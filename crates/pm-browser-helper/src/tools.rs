//! The window's tool calls: handed to the agent tools, answered with `ToolDone`, and the clearing of a page's data.
//!
//! The window sends `Tool` and waits for `ToolDone`; the tools themselves are
//! run by [`crate::browser_agent`]. A call on a page that shows a sealed document or
//! developer tools is refused here.

use std::cell::RefCell;
use std::collections::{HashMap, HashSet};

use hermit_engine::embed::{reload, send_devtools_message};
use pm_browser::wire::{Caller, Event, ToolResult};
use serde_json::{Value, json};

use crate::browser_agent;
pub use crate::browser_agent::Recorded;
use crate::control::Reporter;
use crate::{cdp, engine, state};

thread_local! {
    /// The DevTools message ids of the commands that clear a page's data and have not answered yet, by page.
    static CLEARING: RefCell<HashMap<u32, HashSet<u64>>> = RefCell::new(HashMap::new());
}

/// What a tool call on a sealed page is told.
const SEALED_REFUSAL: &str = "This tab shows a document an agent drew for the reader, sealed from the network; the browser tools do not work on it. Open a tab of your own with browser_tabs.";

/// What a tool call on developer tools is told.
const TOOLS_REFUSAL: &str = "These tools do not work on developer tools.";

/// A tool answer that failed with `text`.
pub(crate) fn failure(call: u64, text: &str) -> ToolResult {
    ToolResult {
        call,
        ok: false,
        text: text.to_string(),
        image: None,
        step: None,
    }
}

/// Reports the end of a call.
fn done(reporter: &Reporter, page: u32, result: ToolResult) {
    reporter.send(&Event::ToolDone {
        page,
        result: Box::new(result),
    });
}

/// Starts the tool `tool` with the JSON `arguments` for `call` on `page` and reports `ToolDone` when it ends.
///
/// A page that shows a sealed document or developer tools is answered at once
/// with a refusal.
pub fn start(
    reporter: &Reporter,
    page: u32,
    call: u64,
    tool: &str,
    arguments: &str,
    caller: Caller,
) {
    if state::sealed(page) {
        done(reporter, page, failure(call, SEALED_REFUSAL));
        return;
    }
    if state::with(page, |state| state.tools) {
        done(reporter, page, failure(call, TOOLS_REFUSAL));
        return;
    }
    let reporter = reporter.clone();
    browser_agent::run(
        page,
        call,
        tool.to_string(),
        arguments.to_string(),
        caller,
        move |result| done(&reporter, page, result),
    );
}

/// Starts keeping the call `call` of `tool`, which the window answered itself, in the recording of its session, with a picture of `page`; reports `ToolDone` with the step when the session is recorded.
pub fn start_record(reporter: &Reporter, page: u32, call: Recorded, caller: Caller) {
    let reporter = reporter.clone();
    browser_agent::record(page, call, &caller, move |result| {
        done(&reporter, page, result);
    });
}

/// The origin of the address `url`, such as `https://example.com:8443`; nothing for an address without one.
fn origin_of(url: &str) -> Option<String> {
    let (scheme, rest) = url.split_once("://")?;
    if scheme != "http" && scheme != "https" {
        return None;
    }
    let authority = rest.split(['/', '?', '#']).next()?;
    let host = authority.rsplit('@').next()?;
    (!host.is_empty()).then(|| format!("{scheme}://{host}"))
}

/// The DevTools command `method` with `params`, numbered `id`.
fn command(id: u64, method: &str, params: &Value) -> Vec<u8> {
    json!({ "id": id, "method": method, "params": params })
        .to_string()
        .into_bytes()
}

/// Throws away the cookies, the cache and the site storage of the origin `url` of `page`, then loads the page again.
///
/// The page is loaded again at once when nothing could be sent; otherwise
/// once every command has answered, whether it worked or not, so what is left
/// shows.
pub fn clear_data(page: u32, url: &str) {
    let mut commands = vec![
        ("Network.clearBrowserCookies", json!({})),
        ("Network.clearBrowserCache", json!({})),
    ];
    if let Some(origin) = origin_of(url) {
        commands.push((
            "Storage.clearDataForOrigin",
            json!({ "origin": origin, "storageTypes": "all" }),
        ));
    }
    let mut waiting = HashSet::new();
    for (method, params) in commands {
        let id = cdp::next_id();
        if send_devtools_message(engine::id(page), &command(id, method, &params)) {
            waiting.insert(id);
        }
    }
    if waiting.is_empty() {
        reload(engine::id(page));
        return;
    }
    CLEARING.with(|clearing| clearing.borrow_mut().insert(page, waiting));
}

/// Notes that the command `id` of `page`'s data clearing answered, and loads the page again when it was the last one; returns whether `id` was one of them.
fn cleared(page: u32, id: u64) -> bool {
    let finished = CLEARING.with(|clearing| {
        let mut clearing = clearing.borrow_mut();
        let waiting = clearing.get_mut(&page)?;
        if !waiting.remove(&id) {
            return None;
        }
        let finished = waiting.is_empty();
        if finished {
            clearing.remove(&page);
        }
        Some(finished)
    });
    match finished {
        Some(true) => {
            reload(engine::id(page));
            true
        }
        Some(false) => true,
        None => false,
    }
}

/// Handles a DevTools message of `page`; returns whether it answers a command of the data clearing.
pub fn answer(page: u32, message: &[u8]) -> bool {
    let Ok(parsed) = serde_json::from_slice::<Value>(message) else {
        return false;
    };
    let Some(id) = parsed.get("id").and_then(Value::as_u64) else {
        return false;
    };
    cleared(page, id)
}

/// Forgets what is kept about the data clearing of `page`, which closed.
pub fn abandon(page: u32) {
    CLEARING.with(|clearing| clearing.borrow_mut().remove(&page));
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The origin is the scheme and the authority without a login, and only web addresses have one.
    #[test]
    fn origins_come_from_web_addresses() {
        assert_eq!(
            origin_of("https://user@example.com:8443/a?b#c").as_deref(),
            Some("https://example.com:8443")
        );
        assert_eq!(
            origin_of("http://localhost/").as_deref(),
            Some("http://localhost")
        );
        assert_eq!(origin_of("about:blank"), None);
        assert_eq!(origin_of("file:///tmp/a"), None);
    }

    /// A failed answer carries its call number and text.
    #[test]
    fn failures_keep_the_call() {
        let result = failure(4, "no");
        assert!(!result.ok);
        assert_eq!(result.call, 4);
    }
}
