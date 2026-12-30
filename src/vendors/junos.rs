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
