//! What a sealed page may do: it shows a document an agent wrote, a prototype or the mockup of an answer. Its scripts
//! may run and nothing in it may reach the network or leave the document.
//!
//! The engine keeps a sealed page's requests to `data:`, `blob:` and `about:` addresses and gives it a context of its
//! own with no route out; this module decides what the helper adds: how large the document may be, the content
//! security policy put into it, the address it is loaded from and where the page may go.

use base64::Engine;
use base64::engine::general_purpose::STANDARD;
use hermit_engine::embed::{self, Navigation};

/// The most bytes of HTML a sealed page takes, as the harness allows an agent to write.
pub const LARGEST_DOCUMENT: usize = 256 * 1024;

/// The content security policy a sealed document is given, as defence in depth behind the cancelled requests: nothing is fetched from anywhere, inline scripts and styles run, forms go nowhere and WebRTC opens no connection.
const CONTENT_POLICY: &str = "default-src 'none'; \
script-src 'unsafe-inline' 'unsafe-eval' data: blob:; \
style-src 'unsafe-inline' data: blob:; \
img-src data: blob:; \
font-src data: blob:; \
media-src data: blob:; \
connect-src data: blob:; \
worker-src data: blob:; \
child-src data: blob:; \
frame-src data: blob: about:; \
object-src 'none'; \
base-uri 'none'; \
form-action 'none'; \
webrtc 'block'";

/// The smallest side of a viewport a render takes, in CSS pixels.
const SMALLEST_SIDE: u32 = 16;

/// The largest side of a viewport a render takes, in CSS pixels.
const LARGEST_SIDE: u32 = 4096;

/// Why a document cannot be shown sealed, if it cannot.
#[must_use]
pub fn refusal(html: &str) -> Option<&'static str> {
    if html.is_empty() {
        Some("There is no document to show.")
    } else if html.len() > LARGEST_DOCUMENT {
        Some("The document is larger than 256 KiB.")
    } else {
        None
    }
}

/// The page shown in place of a document that may not be shown sealed, which says why.
#[must_use]
pub fn refused_page(reason: &str) -> String {
    format!(
        "<!doctype html><title>Not shown</title><p style=\"font: 14px sans-serif\">{reason}</p>"
    )
}

/// The document with the content security policy as its first element: after the doctype when it has one, so that the page keeps the rendering mode it asked for, and before everything else, so that the policy holds for all of it.
#[must_use]
pub fn sealed_document(html: &str) -> String {
    let policy =
        format!("<meta http-equiv=\"Content-Security-Policy\" content=\"{CONTENT_POLICY}\">");
    let body = html.strip_prefix('\u{feff}').unwrap_or(html);
    let trimmed = body.trim_start();
    let starts_with_doctype = trimmed
        .get(..9)
        .is_some_and(|head| head.eq_ignore_ascii_case("<!doctype"));
    if !starts_with_doctype {
        return policy + html;
    }
    let at = body.len() - trimmed.len() + trimmed.find('>').map_or(0, |end| end + 1);
    format!("{}{policy}{}", &body[..at], &body[at..])
}

/// The address a sealed document is loaded from: the document itself as a `data:` address, which has an origin of its own with no cookies and no storage.
#[must_use]
pub fn address(html: &str) -> String {
    format!(
        "data:text/html;charset=utf-8;base64,{}",
        STANDARD.encode(sealed_document(html))
    )
}

/// Whether `side` is a usable side of a viewport, in CSS pixels.
#[must_use]
pub fn usable_side(side: u32) -> bool {
    (SMALLEST_SIDE..=LARGEST_SIDE).contains(&side)
}

/// Whether a sealed page whose document is loaded from `document` may go through `navigation`: its main frame only to that address, so it can neither leave its document nor swap it for one without the content security policy, and its frames only to what is inside the document.
#[must_use]
pub fn allows(navigation: &Navigation, document: &str) -> bool {
    if navigation.main_frame {
        navigation.url == document && !navigation.redirect
    } else {
        embed::sealed_allows(&navigation.url)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A navigation as the engine reports one.
    fn navigation(url: &str, main_frame: bool, from_page: bool) -> Navigation {
        Navigation {
            url: url.to_string(),
            main_frame,
            from_page,
            redirect: false,
        }
    }

    /// The policy goes after the doctype when there is one, and first otherwise.
    #[test]
    fn the_policy_comes_first() {
        let with = sealed_document("  <!DOCTYPE html><p>x");
        assert!(with.starts_with("  <!DOCTYPE html><meta http-equiv"));
        assert!(with.ends_with("><p>x"));
        assert!(sealed_document("<p>x").starts_with("<meta http-equiv"));
    }

    /// Empty and oversize documents are refused.
    #[test]
    fn documents_are_bounded() {
        assert!(refusal("").is_some());
        assert!(refusal(&"x".repeat(LARGEST_DOCUMENT + 1)).is_some());
        assert!(refusal("<p>").is_none());
    }

    /// A sealed page keeps its document: the helper loads it, the page does not leave it.
    #[test]
    fn a_sealed_page_stays_in_its_document() {
        let document = "data:text/html;base64,AA";
        assert!(allows(&navigation(document, true, true), document));
        assert!(!allows(
            &navigation("data:text/html,x", true, false),
            document
        ));
        assert!(!allows(
            &navigation("https://a.test/", true, false),
            document
        ));
        assert!(allows(&navigation("about:srcdoc", false, true), document));
        assert!(!allows(
            &navigation("https://a.test/", false, true),
            document
        ));
    }

    /// Viewport sides are bounded.
    #[test]
    fn sides_are_bounded() {
        assert!(!usable_side(8));
        assert!(usable_side(400));
        assert!(!usable_side(5000));
    }
}
