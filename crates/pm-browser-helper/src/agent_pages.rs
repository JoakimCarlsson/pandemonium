//! The helper's pages as the agent tools reach them: listed, driven through their DevTools channel, and, for scripts, opened without a tab.
//!
//! [`Pages`] is the [`PageHost`] the agent tools drive. Every call arrives on
//! a thread of the tools and reaches the engine through the UI thread, which
//! it waits for. A script that opens a context may get pages no tab shows,
//! which live in a profile kept in memory and are numbered from
//! [`HEADLESS_FIRST`] so they never meet a page of the window, or tabs the
//! window opens for it in the same profile.

use std::collections::{HashMap, HashSet};
use std::sync::atomic::{AtomicU32, Ordering};
use std::sync::mpsc::{self, Sender};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use hermit_agent::{PageEntry, PageHost};
use hermit_engine::embed;
use pm_browser::wire::Event;
use serde_json::{Value, json};

use crate::control::Reporter;
use crate::dispatch::Dispatcher;
use crate::{cdp, dialogs, engine, state};

/// The first number of a page that no tab shows.
pub const HEADLESS_FIRST: u32 = 1 << 29;

/// How long the window is given to open a tab for a context.
const TAB_WAIT: Duration = Duration::from_secs(10);

/// How long a new page is given to become ready.
const READY_WAIT: Duration = Duration::from_secs(10);

/// The number of the next page no tab shows.
static NEXT_HEADLESS: AtomicU32 = AtomicU32::new(HEADLESS_FIRST);

/// The pages no tab shows.
static HEADLESS: Mutex<Option<HashSet<u32>>> = Mutex::new(None);

/// Senders waiting for a tab of a profile to open, by the profile's name.
static AWAITED: Mutex<Option<HashMap<String, Sender<u32>>>> = Mutex::new(None);

/// What the host needs of the helper.
pub struct Pages {
    /// Opens pages.
    pub dispatcher: Arc<Dispatcher>,
    /// Reports to the window.
    pub reporter: Reporter,
}

/// Runs `work` on the engine's UI thread and gives back what it returns; nothing when the engine stopped first.
pub fn on_ui<R: Send + 'static>(work: impl FnOnce() -> R + Send + 'static) -> Option<R> {
    let (sender, receiver) = mpsc::channel();
    embed::post(move || {
        let _ = sender.send(work());
    });
    receiver.recv().ok()
}

/// Sends the command `method` to `page` and waits at most `limit` for its result.
fn call_page(page: u32, method: &str, limit: Duration) -> Result<Value, String> {
    let (sender, receiver) = mpsc::channel();
    let name = method.to_string();
    embed::post(move || {
        cdp::send(page, &name, &json!({}), move |outcome| {
            let _ = sender.send(outcome);
        });
    });
    receiver
        .recv_timeout(limit)
        .map_err(|_| format!("{method} did not answer"))?
}

/// The page number an id of the tools names.
fn number(id: &str) -> Option<u32> {
    id.parse().ok()
}

/// Whether `page` is one no tab shows.
#[must_use]
pub fn is_headless(page: u32) -> bool {
    HEADLESS
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner())
        .as_ref()
        .is_some_and(|pages| pages.contains(&page))
}

/// Whether any page no tab shows is open.
#[must_use]
pub fn any_headless() -> bool {
    HEADLESS
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner())
        .as_ref()
        .is_some_and(|pages| !pages.is_empty())
}

/// Waits until `page` answers the protocol.
fn wait_ready(page: u32) -> Result<(), String> {
    let mut waited = Duration::ZERO;
    while waited < READY_WAIT {
        if call_page(page, "Page.getFrameTree", Duration::from_secs(1)).is_ok() {
            return Ok(());
        }
        std::thread::sleep(Duration::from_millis(50));
        waited += Duration::from_millis(50);
    }
    Err("the page did not become ready".to_string())
}

impl Pages {
    /// Opens a blank page no tab shows, `width` by `height`, in the profile `partition` names, kept in memory.
    fn open_headless(&self, partition: &str, size: (u32, u32)) -> Result<u32, String> {
        let page = NEXT_HEADLESS.fetch_add(1, Ordering::SeqCst);
        HEADLESS
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
            .get_or_insert_with(HashSet::new)
            .insert(page);
        let dispatcher = Arc::clone(&self.dispatcher);
        let name = partition.to_string();
        let opened = on_ui(move || {
            dispatcher.open_page(page, "about:blank", size, 1.0, Some(&name));
        });
        if opened.is_none() {
            return Err("the helper is closing".to_string());
        }
        if let Err(error) = wait_ready(page) {
            close_headless(page);
            return Err(error);
        }
        Ok(page)
    }

    /// Asks the window for a tab in the profile `partition` next to `base`'s and waits for it.
    fn open_shown(&self, base: u32, partition: &str) -> Result<u32, String> {
        let (sender, receiver) = mpsc::channel();
        AWAITED
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
            .get_or_insert_with(HashMap::new)
            .insert(partition.to_string(), sender);
        self.reporter.send(&Event::OpenRequested {
            page: base,
            url: "about:blank".to_string(),
            agent: true,
            partition: Some(partition.to_string()),
        });
        let page = receiver.recv_timeout(TAB_WAIT);
        AWAITED
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
            .get_or_insert_with(HashMap::new)
            .remove(partition);
        let page = page.map_err(|_| {
            "the window opened no tab for the context; the strip may be full, or the window may be too old for contexts shown in the pane".to_string()
        })?;
        wait_ready(page)?;
        Ok(page)
    }
}

