//! Embedded, loopback-only SSH server for transport and BDD tests.
mod scenario;

use anyhow::Result;
use russh::{
    Channel, ChannelId, Disconnect, Pty,
    keys::{Algorithm, HashAlg, PrivateKey},
    server::{self, Auth, ChannelOpenHandle, Msg, Session, VerifiedPublicKey},
};
use std::{path::Path, sync::{Arc, Mutex, atomic::{AtomicBool, Ordering}}, time::Duration};
use tempfile::NamedTempFile;
use tokio::{net::TcpListener, sync::oneshot, task::JoinHandle, time::{sleep, timeout}};
use uuid::Uuid;

pub use scenario::PROMPT;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum MockVendor { Linux, EarlyShellData, Eos, Ios, Junos, Frr, Sonic, EosRejected, EosConfig, EosTimeout, ZebraRs, ZebraRsModeRejected, ZebraRsModeUnstable, ZebraRsModeWrongHost, Jump }

impl MockVendor {
    fn prompt(self) -> &'static str {
        match self {
            Self::Linux | Self::EarlyShellData | Self::Jump => PROMPT,
            Self::Eos | Self::EosRejected | Self::EosTimeout => "edge01#",
            Self::EosConfig => "edge01(config)#",
            Self::Ios => "ios01#",
            Self::Junos => "tester@mx1>",
            Self::Frr => "frr01#",
            Self::Sonic => "tester@sonic:~$",
            Self::ZebraRs | Self::ZebraRsModeRejected | Self::ZebraRsModeUnstable | Self::ZebraRsModeWrongHost => "zebra-lab>",
        }
    }
}

pub struct MockServer {
    addr: std::net::SocketAddr,
    fingerprint: String,
    password: String,
    client_key: NamedTempFile,
    stop: Option<oneshot::Sender<()>>,
    task: Option<JoinHandle<()>>,
    commands: Arc<Mutex<Vec<String>>>,
    pager_inputs: Arc<Mutex<Vec<u8>>>,
    accepted: Arc<AtomicBool>,
}

impl MockServer {
    pub async fn start() -> Result<Self> {
        Self::start_vendor(MockVendor::Linux).await
    }

    pub async fn start_vendor(vendor: MockVendor) -> Result<Self> {
        // Generate separate, ephemeral host and client identities.
        let host_key = PrivateKey::random(&mut rand::rng(), Algorithm::Ed25519)?;
        let fingerprint = host_key.public_key().fingerprint(HashAlg::Sha256).to_string();
        let client_key = PrivateKey::random(&mut rand::rng(), Algorithm::Ed25519)?;
        let allowed_key = client_key.public_key().fingerprint(HashAlg::Sha256).to_string();
        let mut key_file = NamedTempFile::new()?;
        client_key.write_openssh(key_file.as_file_mut(), Default::default())?;

        let password = Uuid::new_v4().to_string();
        let mut config = server::Config::default();
        config.keys = vec![host_key];
        config.inactivity_timeout = Some(Duration::from_secs(30));
        config.auth_rejection_time = Duration::from_millis(100);
        config.auth_rejection_time_initial = Some(Duration::from_millis(0));
        let config = Arc::new(config);
        let listener = TcpListener::bind(("127.0.0.1", 0)).await?;
        let addr = listener.local_addr()?;
        let (stop, mut shutdown) = oneshot::channel::<()>();
        let commands = Arc::new(Mutex::new(Vec::new()));
        let pager_inputs = Arc::new(Mutex::new(Vec::new()));
        let handler = MockHandler {
            allowed_key,
            password: password.clone(),
            channel: None,
            pty: false,
            rows: 80,
            shell: false,
            input: Vec::new(),
            response: None,
            prompt: vendor.prompt(),
            vendor,
            paging_off: false,
            width: None,
            commands: commands.clone(),
            pager_inputs: pager_inputs.clone(),
            pager_page: None,
            dialog: None,
        };

        // One independent connection per scenario. Binding precedes returning
        // the fixture, so no sleeps, fixed ports or check-then-bind race.
        let accepted = Arc::new(AtomicBool::new(false));
        let accepted_signal = accepted.clone();
        let task = tokio::spawn(async move {
            let stream = tokio::select! {
                accepted = listener.accept() => match accepted { Ok((stream, _)) => stream, Err(_) => return },
                _ = &mut shutdown => return,
            };
            accepted_signal.store(true, Ordering::SeqCst);
            drop(listener);
            let session = tokio::select! {
                result = server::run_stream(config, stream, handler) => match result { Ok(session) => session, Err(_) => return },
                _ = &mut shutdown => return,
            };
            let handle = session.handle();
            let mut session = Box::pin(session);
            tokio::select! {
                _ = &mut session => {},
                _ = &mut shutdown => {
                    let _ = timeout(Duration::from_secs(2), handle.disconnect(
                        Disconnect::ByApplication, "mock fixture shutdown".into(), "en".into()
                    )).await;
                    let _ = timeout(Duration::from_secs(2), session).await;
                }
            }
        });
        Ok(Self { addr, fingerprint, password, client_key: key_file, stop: Some(stop), task: Some(task), commands, pager_inputs, accepted })
    }

