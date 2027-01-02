use anyhow::{Context, Result, bail, ensure};
use russh::{Channel, ChannelMsg, Disconnect, client};
use russh::keys::{HashAlg, PublicKeyOrCertificate, load_secret_key};
use russh::keys::key::PrivateKeyWithHashAlg;
use std::{collections::VecDeque, path::PathBuf, sync::Arc, time::Duration};
use tokio::time::{Instant, timeout_at};

const MAX_STARTUP_BYTES: usize = 8 * 1024 * 1024;
const MAX_STARTUP_EVENTS: usize = 4096;

pub struct ConnectConfig {
    pub host: String,
    pub port: u16,
    pub username: String,
    pub host_fingerprints: Vec<String>,
    pub connect_timeout: Duration,
    pub terminal: String,
    pub columns: u32,
    pub rows: u32,
}

impl ConnectConfig {
    /// Validate local inputs without performing DNS, network I/O or authentication.
    pub fn validate(&self) -> Result<()> {
        ensure!(!self.host.is_empty() && !self.host.chars().any(|c| c.is_whitespace() || c.is_control()),
            "invalid SSH host");
        ensure!(self.port != 0, "SSH port must be positive");
        ensure!(!self.username.trim().is_empty() && !self.username.chars().any(char::is_control),
            "invalid SSH username");
        ensure!(!self.terminal.is_empty() && self.terminal.len() <= 128
            && self.terminal.bytes().all(|b| b.is_ascii_graphic()), "invalid PTY terminal");
        ensure!((1..=65535).contains(&self.columns) && (1..=65535).contains(&self.rows),
            "PTY dimensions must be in 1..=65535");
        ensure!(!self.host_fingerprints.is_empty(), "at least one verified host fingerprint is required");
        ensure!(self.host_fingerprints.iter().all(|fp| valid_fingerprint(fp)),
            "fingerprints must use OpenSSH SHA256 format");
        checked_deadline(self.connect_timeout, "connection")?;
        Ok(())
    }
}

fn valid_fingerprint(fp: &str) -> bool {
    // SHA-256 is 32 bytes: 43 unpadded base64 characters. The last
    // character has two zero padding bits. No decoding dependency needed.
    fp.strip_prefix("SHA256:").is_some_and(|s| {
        s.len() == 43 && s.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'+' || b == b'/')
            && s.as_bytes().last().is_some_and(|b| b"AEIMQUYcgkosw048".contains(b))
    })
}

fn checked_deadline(limit: Duration, operation: &str) -> Result<Instant> {
    ensure!(!limit.is_zero(), "{operation} timeout must be positive");
    Instant::now().checked_add(limit).with_context(|| format!("{operation} deadline overflow"))
}

/// Explicit authentication choice. Secrets are deliberately not Debug or Display.
pub enum AuthMethod {
    Password(String),
    PrivateKey {
        path: PathBuf,
        passphrase: Option<String>,
    },
}

// Internal selection retains the original public AuthMethod enum.
enum ConnectionAuth {
    Standard(AuthMethod),
    KeyboardInteractive(String),
}

struct HostVerifier {
    fingerprints: Vec<String>,
}

impl client::Handler for HostVerifier {
    type Error = russh::Error;

    async fn check_server_key(
        &mut self,
        presented: &PublicKeyOrCertificate,
    ) -> std::result::Result<bool, Self::Error> {
        // Phase 1 supports pinned plain host keys, not SSH host certificates.
        if presented.certificate().is_some() {
            return Ok(false);
        }
        let fingerprint = presented.public_key().fingerprint(HashAlg::Sha256).to_string();
        Ok(self.fingerprints.iter().any(|expected| expected == &fingerprint))
    }
}

#[derive(Debug, PartialEq, Eq)]
pub enum ReadEvent {
    Data(Vec<u8>),
    ExtendedData { stream: u32, data: Vec<u8> },
    Timeout,
    Closed,
}

pub struct CliTransport {
    session: client::Handle<HostVerifier>,
    channel: Channel<client::Msg>,
    pending: VecDeque<ReadEvent>,
    pending_bytes: usize,
    closed: bool,
}

