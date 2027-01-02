use super::{PromptProfile, identifier};
use crate::engine::prompt::PromptKind;

/// Junos CLI user@host> or user@host#. The preceding [edit ...] or
/// routing-engine status line remains separate from the prompt itself.
#[derive(Clone, Copy, Debug, Default)]
pub struct JunosPrompt;

impl PromptProfile for JunosPrompt {
    fn classify(&self, line: &str) -> Option<PromptKind> {
        let (body, kind) = match line.as_bytes().last() {
            Some(b'>') => (&line[..line.len()-1], PromptKind::NetworkUser),
            Some(b'#') => (&line[..line.len()-1], PromptKind::NetworkConfiguration),
            _ => return None,
        };
        let (user, host) = body.split_once('@')?;
        (identifier(user) && identifier(host)).then_some(kind)
    }
}

use super::driver::{PreparationOptions, PreparationKind, PreparationStep, VendorDriver, known_error, network_error};
use anyhow::{Result, ensure};

#[derive(Clone, Copy, Debug, Default)]
pub struct JunosDriver;

impl VendorDriver for JunosDriver {
    fn echo_match_policy(&self) -> crate::EchoMatchPolicy {
        // Observed on authenticated vJunos-router 26.2R1.7 PTY: command + space + CRLF.
        crate::EchoMatchPolicy::AllowSingleTrailingSpace
    }
    fn name(&self) -> &'static str { "junos" }
    fn prompt_profile(&self) -> &dyn PromptProfile { &JunosPrompt }
    fn preparation_plan(&self, kind: PromptKind, options: PreparationOptions) -> Result<Vec<PreparationStep>> {
        ensure!(kind == PromptKind::NetworkUser, "Junos preparation requires operational mode");
        let mut steps = Vec::new();
        if options.disable_paging {
            steps.push(PreparationStep::new(PreparationKind::DisablePaging, "set cli screen-length 0"));
        }
        if let Some(width) = options.terminal_width {
            ensure!((40..=1024).contains(&width), "Junos driver CLI width must be 40..=1024");
            steps.push(PreparationStep::new(PreparationKind::TerminalWidth, format!("set cli screen-width {width}")));
        }
        Ok(steps)
    }
    fn preparation_error(&self, output: &str) -> Option<String> {
        network_error(output).or_else(|| known_error(output, &["syntax error", "unknown command", "missing argument", "invalid argument"]))
    }
}
