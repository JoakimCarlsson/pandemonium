//! The app's side of the harness: the agents it ships, the conversation held with one, and what its files say about it.
//!
//! The harness is a program of its own that runs the agent loop and the
//! tools. This crate starts it, speaks its protocol, and turns what it
//! reports into the events the app keeps; it knows the agents the app ships,
//! finds out what one offers, signs one in and reads the customizations that
//! belong to it.

mod account;
mod agent;
mod chat;
mod discover;
mod event;
mod files;
mod history;
mod inprocess;
mod language;
mod limits;
mod listing;
mod login;
mod mcp;
mod model_servers;
mod product;
mod profile;
mod slash;
mod slots;
mod tool_registry;
mod web;

pub use account::{SAVED_KEY, UNNAMED, account, account_in_folder, default_account};
pub use agent::{Agent, agent, agents, refresh_agents};
pub use chat::{Chat, Given, Notify};
pub use discover::discover;
pub use event::{
    Allowance, Alternative, Background, Choice, Diff, Discovery, Event, Goal, GoalState, Input,
    Inquiry, Kind, Limit, LimitUnit, Limits, Merge, ModelSpend, Part, Permission, Pick, PlanStep,
    Progress, Question, Reply, Setting, Skipped, Slash, Spent, Standing, Subagent, SubagentSpend,
    SubagentState, Tool, ToolState, TrustRequest, Usage, Verdict, Worktree, dollars,
};
pub use event::{Exhibit, ExhibitKind};
pub use files::{FileNews, TurnChange};
pub use history::{
    delete_saved, fork_saved, import_saved, rename_saved, saved_conversation, saved_summary,
};
pub use language::LanguageServers;
pub use limits::allowance;
pub use listing::harness_tools;
pub use mcp::{command_line, command_words, mcp_servers};
pub use model_servers::{find_models, model_servers, remove_model_server, save_model_server};
pub use omc_wire::Conversation;
pub use omc_wire::Event as WireEvent;
pub use omc_wire::FusionLeg;
pub use omc_wire::PastTurn;
pub use omc_wire::SavedConversation;
pub use omc_wire::{Imported, ImportedTurn};
pub use omc_wire::{Reach, SignIn, ToolServer};
pub use omc_wire::{Server as ModelServer, ServerWire};
pub use product::Product;
pub use slash::{BTW, FRESH, HANDOFF, RETRY, aside_question, btw_prompt, handoff_prompt};
pub use slots::{
    BUILT_IN_SLOTS, PresetInfo, PresetSlot, SlotBook, SlotChange, SlotInfo, SlotProvider,
    SlotScope, SlotSource, model_slots, slot_purpose,
};
pub use tool_registry::{Listing, search as search_tools};
pub use web::{is_web_address, open as open_address};
