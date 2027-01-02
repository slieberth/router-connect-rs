use router_connect_rs::{EchoCapture, EchoLayout, EchoPolicy, EchoStatus, TerminalLimits, TerminalError};

fn bare(command: &str, policy: EchoPolicy) -> EchoCapture {
    EchoCapture::new(command, policy, EchoLayout::Bare).unwrap()
}

#[test]
fn echo_is_verified_at_every_chunk_boundary_and_payload_is_retained() {
    let raw = b"show version\r\n\x1b[32mMock OS 1.0\x1b[0m\r\nedge01# ";
    for split in 0..=raw.len() {
        let mut c = bare("show version", EchoPolicy::Required);
        c.push(&raw[..split]).unwrap();
        c.push(&raw[split..]).unwrap();
        assert_eq!(c.status(), EchoStatus::Verified);
        assert!(c.accepted());
        assert_eq!(c.echo_line(), Some("show version"));
        assert_eq!(c.output(), "Mock OS 1.0\nedge01# ");
        assert_eq!(c.terminal().text(), "show version\nMock OS 1.0\nedge01# ");
        assert_eq!(c.raw(), raw);
    }
}

#[test]
fn partial_or_unterminated_echo_is_not_verified() {
    let mut c = bare("whoami", EchoPolicy::Required);
    c.push(b"who").unwrap();
    c.push(b"ami\r").unwrap();
    assert_eq!(c.status(), EchoStatus::Pending);
    assert!(!c.accepted());
    assert_eq!(c.output(), "whoami");
    c.push(b"\n").unwrap();
    assert_eq!(c.status(), EchoStatus::Verified);
    assert_eq!(c.output(), "");
    let mut c = bare("whoami", EchoPolicy::Required);
    c.push(b"whoami").unwrap();
    c.finish().unwrap();
    assert_eq!(c.status(), EchoStatus::MissingLine);
    assert_eq!(c.output(), "whoami");
}

#[test]
fn only_first_echo_is_removed_even_when_output_repeats_the_command() {
    let mut c = bare("echo repeated", EchoPolicy::Required);
    c.push(b"echo repeated\r\necho repeated\r\nedge01# ").unwrap();
    assert_eq!(c.output(), "echo repeated\nedge01# ");
    assert_eq!(c.echo_line(), Some("echo repeated"));
}

#[test]
fn mismatch_does_not_search_or_remove_a_later_matching_line() {
    for policy in [EchoPolicy::Required, EchoPolicy::Optional] {
        let mut c = bare("show noecho", policy);
        c.push(b"DATA WITHOUT ECHO\r\n").unwrap();
        c.push(b"show noecho\r\nedge01# ").unwrap();
        assert_eq!(c.status(), EchoStatus::FirstLineMismatch);
        assert_eq!(c.accepted(), policy == EchoPolicy::Optional);
        assert_eq!(c.output(), "DATA WITHOUT ECHO\nshow noecho\nedge01# ");
        assert_eq!(c.echo_line(), None);
    }
}

#[test]
fn disabled_preserves_even_an_exact_first_line() {
    let mut c = bare("whoami", EchoPolicy::Disabled);
    c.push(b"whoami\r\ntester\r\n").unwrap();
    c.finish().unwrap();
    assert_eq!(c.status(), EchoStatus::Disabled);
    assert!(c.accepted());
    assert_eq!(c.output(), "whoami\ntester\n");
    assert_eq!(c.echo_line(), None);
}

#[test]
fn exact_rendered_prompt_prefix_requires_explicit_layout() {
    let raw = b"tester@mock:~$ show prefixed\r\nPREFIX OK\r\n";
    let mut c = EchoCapture::new("show prefixed", EchoPolicy::Required,
        EchoLayout::BareOrPromptPrefix("tester@mock:~$ ".into())).unwrap();
    c.push(raw).unwrap();
    assert_eq!(c.status(), EchoStatus::Verified);
    assert_eq!(c.output(), "PREFIX OK\n");
    let mut c = bare("show prefixed", EchoPolicy::Required);
    c.push(raw).unwrap();
    assert_eq!(c.status(), EchoStatus::FirstLineMismatch);
    let mut c = EchoCapture::new("show prefixed", EchoPolicy::Required,
        EchoLayout::BareOrPromptPrefix("tester@mock:~$ ".into())).unwrap();
    c.push(b"other@mock:~$ show prefixed\r\n").unwrap();
    assert_eq!(c.status(), EchoStatus::FirstLineMismatch);
}

#[test]
fn ansi_backspace_and_utf8_are_normalized_before_comparison() {
    let mut c = bare("echo Grüße", EchoPolicy::Required);
    let raw = "echo GrX\x08ü\x1b[31mße\x1b[0m\r\nOK\r\n".as_bytes();
    for b in raw.chunks(1) { c.push(b).unwrap(); }
    assert_eq!(c.status(), EchoStatus::Verified);
    assert_eq!(c.output(), "OK\n");
    assert_eq!(c.raw(), raw);
}

