use super::{PromptProfile, linux::{LinuxPrompt, LinuxDriver}, driver::*};
use crate::PromptKind;
use anyhow::Result;

/// SONiC Linux shell (not an automatically entered FRR vtysh context).
#[derive(Clone, Copy, Debug, Default)]
pub struct SonicDriver;

impl VendorDriver for SonicDriver {
    fn name(&self) -> &'static str { "sonic" }
    fn prompt_profile(&self) -> &dyn PromptProfile { &LinuxPrompt }
    fn preparation_plan(&self, kind: PromptKind, options: PreparationOptions) -> Result<Vec<PreparationStep>> {
        LinuxDriver.preparation_plan(kind, options)
    }
    fn preparation_error(&self, _: &str) -> Option<String> { None }
}
