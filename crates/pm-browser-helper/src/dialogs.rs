//! The JavaScript dialogs of pages: reported to the window, answered by the reader or by an agent's tool, dismissed when nobody answers or a page floods.
//!
//! A page stops while its dialog is open, so one that nobody answers is
//! dismissed after [`PATIENCE_MS`], and a page that opens more than
//! [`BOX_LIMIT`] dialogs within [`BOX_WINDOW`] has the rest dismissed unseen. A
//! dialog a page opens while an agent's tool runs on it is the agent's to
//! answer with `browser_handle_dialog`, and is not shown to the reader. What
//! happened to dialogs since an agent was last told is added to what its next
//! tool answers. Everything here runs on the engine's UI thread.

use std::cell::{Cell, RefCell};
use std::collections::HashMap;
use std::time::{Duration, Instant};

use hermit_engine::embed::{self, DialogReply, JsDialog, JsDialogKind};
use pm_browser::chrome::{Dialog, DialogKind, PageReport};

use crate::address::host_of;
use crate::control::Reporter;

/// How long a dialog may wait for the reader or an agent, in milliseconds.
pub const PATIENCE_MS: i64 = 60_000;

/// How many dialogs a page may open within [`BOX_WINDOW`] before the rest are dismissed unseen.
const BOX_LIMIT: usize = 3;

/// The stretch of time [`BOX_LIMIT`] counts dialogs in.
const BOX_WINDOW: Duration = Duration::from_secs(30);

/// The most sentences about closed dialogs kept for an agent.
const KEPT_NOTES: usize = 20;

/// What a dialog says, as an agent is told of it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Info {
    /// `alert`, `confirm` or `prompt`.
    pub kind: &'static str,
    /// What it says.
    pub message: String,
    /// The text a prompt starts with.
    pub default_text: String,
    /// The address of the page that opened it.
    pub url: String,
}

/// A dialog that waits for an answer.
struct Open {
    /// The number the window knows it by.
    id: u64,
    /// Answers it.
    reply: DialogReply,
    /// What it says.
    info: Info,
    /// Whether it is an agent's to answer, and so was not shown to the reader.
    agent: bool,
}

thread_local! {
    /// The dialog each page has open, by the window's page number.
    static OPEN: RefCell<HashMap<u32, Open>> = RefCell::new(HashMap::new());
    /// When each page opened its latest dialogs, by the window's page number.
    static RECENT: RefCell<HashMap<u32, Vec<Instant>>> = RefCell::new(HashMap::new());
    /// Sentences about dialogs that closed since an agent was last told, by the window's page number.
    static NOTES: RefCell<HashMap<u32, Vec<String>>> = RefCell::new(HashMap::new());
    /// How many dialogs each page has opened, by the window's page number.
    static EPOCHS: RefCell<HashMap<u32, u64>> = RefCell::new(HashMap::new());
    /// The number of the next dialog.
    static NEXT: Cell<u64> = const { Cell::new(1) };
}

/// The window's kind of dialog for the engine's.
fn kind_of(kind: JsDialogKind) -> DialogKind {
    match kind {
        JsDialogKind::Alert => DialogKind::Alert,
        JsDialogKind::Confirm => DialogKind::Confirm,
        JsDialogKind::Prompt => DialogKind::Prompt,
    }
}

/// The name an agent is told a dialog of `kind` has.
fn name_of(kind: JsDialogKind) -> &'static str {
    match kind {
        JsDialogKind::Alert => "alert",
        JsDialogKind::Confirm => "confirm",
        JsDialogKind::Prompt => "prompt",
    }
}

/// Counts a dialog of `page` opened at `now` and says whether the page opened too many lately.
fn flooding(page: u32, now: Instant) -> bool {
    RECENT.with(|recent| {
        let mut recent = recent.borrow_mut();
        let times = recent.entry(page).or_default();
        times.retain(|at| now.duration_since(*at) < BOX_WINDOW);
        if times.len() >= BOX_LIMIT {
            return true;
        }
        times.push(now);
        false
    })
}