    pub fn port(&self) -> u16 { self.addr.port() }
    pub fn fingerprint(&self) -> &str { &self.fingerprint }
    pub fn key_path(&self) -> &Path { self.client_key.path() }
    pub fn password(&self) -> &str { &self.password }
    #[allow(dead_code)]
    pub fn accepted_connection(&self) -> bool { self.accepted.load(Ordering::SeqCst) }
    pub fn commands(&self) -> Vec<String> { self.commands.lock().unwrap().clone() }
    pub fn pager_inputs(&self) -> Vec<u8> { self.pager_inputs.lock().unwrap().clone() }

    pub async fn stop(mut self) -> Result<()> {
        if let Some(stop) = self.stop.take() { let _ = stop.send(()); }
        if let Some(mut task) = self.task.take() {
            match timeout(Duration::from_secs(5), &mut task).await {
                Ok(result) => result?,
                Err(_) => {
                    task.abort();
                    let _ = task.await;
                    anyhow::bail!("mock SSH server did not stop in time");
                }
            }
        }
        Ok(())
    }
}

impl Drop for MockServer {
    fn drop(&mut self) {
        if let Some(stop) = self.stop.take() { let _ = stop.send(()); }
    }
}

struct MockHandler {
    allowed_key: String,
    password: String,
    channel: Option<ChannelId>,
    pty: bool,
    rows: u32,
    shell: bool,
    input: Vec<u8>,
    response: Option<JoinHandle<()>>,
    prompt: &'static str,
    vendor: MockVendor,
    paging_off: bool,
    width: Option<u16>,
    commands: Arc<Mutex<Vec<String>>>,
    pager_inputs: Arc<Mutex<Vec<u8>>>,
    pager_page: Option<u8>,
    dialog: Option<u8>,
}

impl Drop for MockHandler {
    fn drop(&mut self) {
        if let Some(task) = self.response.take() { task.abort(); }
    }
}

impl server::Handler for MockHandler {
    type Error = russh::Error;

    async fn auth_password(&mut self, user: &str, password: &str) -> Result<Auth, Self::Error> {
        Ok(if user == "tester" && password == self.password { Auth::Accept } else { Auth::reject() })
    }

    async fn auth_publickey(&mut self, user: &str, key: VerifiedPublicKey<'_>) -> Result<Auth, Self::Error> {
        let fingerprint = key.public_key.fingerprint(HashAlg::Sha256).to_string();
        Ok(if user == "tester" && fingerprint == self.allowed_key { Auth::Accept } else { Auth::reject() })
    }

    async fn channel_open_session(&mut self, channel: Channel<Msg>, reply: ChannelOpenHandle, _: &mut Session) -> Result<(), Self::Error> {
        // Only a single interactive session is supported. Other channel types
        // remain rejected by russh's default handlers.
        if self.channel.is_none() {
            self.channel = Some(channel.id());
            reply.accept().await;
        } // Dropping an unaccepted reply rejects it.
        Ok(())
    }

