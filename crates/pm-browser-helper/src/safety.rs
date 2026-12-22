//! The rules for where a page may go.
//!
//! The top frame of a page goes only to web addresses when the page sends it
//! there, by a link, a form, a script or a redirect: addresses of other kinds,
//! such as `mailto:`, `file:`, `data:` and `javascript:`, and the external
//! protocols the system would hand to another program, are stopped. What the
//! window itself loads is not held to this, and frames are left alone.

use hermit_engine::embed::Navigation;

use crate::address::is_web_address;

/// Whether `navigation` may go ahead.
#[must_use]
pub fn allows(navigation: &Navigation) -> bool {
    if !navigation.main_frame || !(navigation.from_page || navigation.redirect) {
        return true;
    }
    is_web_address(&navigation.url)
        || navigation.url == "about:blank"
        || navigation.url.starts_with("chrome-error:")
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A navigation as the engine reports one.
    fn navigation(url: &str, main_frame: bool, from_page: bool, redirect: bool) -> Navigation {
        Navigation {
            url: url.to_string(),
            main_frame,
            from_page,
            redirect,
        }
    }

    /// A page may send its top frame to web addresses only.
    #[test]
    fn pages_go_to_web_addresses_only() {
        assert!(allows(&navigation("https://a.test/", true, true, false)));
        assert!(!allows(&navigation("mailto:a@b.test", true, true, false)));
        assert!(!allows(&navigation(
            "file:///etc/passwd",
            true,
            true,
            false
        )));
        assert!(!allows(&navigation("data:text/html,x", true, true, true)));
    }

    /// The window's own loads and the frames inside a page are not held to it.
    #[test]
    fn loads_of_the_window_and_frames_are_free() {
        assert!(allows(&navigation("file:///a.html", true, false, false)));
        assert!(allows(&navigation("data:text/html,x", false, true, false)));
    }

    /// A blank page and the engine's error page are always fine.
    #[test]
    fn blank_and_error_pages_are_fine() {
        assert!(allows(&navigation("about:blank", true, true, false)));
        assert!(allows(&navigation(
            "chrome-error://chromewebdata/",
            true,
            true,
            false
        )));
    }
}