impl CliTransport {
    /// Backward-compatible password-only entry point.
    pub async fn connect(config: ConnectConfig, password: String) -> Result<Self> {
        Self::connect_with_auth(config, AuthMethod::Password(password)).await
    }

    /// Connect using exactly the selected authentication method; no implicit fallback.
    pub async fn connect_with_auth(config: ConnectConfig, auth: AuthMethod) -> Result<Self> {
        Self::connect_selected(config, ConnectionAuth::Standard(auth)).await
    }

    /// Explicit password-based SSH keyboard-interactive authentication.
    /// No password-method fallback, repeated secret, or MFA response.
    pub async fn connect_keyboard_interactive(config: ConnectConfig, password: String) -> Result<Self> {
        Self::connect_selected(config, ConnectionAuth::KeyboardInteractive(password)).await
    }

    async fn connect_selected(config: ConnectConfig, auth: ConnectionAuth) -> Result<Self> {
        config.validate()?;
        let deadline = checked_deadline(config.connect_timeout, "connection")?;
        let verifier = HostVerifier { fingerprints: config.host_fingerprints };
        let mut session = timeout_at(deadline, client::connect(
            Arc::new(client::Config::default()),
            (config.host.as_str(), config.port),
            verifier,
        )).await.context("SSH connect timeout")?.context("SSH connect or host-key verification failed")?;

        let authenticated = match auth {
            ConnectionAuth::Standard(AuthMethod::Password(password)) => {
                timeout_at(deadline, session.authenticate_password(config.username, password))
                    .await.context("password authentication timeout")??.success()
            }
            ConnectionAuth::KeyboardInteractive(password) => {
                authenticate_keyboard_interactive(
                    &mut session,
                    config.username,
                    &password,
                    deadline,
                ).await?
            }
            ConnectionAuth::Standard(AuthMethod::PrivateKey { path, passphrase }) => {
                // Key parsing/decryption can block; keep it off the async executor.
                let key = timeout_at(deadline, tokio::task::spawn_blocking(move || {
                    load_secret_key(&path, passphrase.as_deref())
                })).await.context("private key loading timeout")?
                    .context("private key loading task failed")?
                    .context("cannot load private key; check file format and passphrase")?;

                // For RSA use the server-advertised SHA-2 algorithm if present.
                // Never fall back to legacy RSA/SHA-1. Non-RSA keys ignore this hash.
                let hash = timeout_at(deadline, session.best_supported_rsa_hash())
                    .await.context("RSA algorithm negotiation timeout")??
                    .flatten()
                    .or(Some(HashAlg::Sha256));
                let key = PrivateKeyWithHashAlg::new(Arc::new(key), hash);
                timeout_at(deadline, session.authenticate_publickey(config.username, key))
                    .await.context("public key authentication timeout")??.success()
            }
        };
        ensure!(authenticated, "selected authentication rejected or additional authentication required");

        let channel = timeout_at(deadline, session.channel_open_session())
            .await.context("channel open timeout")??;
        let mut transport = Self {
            session, channel, pending: VecDeque::new(), pending_bytes: 0, closed: false,
        };
        let setup: Result<()> = async {
        timeout_at(deadline, transport.channel.request_pty(
            true, &config.terminal, config.columns, config.rows, 0, 0, &[],
        )).await.context("PTY request timeout")??;
        transport.await_request_reply(deadline, "PTY").await?;
        timeout_at(deadline, transport.channel.request_shell(true))
            .await.context("shell request timeout")??;
        transport.await_request_reply(deadline, "shell").await?;
        Ok(())
        }.await;
        if let Err(error) = setup {
            // Keep the original error; allow a separate bounded cleanup budget.
            let _ = transport.disconnect(Duration::from_secs(2)).await;
            return Err(error);
        }
        Ok(transport)
    }

