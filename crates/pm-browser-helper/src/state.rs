//! What the helper remembers about each page between requests.
//!
//! Requests are carried out on the engine's UI thread, and so are the reports
//! of the pages, so one thread-local table serves both.

use std::cell::RefCell;
use std::collections::HashMap;

thread_local! {
    /// The state of every open page, by the window's page number.
    static PAGES: RefCell<HashMap<u32, PageState>> = RefCell::new(HashMap::new());
}

/// What is remembered about one page.
#[derive(Clone, Debug)]
pub struct PageState {
    /// The zoom the reader chose, as a factor; 1 is 100%.
    pub zoom: f64,
    /// Whether the page's sound is muted.
    pub muted: bool,
    /// Whether the page makes sound now.
    pub audible: bool,
    /// The address the page shows.
    pub url: String,
    /// The text and direction of a search whose first match is not marked yet.
    pub first_match: Option<(String, bool)>,
    /// Whether the page's history has a page before the one shown.
    pub can_back: bool,
    /// Whether the page shows a sealed document, which the ad blocker and the agents' tools leave alone.
    pub sealed: bool,
    /// What the page's document calls itself.
    pub title: String,
    /// Whether the page shows the developer tools of another page, which the agents' tools, captures and reader view leave alone.
    pub tools: bool,
    /// Whether the page lives in a profile kept in memory only, which keeps no logins.
    pub private: bool,
}

impl Default for PageState {
    /// A page at 100% that is not muted, makes no sound and shows nothing yet.
    fn default() -> Self {
        Self {
            zoom: 1.0,
            muted: false,
            audible: false,
            url: String::new(),
            first_match: None,
            can_back: false,
            sealed: false,
            title: String::new(),
            tools: false,
            private: false,
        }
    }
}

/// Runs `change` on the state of `page`, which starts out as the default when it has none yet, and returns what it returns.
pub fn with<R>(page: u32, change: impl FnOnce(&mut PageState) -> R) -> R {
    PAGES.with(|pages| change(pages.borrow_mut().entry(page).or_default()))
}

/// Whether `page` shows a sealed document; false for a page with no state.
#[must_use]
pub fn sealed(page: u32) -> bool {
    PAGES.with(|pages| pages.borrow().get(&page).is_some_and(|state| state.sealed))
}

/// The window's numbers of the pages that have state, in no particular order.
#[must_use]
pub fn pages() -> Vec<u32> {
    PAGES.with(|pages| pages.borrow().keys().copied().collect())
}

/// Drops what is remembered about `page`, which closed.
pub fn forget(page: u32) {
    PAGES.with(|pages| {
        pages.borrow_mut().remove(&page);
    });
}
