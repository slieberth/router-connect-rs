use router_connect_rs::{PromptKind, TerminalParser, prompt_candidate};
use router_connect_rs::vendors::{
    PromptProfile, linux::LinuxPrompt, network_cli::NetworkCliPrompt, junos::JunosPrompt,
};

fn parse(bytes: &[u8]) -> TerminalParser {
    let mut p = TerminalParser::new();
    for b in bytes.chunks(1) { p.push(b).unwrap(); }
    p
}

#[test]
fn profiles_classify_only_supported_prompt_grammars() {
    let cases: &[(&dyn PromptProfile, &str, PromptKind)] = &[
        (&LinuxPrompt, "tester@bngblaster:~$ ", PromptKind::ShellUser),
        (&LinuxPrompt, "root@lab:/var/log# ", PromptKind::ShellRoot),
        (&LinuxPrompt, "tester@lab:/path with spaces$ ", PromptKind::ShellUser),
        (&NetworkCliPrompt, "edge01>", PromptKind::NetworkUser),
        (&NetworkCliPrompt, "edge01#", PromptKind::NetworkPrivileged),
        (&NetworkCliPrompt, "edge01(config)#", PromptKind::NetworkConfiguration),
        (&NetworkCliPrompt, "edge01(config-if)#", PromptKind::NetworkConfiguration),
        (&JunosPrompt, "tester@mx1>", PromptKind::NetworkUser),
        (&JunosPrompt, "tester@mx1#", PromptKind::NetworkConfiguration),
    ];
    for (profile, text, kind) in cases {
        let prompt = prompt_candidate(&parse(text.as_bytes()), *profile).expect(text);
        assert_eq!(prompt.kind(), *kind);
        assert_eq!(prompt.text(), text.trim_end());
    }
}

#[test]
fn prompt_survives_fragmented_ansi_and_utf8_waits() {
    let raw = b"Banner\r\n\x1b[?2004htester@mock:~$ ";
    for split in 0..=raw.len() {
        let mut p = TerminalParser::new();
        p.push(&raw[..split]).unwrap();
        p.push(&raw[split..]).unwrap();
        assert_eq!(prompt_candidate(&p, &LinuxPrompt).unwrap().text(), "tester@mock:~$");
        assert_eq!(p.raw(), raw);
    }
    let mut p = parse(b"edge01#\x1b[");
    assert!(prompt_candidate(&p, &NetworkCliPrompt).is_none());
    p.push(b"0m").unwrap();
    assert!(prompt_candidate(&p, &NetworkCliPrompt).is_some());
    p.push(b"\xc3").unwrap();
    assert!(prompt_candidate(&p, &NetworkCliPrompt).is_none());
}

#[test]
fn detection_is_exact_and_active_line_only() {
    let expected = prompt_candidate(&parse(b"edge01# "), &NetworkCliPrompt).unwrap();
    for raw in [
        b"edge01#\r\n".as_slice(),
        b"edge01#\r\ncommand output".as_slice(),
        b"prefix edge01#".as_slice(),
        b"edge01# suffix".as_slice(),
        b"edge02#".as_slice(),
        b"edge01(config)#".as_slice(),
        b"edge01>".as_slice(),
        b"edge01#\x1b[".as_slice(),
    ] {
        assert!(!expected.matches(&parse(raw)), "unexpected match: {raw:?}");
    }
    assert!(expected.matches(&parse(b"output\r\nedge01#  ")));
}

#[test]
fn login_pager_and_arbitrary_output_are_not_linux_prompts() {
    for raw in ["Password:", "login:", "--More--", "output ends with #", "tester@mock:~$ whoami", " tester@mock:~$"] {
        assert!(prompt_candidate(&parse(raw.as_bytes()), &LinuxPrompt).is_none(), "{raw}");
    }
    assert!(prompt_candidate(&parse(b"edge01#"), &LinuxPrompt).is_none());
    assert!(prompt_candidate(&parse(b"tester@mock:~$"), &NetworkCliPrompt).is_none());
}

#[test]
fn prompt_identity_has_its_own_length_limit() {
    let raw = format!("{}#", "a".repeat(513));
    assert!(prompt_candidate(&parse(raw.as_bytes()), &NetworkCliPrompt).is_none());
}

#[test]
fn custom_vendor_profile_without_engine_changes() {
    struct Custom;
    impl PromptProfile for Custom {
        fn classify(&self, line: &str) -> Option<PromptKind> {
            (line == "[lab]=>").then_some(PromptKind::NetworkUser)
        }
    }
    assert_eq!(prompt_candidate(&parse(b"[lab]=> "), &Custom).unwrap().text(), "[lab]=>");
}
