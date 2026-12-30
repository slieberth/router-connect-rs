mod mock_ssh;

use router_connect_rs::{AuthMethod, CliTransport, ConnectConfig, ReadEvent};
use std::time::Duration;

fn config(server: &mock_ssh::MockServer) -> ConnectConfig {
    ConnectConfig {
        host: "127.0.0.1".into(), port: server.port(), username: "tester".into(),
        host_fingerprints: vec![server.fingerprint().into()], connect_timeout: Duration::from_secs(5),
        terminal: "vt100".into(), columns: 200, rows: 80,
    }
}

async fn read_until_prompt(cli: &mut CliTransport) -> Vec<u8> {
    let mut buffer = Vec::new();
    tokio::time::timeout(Duration::from_secs(5), async {
        loop {
            match cli.read(Duration::from_secs(5)).await.unwrap() {
                ReadEvent::Data(data) => buffer.extend_from_slice(&data),
                _ => panic!("expected data before mock prompt"),
            }
            if buffer.ends_with(format!("{} ", mock_ssh::PROMPT).as_bytes()) { break; }
        }
    }).await.expect("mock prompt timed out");
    buffer
}

#[tokio::test]
async fn password_authentication_over_real_ssh() {
    let server = mock_ssh::MockServer::start().await.unwrap();
    let mut cli = CliTransport::connect_with_auth(config(&server), AuthMethod::Password(server.password().to_owned())).await.unwrap();
    read_until_prompt(&mut cli).await;
    cli.write(b"whoami\n", Duration::from_secs(5)).await.unwrap();
    assert_eq!(read_until_prompt(&mut cli).await, b"whoami\r\ntester\r\ntester@mock:~$ ");
    cli.disconnect(Duration::from_secs(5)).await.unwrap();
    server.stop().await.unwrap();
}

#[tokio::test]
async fn incorrect_password_rejected() {
    let server = mock_ssh::MockServer::start().await.unwrap();
    let result = CliTransport::connect_with_auth(config(&server), AuthMethod::Password("wrong-fixture-password".into())).await;
    assert!(matches!(result, Err(e) if e.to_string().contains("selected authentication rejected")));
    server.stop().await.unwrap();
}

#[tokio::test]
async fn public_key_authentication_over_real_ssh() {
    let server = mock_ssh::MockServer::start().await.unwrap();
    let mut cli = CliTransport::connect_with_auth(config(&server), AuthMethod::PrivateKey {
        path: server.key_path().to_path_buf(), passphrase: None,
    }).await.unwrap();
    read_until_prompt(&mut cli).await;
    cli.write(b"true\n", Duration::from_secs(5)).await.unwrap();
    assert_eq!(read_until_prompt(&mut cli).await, b"true\r\ntester@mock:~$ ");
    cli.disconnect(Duration::from_secs(5)).await.unwrap();
    server.stop().await.unwrap();
}
