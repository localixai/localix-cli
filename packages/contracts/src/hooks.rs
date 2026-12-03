//! Plugins' hooks as the agent meets them (ARCHITECTURE.md G5): around each tool call it makes,
//! and when its model answers with no call. What a hook is, where it comes from and how it runs
//! are the app's: the agent knows this port alone (L5, C1).

use crate::chat::ToolCall;
use crate::tool::{ToolError, ToolOutput};

/// What a call came to, as its tool said it.
pub type Outcome = Result<ToolOutput, ToolError>;

pub trait Hooks: Send + Sync {
    /// `call` carried out by `run`, as the hooks let it: refused with their reason (`run` never
    /// called), or run, with what they answered settling what the gate would have asked, and its
    /// result told to them; what they add for the model is in the result it gets.
    fn call(&self, call: &ToolCall, run: &dyn Fn() -> Outcome) -> Outcome;

    /// The model answered with no call and its agent would end the task; `continuing`: this
    /// answer is to a turn the hooks asked for. Their reasons to go on for one more turn, or
    /// none, and the task ends.
    fn stop(&self, continuing: bool) -> Vec<String>;
}
