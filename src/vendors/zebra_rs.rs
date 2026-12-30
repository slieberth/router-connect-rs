//! Native Zebra-RS vty CLI, not the noninteractive FRR compatibility layer.
use super::{PromptProfile, identifier};
use super::driver::{PreparationOptions, PreparationStep, VendorDriver, known_error};
use crate::{Prompt, PromptKind, PagerProfile, PagerAction, TerminalParser, CliMode, ModeTransitionPlan};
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

    fn pager_profile(&self) -> Option<&dyn PagerProfile> { Some(&ZebraRsPager) }
    fn supports_mode_transitions(&self) -> bool { true }

    fn mode_transition(&self, current: &Prompt, target: CliMode) -> Result<ModeTransitionPlan> {
        let (command, host, suffix) = match (current.kind(), target) {
            (PromptKind::NetworkUser, CliMode::Configuration) =>
                ("configure", current.text().strip_suffix('>'), '#'),
            (PromptKind::NetworkConfiguration, CliMode::Operational) =>
                ("exit", current.text().strip_suffix('#'), '>'),
            _ => anyhow::bail!("unsupported or already active Zebra-RS CLI mode"),
        };
        let host = host.filter(|host| identifier(host)).ok_or_else(|| anyhow::anyhow!("invalid Zebra-RS prompt identity"))?;
        let expected = Prompt::candidate(&format!("{host}{suffix}"), &ZebraRsPrompt)
            .ok_or_else(|| anyhow::anyhow!("invalid Zebra-RS transition target"))?;
        Ok(ModeTransitionPlan { command: command.into(), expected })
    }

    fn command_error(&self, output: &str) -> Option<String> {
        known_error(output, &["% no such command:", "less: command not found"])
    }
}

/// Observed Zebra-RS 26.12.4 less protocol with TERM=vt100.
/// Require both the exact marker bytes and active keypad mode entry.
#[derive(Clone, Copy, Debug, Default)]
pub struct ZebraRsPager;
impl PagerProfile for ZebraRsPager {
    fn action(&self, terminal: &TerminalParser) -> Option<PagerAction> {
        if terminal.has_pending_input() { return None; }
        let raw = terminal.raw();
        let marker = match terminal.current_line().as_str() {
            ":" if raw.ends_with(b":\x1b[K") => PagerAction::Advance,
            "(END)" if raw.ends_with(b"\x1b[7m(END)\x1b[m\x1b[K") => PagerAction::Quit,
            _ => return None,
        };
        let enter = b"\x1b[?1h\x1b=";
        let leave = b"\x1b[?1l";
        let start = raw.windows(enter.len()).rposition(|w| w == enter)?;
        let end = raw.windows(leave.len()).rposition(|w| w == leave);
        let keypad_exit = raw.windows(2).rposition(|w| w == b"\x1b>");
        if end.is_some_and(|end| end >= start) || keypad_exit.is_some_and(|end| end >= start) {
            return None;
        }
        Some(marker)
    }

    fn response(&self, action: PagerAction) -> u8 {
        match action { PagerAction::Advance => b' ', PagerAction::Quit => b'q' }
    }
}
