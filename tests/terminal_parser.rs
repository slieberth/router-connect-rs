#[path = "fixtures/terminal.rs"]
mod fixtures;

use router_connect_rs::{TerminalError, TerminalLimits, TerminalParser};

#[test]
fn every_fixture_at_every_split_boundary() {
    for case in fixtures::FIXTURES {
        let f = fixtures::fixture(case.name).unwrap();
        for split in 0..=f.raw.len() {
            let mut parser = TerminalParser::new();
            parser.push(&f.raw[..split]).unwrap();
            parser.push(&f.raw[split..]).unwrap();
            parser.finish().unwrap();
            assert_eq!(parser.text(), f.expected, "{} at split {split}", f.name);
            assert_eq!(parser.raw(), f.raw);
        }
        let mut parser = TerminalParser::new();
        for chunk in f.raw.chunks(1) { parser.push(chunk).unwrap(); }
        parser.finish().unwrap();
        assert_eq!(parser.text(), f.expected, "{} bytewise", f.name);
        assert_eq!(parser.raw(), f.raw);
    }
}

#[test]
fn incremental_view_retains_prompt_whitespace_and_pending_sequences() {
    let mut p = TerminalParser::new();
    p.push(b"line\r\n\x1b[").unwrap();
    assert_eq!(p.completed_text(), "line\n");
    assert_eq!(p.current_line(), "");
    p.push(b"32m\xc3").unwrap();
    assert_eq!(p.text(), "line\n");
    p.push(b"\xbc$ ").unwrap();
    assert_eq!(p.current_line(), "ü$ ");
    p.finish().unwrap();
    p.finish().unwrap();
    assert_eq!(p.push(b"x"), Err(TerminalError::Finished));
}

#[test]
fn incomplete_and_invalid_sequences_are_counted() {
    let mut p = TerminalParser::new();
    p.push(b"a\xe2\x82b\xff\x1b[31").unwrap();
    p.finish().unwrap();
    assert_eq!(p.text(), "a�b�");
    assert_eq!(p.stats().invalid_utf8, 2);
    assert_eq!(p.stats().incomplete_sequences, 1);
    let mut p = TerminalParser::new();
    p.push(b"\xf0\x9f").unwrap();
    p.finish().unwrap();
    assert_eq!(p.text(), "�");
    assert_eq!(p.stats().invalid_utf8, 1);
}

#[test]
fn unsupported_screen_commands_are_reported() {
    let mut p = TerminalParser::new();
    p.push(b"abc\x1b[2J\x1b[1;1H\x1bPignored\x1b\\\xc2\x9b").unwrap();
    p.finish().unwrap();
    assert_eq!(p.text(), "abc");
    assert_eq!(p.stats().unsupported_sequences, 3);
    assert_eq!(p.stats().control_sequences, 3);
}

#[test]
fn erase_modes_and_unicode_overwrite() {
    let mut p = TerminalParser::new();
    p.push("äbc\rX\x1b[1K".as_bytes()).unwrap();
    assert_eq!(p.text(), "  c");
    p.push(b"\x1b[2K\rOK\r\n").unwrap();
    assert_eq!(p.text(), "OK\n");
}

#[test]
fn bounded_raw_line_and_normalized_text() {
    let mut p = TerminalParser::with_limits(TerminalLimits {
        max_raw_bytes: 3, ..TerminalLimits::default()
    });
    p.push(b"abc").unwrap();
    assert_eq!(p.push(b"d"), Err(TerminalError::RawLimitExceeded));
    assert_eq!(p.raw(), b"abc");
    assert_eq!(p.finish(), Err(TerminalError::Failed));

    let mut p = TerminalParser::with_limits(TerminalLimits {
        max_line_columns: 8, ..TerminalLimits::default()
    });
    assert_eq!(p.push(b"\x1b[999G"), Err(TerminalError::LineLimitExceeded));
    assert_eq!(p.raw(), b"\x1b[999G");

    let mut p = TerminalParser::with_limits(TerminalLimits {
        max_text_bytes: 4, ..TerminalLimits::default()
    });
    assert_eq!(p.push(b"\x1b[8Gx"), Err(TerminalError::TextLimitExceeded));
    assert_eq!(p.text(), "");
}
