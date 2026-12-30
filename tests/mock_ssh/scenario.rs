use std::time::Duration;

/// One explicit write to the SSH channel after a relative delay.
/// SSH client read boundaries are intentionally NOT assumed to match writes.
pub(super) struct Chunk {
    pub delay: Duration,
    pub data: Vec<u8>,
}

pub(super) fn chunk(ms: u64, data: impl Into<Vec<u8>>) -> Chunk {
    Chunk { delay: Duration::from_millis(ms), data: data.into() }
}

pub const PROMPT: &str = "tester@mock:~$";

/// No real shell is executed. All responses come from a fixed command dictionary.
pub(super) fn response(command: &str, prompt: &str) -> Vec<Chunk> {
    match command {
        "" => vec![
            chunk(0, b"\r\n".to_vec()),
            chunk(25, prompt.as_bytes()[..prompt.len()/2].to_vec()),
            chunk(25, format!("{} ", &prompt[prompt.len()/2..]).into_bytes()),
        ],
        "jump zebra" | "jump leaf" | "jump wrong" | "jump ambiguous" | "wrong return" => vec![
            chunk(0, format!("{command}\r\nMock context changed\r\n").into_bytes()),
            chunk(25, prompt.as_bytes()[..prompt.len()-1].to_vec()),
            chunk(25, prompt.as_bytes()[prompt.len()-1..].to_vec()),
        ],
        "jump password" => vec![chunk(0, b"jump password\r\nPassword: ".to_vec())],
        "jump hostkey" => vec![chunk(0, b"jump hostkey\r\nAre you sure you want to continue connecting (yes/no/[fingerprint])? ".to_vec())],
        "jump mock-router" => vec![
            chunk(0, b"jump mock-router\r\nMock context changed\r\ntransient#".to_vec()),
            chunk(50, format!("\r\n{prompt} ").into_bytes()),
        ],
        "jump unstable" | "exit" => vec![
            chunk(0, format!("{command}\r\nMock context changed\r\n").into_bytes()),
            chunk(50, format!("{prompt} ").into_bytes()),
        ],
        "echo repeated" => vec![
            chunk(0, format!("echo repeated\r\necho repeated\r\n{prompt} ").into_bytes()),
        ],
        "show noecho" => vec![
            chunk(0, format!("DATA WITHOUT ECHO\r\nshow noecho\r\n{prompt} ").into_bytes()),
        ],
        "show prefixed" => vec![
            chunk(0, format!("{prompt} show prefixed\r\nPREFIX OK\r\n{prompt} ").into_bytes()),
        ],
        "show slowecho" => vec![
            chunk(0, b"show ".to_vec()),
            chunk(650, format!("slowecho\r\nSLOW OK\r\n{prompt} ").into_bytes()),
        ],
        "show falseprompt" => vec![
            chunk(0, format!("show falseprompt\r\n{prompt} ").into_bytes()),
            chunk(60, b"\r\nSTILL RUNNING\r\n".to_vec()),
            chunk(60, format!("{prompt} ").into_bytes()),
        ],
        "show unsolicited" => vec![
            chunk(0, format!("show unsolicited\r\nOK\r\n{prompt} ").into_bytes()),
            chunk(600, b"\r\nASYNC EVENT\r\n".to_vec()),
        ],
        "show neverprompt" => vec![
            chunk(0, b"show neverprompt\r\nPARTIAL\r\n".to_vec()),
        ],
        "show silent" => vec![],
        "show continuous" => {
            let mut chunks = vec![chunk(0, b"show continuous\r\nSTART\r\n".to_vec())];
            for i in 0..20 {
                chunks.push(chunk(80, format!("LINE {i}\r\n").into_bytes()));
            }
            chunks.push(chunk(0, format!("{prompt} ").into_bytes()));
            chunks
        }
        "show version" => vec![
            chunk(0, b"show ver".to_vec()),
            chunk(50, b"sion\r\n".to_vec()),
            chunk(50, b"Mock OS 1.0\r\n".to_vec()),
            chunk(50, prompt.as_bytes()[..prompt.len()/2].to_vec()),
            chunk(50, format!("{} ", &prompt[prompt.len()/2..]).into_bytes()),
        ],
        "show delayed" => vec![
            chunk(0, b"show delayed\r\nSTART\r\n".to_vec()),
            chunk(1200, b"END\r\n".to_vec()),
            chunk(0, format!("{prompt} ").into_bytes()),
        ],
        "whoami" => vec![chunk(0, format!("whoami\r\ntester\r\n{prompt} ").into_bytes())],
        "true" => vec![chunk(0, format!("true\r\n{prompt} ").into_bytes())],
        _ => vec![chunk(0, format!("{command}\r\n% Unknown mock command\r\n{prompt} ").into_bytes())],
    }
}

