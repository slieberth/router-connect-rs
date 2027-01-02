//! Asynchronous multi-vendor network CLI automation.
//!
//! The transport handles authenticated SSH PTYs; the command and vendor
//! layers establish framing and context. Persistent sessions require a
//! verified command echo, exact learned prompt and quiet interval.
//!
//! Construct plans without network access:
//!
//! ```
//! use router_connect_rs::{CommandOptions, DialogPlan, DialogStep,
//!     JumpPlan, RegistryOptions, SessionRegistry, vendors::zebra_rs::ZebraRsDriver};
//! use std::time::Duration;
//!
//! let options = CommandOptions::default();
//! options.validate().unwrap();
//! let registry = SessionRegistry::new(RegistryOptions::default()).unwrap();
//! assert!(registry.is_empty());
//! let jump = JumpPlan::new("ssh zebra", &ZebraRsDriver, "zebra-lab>", "exit").unwrap();
//! assert_eq!(jump.expected_prompt().text(), "zebra-lab>");
//! let dialog = DialogPlan::new(vec![DialogStep::reply("Confirm? ", "yes").unwrap()],
//!     Duration::from_millis(300)).unwrap();
//! drop(dialog);
//! ```
//!
//! Command completion is framing, not proof of command or device success.
//! See the repository's API contract for security and lifecycle limitations.
pub mod transport;
pub use transport::{AuthMethod, CliTransport, ConnectConfig, ReadEvent};

pub mod engine;
pub use engine::terminal::{TerminalError, TerminalLimits, TerminalParser, TerminalStats};
pub mod vendors;
pub use engine::prompt::{DiscoveryOptions, DiscoveryResult, ProbeNewline, Prompt, PromptKind,
    PromptTracker, prompt_candidate};
pub use engine::echo::{EchoCapture, EchoLayout, EchoPolicy, EchoStatus, EchoWaitEnd, EchoMatchPolicy};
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
pub use engine::dialog::{DialogStep, DialogPlan, DialogResult, DialogTransitionResult};
