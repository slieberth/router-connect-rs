use router_connect_rs::{CommandOptions, CompletionMode, EchoPolicy, PagerAction, PagerOptions,
    PagerProfile, TerminalParser, vendors::zebra_rs::ZebraRsPager};
use std::time::Duration;

// Adapted directly from the user-supplied Zebra-RS vt100 capture (one
// representative route table, no SSH login or interactive echo redraw).
const PAGE1: &[u8] = b"show ip route\r\n\x1b[?2004l\r\x1b[?1h\x1b=\rCodes: K - kernel, D - DHCP route, A - RA route, C - connected, S - static\r\n       O - OSPF, IA - OSPF inter area, N1/N2 - OSPF NSSA external type 1/2\r\n       E1/E2 - OSPF external type 1/2\r\n       L1/L2 - IS-IS level-1/2, B - BGP\r\n:\x1b[K";
const PAGE2: &[u8] = b"\r\x1b[K       > - selected route, * - FIB route, ? - backup route\r\n\r\nK  *> 0.0.0.0/0 [0/0] via 172.17.0.1, eth0, 01:00:31\r\nC  *> 127.0.0.0/8 is directly connected, lo, 01:00:31\r\n:\x1b[K";
const PAGE3: &[u8] = b"\r\x1b[KC  *> 172.17.0.0/16 is directly connected, eth0, 01:00:31\r\n\x1b[7m(END)\x1b[m\x1b[K";
const END: &[u8] = b"\r\x1b[K\x1b[?1l\x1b>\x1b[?2004hzebra-lab>";

#[test]
fn recorded_pager_markers_survive_all_two_chunk_splits() {
    for (prior, page, expected) in [
        (vec![], PAGE1, Some(PagerAction::Advance)),
        (PAGE1.to_vec(), PAGE2, Some(PagerAction::Advance)),
        ([PAGE1, PAGE2].concat(), PAGE3, Some(PagerAction::Quit)),
        ([PAGE1, PAGE2, PAGE3].concat(), END, None),
    ] {
        for split in 0..=page.len() {
            let mut parser = TerminalParser::new();
            parser.push(&prior).unwrap();
            parser.push(&page[..split]).unwrap();
            parser.push(&page[split..]).unwrap();
            assert_eq!(ZebraRsPager.action(&parser), expected, "split {split}");
        }
    }
}

#[test]
fn recorded_stream_clears_pager_markers_and_preserves_every_payload_line() {
    let mut parser = TerminalParser::new();
    let raw = [PAGE1, PAGE2, PAGE3, END].concat();
    for b in &raw { parser.push(&[*b]).unwrap(); }
    assert_eq!(parser.raw(), raw.as_slice());
    let normalized = parser.text();
    assert!(normalized.contains("K  *> 0.0.0.0/0"));
    assert!(normalized.contains("C  *> 127.0.0.0/8"));
    assert!(normalized.contains("C  *> 172.17.0.0/16"));
    assert!(!normalized.lines().any(|line| matches!(line, ":" | "(END)")));
    assert_eq!(parser.current_line(), "zebra-lab>");
    assert_eq!(ZebraRsPager.action(&parser), None);
}

#[test]
fn ordinary_output_partial_markers_and_old_pagers_do_not_authorize_input() {
    for raw in [
        b"show ip route\r\n:\x1b[K".as_slice(),
        b"\x1b[?1h\x1b=\r\n:".as_slice(),
        b"\x1b[?1h\x1b=\r\n:\x1b[".as_slice(),
        b"\x1b[?1h\x1b=\r\n\x1b[?1l\x1b>\r\n:\x1b[K".as_slice(),
        b"\x1b[?1h\x1b=\r\n(END)\x1b[K".as_slice(),
    ] {
        let mut parser = TerminalParser::new();
        parser.push(raw).unwrap();
        assert_eq!(ZebraRsPager.action(&parser), None, "{raw:?}");
    }
}

#[test]
fn pager_options_require_hybrid_verified_echo_and_bounded_controls() {
    let defaults = CommandOptions::default();
    let pager = PagerOptions::default();
    assert!(pager.validate(defaults).is_ok());
    assert!(pager.validate(CommandOptions { mode: CompletionMode::Timing, ..defaults }).is_err());
    assert!(pager.validate(CommandOptions { echo_policy: EchoPolicy::Optional, ..defaults }).is_err());
    assert!(PagerOptions { max_advances: 0, ..pager }.validate(defaults).is_err());
    assert!(PagerOptions { quiet_period: Duration::ZERO, ..pager }.validate(defaults).is_err());
}
