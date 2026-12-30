use std::time::Duration;

/// One explicit write to the SSH channel after a relative delay.
/// SSH client read boundaries are intentionally NOT assumed to match writes.
pub(super) struct Chunk {
    pub delay: Duration,
    pub data: Vec<u8>,
}

fn chunk(ms: u64, data: impl Into<Vec<u8>>) -> Chunk {
    Chunk { delay: Duration::from_millis(ms), data: data.into() }
}

pub const PROMPT: &str = "tester@mock:~$";

/// No real shell is executed. All responses come from a fixed command dictionary.
pub(super) fn response(command: &str) -> Vec<Chunk> {
    match command {
        "show version" => vec![
            chunk(0, b"show ver".to_vec()),
            chunk(50, b"sion\r\n".to_vec()),
            chunk(50, b"Mock OS 1.0\r\n".to_vec()),
            chunk(50, b"tester@".to_vec()),
            chunk(50, b"mock:~$ ".to_vec()),
        ],
        "show delayed" => vec![
            chunk(0, b"show delayed\r\nSTART\r\n".to_vec()),
            chunk(1200, b"END\r\n".to_vec()),
            chunk(0, format!("{PROMPT} ").into_bytes()),
        ],
        "whoami" => vec![chunk(0, format!("whoami\r\ntester\r\n{PROMPT} ").into_bytes())],
        "true" => vec![chunk(0, format!("true\r\n{PROMPT} ").into_bytes())],
        _ => vec![chunk(0, format!("{command}\r\n% Unknown mock command\r\n{PROMPT} ").into_bytes())],
    }
}
