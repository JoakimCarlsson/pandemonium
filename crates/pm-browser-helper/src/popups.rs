//! New windows pages ask for.
//!
//! `window.open` with features makes a window that keeps its `window.opener`,
//! as sign-in and payment flows need: the engine makes it at once, the helper
//! holds it, reports it as [`Event::PopupOpened`] and waits for the window to
//! adopt it as a page of its own or to drop it. A link with `target=_blank`
//! or a `window.open` without features opens nothing here; the window opens
//! the address in a tab of its own. Everything here runs on the engine's UI
//! thread.

use std::cell::{Cell, RefCell};
use std::collections::HashMap;
use std::path::Path;
use std::rc::Rc;

use hermit_engine::embed::{
    self, DirtyRect, NewWindow, NewWindowChoice, NewWindowKind, PageId, PageListener,
};
use pm_browser::wire::Event;

use crate::address::is_web_address;
use crate::control::Reporter;
use crate::page::PageView;
use crate::surface::Surface;
use crate::{engine, state};

/// How long a window waits to be adopted before it is closed, in milliseconds.
const HOLD_FOR_MS: i64 = 30_000;

/// The engine numbers of held windows start here, above every number the window gives a page.
const HELD_FIRST: u64 = 1 << 40;

/// What a held window shows so far, kept to tell the page that adopts it.
#[derive(Default)]
struct Held {
    /// The engine's number for it.
    engine: u64,
    /// The address it shows.
    address: String,
    /// Its title.
    title: String,
    /// Whether the window that opened it lives in a profile kept in memory only, which its popup shares.
    private: bool,
}

thread_local! {
    /// The windows waiting to be adopted, by the helper's number for each.
    static HELD: RefCell<HashMap<u64, Held>> = RefCell::new(HashMap::new());
    /// The helper's number for the next window.
    static NEXT: Cell<u64> = const { Cell::new(1) };
}

/// What a held window reports to: it paints nothing and only notes its address and title.
struct HeldView {
    /// The helper's number for the window.
    popup: u64,
}

impl PageListener for HeldView {
    /// A window nobody shows does not paint anywhere.
    fn on_paint(
        &self,
        _page: PageId,
        _bgra: &[u8],
        _width: u32,
        _height: u32,
        _dirty: &[DirtyRect],
    ) {
    }

    /// Keeps the address for the page that adopts the window.
    fn on_address(&self, _page: PageId, url: &str) {
        HELD.with(|held| {
            if let Some(held) = held.borrow_mut().get_mut(&self.popup) {
                held.address = url.to_string();
            }
        });
    }

    /// Keeps the title for the page that adopts the window.
    fn on_title(&self, _page: PageId, title: &str) {
        HELD.with(|held| {
            if let Some(held) = held.borrow_mut().get_mut(&self.popup) {
                held.title = title.to_string();
            }
        });
    }

    /// Forgets the window when it closes before anyone adopted it.
    fn on_closed(&self, _page: PageId, _requested: bool) {
        HELD.with(|held| held.borrow_mut().remove(&self.popup));
    }
}

/// Whether a window may open as a popup that keeps its opener: for `window.open` with features, to a web address or a blank one the script fills in.
fn popup_allowed(window: &NewWindow) -> bool {
    window.kind == NewWindowKind::Popup
        && (window.url.is_empty() || window.url == "about:blank" || is_web_address(&window.url))
}

/// Decides what happens to the window `page` asks for: a popup is made and held, a web address is handed to the window as a tab, anything else opens nothing.
pub fn requested(reporter: &Reporter, page: u32, window: &NewWindow) -> NewWindowChoice {
    if popup_allowed(window) {
        let popup = NEXT.with(|next| next.replace(next.get() + 1));
        let engine = HELD_FIRST + popup;
        HELD.with(|held| {
            held.borrow_mut().insert(
                popup,
                Held {
                    engine,
                    private: state::with(page, |state| state.private),
                    ..Held::default()
                },
            );
        });
        reporter.send(&Event::PopupOpened {
            page,
            popup,
            url: window.url.clone(),
            agent: false,
        });
        embed::post_later(HOLD_FOR_MS, move || drop_popup(popup));
        return NewWindowChoice::Open {
            page: engine,
            listener: Rc::new(HeldView { popup }),
        };
    }
    if is_web_address(&window.url) {
        reporter.send(&Event::OpenRequested {
            page,
            url: window.url.clone(),
            agent: false,
            partition: None,
        });
    }
    NewWindowChoice::Block
}

/// Makes the held window `popup` the window's page `page`, `width` by `height` logical pixels at display `scale`; the window's page then reports what the held window showed.
pub fn adopt(
    reporter: &Reporter,
    surfaces: &Path,
    page: u32,
    popup: u64,
    size: (u32, u32),
    scale: f32,
) {
    let Some(held) = HELD.with(|held| held.borrow_mut().remove(&popup)) else {
        return;
    };
    state::with(page, |state| {
        state.url.clone_from(&held.address);
        state.private = held.private;
    });
    engine::bind(page, held.engine);
    let view = Rc::new(PageView::new(
        page,
        reporter.clone(),
        Surface::new(surfaces, page),
    ));
    embed::set_listener(held.engine, view.clone());
    embed::resize(held.engine, size.0, size.1, scale);
    embed::set_zoom_factor(held.engine, 1.0);
    crate::console::enable(page);
    crate::browser_agent::opened(page);
    crate::passwords::enable(page);
    embed::invalidate(held.engine);
    view.on_title(held.engine, &held.title);
    view.on_address(held.engine, &held.address);
}

/// Closes the held window `popup`, which the window will not show; does nothing when it was adopted or is gone.
pub fn drop_popup(popup: u64) {
    if let Some(held) = HELD.with(|held| held.borrow_mut().remove(&popup)) {
        embed::close_browser(held.engine);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A window request as the engine reports one.
    fn window(url: &str, kind: NewWindowKind) -> NewWindow {
        NewWindow {
            url: url.to_string(),
            kind,
            user_gesture: true,
            width: None,
            height: None,
        }
    }

    /// Only a window with features, to the web or a blank page, may keep its opener.
    #[test]
    fn popups_keep_their_opener_only_for_the_web_or_blank() {
        assert!(popup_allowed(&window(
            "https://a.test/",
            NewWindowKind::Popup
        )));
        assert!(popup_allowed(&window("", NewWindowKind::Popup)));
        assert!(popup_allowed(&window("about:blank", NewWindowKind::Popup)));
        assert!(!popup_allowed(&window(
            "https://a.test/",
            NewWindowKind::Tab
        )));
        assert!(!popup_allowed(&window("file:///a", NewWindowKind::Popup)));
    }
}