/// Takes the open dialog of `page` when it is the dialog `id`, or whichever is open when `id` is nothing.
fn take(page: u32, id: Option<u64>) -> Option<Open> {
    OPEN.with(|open| {
        let mut open = open.borrow_mut();
        if id.is_some_and(|id| open.get(&page).is_none_or(|held| held.id != id)) {
            return None;
        }
        open.remove(&page)
    })
}

/// Tells the window that the dialog `id` of `page` is over.
fn closed(reporter: &Reporter, page: u32, id: u64) {
    reporter.chrome(page, PageReport::DialogClosed { id });
}

/// Keeps `sentence` about a dialog of `page` for the next answer of an agent's tool.
fn remember(page: u32, sentence: String) {
    NOTES.with(|notes| {
        let mut notes = notes.borrow_mut();
        let lines = notes.entry(page).or_default();
        lines.push(sentence);
        while lines.len() > KEPT_NOTES {
            lines.remove(0);
        }
    });
}

/// How a dialog is named in a sentence: its kind and what it says.
fn quoted(info: &Info) -> String {
    format!("{} \"{}\"", info.kind, info.message)
}

/// Counts a dialog the page opened.
fn count(page: u32) {
    EPOCHS.with(|epochs| *epochs.borrow_mut().entry(page).or_default() += 1);
}

/// How many dialogs `page` has opened; a change tells that one opened since.
#[must_use]
pub fn epoch(page: u32) -> u64 {
    EPOCHS.with(|epochs| epochs.borrow().get(&page).copied().unwrap_or(0))
}

/// What the dialog stopping `page` says, when one does.
#[must_use]
pub fn pending(page: u32) -> Option<Info> {
    OPEN.with(|open| open.borrow().get(&page).map(|held| held.info.clone()))
}

/// Shows the window the dialog `dialog` of `page`, or keeps it for an agent's tool that runs on the page, and keeps its answer for later; always takes charge of it.
pub fn opened(reporter: &Reporter, page: u32, dialog: JsDialog) -> bool {
    let crowded = OPEN.with(|open| open.borrow().contains_key(&page));
    let agent = crate::browser_agent::busy(page);
    let info = Info {
        kind: name_of(dialog.kind),
        message: dialog.message.clone(),
        default_text: dialog.default_text.clone(),
        url: dialog.origin.clone(),
    };
    if crowded {
        dialog.reply.answer(false, "");
        return true;
    }
    if !agent && flooding(page, Instant::now()) {
        dialog.reply.answer(false, "");
        remember(
            page,
            format!(
                "A {} was dismissed unseen: the page opened more than {BOX_LIMIT} dialogs in {} seconds.",
                quoted(&info),
                BOX_WINDOW.as_secs()
            ),
        );
        return true;
    }
    let id = NEXT.with(|next| next.replace(next.get() + 1));
    OPEN.with(|open| {
        open.borrow_mut().insert(
            page,
            Open {
                id,
                reply: dialog.reply.clone(),
                info,
                agent,
            },
        );
    });
    count(page);
    if !agent {
        reporter.chrome(
            page,
            PageReport::Dialog(Box::new(Dialog {
                id,
                kind: kind_of(dialog.kind),
                message: dialog.message,
                default_text: dialog.default_text,
                host: host_of(&dialog.origin).unwrap_or_default(),
            })),
        );
    }
    let waiting = reporter.clone();
    embed::post_later(PATIENCE_MS, move || dismiss(&waiting, page, id));
    true
}

/// Gives the page the reader's answer to the dialog `id`; an answer to a dialog that is over is ignored.
pub fn answer(reporter: &Reporter, page: u32, id: u64, accept: bool, text: &str) {
    if let Some(open) = take(page, Some(id)) {
        open.reply.answer(accept, text);
        closed(reporter, page, id);
    }
}

/// Gives the page an agent's answer to the dialog that stops it, whoever it was shown to; nothing when none is open.
pub fn answer_for_agent(reporter: &Reporter, page: u32, accept: bool, text: &str) -> Option<Info> {
    let open = take(page, None)?;
    open.reply.answer(accept, text);
    if !open.agent {
        closed(reporter, page, open.id);
    }
    Some(open.info)
}

