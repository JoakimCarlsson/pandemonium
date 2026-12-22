//! Developer tools, shown as a page of the pane.
//!
//! The engine cannot draw the tools of a windowless page into a view of its
//! own: it makes a window of the system for them. So the helper has the engine
//! serve its DevTools frontend on a loopback port of its own, chosen at random
//! when the helper starts since the engine takes the port only then, and opens
//! that frontend, aimed at the inspected page, as an ordinary page of the pane.
//! The helper learns the inspected page's target from the page's own protocol.
//! The engine accepts a connection from a page's script only when its origin is
//! the frontend's, and the helper keeps every other page from navigating to the
//! port. Everything here runs on the engine's UI thread, apart from the port,
//! which is set before the engine starts.

use std::cell::RefCell;
use std::collections::HashMap;
use std::path::Path;
use std::rc::Rc;
use std::sync::OnceLock;

use hermit_engine::embed::{self, BrowserOptions, PageListener};
use pm_browser::wire::Event;
use serde_json::{Value, json};

use crate::control::Reporter;
use crate::page::PageView;
use crate::surface::Surface;
use crate::{cdp, state};

/// The loopback port the engine serves its DevTools frontend on.
static PORT: OnceLock<u16> = OnceLock::new();

thread_local! {
    /// The page that shows the tools of a page, by the inspected page.
    static OPEN: RefCell<HashMap<u32, u32>> = RefCell::new(HashMap::new());
}

/// Notes that the engine serves its DevTools frontend on `port`, so pages can show developer tools.
pub fn serve_on(port: u16) {
    let _ = PORT.set(port);
}

/// Whether `url` is an address on the port the engine serves its DevTools frontend on.
#[must_use]
pub fn reaches(url: &str) -> bool {
    let Some(port) = PORT.get() else {
        return false;
    };
    let Some((_, rest)) = url.split_once("://") else {
        return false;
    };
    let authority = rest.split(['/', '?', '#']).next().unwrap_or_default();
    let authority = authority.rsplit('@').next().unwrap_or_default();
    authority
        .rsplit_once(':')
        .is_some_and(|(_, given)| given.parse::<u16>().ok() == Some(*port))
}

/// The address of the frontend that shows the page the engine knows as `target`, served on `port`.
#[must_use]
fn frontend_address(port: u16, target: &str) -> String {
    format!(
        "http://127.0.0.1:{port}/devtools/inspector.html?ws=127.0.0.1:{port}/devtools/page/{target}"
    )
}

/// The target number `reply` of `Target.getTargetInfo` names, or nothing when it names none.
fn target_of(reply: &Value) -> Option<String> {
    reply
        .pointer("/targetInfo/targetId")
        .and_then(Value::as_str)
        .filter(|target| !target.is_empty())
        .map(ToString::to_string)
}

/// Tells the window the page `page` is gone, as when its tools could not open.
fn give_up(reporter: &Reporter, page: u32) {
    state::forget(page);
    reporter.send(&Event::PageClosed { page });
}

/// Opens the developer tools of `of` as the new page `page`, `size` in logical pixels at display `scale`.
///
/// The window is told the page closed when the tools cannot be opened: when
/// no port could be found for the engine, or when `of` is not open or is
/// itself a sealed document or developer tools.
pub fn open(
    reporter: &Reporter,
    surfaces: &Path,
    page: u32,
    of: u32,
    size: (u32, u32),
    scale: f32,
) {
    let inspectable = state::with(of, |state| !state.sealed && !state.tools);
    let Some(port) = PORT.get().copied().filter(|_| inspectable) else {
        give_up(reporter, page);
        return;
    };
    state::with(page, |state| state.tools = true);
    let reporter = reporter.clone();
    let surfaces = surfaces.to_path_buf();
    cdp::send(of, "Target.getTargetInfo", &json!({}), move |reply| {
        let Some(target) = reply.ok().as_ref().and_then(target_of) else {
            give_up(&reporter, page);
            return;
        };
        let view: Rc<dyn PageListener> = Rc::new(PageView::new(
            page,
            reporter.clone(),
            Surface::new(&surfaces, page),
        ));
        let mut options =
            BrowserOptions::new(&frontend_address(port, &target), size.0, size.1, scale);
        options.audio_events = true;
        match embed::create_browser(u64::from(page), &options, view) {
            Ok(()) => {
                OPEN.with(|open| open.borrow_mut().insert(of, page));
            }
            Err(error) => {
                eprintln!("pandemonium-browser: cannot open the tools of page {of}: {error}");
                give_up(&reporter, page);
            }
        }
    });
}

/// Makes the element of `page` at `x`, `y` logical pixels from its top left the node `$0` stands for in the console of its developer tools, and outlines it there, when the tools are open.
pub fn inspect_at(page: u32, x: i32, y: i32) {
    let open = OPEN.with(|open| open.borrow().contains_key(&page));
    if !open {
        return;
    }
    cdp::send(
        page,
        "DOM.getNodeForLocation",
        &json!({ "x": x, "y": y }),
        move |found| {
            let Some(node) = found
                .ok()
                .and_then(|found| found.get("backendNodeId").and_then(Value::as_i64))
            else {
                return;
            };
            cdp::fire(page, "DOM.setInspectedNode", &json!({ "nodeId": node }));
            cdp::fire(
                page,
                "Overlay.highlightNode",
                &json!({
                    "highlightConfig": { "contentColor": { "r": 111, "g": 168, "b": 220, "a": 0.66 } },
                    "backendNodeId": node,
                }),
            );
        },
    );
}

/// Closes the tools of `page`, or forgets the tools that are `page`, which closed.
pub fn forget(page: u32) {
    let tools = OPEN.with(|open| {
        let mut open = open.borrow_mut();
        let shown = open.remove(&page);
        open.retain(|_, tools| *tools != page);
        shown
    });
    if let Some(tools) = tools {
        embed::close_browser(u64::from(tools));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The frontend is aimed at the target on the engine's own port.
    #[test]
    fn the_frontend_is_aimed_at_the_target() {
        assert_eq!(
            frontend_address(9, "ABC"),
            "http://127.0.0.1:9/devtools/inspector.html?ws=127.0.0.1:9/devtools/page/ABC"
        );
    }

    /// A target is read from the answer, and an answer without one gives none.
    #[test]
    fn targets_are_read_from_the_answer() {
        assert_eq!(
            target_of(&json!({"targetInfo": {"targetId": "T1"}})),
            Some("T1".to_string())
        );
        assert_eq!(target_of(&json!({"targetInfo": {"targetId": ""}})), None);
        assert_eq!(target_of(&json!({})), None);
    }
}
