pub mod transport;
pub use transport::{AuthMethod, CliTransport, ConnectConfig, ReadEvent};

pub mod engine;
pub use engine::terminal::{TerminalError, TerminalLimits, TerminalParser, TerminalStats};
pub mod vendors;
pub use engine::prompt::{DiscoveryOptions, DiscoveryResult, ProbeNewline, Prompt, PromptKind,
    PromptTracker, prompt_candidate};
pub use engine::echo::{EchoCapture, EchoLayout, EchoPolicy, EchoStatus, EchoWaitEnd};
pub use engine::command::{CommandOptions, CommandResult, CommandSession, CompletionMode, CompletionReason, SessionState};
pub use vendors::{VendorDriver, VendorSession, PreparationOptions, PreparationKind,
    PreparationStep, PreparationState, PreparationOutcome, PreparationRecord, PreparationReport};
pub use engine::pager::{PagerAction, PagerOptions, PagerProfile, PagerStats};
pub use engine::mode::{CliMode, ModeTransitionPlan, ModeTransitionResult, TransitionOutcome, validate_transition_options};
pub use vendors::{JumpPlan, MAX_CONTEXT_DEPTH};
pub mod session_manager;
pub use session_manager::{BatchCancellation, SessionManager, SessionJob, SessionPlan,
    SessionPhase, SessionOutcome, SessionReport, SessionCommandRecord};
pub mod session_registry;
pub use session_registry::{RegistryOptions, RegistrySnapshot, SessionRegistry};