/// Closes a page no tab shows.
fn close_headless(page: u32) {
    HEADLESS
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner())
        .get_or_insert_with(HashSet::new)
        .remove(&page);
    on_ui(move || embed::close_browser(engine::id(page)));
}

/// Tells a script waiting for a tab of `partition` that the window opened `page` for it.
pub fn tab_opened(page: u32, partition: Option<&str>) {
    let Some(partition) = partition else {
        return;
    };
    let waiting = AWAITED
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner())
        .as_mut()
        .and_then(|waiting| waiting.remove(partition));
    if let Some(sender) = waiting {
        let _ = sender.send(page);
    }
}

impl PageHost for Pages {
    /// The pages the window shows as tabs, in the order of their numbers; sealed documents and developer tools are not offered to the tools.
    fn pages(&self) -> Vec<PageEntry> {
        on_ui(|| {
            let mut numbers = state::pages();
            numbers.sort_unstable();
            numbers
                .into_iter()
                .filter(|page| !is_headless(*page))
                .filter_map(|page| {
                    state::with(page, |kept| {
                        (!kept.sealed && !kept.tools).then(|| PageEntry {
                            id: page.to_string(),
                            title: kept.title.clone(),
                            url: kept.url.clone(),
                        })
                    })
                })
                .collect()
        })
        .unwrap_or_default()
    }

    /// Tabs belong to the window: refuses, and points at `browser_tabs`.
    fn open_page(&self, _url: &str) -> Result<String, String> {
        Err("tabs are opened with browser_tabs".to_string())
    }

    /// Tabs belong to the window: refuses, and points at `browser_tabs`.
    fn close_page(&self, _id: &str) -> Result<(), String> {
        Err("tabs are closed with browser_tabs".to_string())
    }

    /// Hands a command of the tools to the page, which answers it under the tools' own number.
    fn send_to_page(&self, id: &str, frame: String) -> Result<(), String> {
        let page = number(id).ok_or_else(|| format!("no page {id}"))?;
        let parsed: Value = serde_json::from_str(&frame).map_err(|error| error.to_string())?;
        let command = parsed
            .get("id")
            .and_then(Value::as_u64)
            .ok_or("a command has no number")?;
        let method = parsed
            .get("method")
            .and_then(Value::as_str)
            .unwrap_or_default()
            .to_string();
        let params = parsed.get("params").cloned().unwrap_or_else(|| json!({}));
        let id = id.to_string();
        embed::post(move || {
            let name = method.clone();
            cdp::send(page, &method, &params, move |outcome| {
                crate::browser_agent::answered(&id, command, &name, &outcome);
            });
        });
        Ok(())
    }

    /// How many dialogs the page has opened.
    fn dialog_epoch(&self, id: &str) -> u64 {
        let Some(page) = number(id) else { return 0 };
        on_ui(move || dialogs::epoch(page)).unwrap_or(0)
    }

    /// Whether a dialog stops the page.
    fn dialog_pending(&self, id: &str) -> bool {
        let Some(page) = number(id) else {
            return false;
        };
        on_ui(move || dialogs::pending(page).is_some()).unwrap_or(false)
    }

    /// What happened to the page's dialogs since the agent was told.
    fn dialog_report(&self, id: &str) -> String {
        let Some(page) = number(id) else {
            return String::new();
        };
        on_ui(move || dialogs::report(page)).unwrap_or_default()
    }

    /// Answers the dialog that stops the page, whoever it was shown to.
    fn answer_dialog(&self, id: &str, accept: bool, text: Option<&str>) -> Result<String, String> {
        let page = number(id).ok_or_else(|| format!("no page {id}"))?;
        let reporter = self.reporter.clone();
        let text = text.unwrap_or_default().to_string();
        let shown = on_ui(move || dialogs::answer_for_agent(&reporter, page, accept, &text))
            .ok_or("the engine stopped")?;
        let shown = shown.ok_or_else(|| "No dialog is open.".to_string())?;
        Ok(format!(
            "{} the {} \"{}\".",
            if accept { "Accepted" } else { "Dismissed" },
            shown.kind,
            shown.message
        ))
    }

    /// Whether the page is open, a page no tab shows included.
    fn page_exists(&self, id: &str) -> bool {
        let Some(page) = number(id) else {
            return false;
        };
        on_ui(move || state::pages().contains(&page)).unwrap_or(false)
    }

    /// Opens a page of a context of its own, shown as a tab next to `base` or hidden.
    fn open_context_page(
        &self,
        base: &str,
        partition: &str,
        size: (u32, u32),
        shown: bool,
    ) -> Result<String, String> {
        let page = if shown {
            let base = number(base).ok_or_else(|| format!("no page {base}"))?;
            self.open_shown(base, partition)?
        } else {
            self.open_headless(partition, size)?
        };
        Ok(page.to_string())
    }

    /// Closes a page of a context: the window is asked to close a tab, a hidden page is closed here.
    fn close_context_page(&self, id: &str, shown: bool) {
        let Some(page) = number(id) else { return };
        if shown {
            self.reporter.send(&Event::PageClosed { page });
        } else {
            close_headless(page);
        }
    }
}
