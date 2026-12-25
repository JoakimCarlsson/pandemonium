//! What goes over the connection, each message one JSON text message, possibly split across frames.

use pm_harness::Event;
use serde::{Deserialize, Serialize};

use crate::{Request, Response, SessionInfo, SessionStanding};

/// A message from a client to the server.
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[allow(clippy::large_enum_variant)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum ClientMessage {
    /// The first message of a connection: which protocol the client speaks and the token that lets it in.
    Hello {
        /// The protocol version.
        version: u32,
        /// The revision of the protocol the client is at, [`crate::REVISION`]; 0 from one that predates revisions.
        #[serde(default)]
        revision: u32,
        /// The token the server wants, when it wants one.
        token: Option<String>,
    },
    /// The first message of a phone that is not paired yet: the code shown in a window, which lets it in once. Answered with `paired`, then `ready`.
    Pair {
        /// The protocol version.
        version: u32,
        /// The revision of the protocol the phone is at, [`crate::REVISION`]; 0 from one that predates revisions.
        #[serde(default)]
        revision: u32,
        /// The code.
        code: String,
        /// What the phone calls itself.
        name: String,
    },
    /// A request, to be answered by the response carrying the same `id`.
    Request {
        /// What the answer will be matched to.
        id: u64,
        /// What is asked.
        request: Request,
    },
}

/// A message from the server to a client.
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum ServerMessage {
    /// The client was let in.
    Ready {
        /// The protocol version the server speaks.
        version: u32,
        /// The revision of the protocol the server is at, [`crate::REVISION`]; 0 from one that predates revisions.
        #[serde(default)]
        revision: u32,
        /// The version of the server program.
        server: String,
    },
    /// The client was turned away, for this reason.
    Denied {
        /// Why.
        reason: String,
    },
    /// The phone was paired, and is let in with this token from now on.
    Paired {
        /// The token to say hello with.
        token: String,
    },
    /// The answer to the request with this `id`.
    Response {
        /// The request it answers.
        id: u64,
        /// The answer.
        response: Response,
    },
    /// Another client started a session. Sent to every client but the one that started it.
    SessionAdded {
        /// What the server knows about the session.
        info: SessionInfo,
    },
    /// Another client closed a session. Sent to every client but the one that closed it.
    SessionClosed {
        /// The session.
        session: u64,
    },
    /// Another client deleted a session for good. Sent to every client but the one that deleted it.
    SessionDeleted {
        /// The session.
        session: u64,
    },
    /// A session stands differently: its agent started or ended a turn, or asked the reader something or was answered. Sent to every client, whether or not it watches the session.
    SessionStands {
        /// The session.
        session: u64,
        /// How it stands now.
        standing: SessionStanding,
        /// What it is called now.
        title: String,
        /// When it last changed, in milliseconds since the epoch.
        updated: u64,
    },
    /// Another client changed the projects. Sent to every client but the one that changed them.
    ProjectsChanged {
        /// The projects now, oldest first.
        paths: Vec<String>,
    },
    /// Another client changed what the browser remembers of sites. Sent to every client but the one that changed it.
    BrowserSitesChanged {
        /// What is remembered now.
        sites: crate::BrowserSites,
    },
    /// Whether phones may connect changed, or the phones paired did, or one of them connected or left. Sent to every client that is not a phone.
    PhonesChanged {
        /// How things are now.
        access: crate::PhoneAccess,
    },
    /// Where a phone reaches the server from now on, in place of what it knew. Sent to a phone when it connects and when the relay changes, but only while the server is connected to the relay that is set, if any.
    PhoneWays {
        /// The addresses to try on the server's own networks, each as `host:port`.
        addresses: Vec<String>,
        /// The key the server is known by on other networks, when phones there can reach it.
        #[serde(default)]
        key: Option<String>,
        /// The address of the relay it is found at there, holding its password.
        #[serde(default)]
        relay: Option<String>,
    },
    /// Something a session's agent did, numbered so a client can ask for what it missed.
    Event {
        /// The session.
        session: u64,
        /// Counted from one for each session.
        seq: u64,
        /// What happened.
        event: Event,
    },
    /// What a shell printed, which a client feeds to its emulator.
    TerminalOutput {
        /// The shell.
        terminal: u64,
        /// How many bytes the shell had printed before these.
        offset: u64,
        /// The bytes.
        #[serde(with = "crate::bytes")]
        data: Vec<u8>,
    },
    /// A shell ended.
    TerminalExited {
        /// The shell.
        terminal: u64,
    },
    /// A program started in a shell serves a web page on a port of the server's machine, as the shell's output says and the port listening bears out.
    TerminalServing {
        /// The shell.
        terminal: u64,
        /// The address of the page, as the server's machine knows it.
        url: String,
    },
    /// What a language server finds wrong with a file the connection opened, replacing what it found before.
    Diagnostics {
        /// The folder the file was opened in.
        directory: String,
        /// The file, from the root of the folder.
        path: String,
        /// The version of the text the diagnostics are about, when the server says.
        version: Option<i32>,
        /// What is wrong.
        diagnostics: Vec<pm_lsp::Diagnostic>,
    },
    /// The files of a folder the connection watches, or what git keeps about them, changed. Changes coming close together are told once.
    FolderChanged {
        /// The folder, as the connection named it.
        directory: String,
    },
    /// A debugging session moved on: what it looks like now, and what the window should act on.
    Debug {
        /// The session.
        debug: u64,
        /// What it looks like now.
        view: crate::DebugView,
        /// What happened since the last message, oldest first.
        events: Vec<crate::DebugEvent>,
    },
    /// The extensions changed: one was installed or removed, or installing one moved on. Sent to every client.
    ExtensionsChanged {
        /// Every extension, as `extensions` lists them.
        extensions: Vec<crate::ExtensionInfo>,
    },
    /// An agent asked for a browser tool, which this client is to run in its browser and answer with `browser_result`.
    BrowserCall {
        /// The call, to be given back with the answer.
        call: u64,
        /// The session whose agent made the call; the tool acts on that session's tabs only. Zero from a server that predates it.
        #[serde(default)]
        session: u64,
        /// The tool, such as `browser_screenshot`.
        tool: String,
        /// What the agent gave it, as JSON text.
        arguments: String,
    },
    /// How far the download of an update has got. Sent to the client that asked for it.
    UpdateProgress {
        /// How many bytes have arrived.
        received: u64,
        /// How many there are in all; zero when not known.
        total: u64,
    },
    /// How continuing a chat in a project, asked for with `continue_chat`, went. Sent to the client that asked, or, when it has gone, to every client connected, so that it hears after connecting again; the other clients are told of the session with `session_added`.
    ChatContinued {
        /// The chat that was continued.
        chat: u64,
        /// The session that continues it, when one was started.
        #[serde(default)]
        started: Option<SessionInfo>,
        /// Why no session was started: the summary turn failed or was stopped, or the session could not be made.
        #[serde(default)]
        failure: Option<String>,
    },
    /// A sign-in the client asked for with `sign_in` or `sign_in_session` waits for the reader to enter `code` on the page `url`. Sent to that client alone; the answer to its request says when the sign-in is over.
    SignInCode {
        /// The agent being signed in, by its id.
        agent: String,
        /// The page to enter the code on.
        url: String,
        /// The code to enter.
        code: String,
    },
    /// The dependencies of a folder the connection watches were audited, while auditing is on: when the folder was first watched or auditing was turned on, and whenever a lockfile in it changed. Sent to every connection watching the folder; `dependency_audit` asks for the last one after connecting again.
    DependencyAudit {
        /// The folder, as the connection named it.
        directory: String,
        /// What the audit found.
        audit: crate::DependencyAudit,
    },
}

#[cfg(test)]
/// Tests for how the server's messages are written.
mod tests {
    use super::*;

    /// A fallback to a backup model, the rating of a routed prompt, a fusion plan and the slots a conversation told are written as session events and read back as they were.
    #[test]
    fn slot_events_round_trip() {
        for event in [
            Event::ModelFallback {
                slot: "main".to_owned(),
                from: "claude-opus-4-5".to_owned(),
                to: "openai/gpt-5".to_owned(),
                reason: "provider returned 529: overloaded".to_owned(),
            },
            Event::Routed {
                routine: true,
                model: "claude-sonnet-5-5".to_owned(),
            },
            Event::Fusion {
                pattern: "cascade".to_owned(),
                legs: vec![pm_harness::FusionLeg {
                    role: "judge".to_owned(),
                    model: "codex/gpt-6.2-sol".to_owned(),
                    state: "done".to_owned(),
                    note: Some("score 2/5".to_owned()),
                    effort: Some("high".to_owned()),
                }],
                rule: Some("high.codegen-cascade".to_owned()),
                level: Some("high".to_owned()),
                sticky: true,
            },
            Event::Slots(vec![pm_harness::SlotInfo {
                name: "fast".to_owned(),
                model: Some("claude/haiku:low".to_owned()),
                backups: vec!["openai/gpt-5-mini".to_owned()],
                resolved: Some("claude/haiku:low".to_owned()),
                source: pm_harness::SlotSource::User,
                inherited: false,
                recommended: None,
                providers: Vec::new(),
            }]),
        ] {
            let message = ServerMessage::Event {
                session: 2,
                seq: 7,
                event,
            };
            let text = serde_json::to_string(&message).unwrap();
            assert_eq!(
                serde_json::from_str::<ServerMessage>(&text).unwrap(),
                message
            );
        }
        let text = serde_json::to_value(Event::ModelFallback {
            slot: "main".to_owned(),
            from: "a".to_owned(),
            to: "b".to_owned(),
            reason: "overloaded".to_owned(),
        })
        .unwrap();
        assert_eq!(text["ModelFallback"]["to"], "b");
    }

    /// The message that a session was deleted is written under its own name and read back as it was.
    #[test]
    fn a_deleted_session_is_told_by_its_own_message() {
        let message = ServerMessage::SessionDeleted { session: 7 };
        let text = serde_json::to_string(&message).unwrap();
        let value: serde_json::Value = serde_json::from_str(&text).unwrap();
        assert_eq!(value["type"], "session_deleted");
        assert_eq!(
            serde_json::from_str::<ServerMessage>(&text).unwrap(),
            message
        );
    }
}
