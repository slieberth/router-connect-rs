use super::{PromptProfile, network_cli::NetworkCliPrompt, driver::*};
use crate::PromptKind;
use anyhow::Result;

#[derive(Clone, Copy, Debug, Default)]
pub struct EosDriver;

impl VendorDriver for EosDriver {
    fn name(&self) -> &'static str { "eos" }
    fn prompt_profile(&self) -> &dyn PromptProfile { &NetworkCliPrompt }
    fn preparation_plan(&self, kind: PromptKind, options: PreparationOptions) -> Result<Vec<PreparationStep>> {
        require_exec(kind)?;
        // EOS documents terminal length in EXEC as session-local. Width is
        // negotiated through the SSH PTY, not an assumed EOS width command.
        Ok(if options.disable_paging {
            vec![PreparationStep::new(PreparationKind::DisablePaging, "terminal length 0")]
        } else { Vec::new() })
    }
    fn preparation_error(&self, output: &str) -> Option<String> { network_error(output) }
}
