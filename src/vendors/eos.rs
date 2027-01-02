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
    fn supports_mode_transitions(&self) -> bool {
        true
    }

    fn mode_transition(
        &self,
        current: &crate::Prompt,
        target: crate::CliMode,
    ) -> Result<crate::ModeTransitionPlan> {
        use crate::CliMode;

        let (command, host, suffix) = match (current.kind(), target) {
            (PromptKind::NetworkPrivileged, CliMode::Configuration) =>
                ("configure terminal", current.text().strip_suffix('#'), "(config)#"),
            (PromptKind::NetworkConfiguration, CliMode::Operational) =>
                ("end", current.text().strip_suffix("(config)#"), "#"),
            _ => anyhow::bail!("unsupported or already active EOS CLI mode"),
        };

        eos_transition_plan(command, host, suffix)
    }

    fn supports_privileged_mode(&self) -> bool { true }

    fn privileged_mode_transition(&self, current: &crate::Prompt) -> Result<crate::ModeTransitionPlan> {
        anyhow::ensure!(current.kind() == PromptKind::NetworkUser, "EOS enable requires user EXEC mode");
        eos_transition_plan("enable", current.text().strip_suffix('>'), "#")
    }

    fn command_error(&self, output: &str) -> Option<String> {
        super::driver::known_error(output, &[
            "% invalid input",
        ])
    }
}

fn eos_transition_plan(command: &str, host: Option<&str>, suffix: &str) -> Result<crate::ModeTransitionPlan> {
    let host = host
        .filter(|host| super::identifier(host))
        .ok_or_else(|| anyhow::anyhow!("invalid EOS prompt identity"))?;

    let expected = crate::Prompt::candidate(
        &format!("{host}{suffix}"),
        &NetworkCliPrompt,
    )
    .ok_or_else(|| anyhow::anyhow!("invalid EOS transition target"))?;

    Ok(crate::ModeTransitionPlan {
        command: command.into(),
        expected,
    })
}

#[cfg(test)]
mod eos_live_contract_tests {
    use super::*;
    use crate::{CliMode, Prompt};

    #[test]
    fn verified_eos_mode_transitions() {
        let driver = EosDriver;

        assert!(driver.supports_mode_transitions());

        assert!(driver.supports_privileged_mode());
        let user = Prompt::candidate("c1r1>", &NetworkCliPrompt).unwrap();
        let enable = driver.privileged_mode_transition(&user).unwrap();
        assert_eq!(enable.command, "enable");
        assert_eq!(enable.expected.text(), "c1r1#");

        for (start, target, command, expected) in [
            ("c1r1#", CliMode::Configuration,
                "configure terminal", "c1r1(config)#"),
            ("c1r1(config)#", CliMode::Operational,
                "end", "c1r1#"),
        ] {
            let current =
                Prompt::candidate(start, &NetworkCliPrompt).unwrap();

            let plan =
                driver.mode_transition(&current, target).unwrap();

            assert_eq!(plan.command, command);
            assert_eq!(plan.expected.text(), expected);
        }
    }

    #[test]
    fn rejects_unverified_direct_config_transition() {
        let driver = EosDriver;

        let current =
            Prompt::candidate("c1r1>", &NetworkCliPrompt).unwrap();

        assert!(driver.mode_transition(
            &current, CliMode::Configuration,
        ).is_err());
    }

    #[test]
    fn recognizes_eos_device_errors() {
        let driver = EosDriver;

        assert!(driver.command_error(
            "% Invalid input (privileged mode required)"
        ).is_some());

        assert!(driver.command_error(
            "Ethernet1 is up, line protocol is up"
        ).is_none());
    }
}