/// Dismisses the dialog `id` of `page` when it is still open, as the patience for an answer ran out, and keeps a note of it.
fn dismiss(reporter: &Reporter, page: u32, id: u64) {
    if let Some(open) = take(page, Some(id)) {
        open.reply.answer(false, "");
        if !open.agent {
            closed(reporter, page, id);
        }
        remember(
            page,
            format!(
                "A {} was dismissed after {} seconds without an answer.",
                quoted(&open.info),
                PATIENCE_MS / 1000
            ),
        );
    }
}

/// Tells the window that the dialog of `page` ended without an answer from it, as when the page went to another address.
pub fn reset(reporter: &Reporter, page: u32) {
    if let Some(open) = take(page, None) {
        if !open.agent {
            closed(reporter, page, open.id);
        }
        remember(
            page,
            format!(
                "A {} closed without an answer from here.",
                quoted(&open.info)
            ),
        );
    }
}

/// What an agent should know about dialogs, to add to a tool's answer: those that closed since it was last told, and the one that is open.
#[must_use]
pub fn report(page: u32) -> String {
    let mut lines = NOTES.with(|notes| notes.borrow_mut().remove(&page).unwrap_or_default());
    if let Some(info) = pending(page) {
        lines.push(describe(&info));
    }
    if lines.is_empty() {
        return String::new();
    }
    let list: Vec<String> = lines.iter().map(|line| format!("- {line}")).collect();
    format!("\n\nDialogs:\n{}", list.join("\n"))
}

/// The open dialog `info`, in words: what it is and how to answer it.
#[must_use]
pub fn describe(info: &Info) -> String {
    let starts = if info.kind == "prompt" {
        format!(" (it starts with \"{}\")", info.default_text)
    } else {
        String::new()
    };
    format!(
        "A {} dialog is open on {}: \"{}\"{starts}. The page is stopped until it is answered; answer it with browser_handle_dialog (it is dismissed by itself after {} seconds).",
        info.kind,
        info.url,
        info.message,
        PATIENCE_MS / 1000
    )
}

/// Drops what is kept about the dialogs of `page`, which closed.
pub fn forget(page: u32) {
    OPEN.with(|open| open.borrow_mut().remove(&page));
    RECENT.with(|recent| recent.borrow_mut().remove(&page));
    NOTES.with(|notes| notes.borrow_mut().remove(&page));
    EPOCHS.with(|epochs| epochs.borrow_mut().remove(&page));
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A page may open three dialogs in a short time and has the fourth dismissed.
    #[test]
    fn the_fourth_dialog_floods() {
        let now = Instant::now();
        assert!(!flooding(91, now));
        assert!(!flooding(91, now));
        assert!(!flooding(91, now));
        assert!(flooding(91, now));
        assert!(!flooding(92, now));
        forget(91);
        forget(92);
    }

    /// Dialogs of the engine map to the window's kinds.
    #[test]
    fn kinds_map() {
        assert_eq!(kind_of(JsDialogKind::Prompt), DialogKind::Prompt);
        assert_eq!(kind_of(JsDialogKind::Alert), DialogKind::Alert);
        assert_eq!(name_of(JsDialogKind::Confirm), "confirm");
    }

    /// An agent is told of the notes once, then of the dialog that is open.
    #[test]
    fn notes_are_told_once() {
        remember(
            93,
            "A confirm \"x\" closed without an answer from here.".to_string(),
        );
        let told = report(93);
        assert!(told.starts_with("\n\nDialogs:\n- A confirm"));
        assert_eq!(report(93), "");
        forget(93);
    }

    /// A prompt is described with the text it starts with, and the way to answer it.
    #[test]
    fn prompts_say_how_to_answer() {
        let info = Info {
            kind: "prompt",
            message: "Name?".to_string(),
            default_text: "Ada".to_string(),
            url: "http://127.0.0.1:1".to_string(),
        };
        let text = describe(&info);
        assert!(text.contains("(it starts with \"Ada\")"));
        assert!(text.contains("browser_handle_dialog"));
    }
}
