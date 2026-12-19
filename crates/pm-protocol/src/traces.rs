//! What is said about the traces the agent's harness keeps beside each session's history: which
//! sessions have one, and the spans of one, to look through how its turns went.

use serde::{Deserialize, Serialize};

/// A session that keeps a trace, as the list of traces shows it.
#[derive(Clone, Debug, Default, Eq, PartialEq, Serialize, Deserialize)]
pub struct TraceSession {
    /// The session's number on the server.
    pub session: u64,
    /// What the session is called.
    pub title: String,
    /// The project folder the session works on.
    pub repository: String,
    /// How many turns its trace holds.
    pub turns: u32,
    /// How many spans its trace holds.
    pub spans: u32,
    /// How many of those failed.
    pub failed: u32,
    /// What its requests cost at list prices, in millionths of a US dollar, when any was priced.
    #[serde(default)]
    pub cost: Option<u64>,
    /// When its first span started, in milliseconds since the Unix epoch.
    pub started: u64,
    /// When its last span ended, in milliseconds since the Unix epoch.
    pub ended: u64,
    /// How big its trace file is, in bytes.
    pub bytes: u64,
}

/// One span of a trace.
#[derive(Clone, Debug, Default, Eq, PartialEq, Serialize, Deserialize)]
pub struct TraceSpan {
    /// The trace it belongs to: one turn and what was done in it.
    pub trace_id: String,
    /// Its own id.
    pub span_id: String,
    /// The span it was done in, when it was done in one.
    #[serde(default)]
    pub parent: Option<String>,
    /// What it was, such as `chat claude-sonnet-5-5` or `execute_tool bash`.
    pub name: String,
    /// The operation it was: `invoke_agent`, `chat`, `execute_tool`, `compact`, `permission` or `turn_outcome`.
    pub operation: String,
    /// When it started, in nanoseconds since the Unix epoch.
    pub start: u64,
    /// When it ended, in nanoseconds since the Unix epoch.
    pub end: u64,
    /// Whether it failed.
    pub failed: bool,
    /// Why it failed, when it did.
    #[serde(default)]
    pub message: Option<String>,
    /// Its attributes, as a JSON object.
    pub attributes: String,
}
