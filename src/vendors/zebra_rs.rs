//! Native Zebra-RS vty CLI, not the noninteractive FRR compatibility layer.
use super::{PromptProfile, identifier};
use super::driver::{PreparationOptions, PreparationStep, VendorDriver, known_error};
use crate::PromptKind;
use anyhow::{Result, ensure};

#[derive(Clone, Copy, Debug, Default)]
pub struct ZebraRsPrompt;

impl PromptProfile for ZebraRsPrompt {
    fn classify(&self, line: &str) -> Option<PromptKind> {
        let (host, kind) = match line.as_bytes().last() {
            Some(b'>') => (&line[..line.len()-1], PromptKind::NetworkUser),
            Some(b'#') => (&line[..line.len()-1], PromptKind::NetworkConfiguration),
            _ => return None,
        };
        identifier(host).then_some(kind)
    }
}

#[derive(Clone, Copy, Debug, Default)]
pub struct ZebraRsDriver;

impl VendorDriver for ZebraRsDriver {
    fn name(&self) -> &'static str { "zebra-rs" }
    fn prompt_profile(&self) -> &dyn PromptProfile { &ZebraRsPrompt }

    fn preparation_plan(&self, kind: PromptKind, options: PreparationOptions) -> Result<Vec<PreparationStep>> {
        ensure!(kind == PromptKind::NetworkUser, "Zebra-RS preparation requires operational mode");
        // No native disable command is established for 26.12.4. Never claim
        // paging is disabled or send Junos/FRR commands to this CLI.
        ensure!(!options.disable_paging, "Zebra-RS pager disable is not verified; omit --prepare or use --skip-paging");
        // Width is negotiated in the SSH PTY, not a CLI setting.
        Ok(Vec::new())
    }

    fn preparation_error(&self, output: &str) -> Option<String> {
        self.command_error(output)
    }

    fn command_error(&self, output: &str) -> Option<String> {
        known_error(output, &["% no such command:", "less: command not found"])
    }
}
