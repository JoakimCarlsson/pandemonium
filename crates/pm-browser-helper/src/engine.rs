//! Which engine browser each of the window's page numbers is.
//!
//! A page the window opens has the engine number of its own page number. A
//! window a page opened with `window.open` is made by the engine before the
//! window numbers it, so it keeps the engine number it was born with once the
//! window adopts it. Everything here runs on the engine's UI thread.

use std::cell::RefCell;
use std::collections::HashMap;

thread_local! {
    /// The engine numbers of the pages that are not their own number, by the window's page number.
    static BOUND: RefCell<HashMap<u32, u64>> = RefCell::new(HashMap::new());
}

/// The engine's number for the window's page `page`.
#[must_use]
pub fn id(page: u32) -> u64 {
    BOUND.with(|bound| {
        bound
            .borrow()
            .get(&page)
            .copied()
            .unwrap_or(u64::from(page))
    })
}

/// Makes `page` of the window the engine's browser `engine`.
pub fn bind(page: u32, engine: u64) {
    BOUND.with(|bound| bound.borrow_mut().insert(page, engine));
}

/// Forgets what `page` was bound to, as when it closed.
pub fn release(page: u32) {
    BOUND.with(|bound| bound.borrow_mut().remove(&page));
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A page is its own engine number until bound, and is again once released.
    #[test]
    fn pages_are_themselves_until_bound() {
        assert_eq!(id(5), 5);
        bind(5, 1 << 40);
        assert_eq!(id(5), 1 << 40);
        release(5);
        assert_eq!(id(5), 5);
    }
}
