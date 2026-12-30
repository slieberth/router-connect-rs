use router_connect_rs::{CliMode, CommandOptions, CompletionMode, EchoPolicy, Prompt,
    PromptKind, VendorDriver, validate_transition_options,
    vendors::{zebra_rs::{ZebraRsDriver, ZebraRsPrompt}, network_cli::GenericNetworkDriver}};
use std::time::Duration;

#[test]
fn zebra_mode_plans_keep_the_exact_router_identity() {
    let operational = Prompt::candidate("zebra-lab>", &ZebraRsPrompt).unwrap();
    let configure = ZebraRsDriver.mode_transition(&operational, CliMode::Configuration).unwrap();
    assert_eq!(configure.command, "configure");
    assert_eq!(configure.expected.text(), "zebra-lab#");
    assert_eq!(configure.expected.kind(), PromptKind::NetworkConfiguration);
    let exit = ZebraRsDriver.mode_transition(&configure.expected, CliMode::Operational).unwrap();
    assert_eq!(exit.command, "exit");
    assert_eq!(exit.expected, operational);
    assert!(ZebraRsDriver.mode_transition(&operational, CliMode::Operational).is_err());
    assert!(ZebraRsDriver.mode_transition(&configure.expected, CliMode::Configuration).is_err());
    assert!(GenericNetworkDriver.mode_transition(&operational, CliMode::Configuration).is_err());
    assert!(Prompt::candidate("unknown host>", &ZebraRsPrompt).is_none());
}

#[test]
fn mode_transitions_require_echo_hybrid_and_two_quiet_intervals() {
    let opts = CommandOptions::default();
    assert!(validate_transition_options(opts).is_ok());
    assert!(validate_transition_options(CommandOptions { mode: CompletionMode::Prompt, ..opts }).is_err());
    assert!(validate_transition_options(CommandOptions { echo_policy: EchoPolicy::Optional, ..opts }).is_err());
    assert!(validate_transition_options(CommandOptions { timeout: Duration::from_millis(600), ..opts }).is_err());
}
