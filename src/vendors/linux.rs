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
