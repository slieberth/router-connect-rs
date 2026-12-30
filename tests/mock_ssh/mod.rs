//! Embedded, loopback-only SSH server for transport and BDD tests.
mod scenario;

use anyhow::Result;
use russh::{
    Channel, ChannelId, Disconnect, Pty,
    keys::{Algorithm, HashAlg, PrivateKey},
    server::{self, Auth, ChannelOpenHandle, Msg, Session, VerifiedPublicKey},
};
use std::{path::Path, sync::Arc, time::Duration};
use tempfile::NamedTempFile;
use tokio::{net::TcpListener, sync::oneshot, task::JoinHandle, time::{sleep, timeout}};
use uuid::Uuid;

pub use scenario::PROMPT;

pub struct MockServer {
    addr: std::net::SocketAddr,
    fingerprint: String,
    password: String,
    client_key: NamedTempFile,
    stop: Option<oneshot::Sender<()>>,
    task: Option<JoinHandle<()>>,
}

impl MockServer {
    pub async fn start() -> Result<Self> {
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
        let handler = MockHandler {
            allowed_key,
            password: password.clone(),
            channel: None,
            pty: false,
            shell: false,
            input: Vec::new(),
            response: None,
            prompt: PROMPT,
        };

        // One independent connection per scenario. Binding precedes returning
        // the fixture, so no sleeps, fixed ports or check-then-bind race.
        let task = tokio::spawn(async move {
            let stream = tokio::select! {
                accepted = listener.accept() => match accepted { Ok((stream, _)) => stream, Err(_) => return },
                _ = &mut shutdown => return,
            };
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
        Ok(Self { addr, fingerprint, password, client_key: key_file, stop: Some(stop), task: Some(task) })
    }

    pub fn port(&self) -> u16 { self.addr.port() }
    pub fn fingerprint(&self) -> &str { &self.fingerprint }
    pub fn key_path(&self) -> &Path { self.client_key.path() }
    pub fn password(&self) -> &str { &self.password }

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
    shell: bool,
    input: Vec<u8>,
    response: Option<JoinHandle<()>>,
    prompt: &'static str,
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

    async fn pty_request(&mut self, channel: ChannelId, _: &str, _: u32, _: u32, _: u32, _: u32, _: &[(Pty, u32)], session: &mut Session) -> Result<(), Self::Error> {
        if self.channel == Some(channel) && !self.shell {
            self.pty = true;
            session.channel_success(channel)?;
        } else { session.channel_failure(channel)?; }
        Ok(())
    }

    async fn shell_request(&mut self, channel: ChannelId, session: &mut Session) -> Result<(), Self::Error> {
        if self.channel == Some(channel) && self.pty && !self.shell {
            self.shell = true;
            session.channel_success(channel)?;
            session.data(channel, format!("Mock SSH ready\r\n{PROMPT} ").into_bytes())?;
        } else { session.channel_failure(channel)?; }
        Ok(())
    }

    async fn data(&mut self, channel: ChannelId, data: &[u8], session: &mut Session) -> Result<(), Self::Error> {
        if !self.shell || self.channel != Some(channel) { return Ok(()); }
        if self.input.len().saturating_add(data.len()) > 8192 { return Err(russh::Error::Disconnect); }
        self.input.extend_from_slice(data);
        let Some(end) = self.input.iter().position(|b| *b == b'\n' || *b == b'\r') else { return Ok(()); };
        let command = String::from_utf8_lossy(&self.input[..end]).into_owned();
        self.input.drain(..=end);
        while self.input.first().is_some_and(|b| *b == b'\r' || *b == b'\n') { self.input.remove(0); }
        // Phase 1 fixture supports one in-flight command. Never reorder writes.
        if self.response.as_ref().is_some_and(|task| !task.is_finished()) { return Err(russh::Error::Disconnect); }
        // Scripted interactive context changes; no nested real SSH process.
        self.prompt = match command.as_str() {
            "jump mock-router" => "edge01#",
            "jump unstable" => "unstable#",
            "exit" => PROMPT,
            "" if self.prompt == "unstable#" => "different#",
            _ => self.prompt,
        };
        let chunks = scenario::response(&command, self.prompt);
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
