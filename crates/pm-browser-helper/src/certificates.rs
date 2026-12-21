//! Sites whose certificate is not trusted: refused, reported to the window, and loaded only when the reader chose to.
//!
//! A refused load of the top frame is reported as a [`Event::CertificateError`]
//! and waits for the reader's [`Request::CertificateChoice`](pm_browser::wire::Request::CertificateChoice).
//! A choice to proceed holds for that origin and certificate until the helper
//! ends. Everything here runs on the engine's UI thread.

use std::cell::RefCell;
use std::collections::{HashMap, HashSet};

use base64::Engine;
use base64::engine::general_purpose::STANDARD;
use hermit_engine::embed::{self, CertificateProblem};
use pm_browser::wire::{CertificateInfo, Event};
use sha2::{Digest, Sha256};

use crate::address::{date_of, origin_of};
use crate::{control::Reporter, engine, state};

/// A refused certificate the reader is asked about.
struct Pending {
    /// The address that was being opened.
    url: String,
    /// What the choice to proceed is remembered under: the origin and the certificate.
    trust: String,
}

thread_local! {
    /// The question each page waits on, by the window's page number.
    static PENDING: RefCell<HashMap<u32, Pending>> = RefCell::new(HashMap::new());
    /// The origins and certificates the reader let through.
    static TRUSTED: RefCell<HashSet<String>> = RefCell::new(HashSet::new());
    /// The address of the latest navigation of the top frame, by the window's page number.
    static NAVIGATING: RefCell<HashMap<u32, String>> = RefCell::new(HashMap::new());
}

/// `url` without its fragment.
fn without_fragment(url: &str) -> &str {
    url.split('#').next().unwrap_or(url)
}

/// The SHA-256 fingerprint of a certificate in DER form, written as `sha256/` and its digest in base64.
fn fingerprint_of(der: &[u8]) -> String {
    format!("sha256/{}", STANDARD.encode(Sha256::digest(der)))
}

/// Notes that the top frame of `page` goes to `url`, and withdraws the question about the site it leaves.
pub fn navigating(reporter: &Reporter, page: u32, url: &str) {
    if url.starts_with("chrome-error:") {
        return;
    }
    NAVIGATING.with(|latest| latest.borrow_mut().insert(page, url.to_string()));
    let pending = PENDING.with(|pending| pending.borrow_mut().remove(&page));
    if pending.is_some() {
        reporter.send(&Event::CertificateCleared { page });
    }
}

/// Handles a site of `page` whose certificate is not trusted: lets it through when the reader did before, otherwise refuses it and, for the top frame, asks the window; returns whether it took charge.
pub fn problem(reporter: &Reporter, page: u32, problem: CertificateProblem) -> bool {
    let Some(origin) = origin_of(&problem.url) else {
        return false;
    };
    let fingerprint = fingerprint_of(&problem.der);
    let trust = format!("{origin}|{fingerprint}");
    if TRUSTED.with(|trusted| trusted.borrow().contains(&trust)) {
        problem.reply.proceed();
        return true;
    }
    problem.reply.refuse();
    let top = NAVIGATING.with(|latest| {
        latest
            .borrow()
            .get(&page)
            .is_some_and(|url| without_fragment(url) == without_fragment(&problem.url))
    });
    if top {
        PENDING.with(|pending| {
            pending.borrow_mut().insert(
                page,
                Pending {
                    url: problem.url.clone(),
                    trust,
                },
            );
        });
        reporter.send(&Event::CertificateError {
            page,
            info: Box::new(CertificateInfo {
                url: problem.url,
                error: problem.name,
                subject: problem.subject,
                issuer: problem.issuer,
                fingerprint,
                expires: problem.expires.map(date_of).unwrap_or_default(),
            }),
        });
    }
    true
}

/// Applies the reader's choice for `page`: loads the site anyway, or goes back from it.
pub fn choose(reporter: &Reporter, page: u32, proceed: bool) {
    let Some(pending) = PENDING.with(|pending| pending.borrow_mut().remove(&page)) else {
        return;
    };
    reporter.send(&Event::CertificateCleared { page });
    let engine = engine::id(page);
    if proceed {
        TRUSTED.with(|trusted| trusted.borrow_mut().insert(pending.trust));
        embed::load_url(engine, &pending.url);
    } else if state::with(page, |state| state.can_back) {
        embed::go_back(engine);
    } else {
        embed::load_url(engine, "about:blank");
    }
}

/// Drops what is kept about the certificates of `page`, which closed.
pub fn forget(page: u32) {
    PENDING.with(|pending| pending.borrow_mut().remove(&page));
    NAVIGATING.with(|latest| latest.borrow_mut().remove(&page));
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A fingerprint names its algorithm and carries the digest in base64.
    #[test]
    fn fingerprints_are_sha256() {
        assert_eq!(
            fingerprint_of(b""),
            "sha256/47DEQpj8HBSa+/TImW+5JCeuQeRkm5NMpJWZG3hSuFU="
        );
    }

    /// A fragment does not make an address another.
    #[test]
    fn fragments_are_ignored() {
        assert_eq!(without_fragment("https://a/b#c"), "https://a/b");
        assert_eq!(without_fragment("https://a/b"), "https://a/b");
    }
}
