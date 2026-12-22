//! One page of the window: its surface, and the reports its browser makes.

use std::cell::RefCell;

use hermit_engine::embed::{
    self, CertificateProblem, ContextMenuInfo, DirtyRect, DownloadDecision, DownloadStart,
    DownloadStatus, FileDialog, FindResult, JsDialog, LoadError, LoadingState, Navigation,
    NewWindow, NewWindowChoice, PageId, PageListener, PermissionRequest, Termination, ViewRect,
};
use pm_browser::Cursor;
use pm_browser::chrome::PageReport;
use pm_browser::wire::Event;

use crate::control::Reporter;
use crate::surface::Surface;
use crate::{
    blocking, capture, cdp, certificates, chooser, clipboard, console, dialogs, downloads, engine,
    inspector, menu, passwords, permissions, pick, popups, reader, safety, scripts, sealed, state,
    tools, zoom,
};

/// The engine's number for a load that was stopped.
const ABORTED: i32 = -3;

/// The engine's numbers for certificate errors, which the window asks the reader about instead of showing an error.
const CERTIFICATE_ERRORS: std::ops::RangeInclusive<i32> = -299..=-200;

/// The engine's name for an error as the wire carries it: `ERR_` followed by capitals, without the `net::` the engine may put before it.
#[must_use]
pub fn error_name(text: &str) -> String {
    let bare = text.strip_prefix("net::").unwrap_or(text);
    if bare.starts_with("ERR_") {
        bare.to_string()
    } else {
        format!("ERR_{bare}")
    }
}

/// Progress reported while a load is under way; the engine does not say how far it is.
const LOADING_PROGRESS: f32 = 0.5;

/// Progress reported when a navigation of the main frame starts.
const NAVIGATING_PROGRESS: f32 = 0.25;

/// Progress reported when a load ended.
const LOADED_PROGRESS: f32 = 1.0;

/// The cursor that looks as the CSS cursor `name` asks for.
#[must_use]
pub fn cursor_of(name: &str) -> Cursor {
    match name {
        "pointer" | "alias" | "copy" | "context-menu" | "zoom-in" | "zoom-out" => Cursor::Hand,
        "text" | "vertical-text" => Cursor::Text,
        "crosshair" | "cell" => Cursor::Cross,
        "wait" | "progress" => Cursor::Wait,
        "help" => Cursor::Help,
        "col-resize" | "ew-resize" | "e-resize" | "w-resize" => Cursor::ResizeHorizontal,
        "row-resize" | "ns-resize" | "n-resize" | "s-resize" => Cursor::ResizeVertical,
        "nwse-resize" | "nw-resize" | "se-resize" => Cursor::ResizeNwse,
        "nesw-resize" | "ne-resize" | "sw-resize" => Cursor::ResizeNesw,
        "grab" => Cursor::Grab,
        "grabbing" => Cursor::Grabbing,
        "move" | "all-scroll" => Cursor::Move,
        "not-allowed" | "no-drop" => Cursor::NotAllowed,
        _ => Cursor::Arrow,
    }
}

/// Reports one browser to the window and paints it into shared files.
pub struct PageView {
    /// The page number the window uses.
    page: u32,
    /// Where reports go.
    reporter: Reporter,
    /// The files pictures are written into.
    surface: RefCell<Surface>,
    /// What the page is called while its document names nothing, and the address its document is loaded from, when the page shows a sealed document.
    sealed: Option<(String, String)>,
}

impl PageView {
    /// A view of `page` that reports through `reporter` and paints into `surface`.
    #[must_use]
    pub fn new(page: u32, reporter: Reporter, surface: Surface) -> Self {
        Self {
            page,
            reporter,
            surface: RefCell::new(surface),
            sealed: None,
        }
    }

    /// Makes the view one of a sealed page whose document is loaded from `address`, called `title` until the document names itself: it may go nowhere, open no window and ask for nothing.
    #[must_use]
    pub fn sealed(mut self, title: String, address: String) -> Self {
        self.sealed = Some((title, address));
        self
    }

