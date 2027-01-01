use super::{PromptProfile, network_cli::NetworkCliPrompt, driver::*};
use crate::PromptKind;
use anyhow::{Result, ensure};

#[derive(Clone, Copy, Debug, Default)]
pub struct IosDriver;

impl VendorDriver for IosDriver {
    fn name(&self) -> &'static str { "ios" }
    fn prompt_profile(&self) -> &dyn PromptProfile { &NetworkCliPrompt }
    fn preparation_plan(&self, kind: PromptKind, options: PreparationOptions) -> Result<Vec<PreparationStep>> {
        require_exec(kind)?;
        let mut steps = Vec::new();
        if options.disable_paging {
            steps.push(PreparationStep::new(PreparationKind::DisablePaging, "terminal length 0"));
        }
        if let Some(width) = options.terminal_width {
            ensure!((40..=511).contains(&width), "IOS driver CLI width must be 40..=511");
            steps.push(PreparationStep::new(PreparationKind::TerminalWidth, format!("terminal width {width}")));
        }
        Ok(steps)
    }
    fn preparation_error(&self, output: &str) -> Option<String> { network_error(output) }
    // Application output can contain arbitrary data, so use narrower IOS
    // diagnostic prefixes than the shared preparation-error classifier.
    fn command_error(&self, output: &str) -> Option<String> {
        known_error(output, &[
            "% invalid input detected",
            "% incomplete command",
            "% ambiguous command",
            "% unrecognized command",
            "% unknown command",
            "% authorization failed",
            "% access denied",
            "% permission denied",
        ])
    }
}