    async fn await_request_reply(&mut self, deadline: Instant, request: &str) -> Result<()> {
        loop {
            ensure!(Instant::now() < deadline, "{request} reply timeout");
            let msg = timeout_at(deadline, self.channel.wait()).await
                .with_context(|| format!("{request} reply timeout"))?;
            match msg {
                Some(ChannelMsg::Success) => return Ok(()),
                Some(ChannelMsg::Failure) => bail!("{request} denied by SSH server"),
                Some(ChannelMsg::Data { data }) => queue_startup(
                    &mut self.pending, &mut self.pending_bytes, ReadEvent::Data(data.to_vec()))?,
                Some(ChannelMsg::ExtendedData { ext, data }) => queue_startup(
                    &mut self.pending, &mut self.pending_bytes, ReadEvent::ExtendedData { stream: ext, data: data.to_vec() })?,
                Some(ChannelMsg::Eof | ChannelMsg::Close) | None => bail!("channel closed during {request}"),
                _ => {}
            }
        }
    }

    /// Sends bytes unchanged. No newline, echo handling, prompt matching or retry.
    pub async fn write(&self, data: &[u8], limit: Duration) -> Result<()> {
        ensure!(!self.closed, "channel already closed");
        let deadline = checked_deadline(limit, "write")?;
        timeout_at(deadline, self.channel.data(data)).await.context("write timeout")??;
        Ok(())
    }

    /// Read one SSH data event, preserving bytes and extended-data stream number.
    /// Control messages do not reset the deadline.
    pub async fn read(&mut self, limit: Duration) -> Result<ReadEvent> {
        // Validate even when buffered data is available. Zero is a
        // nonblocking buffered read; it never waits on the wire.
        let deadline = Instant::now().checked_add(limit).context("read deadline overflow")?;
        if let Some(event) = self.pending.pop_front() {
            self.pending_bytes -= event_bytes(&event);
            return Ok(event);
        }
        if self.closed {
            return Ok(ReadEvent::Closed);
        }
        loop {
            if Instant::now() >= deadline { return Ok(ReadEvent::Timeout); }
            match timeout_at(deadline, self.channel.wait()).await {
                Err(_) => return Ok(ReadEvent::Timeout),
                Ok(Some(ChannelMsg::Data { data })) if !data.is_empty() =>
                    return Ok(ReadEvent::Data(data.to_vec())),
                Ok(Some(ChannelMsg::ExtendedData { ext, data })) if !data.is_empty() =>
                    return Ok(ReadEvent::ExtendedData { stream: ext, data: data.to_vec() }),
                Ok(Some(ChannelMsg::Eof | ChannelMsg::Close) | None) => {
                    self.closed = true;
                    return Ok(ReadEvent::Closed);
                }
                Ok(_) => {}
            }
        }
    }

    pub async fn disconnect(self, limit: Duration) -> Result<()> {
        let deadline = checked_deadline(limit, "disconnect")?;
        timeout_at(deadline, self.session.disconnect(
            Disconnect::ByApplication, "client disconnect", "en",
        )).await.context("disconnect timeout")??;
        Ok(())
    }
}


const MAX_AUTH_CHALLENGES: usize = 8;

async fn authenticate_keyboard_interactive(
    session: &mut client::Handle<HostVerifier>,
    username: String,
    password: &str,
    deadline: Instant,
) -> Result<bool> {
    use client::KeyboardInteractiveAuthResponse;

    let mut response = timeout_at(
        deadline,
        session.authenticate_keyboard_interactive_start(
            username,
            None::<String>,
        ),
    )
    .await
    .context("keyboard-interactive authentication timeout")??;

    let mut password_sent = false;
    let mut rounds = 0;

    loop {
        match response {
            KeyboardInteractiveAuthResponse::Success => {
                ensure!(
                    password_sent,
                    "no password challenge received"
                );
                return Ok(true);
            }

            KeyboardInteractiveAuthResponse::Failure { .. } => {
                return Ok(false);
            }

            KeyboardInteractiveAuthResponse::InfoRequest {
                prompts, ..
            } => {
                ensure!(
                    rounds < MAX_AUTH_CHALLENGES,
                    "too many authentication challenges"
                );

                rounds += 1;

                let answers = keyboard_interactive_answers(
                    &prompts,
                    password,
                    &mut password_sent,
                )?;

                response = timeout_at(
                    deadline,
                    session.authenticate_keyboard_interactive_respond(
                        answers
                    ),
                )
                .await
                .context("keyboard-interactive response timeout")??;
            }
        }
    }
}