    /// Reports `report` for the pane around the page.
    fn chrome(&self, report: PageReport) {
        self.reporter.send(&Event::Chrome {
            page: self.page,
            report,
        });
    }
}

impl PageListener for PageView {
    /// Writes the picture into the next file, announcing new files first, then reports it painted.
    fn on_paint(&self, _page: PageId, bgra: &[u8], width: u32, height: u32, dirty: &[DirtyRect]) {
        let written = self.surface.borrow_mut().write(bgra, width, height, dirty);
        let written = match written {
            Ok(written) => written,
            Err(error) => {
                eprintln!(
                    "pandemonium-browser: paint of page {} failed: {error}",
                    self.page
                );
                return;
            }
        };
        if let Some(opened) = written.opened {
            self.reporter.send(&Event::Surface {
                page: self.page,
                width: opened.width,
                height: opened.height,
                paths: opened.paths,
            });
        }
        self.reporter.send(&Event::Painted {
            page: self.page,
            buffer: written.buffer,
            generation: written.generation,
            dirty: Some(written.dirty),
        });
    }

    /// Reports the new title.
    fn on_title(&self, _page: PageId, title: &str) {
        state::with(self.page, |state| state.title = title.to_string());
        let shown = match &self.sealed {
            Some((named, _)) if title.starts_with("data:") || title.trim().is_empty() => named,
            _ => title,
        };
        self.reporter.send(&Event::Title {
            page: self.page,
            title: shown.to_string(),
        });
    }

    /// Reports the new address.
    fn on_address(&self, _page: PageId, url: &str) {
        state::with(self.page, |state| state.url = url.to_string());
        if self.sealed.is_none() {
            self.reporter.send(&Event::Address {
                page: self.page,
                url: url.to_string(),
            });
            blocking::report(&self.reporter, self.page);
        }
        zoom::report(&self.reporter, self.page);
        if self.sealed.is_none() {
            passwords::moved(self.page);
        }
    }

    /// Reports the cursor the page asks for.
    fn on_cursor(&self, _page: PageId, css_cursor: &str) {
        self.reporter.send(&Event::Cursor {
            page: self.page,
            cursor: cursor_of(css_cursor),
        });
    }

    /// Reports whether the page is loading and what its history allows.
    fn on_loading_state(&self, _page: PageId, state: LoadingState) {
        if !state.loading {
            reader::stopped(&self.reporter, self.page);
        }
        crate::state::with(self.page, |kept| kept.can_back = state.can_go_back);
        self.reporter.send(&Event::Loading {
            page: self.page,
            loading: state.loading,
            progress: if state.loading {
                LOADING_PROGRESS
            } else {
                LOADED_PROGRESS
            },
        });
        self.reporter.send(&Event::History {
            page: self.page,
            back: state.can_go_back,
            forward: state.can_go_forward,
        });
    }

    /// Gives an answer of the engine's DevTools protocol to the tool call waiting for it.
    fn on_devtools_message(&self, _page: PageId, message: &[u8]) {
        if !cdp::dispatch(&self.reporter, self.page, message) {
            tools::answer(self.page, message);
        }
    }

    /// Asks the engine to report the console of a page of the web, which captures and tools read.
    fn on_created(&self, _page: PageId) {
        if self.sealed.is_none() && !state::with(self.page, |state| state.tools) {
            console::enable(self.page);
            crate::browser_agent::opened(self.page);
            passwords::enable(self.page);
        }
    }

    /// Settles what the page left open, and tells the window the page closed when the page closed itself.
    fn on_closed(&self, _page: PageId, requested: bool) {
        tools::abandon(self.page);
        crate::browser_agent::closed(self.page);
        cdp::abandon(self.page);
        console::forget(self.page);
        pick::forget(self.page);
        capture::forget(self.page);
        reader::forget(self.page);
        inspector::forget(self.page);
        dialogs::forget(self.page);
        permissions::forget(&self.reporter, self.page);
        certificates::forget(self.page);
        menu::forget(self.page);
        passwords::forget(self.page);
        state::forget(self.page);
        engine::release(self.page);
        self.surface.borrow_mut().close();
        if !requested {
            self.reporter.send(&Event::PageClosed { page: self.page });
        }
    }

