use router_connect_rs::{CommandOptions, CompletionMode, EchoPolicy};
use std::time::Duration;

#[test]
fn command_options_default_to_hybrid_and_required_echo() {
    let opts = CommandOptions::default();
    assert_eq!(opts.mode, CompletionMode::Hybrid);
    assert_eq!(opts.echo_policy, EchoPolicy::Required);
    assert!(opts.validate().is_ok());
}

#[test]
fn invalid_command_deadlines_rejected_before_send() {
    let opts = CommandOptions::default();
    assert!(CommandOptions { timeout: Duration::ZERO, ..opts }.validate().is_err());
    assert!(CommandOptions { echo_timeout: Duration::ZERO, ..opts }.validate().is_err());
    assert!(CommandOptions { mode: CompletionMode::Timing, idle_timeout: opts.timeout, ..opts }.validate().is_err());
    assert!(CommandOptions { prompt_quiet: opts.timeout, ..opts }.validate().is_err());
    assert!(CommandOptions { mode: CompletionMode::Prompt, idle_timeout: Duration::ZERO,
        prompt_quiet: Duration::ZERO, ..opts }.validate().is_ok());
}

#[test]
fn echo_timeout_can_exceed_overall_budget_and_is_capped_at_runtime() {
    let opts = CommandOptions {
        timeout: Duration::from_secs(1), echo_timeout: Duration::from_secs(3),
        ..Default::default()
    };
    assert!(opts.validate().is_ok());
}