/// Stateful vendor fixtures. These model the preparation contract, not the
/// complete real vendor CLI. Only the matching vendor's commands change state.
pub(super) fn vendor_response(
    vendor: super::MockVendor, command: &str, prompt: &str, rows: u32,
    paging_off: &mut bool, width: &mut Option<u16>,
) -> Option<Vec<Chunk>> {
    use super::MockVendor::*;
    if matches!(vendor, ZebraRs | ZebraRsModeRejected | ZebraRsModeUnstable | ZebraRsModeWrongHost) {
        match command {
            "configure" if vendor == ZebraRsModeRejected => {
                return Some(vec![chunk(0, format!("configure\r\n% No such command: configure\r\n{prompt}").into_bytes())]);
            }
            "configure" if vendor == ZebraRsModeWrongHost => {
                return Some(vec![
                    chunk(0, b"configure\r\nzebra-lab#".to_vec()),
                    chunk(50, format!("\r\n{prompt}").into_bytes()),
                ]);
            }
            "configure" | "exit" => {
                return Some(vec![
                    chunk(0, format!("{command}\r\n").into_bytes()),
                    chunk(25, prompt.as_bytes()[..prompt.len()-1].to_vec()),
                    chunk(25, prompt.as_bytes()[prompt.len()-1..].to_vec()),
                ]);
            }
            "show" if prompt.ends_with('#') => {
                return Some(vec![chunk(0, format!("show\r\n{prompt}").into_bytes())]);
            }
            _ => {}
        }
    }
    if vendor == ZebraRs {
        match command {
            "show ip route" if rows <= 5 => {
                return Some(vec![
                    chunk(0, b"show ip route\r\n\x1b[?2004l\r\x1b[?1h".to_vec()),
                    chunk(20, b"\x1b=\rCodes: K - kernel\r\nPAGE ONE\r\n:".to_vec()),
                    chunk(20, b"\x1b[".to_vec()),
                    chunk(20, b"K".to_vec()),
                ]);
            }
            "show ip route" => {
                return Some(vec![
                    chunk(0, b"show ip ".to_vec()),
                    chunk(20, b"route\r\nCodes: K - kernel\r\n".to_vec()),
                    chunk(20, b"K  *> 0.0.0.0/0 via 172.17.0.1\r\n".to_vec()),
                    chunk(20, format!("{prompt}").into_bytes()),
                ]);
            }
            "show auto-end" => {
                return Some(vec![
                    chunk(0, b"show auto-end\r\n\x1b[?1h\x1b=DATA\r\n\x1b[7m(END)\x1b[m\x1b[K".to_vec()),
                    chunk(50, format!("\r\x1b[K\x1b[?1l\x1b>{prompt}").into_bytes()),
                ]);
            }
            "show literal-colon" => {
                return Some(vec![
                    chunk(0, b"show literal-colon\r\nORDINARY OUTPUT\r\n:\x1b[K".to_vec()),
                    chunk(650, format!("\r\nAFTER COLON\r\n{prompt}").into_bytes()),
                ]);
            }
            "show invalid-command" => {
                return Some(vec![chunk(0, format!("{command}\r\n% No such command: {command}\r\n{prompt}").into_bytes())]);
            }
            _ => {}
        }
    }
    if command == "show vendor status" {
        let paging = if matches!(vendor, Linux | Sonic) { "N/A" }
            else if *paging_off { "OFF" } else { "ON" };
        let width = width.map(|w| w.to_string()).unwrap_or_else(|| "PTY".into());
        return Some(vec![chunk(0, format!("{command}\r\nPAGING={paging}\r\nWIDTH={width}\r\n{prompt} ").into_bytes())]);
    }
    if vendor == EosRejected && command == "terminal length 0" {
        return Some(vec![chunk(0, format!("{command}\r\n% Invalid input detected\r\n{prompt} ").into_bytes())]);
    }
    if vendor == EosTimeout && command == "terminal length 0" {
        return Some(vec![chunk(0, format!("{command}\r\nPARTIAL\r\n").into_bytes())]);
    }
    let accepted_paging = match vendor {
        Eos | Ios => command == "terminal length 0",
        Junos => command == "set cli screen-length 0",
        Frr => command == "no terminal paginate",
        _ => false,
    };
    if accepted_paging {
        *paging_off = true;
        return Some(vec![chunk(0, format!("{command}\r\nPagination disabled\r\n{prompt} ").into_bytes())]);
    }
    let requested_width = match vendor {
        Ios => command.strip_prefix("terminal width "),
        Junos => command.strip_prefix("set cli screen-width "),
        _ => None,
    };
    if let Some(value) = requested_width.and_then(|s| s.parse::<u16>().ok()) {
        *width = Some(value);
        return Some(vec![chunk(0, format!("{command}\r\nTerminal width set\r\n{prompt} ").into_bytes())]);
    }
    None
}

/// Byte-for-byte pager clearing and final mode exit follow the observed trace.
/// The line content is deterministic, not a reconstruction of live routes.
pub(super) fn pager_response(page: u8, input: &[u8], prompt: &str) -> Option<(Option<u8>, Vec<Chunk>)> {
    if input.len() != 1 { return None; }
    match (page, input[0]) {
        (1, b' ') => Some((Some(2), vec![
            chunk(0, b"\r\x1b[KPAGE TWO\r\n:".to_vec()),
            chunk(20, b"\x1b[K".to_vec()),
        ])),
        (2, b' ') => Some((Some(3), vec![
            chunk(0, b"\r\x1b[KPAGE THREE\r\n\x1b[7m(EN".to_vec()),
            chunk(20, b"D)\x1b[m\x1b[K".to_vec()),
        ])),
        (3, b'q') => Some((None, vec![
            chunk(0, format!("\r\x1b[K\x1b[?1l\x1b>\x1b[?2004h{prompt}").into_bytes()),
        ])),
        _ => None,
    }
}
