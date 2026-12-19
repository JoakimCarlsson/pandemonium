//! What is said about how the sessions of a project went: what their agents did, what kept
//! going wrong, and what to change so it goes better, worked out by the agent's harness from
//! the traces it keeps beside each session's history, on the server that keeps them.

use serde::{Deserialize, Serialize};

/// How the sessions of one project went.
#[derive(Clone, Debug, Default, Eq, PartialEq, Serialize, Deserialize)]
pub struct InsightsReport {
    /// How many sessions it covers.
    pub sessions: u32,
    /// How many turns the agents ran.
    pub turns: u32,
    /// How many tools the agents used.
    pub tools: u32,
    /// How many of those failed.
    pub failed: u32,
    /// What the sessions cost at list prices, in millionths of a US dollar, when any request was priced.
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
    /// How many turns ended in failure.
    #[serde(default)]
    pub failed_turns: u32,
    /// How many requests went to models.
    #[serde(default)]
    pub requests: u32,
    /// How many of those failed.
    #[serde(default)]
    pub failed_requests: u32,
    /// How long the models took to answer, in milliseconds, summed.
    #[serde(default)]
    pub model_millis: u64,
    /// How long the tools took, in milliseconds, summed.
    #[serde(default)]
    pub tool_millis: u64,
    /// How many times a session was compacted.
    #[serde(default)]
    pub compactions: u32,
    /// How many times the reader was asked for permission.
    #[serde(default)]
    pub permission_asks: u32,
    /// How many of those the reader refused.
    #[serde(default)]
    pub permission_denied: u32,
    /// How many turns the reader took back afterwards: put the files back or undid what they changed.
    #[serde(default)]
    pub reverted_turns: u32,
    /// How many test runs the agents made.
    #[serde(default)]
    pub test_runs: u32,
    /// How many of those failed.
    #[serde(default)]
    pub test_failures: u32,
    /// The slowest tool calls, the slowest first.
    #[serde(default)]
    pub slowest: Vec<SlowCall>,
    /// How good the turns were, in all and by what ran them.
    #[serde(default)]
    pub quality: TurnQuality,
}

/// How good the turns were: each judged accepted when it answered and the reader neither
/// corrected it, took it back, ran it again nor rated it bad.
#[derive(Clone, Debug, Default, Eq, PartialEq, Serialize, Deserialize)]
pub struct TurnQuality {
    /// The counts of every turn.
    #[serde(default)]
    pub turns: QualityCounts,
    /// The same by crab's version, model, mode, effort and project, the most turns first in each.
    #[serde(default)]
    pub groups: Vec<QualityGroup>,
    /// How many turns went wrong in each way, the most first.
    #[serde(default)]
    pub failure_classes: Vec<FailureClass>,
    /// The latest turns that went wrong, the latest first.
    #[serde(default)]
    pub bad_turns: Vec<BadTurn>,
}

/// The counts of a set of turns.
#[derive(Clone, Debug, Default, Eq, PartialEq, Serialize, Deserialize)]
pub struct QualityCounts {
    /// Turns.
    pub turns: u32,
    /// Of those, the ones the reader accepted.
    pub accepted: u32,
    /// The ones that ended in failure.
    pub failed: u32,
    /// The ones the next prompt corrected.
    pub corrected: u32,
    /// The ones whose files were undone or put back.
    pub reverted: u32,
    /// The ones run again.
    pub retried: u32,
    /// The ones rated good.
    pub rated_good: u32,
    /// The ones rated bad.
    pub rated_bad: u32,
    /// Tool calls made in them.
    pub tool_calls: u32,
    /// Of those, the ones that failed.
    pub failed_tools: u32,
    /// What they cost at list prices, in millionths of a US dollar.
    pub cost: u64,
    /// How long they took, in milliseconds.
    pub millis: u64,
}

/// The counts of the turns sharing one value of what ran them.
#[derive(Clone, Debug, Default, Eq, PartialEq, Serialize, Deserialize)]
pub struct QualityGroup {
    /// What they share: `version`, `model`, `mode`, `effort` or `project`.
    pub dimension: String,
    /// The value they share.
    pub value: String,
    /// Their counts.
    pub counts: QualityCounts,
}

/// How many turns went wrong in one way.
#[derive(Clone, Debug, Default, Eq, PartialEq, Serialize, Deserialize)]
pub struct FailureClass {
    /// The way, such as `looped`, `tests_failing`, `provider_error`, `corrected` or `reverted`.
    pub class: String,
    /// How many turns.
    pub turns: u32,
    /// In how many sessions.
    pub sessions: u32,
}

/// A turn that went wrong.
#[derive(Clone, Debug, Default, Eq, PartialEq, Serialize, Deserialize)]
pub struct BadTurn {
    /// The session it was in.
    pub session: u64,
    /// What the session is called.
    pub title: String,
    /// The turn's id.
    pub turn: String,
    /// The start of its prompt.
    pub prompt: String,
    /// Why it counts as bad: its failure class, or what the reader did to it.
    pub why: Vec<String>,
    /// What the reader said of it, when they rated it.
    #[serde(default)]
    pub note: Option<String>,
    /// What the reader wrote next when it corrected the turn.
    #[serde(default)]
    pub correction: Option<String>,
    /// What the agent last wrote in the turn: its answer.
    #[serde(default)]
    pub reply: Option<String>,
    /// When it ended, in milliseconds since the Unix epoch.
    pub ended: u64,
    /// What it cost, in millionths of a US dollar.
    pub cost: u64,
}

/// How often the agents used tools of one kind, how often they failed and how long they took.
#[derive(Clone, Debug, Default, Eq, PartialEq, Serialize, Deserialize)]
pub struct KindTally {
    /// The kind: `read`, `edit`, `search`, `execute`, `fetch` or `other`.
    pub kind: String,
    /// How many uses there were.
    pub calls: u32,
    /// How many of them failed.
    pub failed: u32,
    /// How long they took, in milliseconds, summed.
    #[serde(default)]
    pub millis: u64,
}

/// One slow tool call.
#[derive(Clone, Debug, Default, Eq, PartialEq, Serialize, Deserialize)]
pub struct SlowCall {
    /// The tool.
    pub tool: String,
    /// What it worked on.
    pub target: String,
    /// How long it took, in milliseconds.
    pub millis: u64,
    /// The session it was in.
    pub session: u64,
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
