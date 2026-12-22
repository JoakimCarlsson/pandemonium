//! Reader view: whether a page looks like an article, and its article taken out of it without menus, sidebars and advertising.
//!
//! Both are found by the readability algorithm, whose files live in the
//! crate's assets and run in a scripting world of the page's own that its
//! scripts cannot reach or change. The window shows the article as a sealed
//! page styled like the app. Everything here runs on the engine's UI thread.

use std::cell::RefCell;
use std::collections::HashMap;

use hermit_engine::embed::post_later;
use pm_browser::chrome::{Article, PageReport};
use pm_browser::wire::Event;
use serde_json::{Value, json};

use crate::cdp;
use crate::control::Reporter;
use crate::state;

/// The article algorithm.
const READABILITY: &str = include_str!("../assets/Readability.js");

/// The quick check whether a document looks like an article.
const READERABLE: &str = include_str!("../assets/Readability-readerable.js");

/// The name of the scripting world reader view runs in, apart from the page's own scripts and the other features' worlds.
const WORLD: &str = "pm-reader";

/// The most bytes of article HTML reported, which leaves room in a sealed document for the styles around it.
const LARGEST_ARTICLE: usize = 240 * 1024;

/// How long after a page stopped loading it is looked at again, for pages whose scripts put the article in late, in milliseconds.
const LOOK_AGAIN: i64 = 1500;

/// The expression that takes the article out of a copy of the document, with the address and title the page has.
const EXTRACT: &str = "(() => { const found = new pandemoniumReader.Readability(document.cloneNode(true)).parse(); return { url: location.href, title: document.title, found: found && { title: found.title, byline: found.byline, siteName: found.siteName, lang: found.lang, dir: found.dir, content: found.content } }; })()";

/// What the window was last told about a page, and how many documents it started.
#[derive(Default)]
struct Watch {
    /// Whether the window was last told the page is an article.
    told: bool,
    /// How many documents the page started, so a late look at an older one says nothing.
    turn: u64,
}

thread_local! {
    /// The watch of every page that has one.
    static WATCHES: RefCell<HashMap<u32, Watch>> = RefCell::new(HashMap::new());
}

/// The script that makes the algorithm ready in the world it runs in, once per document, as `globalThis.pandemoniumReader`.
fn ready_script() -> String {
    format!(
        "globalThis.pandemoniumReader = globalThis.pandemoniumReader || (function () {{\n{READABILITY}\n{READERABLE}\nreturn {{ Readability, isProbablyReaderable }};\n}})();"
    )
}

/// Runs `script` in reader view's world of the top frame of `page`, after making the algorithm ready there, and calls `then` with its value or why it failed.
fn in_world(page: u32, script: &str, then: impl FnOnce(Result<Value, String>) + 'static) {
    let expression = format!("{}\n{script}", ready_script());
    cdp::send(page, "Page.getFrameTree", &json!({}), move |tree| {
        let frame = tree.and_then(|tree| {
            tree.pointer("/frameTree/frame/id")
                .and_then(Value::as_str)
                .map(ToString::to_string)
                .ok_or_else(|| "the page has no frame".to_string())
        });
        let frame = match frame {
            Ok(frame) => frame,
            Err(error) => return then(Err(error)),
        };
        let params = json!({ "frameId": frame, "worldName": WORLD });
        cdp::send(page, "Page.createIsolatedWorld", &params, move |world| {
            let context = world.and_then(|world| {
                world
                    .get("executionContextId")
                    .and_then(Value::as_i64)
                    .ok_or_else(|| "the page has no world".to_string())
            });
            let context = match context {
                Ok(context) => context,
                Err(error) => return then(Err(error)),
            };
            let params = json!({
                "contextId": context,
                "expression": expression,
                "returnByValue": true,
            });
            cdp::send(page, "Runtime.evaluate", &params, move |done| {
                then(done.and_then(|done| {
                    match done.get("exceptionDetails") {
                        Some(details) => Err(details
                            .pointer("/exception/description")
                            .or_else(|| details.get("text"))
                            .and_then(Value::as_str)
                            .unwrap_or("the script threw")
                            .to_string()),
                        None => Ok(done
                            .pointer("/result/value")
                            .cloned()
                            .unwrap_or(Value::Null)),
                    }
                }));
            });
        });
    });
}

/// Tells the window whether `page` looks like an article, when that is not what it was told last.
fn tell(reporter: &Reporter, page: u32, now: bool) {
    let changed = WATCHES.with(|watches| {
        let mut watches = watches.borrow_mut();
        let watch = watches.entry(page).or_default();
        let changed = watch.told != now;
        watch.told = now;
        changed
    });
    if changed {
        reporter.send(&Event::Chrome {
            page,
            report: PageReport::Readable { readable: now },
        });
    }
}

/// Whether `page` takes part in reader view: a page of the web, not a sealed document or developer tools.
fn watched(page: u32) -> bool {
    state::with(page, |state| !state.sealed && !state.tools)
}