    /// Reports that a navigation of the main frame started, even when the page already counted as loading, and clears the tooltip of the page that is left.
    fn on_load_start(&self, _page: PageId, _url: &str) {
        reader::started(&self.reporter, self.page);
        self.reporter.send(&Event::Loading {
            page: self.page,
            loading: true,
            progress: NAVIGATING_PROGRESS,
        });
        self.chrome(PageReport::Tooltip {
            text: String::new(),
            x: 0,
            y: 0,
        });
    }

    /// Reports a failed load of the main frame, except one the reader stopped or one a certificate error caused, which the window asks about itself.
    fn on_load_error(&self, _page: PageId, error: &LoadError) {
        if error.code == ABORTED {
            return;
        }
        if CERTIFICATE_ERRORS.contains(&error.code) {
            return;
        }
        self.reporter.send(&Event::LoadFailed {
            page: self.page,
            url: error.url.clone(),
            code: error.code,
            name: error_name(&error.text),
        });
    }

    /// Reports the count and the current match of a search, once the engine knows which match is current or says the count is final; the engine's earlier updates carry a count with no current match.
    ///
    /// A new search finds its matches without marking one, so the first
    /// final count of it steps to the first match, which then reports.
    fn on_find_result(&self, _page: PageId, result: &FindResult) {
        if result.last && result.total > 0 && result.active == 0 {
            let first = state::with(self.page, |state| state.first_match.take());
            if let Some((text, forward)) = first {
                embed::find(engine::id(self.page), &text, forward, false, true);
                return;
            }
        }
        if result.active == 0 && !result.last {
            return;
        }
        self.reporter.send(&Event::Found {
            page: self.page,
            active: result.active,
            total: result.total,
        });
    }

    /// Reports the tooltip the page asks for.
    fn on_tooltip(&self, _page: PageId, text: &str, x: i32, y: i32) {
        self.chrome(PageReport::Tooltip {
            text: text.to_string(),
            x,
            y,
        });
    }

    /// Reports the link under the pointer.
    fn on_hovered_link(&self, _page: PageId, url: &str) {
        self.chrome(PageReport::HoveredLink {
            url: url.to_string(),
        });
    }

    /// Reports the page going into full screen or out of it.
    fn on_fullscreen(&self, _page: PageId, on: bool) {
        self.chrome(PageReport::Fullscreen { on });
    }

    /// Reports the page starting or stopping to make sound.
    fn on_audio(&self, _page: PageId, audible: bool) {
        let muted = state::with(self.page, |state| {
            state.audible = audible;
            state.muted
        });
        self.chrome(PageReport::Audio { audible, muted });
    }

    /// Reports that the process of the page ended; the page shows nothing new until it is loaded again.
    fn on_terminated(&self, _page: PageId, termination: &Termination) {
        self.reporter.send(&Event::Crashed {
            page: self.page,
            reason: termination.kind.name().to_string(),
        });
    }

    /// Reports that the page stopped answering, or answers again.
    fn on_responsive(&self, _page: PageId, responsive: bool) {
        self.reporter.send(&Event::Responsive {
            page: self.page,
            responsive,
        });
    }

    /// Takes the answers of the scripts the helper runs in the page, and leaves the page's own messages alone.
    fn on_console(&self, _page: PageId, message: &str, _source: &str, _line: i32) -> bool {
        let Some((kind, value)) = scripts::parse(message) else {
            return false;
        };
        clipboard::answered(&self.reporter, self.page, &kind, &value)
            || downloads::answered(&self.reporter, self.page, &kind, &value)
    }

