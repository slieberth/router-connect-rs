use super::{PromptProfile, network_cli::NetworkCliPrompt, driver::*};
use crate::PromptKind;
use anyhow::Result;

/// Explicit FRR vtysh profile. Not a direct connection to a daemon VTY port.
#[derive(Clone, Copy, Debug, Default)]
pub struct FrrDriver;

impl VendorDriver for FrrDriver {
    fn name(&self) -> &'static str { "frr" }
    fn prompt_profile(&self) -> &dyn PromptProfile { &NetworkCliPrompt }
    fn preparation_plan(&self, kind: PromptKind, options: PreparationOptions) -> Result<Vec<PreparationStep>> {
        require_exec(kind)?;
        // Do not write vtysh.conf or modify VTYSH_PAGER.
        Ok(if options.disable_paging {
            vec![PreparationStep::new(PreparationKind::DisablePaging, "no terminal paginate")]
        } else { Vec::new() })
    }
    fn preparation_error(&self, output: &str) -> Option<String> { network_error(output) }
}
