//! The headless server that owns the agents, their worktrees and their sessions.
//!
//! Clients, the window among them, connect over a WebSocket, ask for things
//! with [`pm_protocol::Request`] and are told what the agents do through
//! numbered events. An agent keeps running when every client has gone.

mod audits;
mod browser_sites;
mod browser_tools;
mod chat_index;
mod chats;
mod cli;
mod connection;
mod conversation;
mod core;
mod credential;
mod debugs;
mod dependencies;
pub mod diagnostics;
mod documents;
mod entries;
mod extensions;
mod fetch;
mod folders;
mod handler;
mod handoff;
mod insights;
mod languages;
mod ledger;
mod library;
mod listener;
mod local_history;
mod machine;
mod mcp_endpoint;
mod pages;
mod phones;
mod provider;
mod queue;
mod releases;
mod rewind;
mod scan;
mod serving;
mod session_tools;
mod sessions;
mod tasks;
mod terminals;
mod traces;
mod trust;
mod uploads;

pub use cli::run_with_arguments;
pub use credential::FILE as CREDENTIAL_FILE;
pub use listener::{Settings, run};