    /// Reports where the text being composed is, so the window can put the input method's candidates by it.
    fn on_composition_bounds(&self, _page: PageId, bounds: &[ViewRect]) {
        if let Some(last) = bounds.last() {
            self.reporter.send(&Event::Caret {
                page: self.page,
                x: last.x + last.width,
                y: last.y,
                width: 0,
                height: last.height,
            });
        }
    }

    /// Shows the window a dialog of the page, which the reader answers.
    fn on_dialog(&self, _page: PageId, dialog: JsDialog) -> bool {
        dialogs::opened(&self.reporter, self.page, dialog)
    }

    /// Keeps a page that asks to stay at a `beforeunload` prompt where it is.
    fn on_leave_prompt(&self, _page: PageId, _reload: bool) -> bool {
        false
    }

    /// Tells the window the dialog of the page ended without its answer.
    fn on_dialog_reset(&self, _page: PageId) {
        dialogs::reset(&self.reporter, self.page);
    }

    /// Opens the system's file dialog for the chooser of the page.
    fn on_file_dialog(&self, _page: PageId, dialog: FileDialog) -> bool {
        self.sealed.is_none() && chooser::asked(dialog)
    }

    /// Asks the window about what the page wants to use, unless it was answered before or is refused outright.
    fn on_permission_request(&self, _page: PageId, request: PermissionRequest) -> bool {
        self.sealed.is_none() && permissions::asked(&self.reporter, self.page, request)
    }

    /// Withdraws a question the engine no longer asks.
    fn on_permission_dismissed(&self, _page: PageId, id: u64) {
        permissions::dismissed(&self.reporter, self.page, id);
    }

    /// Saves a download in the Downloads folder.
    fn on_download_start(&self, _page: PageId, download: &DownloadStart) -> DownloadDecision {
        if self.sealed.is_some() {
            return DownloadDecision::Cancel;
        }
        downloads::started(&self.reporter, self.page, download)
    }

    /// Reports how far a download got.
    fn on_download_status(&self, _page: PageId, status: &DownloadStatus) {
        downloads::progressed(&self.reporter, status);
    }

    /// Holds a popup for the window to adopt, or hands the address of a new tab to the window.
    fn on_new_window(&self, _page: PageId, window: &NewWindow) -> NewWindowChoice {
        if self.sealed.is_some() {
            return NewWindowChoice::Block;
        }
        popups::requested(&self.reporter, self.page, window)
    }

    /// Stops a page from going where it may not, and withdraws what was asked about the site it leaves.
    fn on_navigation(&self, _page: PageId, navigation: &Navigation) -> bool {
        if let Some((_, document)) = &self.sealed {
            return sealed::allows(navigation, document);
        }
        if inspector::reaches(&navigation.url) && !state::with(self.page, |state| state.tools) {
            return false;
        }
        if !safety::allows(navigation) {
            return false;
        }
        if crate::browser_agent::guard(self.page, &navigation.url, !navigation.main_frame).is_some()
        {
            return false;
        }
        if navigation.main_frame {
            permissions::forget(&self.reporter, self.page);
            certificates::navigating(&self.reporter, self.page, &navigation.url);
        }
        true
    }

    /// Reports what is under the pointer for the window to draw a menu of.
    fn on_context_menu(&self, _page: PageId, menu: &ContextMenuInfo) {
        menu::shown(&self.reporter, self.page, menu);
    }

    /// Refuses a site whose certificate is not trusted, or lets it through when the reader did before, and asks the window.
    fn on_certificate_error(&self, _page: PageId, problem: CertificateProblem) -> bool {
        certificates::problem(&self.reporter, self.page, problem)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// CSS cursor names map to the window's cursors, and unknown ones to the arrow.
    #[test]
    fn css_cursors_map() {
        assert_eq!(cursor_of("pointer"), Cursor::Hand);
        assert_eq!(cursor_of("text"), Cursor::Text);
        assert_eq!(cursor_of("ns-resize"), Cursor::ResizeVertical);
        assert_eq!(cursor_of("default"), Cursor::Arrow);
    }
}