#[test]
fn no_substrings_no_whitespace_trimming_no_blank_line_skipping() {
    for raw in [b"prefix whoami\n".as_slice(), b"whoami suffix\n", b"whoami \n", b" whoami\n", b"\nwhoami\n"] {
        let mut c = bare("whoami", EchoPolicy::Required);
        c.push(raw).unwrap();
        assert_eq!(c.status(), EchoStatus::FirstLineMismatch);
        assert_eq!(c.output().as_bytes(), raw);
    }
    let mut c = bare("whoami ", EchoPolicy::Required);
    c.push(b"whoami \r\n").unwrap();
    assert_eq!(c.status(), EchoStatus::Verified);
}

#[test]
fn command_validation_and_terminal_limits() {
    for invalid in ["", " ", "whoami\nexit", "whoami\r", "show\tversion", "whoami\x1b"] {
        assert!(EchoCapture::new(invalid, EchoPolicy::Required, EchoLayout::Bare).is_err());
    }
    let mut c = EchoCapture::with_limits("whoami", EchoPolicy::Required, EchoLayout::Bare,
        TerminalLimits { max_raw_bytes: 8, ..Default::default() }).unwrap();
    c.push(b"whoami\r\n").unwrap();
    assert_eq!(c.push(b"x"), Err(TerminalError::RawLimitExceeded));
}

#[test]
fn junos_single_trailing_space_is_verified() {
    use router_connect_rs::EchoMatchPolicy;

    let raw = b"show interfaces terse \r\nOK\r\nadmin@mx1> ";
    for split in 0..=raw.len() {
        let mut c = EchoCapture::with_limits_and_match_policy(
            "show interfaces terse", EchoPolicy::Required, EchoLayout::Bare,
            TerminalLimits::default(), EchoMatchPolicy::AllowSingleTrailingSpace,
        ).unwrap();
        c.push(&raw[..split]).unwrap();
        c.push(&raw[split..]).unwrap();
        assert_eq!(c.status(), EchoStatus::Verified);
        assert_eq!(c.echo_line(), Some("show interfaces terse "));
        assert_eq!(c.output(), "OK\nadmin@mx1> ");
        assert_eq!(c.raw(), raw);
    }
}

#[test]
fn junos_echo_policy_remains_strict() {
    use router_connect_rs::EchoMatchPolicy;
    for raw in [
        b"show version  \r\n".as_slice(),
        b" show version\r\n",
        b"show version extra\r\n",
        b"show interfaces\r\n",
        b"\r\nshow version \r\n",
    ] {
        let mut c = EchoCapture::with_limits_and_match_policy(
            "show version", EchoPolicy::Required, EchoLayout::Bare,
            TerminalLimits::default(), EchoMatchPolicy::AllowSingleTrailingSpace,
        ).unwrap();
        c.push(raw).unwrap();
        assert_eq!(c.status(), EchoStatus::FirstLineMismatch);
        assert!(!c.accepted());
    }
}

#[test]
fn junos_padding_preserves_exact_command_and_prompt_prefix() {
    use router_connect_rs::EchoMatchPolicy;
    for raw in [b"show version\r\n".as_slice(), b"show version \r\n",
                b"admin@mx1> show version \r\n"] {
        let mut c = EchoCapture::with_limits_and_match_policy(
            "show version", EchoPolicy::Required,
            EchoLayout::BareOrPromptPrefix("admin@mx1> ".into()),
            TerminalLimits::default(), EchoMatchPolicy::AllowSingleTrailingSpace,
        ).unwrap();
        c.push(raw).unwrap();
        assert_eq!(c.status(), EchoStatus::Verified);
        assert_eq!(c.output(), "");
    }
    let mut c = EchoCapture::with_limits_and_match_policy(
        "show version ", EchoPolicy::Required, EchoLayout::Bare,
        TerminalLimits::default(), EchoMatchPolicy::AllowSingleTrailingSpace,
    ).unwrap();
    c.push(b"show version\r\n").unwrap();
    assert_eq!(c.status(), EchoStatus::FirstLineMismatch);
}

#[test]
fn junos_policy_is_vendor_specific() {
    use router_connect_rs::{
        EchoMatchPolicy, VendorDriver,
        vendors::{junos::JunosDriver, eos::EosDriver, ios::IosDriver},
    };
    assert_eq!(JunosDriver.echo_match_policy(), EchoMatchPolicy::AllowSingleTrailingSpace);
    assert_eq!(EosDriver.echo_match_policy(), EchoMatchPolicy::Exact);
    assert_eq!(IosDriver.echo_match_policy(), EchoMatchPolicy::Exact);
}
