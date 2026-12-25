//! The messages between a window, or any other client, and the server that owns the agents.

mod address;
mod audit;
mod bytes;
mod chat_search;
mod credential;
mod debug;
mod diagnostics;
mod extensions;
mod history;
mod insights;
mod machine;
mod message;
mod phones;
mod release;
mod request;
mod response;
mod sites;
mod task;
mod traces;
mod usage;

pub use address::{
    CONTAINER_SCHEME, DIRECT_SCHEME, Route, SSH_SCHEME, TUNNEL_SCHEME, WSL_SCHEME, escape_folder,
    host_of, is_destination, route_of, unescape_folder,
};
pub use audit::{AuditAdvisory, DependencyAudit, OutdatedPackage, VulnerablePackage};
pub use chat_search::{ChatField, ChatHit};
pub use credential::{Build, Credential, Target};
pub use debug::{DebugAction, DebugAdapter, DebugFile, DebugInfo, DebugProcess, DebugScenario};
pub use diagnostics::DiagnosticFile;
pub use extensions::{
    CAPABILITIES, ExtensionAssets, ExtensionCommand, ExtensionIcon, ExtensionIconTheme,
    ExtensionInfo, ExtensionTheme, GrammarBundle, GrammarMore,
};
pub use history::{ConflictFiles, LocalVersion};
pub use insights::{
    BadTurn, FailureClass, Finding, FindingSession, InsightsReport, KindTally, QualityCounts,
    QualityGroup, SessionCost, SlowCall, TurnQuality,
};
pub use machine::{
    AgentPreferences, BUDGET_OFF, ExtensionPreferences, FETCH_MINUTES, GitPreferences,
    HISTORY_DAYS, HISTORY_MEGABYTES, HistoryPreferences, LanguagePreferences, MachineSettings,
    SecurityPreferences, ShellPreferences, WorkspacePreferences,
};
pub use message::{ClientMessage, ServerMessage};
pub use phones::{Phone, PhoneAccess, PhoneRelay};
pub use pm_agent_library as library;
pub use pm_buffer::{Position, Span};
pub use pm_dap::{
    Breakpoint, Category as DebugCategory, Event as DebugEvent, Frame as DebugFrame,
    Line as DebugLine, Placed, Scope as DebugScope, Standing, Thread as DebugThread, Variable,
    View as DebugView, Watched as DebugWatched,
};
pub use pm_lsp::{
    CodeAction, CodeLens, ColorPresentation, ColorSwatch, Completion, CompletionKind, Diagnostic,
    DocumentLink, FileEdit, FoldRange, HintKind, Hover, InlayHint, InlineValue, InlineValueKind,
    LinkTarget, Location, Problem, RenameTarget, Seek, SemanticToken, Severity, Signature,
    TextChange, TokenKind, TokenRule, Triggers,
};
pub use pm_task::Task;
pub use release::ReleaseAsset;
pub use request::{Attachment, Login, McpServer, Request, ToolListing};
pub use response::{Response, SessionInfo, SessionStanding, TerminalInfo};
pub use sites::{
    BrowserSites, PLAIN_ZOOM, VISIT_IDS_KEPT, VISITS_KEPT, Visit, origin_of, site_host_of,
    zoom_percent,
};
pub use task::{RunnableTask, ToolchainInfo};
pub use traces::{TraceSession, TraceSpan};
pub use usage::{UsageDay, UsageModel, UsageReport, UsageSession, UsageTotals};

/// The version of the protocol this build speaks; clients and servers refuse each other when they differ.
pub const VERSION: u32 = 1;

/// How much has been added to the protocol since revisions were counted, raised by one with every change that adds requests. Clients and servers at different revisions work together: each says its own when they connect, and one that says none is at 0.
pub const REVISION: u32 = 1;

/// The port a server listens on when it is not told another.
pub const DEFAULT_PORT: u16 = 6868;