    async fn pty_request(&mut self, channel: ChannelId, _: &str, _: u32, rows: u32, _: u32, _: u32, _: &[(Pty, u32)], session: &mut Session) -> Result<(), Self::Error> {
        if self.channel == Some(channel) && !self.shell {
            self.pty = true;
            self.rows = rows;
            session.channel_success(channel)?;
        } else { session.channel_failure(channel)?; }
        Ok(())
    }

    async fn shell_request(&mut self, channel: ChannelId, session: &mut Session) -> Result<(), Self::Error> {
        if self.channel == Some(channel) && self.pty && !self.shell {
            self.shell = true;
            let banner = format!("Mock SSH ready\r\n{} ", self.prompt).into_bytes();
            if self.vendor == MockVendor::EarlyShellData {
                session.data(channel, banner)?;
                session.channel_success(channel)?;
            } else {
                session.channel_success(channel)?;
                session.data(channel, banner)?;
            }
        } else { session.channel_failure(channel)?; }
        Ok(())
    }

    async fn data(&mut self, channel: ChannelId, data: &[u8], session: &mut Session) -> Result<(), Self::Error> {
        if !self.shell || self.channel != Some(channel) { return Ok(()); }
        if let Some(page) = self.pager_page {
            self.pager_inputs.lock().unwrap().extend_from_slice(data);
            if self.response.as_ref().is_some_and(|task| !task.is_finished()) { return Err(russh::Error::Disconnect); }
            let Some((next, chunks)) = scenario::pager_response(page, data, self.prompt) else {
                return Err(russh::Error::Disconnect);
            };
            self.pager_page = next;
            let handle = session.handle();
            self.response = Some(tokio::spawn(async move {
                for chunk in chunks {
                    sleep(chunk.delay).await;
                    if handle.data(channel, chunk.data).await.is_err() { break; }
                }
            }));
            return Ok(());
        }
        if self.input.len().saturating_add(data.len()) > 8192 { return Err(russh::Error::Disconnect); }
        self.input.extend_from_slice(data);
        let Some(end) = self.input.iter().position(|b| *b == b'\n' || *b == b'\r') else { return Ok(()); };
        let command = String::from_utf8_lossy(&self.input[..end]).into_owned();
        self.input.drain(..=end);
        while self.input.first().is_some_and(|b| *b == b'\r' || *b == b'\n') { self.input.remove(0); }
        // Phase 1 fixture supports one in-flight command. Never reorder writes.
        if self.response.as_ref().is_some_and(|task| !task.is_finished()) { return Err(russh::Error::Disconnect); }
        // A separate state machine accepts only explicit dialog answers.
        // Never put dialog input in the mock command log.
        let dialog_chunks = if let Some(stage) = self.dialog.take() {
            use scenario::chunk;
            Some(match (stage, command.as_str()) {
                (1, "yes") => {
                    self.dialog = Some(2);
                    vec![chunk(0, b"yes\r\nPass".to_vec()), chunk(20, b"word: ".to_vec())]
                }
                (2, "demo-token") => vec![chunk(0, format!("demo-token\r\nOK\r\n{} ", self.prompt).into_bytes())],
                (5, "yes") => vec![chunk(0, format!("yes\r\nOK\r\n{} ", self.prompt).into_bytes())],
                (3, "demo-token") => {
                    self.prompt = "zebra-lab>";
                    vec![chunk(0, b"\r\nzebra-lab>".to_vec())]
                }
                (4, _) => {
                    self.dialog = Some(4);
                    vec![chunk(0, b"\r\nPassword: ".to_vec())]
                }
                _ => return Err(russh::Error::Disconnect),
            })
        } else {
            use scenario::chunk;
            match command.as_str() {
                "dialog sequence" => {
                    self.dialog = Some(1);
                    Some(vec![chunk(0, b"dialog sequence\r\nCon".to_vec()), chunk(20, b"firm? ".to_vec())])
                }
                "dialog public" => {
                    self.dialog = Some(5);
                    Some(vec![chunk(0, b"dialog public\r\nConfirm? ".to_vec())])
                }
                "dialog repeat" => {
                    self.dialog = Some(4);
                    Some(vec![chunk(0, b"dialog repeat\r\nPassword: ".to_vec())])
                }
                "dialog wrong order" => {
                    self.dialog = Some(2);
                    Some(vec![chunk(0, b"dialog wrong order\r\nPassword: ".to_vec())])
                }
                "dialog noecho" => {
                    self.dialog = Some(2);
                    Some(vec![chunk(0, b"WRONG\r\nPassword: ".to_vec())])
                }
                "dialog missing" => Some(vec![chunk(0, format!("dialog missing\r\nPassword: \r\n{} ", self.prompt).into_bytes())]),
                "dialog unknown" => Some(vec![chunk(0, b"dialog unknown\r\nOther question? ".to_vec())]),
                "jump dialog" => {
                    self.dialog = Some(3);
                    Some(vec![chunk(0, b"jump dialog\r\nPass".to_vec()), chunk(20, b"word: ".to_vec())])
                }
                _ => None,
            }
        };
        if let Some(chunks) = dialog_chunks {
            let handle = session.handle();
            self.response = Some(tokio::spawn(async move {
                for chunk in chunks {
                    sleep(chunk.delay).await;
                    if handle.data(channel, chunk.data).await.is_err() { break; }
                }
            }));
            return Ok(());
        }
        // Scripted interactive context changes; no nested real SSH process.
        self.prompt = match (self.vendor, command.as_str()) {
            (MockVendor::Jump, "jump zebra") => "zebra-lab>",
            (MockVendor::Jump, "jump leaf") => "leaf01#",
            (MockVendor::Jump, "jump ambiguous") => PROMPT,
            (MockVendor::Jump, "jump password" | "jump hostkey") => self.prompt,
            (MockVendor::Jump, "jump wrong") => "wrong-host>",
            (MockVendor::Jump, "configure") if self.prompt == "zebra-lab>" => "zebra-lab#",
            (MockVendor::Jump, "exit") if self.prompt == "zebra-lab#" || self.prompt == "leaf01#" => "zebra-lab>",
            (MockVendor::Jump, "exit") if self.prompt == "zebra-lab>" => PROMPT,
            (MockVendor::Jump, "wrong return") => "wrong-host>",
            (MockVendor::ZebraRs | MockVendor::ZebraRsModeUnstable, "configure") => "zebra-lab#",
            (MockVendor::ZebraRsModeWrongHost, "configure") => "wrong-host#",
            (MockVendor::ZebraRsModeRejected, "configure") => self.prompt,
            (MockVendor::ZebraRs, "exit") if self.prompt == "zebra-lab#" => "zebra-lab>",
            (MockVendor::ZebraRsModeUnstable, "") if self.prompt == "zebra-lab#" => "wrong-host#",
            _ => match command.as_str() {
            "jump mock-router" => "edge01#",
            "jump unstable" => "unstable#",
            "exit" => PROMPT,
            "" if self.prompt == "unstable#" => "different#",
            _ => self.prompt,
            },
        };
        self.commands.lock().unwrap().push(command.clone());
        let response_vendor = if self.vendor == MockVendor::Jump && self.prompt.starts_with("zebra-lab") {
            MockVendor::ZebraRs
        } else { self.vendor };
        if response_vendor == MockVendor::ZebraRs && command == "show ip route" && self.rows <= 5 {
            self.pager_page = Some(1);
        }
        let chunks = scenario::vendor_response(response_vendor, &command, self.prompt, self.rows,
            &mut self.paging_off, &mut self.width)
            .unwrap_or_else(|| scenario::response(&command, self.prompt));
        let handle = session.handle();
        // Crucial: delay OUTSIDE the handler, so russh can flush earlier chunks
        // and process a disconnect while the next response is delayed.
        self.response = Some(tokio::spawn(async move {
            for chunk in chunks {
                sleep(chunk.delay).await;
                if handle.data(channel, chunk.data).await.is_err() { break; }
            }
        }));
        Ok(())
    }
}
