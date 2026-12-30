//! An explicit, caller-configured interactive context change.
//! This is PTY redispatch, not an SSH direct-tcpip tunnel.
use crate::{EchoCapture, EchoLayout, EchoPolicy, Prompt, VendorDriver};
use anyhow::{Result, Context};

/// Includes the root context. Bound the number of suspended contexts.
pub const MAX_CONTEXT_DEPTH: usize = 8;

/// This plan contains no credentials or host-key callbacks. For an explicit
/// in-band dialog use enter_context_dialog; otherwise arrange noninteractive
/// authentication. Strict nested host-key verification is caller-managed.
pub struct JumpPlan<'a> {
    pub(crate) command: String,
    pub(crate) driver: &'a dyn VendorDriver,
    pub(crate) expected: Prompt,
    pub(crate) return_command: String,
}

impl<'a> JumpPlan<'a> {
    pub fn new(command: &str, driver: &'a dyn VendorDriver, expected: &str,
        return_command: &str) -> Result<Self> {
        // Validate both commands before any I/O. They are trusted caller
        // input, not untrusted host text or constructed shell fragments.
        EchoCapture::new(command, EchoPolicy::Required, EchoLayout::Bare)?;
        EchoCapture::new(return_command, EchoPolicy::Required, EchoLayout::Bare)?;
        let expected = Prompt::candidate(expected, driver.prompt_profile())
            .context("invalid expected jump prompt for target vendor")?;
        Ok(Self { command: command.into(), driver, expected, return_command: return_command.into() })
    }

    pub fn expected_prompt(&self) -> &Prompt { &self.expected }
}