fn keyboard_interactive_answers(
    prompts: &[client::Prompt],
    password: &str,
    password_sent: &mut bool,
) -> Result<Vec<String>> {
    if prompts.is_empty() {
        return Ok(Vec::new());
    }

    ensure!(
        prompts.len() == 1 && !*password_sent,
        "unsupported keyboard-interactive challenge"
    );

    let prompt = &prompts[0];

    ensure!(
        !prompt.echo
            && prompt.prompt.trim().eq_ignore_ascii_case("password:"),
        "unsupported keyboard-interactive password prompt"
    );

    *password_sent = true;

    Ok(vec![password.to_owned()])
}

fn event_bytes(event: &ReadEvent) -> usize {
    match event {
        ReadEvent::Data(data) | ReadEvent::ExtendedData { data, .. } => data.len(),
        _ => 0,
    }
}

fn queue_startup(queue: &mut VecDeque<ReadEvent>, bytes: &mut usize, event: ReadEvent) -> Result<()> {
    let len = event_bytes(&event);
    if len == 0 { return Ok(()); }
    ensure!(queue.len() < MAX_STARTUP_EVENTS && bytes.saturating_add(len) <= MAX_STARTUP_BYTES,
        "SSH startup data limit exceeded");
    *bytes += len;
    queue.push_back(event);
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn startup_buffer_limits_bytes_and_event_count() {
        let mut queue = VecDeque::new();
        let mut bytes = 0;
        queue_startup(&mut queue, &mut bytes, ReadEvent::Data(vec![0; MAX_STARTUP_BYTES])).unwrap();
        assert!(queue_startup(&mut queue, &mut bytes, ReadEvent::Data(vec![1])).is_err());
        assert_eq!(queue.len(), 1);
        assert_eq!(bytes, MAX_STARTUP_BYTES);
        queue.clear();
        bytes = 0;
        for _ in 0..MAX_STARTUP_EVENTS {
            queue_startup(&mut queue, &mut bytes, ReadEvent::ExtendedData { stream: 1, data: vec![1] }).unwrap();
        }
        assert!(queue_startup(&mut queue, &mut bytes, ReadEvent::Data(vec![1])).is_err());
        queue_startup(&mut queue, &mut bytes, ReadEvent::Data(vec![])).unwrap();
        assert_eq!(bytes, MAX_STARTUP_EVENTS);
    }
}

#[cfg(test)]
mod keyboard_interactive_tests {
    use super::*;

    fn prompt(text: &str, echo: bool) -> client::Prompt {
        client::Prompt {
            prompt: text.into(),
            echo,
        }
    }

    #[test]
    fn accepts_password_and_empty_challenges() {
        let mut sent = false;

        assert!(
            keyboard_interactive_answers(&[], "test", &mut sent)
                .unwrap().is_empty()
        );

        assert_eq!(
            keyboard_interactive_answers(
                &[prompt("Password: ", false)],
                "test",
                &mut sent,
            ).unwrap(),
            vec!["test".to_owned()]
        );

        assert!(sent);

        assert!(
            keyboard_interactive_answers(&[], "test", &mut sent)
                .unwrap().is_empty()
        );
    }

    #[test]
    fn rejects_repeated_password_challenge() {
        let mut sent = true;

        assert!(keyboard_interactive_answers(
            &[prompt("Password:", false)],
            "test",
            &mut sent,
        ).is_err());
    }

    #[test]
    fn rejects_unsupported_challenges() {
        for prompts in [
            vec![prompt("OTP:", false)],
            vec![prompt("Password:", true)],
            vec![
                prompt("Password:", false),
                prompt("OTP:", false),
            ],
        ] {
            let mut sent = false;

            assert!(keyboard_interactive_answers(
                &prompts, "test", &mut sent,
            ).is_err());

            assert!(!sent);
        }
    }
}
