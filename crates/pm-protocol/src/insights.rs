//! What is said about how the sessions of a project went: what their agents did, what kept
//! going wrong, and what to change so it goes better, worked out from the sessions' logs on
//! the server that keeps them.

use serde::{Deserialize, Serialize};

/// How the sessions of one project went.
#[derive(Clone, Debug, Default, Eq, PartialEq, Serialize, Deserialize)]
pub struct InsightsReport {
    /// How many sessions it covers.
    pub sessions: u32,
    /// How many turns the reader handed their agents.
    pub turns: u32,
    /// How many tools the agents used.
    pub tools: u32,
    /// How many of those failed.
    pub failed: u32,
    /// What the sessions cost in the days the usage ledger keeps, in millionths of a US dollar, when it is known.
    #[serde(default)]
    pub cost: Option<u64>,
    /// The tools used, by kind, the most used first.
    #[serde(default)]
    pub kinds: Vec<KindTally>,
    /// What to change, the most pressing first.
    #[serde(default)]
    pub findings: Vec<Finding>,
    /// The sessions that cost the most, the costliest first.
    #[serde(default)]
    pub costly: Vec<SessionCost>,
}

/// How often the agents used tools of one kind, and how often they failed.
#[derive(Clone, Debug, Default, Eq, PartialEq, Serialize, Deserialize)]
pub struct KindTally {
    /// The kind: `read`, `edit`, `search`, `execute`, `fetch` or `other`.
    pub kind: String,
    /// How many uses there were.
    pub calls: u32,
    /// How many of them failed.
    pub failed: u32,
}

/// Something that keeps going wrong or keeps being repeated, with what to do about it.
#[derive(Clone, Debug, Default, Eq, PartialEq, Serialize, Deserialize)]
pub struct Finding {
    /// What kind of finding it is: `failing_command`, `retries`, `repeated_prompt` or `turn_errors`.
    pub kind: String,
    /// How pressing it is, from 1 (worth a look) to 3 (costing every session).
    pub severity: u8,
    /// What was found, in a line.
    pub title: String,
    /// The evidence: the error it ends with, the words repeated.
    pub detail: String,
    /// The sessions it was seen in, the most affected first.
    #[serde(default)]
    pub sessions: Vec<FindingSession>,
    /// What to ask an agent so it is fixed for good.
    pub prompt: String,
}

/// A session a finding was seen in.
#[derive(Clone, Debug, Default, Eq, PartialEq, Serialize, Deserialize)]
pub struct FindingSession {
    /// The session's number on the server.
    pub session: u64,
    /// What the session is called.
    pub title: String,
    /// How many times it was seen there.
    pub count: u32,
}

/// What one session cost.
#[derive(Clone, Debug, Default, Eq, PartialEq, Serialize, Deserialize)]
pub struct SessionCost {
    /// The session's number on the server.
    pub session: u64,
    /// What the session is called.
    pub title: String,
    /// What it cost, in millionths of a US dollar.
    pub cost: u64,
    /// How many turns it had.
    pub turns: u32,
}