/// The number of documents `page` started.
fn turn_of(page: u32) -> u64 {
    WATCHES.with(|watches| watches.borrow().get(&page).map_or(0, |watch| watch.turn))
}

/// Notes that `page` started another document, which is no article until looked at.
pub fn started(reporter: &Reporter, page: u32) {
    if !watched(page) {
        return;
    }
    WATCHES.with(|watches| watches.borrow_mut().entry(page).or_default().turn += 1);
    tell(reporter, page, false);
}

/// Looks at the document of the turn `asked` of `page` and tells what it finds, unless another document started since.
fn look(reporter: Reporter, page: u32, asked: u64) {
    let web = state::with(page, |state| {
        state.url.starts_with("http://") || state.url.starts_with("https://")
    });
    if !web {
        if turn_of(page) == asked {
            tell(&reporter, page, false);
        }
        return;
    }
    in_world(
        page,
        "pandemoniumReader.isProbablyReaderable(document)",
        move |found| {
            if turn_of(page) == asked {
                tell(
                    &reporter,
                    page,
                    found.is_ok_and(|found| found == Value::Bool(true)),
                );
            }
        },
    );
}

/// Looks at the page that stopped loading, and again a moment later when it did not look like an article, for pages that build their article late.
pub fn stopped(reporter: &Reporter, page: u32) {
    if !watched(page) {
        return;
    }
    let asked = turn_of(page);
    look(reporter.clone(), page, asked);
    let later = reporter.clone();
    post_later(LOOK_AGAIN, move || {
        let told =
            WATCHES.with(|watches| watches.borrow().get(&page).is_some_and(|watch| watch.told));
        if !told {
            look(later, page, asked);
        }
    });
}

/// An article that is none, for `error`.
fn none(url: &str, title: &str, error: &str) -> Article {
    Article {
        url: url.to_string(),
        title: title.to_string(),
        error: error.to_string(),
        ..Article::default()
    }
}

/// The article of the answer `value` of [`EXTRACT`], or why there is none.
fn article_of(value: &Value) -> Article {
    let text = |value: Option<&Value>| {
        value
            .and_then(Value::as_str)
            .unwrap_or_default()
            .to_string()
    };
    let url = text(value.get("url"));
    let title = text(value.get("title"));
    let found = value.get("found").filter(|found| !found.is_null());
    let html = found
        .map(|found| text(found.get("content")))
        .unwrap_or_default();
    let Some(found) = found.filter(|_| !html.is_empty()) else {
        return none(&url, &title, "No article was found on this page.");
    };
    if html.len() > LARGEST_ARTICLE {
        return none(&url, &title, "The article is too long for reader view.");
    }
    let named = text(found.get("title"));
    Article {
        url,
        title: if named.is_empty() { title } else { named },
        byline: text(found.get("byline")),
        site: text(found.get("siteName")),
        lang: text(found.get("lang")),
        dir: text(found.get("dir")),
        html,
        error: String::new(),
    }
}

/// Takes the article out of `page` and tells the window, as a [`PageReport::Article`].
pub fn read(reporter: &Reporter, page: u32) {
    let report = move |article: Article| Event::Chrome {
        page,
        report: PageReport::Article(Box::new(article)),
    };
    if !watched(page) {
        reporter.send(&report(none("", "", "This page has no article.")));
        return;
    }
    let reporter = reporter.clone();
    in_world(page, EXTRACT, move |found| {
        let article = match found {
            Ok(value) => article_of(&value),
            Err(error) => {
                let (url, title) =
                    state::with(page, |state| (state.url.clone(), state.title.clone()));
                none(
                    &url,
                    &title,
                    &format!("The article could not be read: {error}"),
                )
            }
        };
        reporter.send(&report(article));
    });
}

/// Forgets the watch of `page`, which closed.
pub fn forget(page: u32) {
    WATCHES.with(|watches| watches.borrow_mut().remove(&page));
}

#[cfg(test)]
mod tests {
    use super::*;

    /// An article carries what the algorithm found, the page's title standing in for a missing one.
    #[test]
    fn articles_come_from_what_was_found() {
        let value = json!({
            "url": "http://a.test/",
            "title": "Tab title",
            "found": {"title": "", "byline": "Ann", "siteName": "A", "lang": "en", "dir": "ltr", "content": "<p>x</p>"},
        });
        let article = article_of(&value);
        assert_eq!(article.title, "Tab title");
        assert_eq!(article.byline, "Ann");
        assert_eq!(article.html, "<p>x</p>");
        assert!(article.error.is_empty());
    }

    /// No content, a null result and too long a text each give an article with an error.
    #[test]
    fn missing_or_huge_content_is_an_error() {
        let empty = json!({"url": "u", "title": "t", "found": null});
        assert_eq!(
            article_of(&empty).error,
            "No article was found on this page."
        );
        let huge = json!({"url": "u", "title": "t", "found": {"content": "x".repeat(LARGEST_ARTICLE + 1)}});
        let article = article_of(&huge);
        assert!(article.html.is_empty());
        assert_eq!(article.error, "The article is too long for reader view.");
    }
}
