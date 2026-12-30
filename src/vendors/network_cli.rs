use super::{PromptProfile, identifier};
use crate::engine::prompt::PromptKind;

/// Common single-line CLI grammar used by EOS, FRR and IOS-like CLIs.
/// This is not a full vendor driver, and the caller selects it explicitly.
#[derive(Clone, Copy, Debug, Default)]
pub struct NetworkCliPrompt;

impl PromptProfile for NetworkCliPrompt {
    fn classify(&self, line: &str) -> Option<PromptKind> {
        let (body, kind) = match line.as_bytes().last() {
            Some(b'>') => (&line[..line.len()-1], PromptKind::NetworkUser),
            Some(b'#') => (&line[..line.len()-1], PromptKind::NetworkPrivileged),
            _ => return None,
        };
        if let Some((host, mode)) = body.split_once('(') {
            let mode = mode.strip_suffix(')')?;
            if kind == PromptKind::NetworkPrivileged && identifier(host)
                && identifier(mode)
                && (mode == "config" || mode.starts_with("config-")) {
                return Some(PromptKind::NetworkConfiguration);
            }
            return None;
        }
        identifier(body).then_some(kind)
    }
}
