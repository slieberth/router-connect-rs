use super::{PromptProfile, identifier};
use crate::engine::prompt::PromptKind;

/// Conventional Bash-style user@host:path$ or user@host:path# prompt.
/// Other PS1 formats should use a custom PromptProfile.
#[derive(Clone, Copy, Debug, Default)]
pub struct LinuxPrompt;

impl PromptProfile for LinuxPrompt {
    fn classify(&self, line: &str) -> Option<PromptKind> {
        let (body, kind) = match line.as_bytes().last() {
            Some(b'$') => (&line[..line.len()-1], PromptKind::ShellUser),
            Some(b'#') => (&line[..line.len()-1], PromptKind::ShellRoot),
            _ => return None,
        };
        let (identity, path) = body.split_once(':')?;
        let (user, host) = identity.split_once('@')?;
        if !identifier(user) || !identifier(host) || path.trim().is_empty()
            || !matches!(path.as_bytes().first(), Some(b'~' | b'/'))
            || path.chars().any(|c| c.is_control()) {
            return None;
        }
        Some(kind)
    }
}

use super::driver::{PreparationOptions, PreparationStep, VendorDriver};
use anyhow::{Result, ensure};

/// Conventional Linux shell. PTY dimensions are negotiated in SSH; do not
/// modify PS1, environment variables, shell startup files or system settings.
#[derive(Clone, Copy, Debug, Default)]
pub struct LinuxDriver;

impl VendorDriver for LinuxDriver {
    fn name(&self) -> &'static str { "linux" }
    fn prompt_profile(&self) -> &dyn PromptProfile { &LinuxPrompt }
    fn preparation_plan(&self, kind: PromptKind, _: PreparationOptions) -> Result<Vec<PreparationStep>> {
        ensure!(matches!(kind, PromptKind::ShellUser | PromptKind::ShellRoot), "Linux shell required");
        Ok(Vec::new())
    }
    fn preparation_error(&self, _: &str) -> Option<String> { None }
}
