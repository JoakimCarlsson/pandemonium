//! What the reader adds to the prompt from a page: a picture of what is shown, a picture of the whole page, a picture of a rectangle they drag, and the lines of the page's console.
//!
//! A picture is saved as a file the window attaches; everything is reported as
//! one [`Event::Captured`]. What the page said is untrusted data and is passed
//! on as data. Everything here runs on the engine's UI thread.

use std::cell::{Cell, RefCell};
use std::collections::HashMap;
use std::path::{Path, PathBuf};

use base64::Engine;
use base64::engine::general_purpose::STANDARD;
use hermit_engine::embed::post_later;
use pm_browser::wire::{Capture, CaptureKind, CapturedPicture, Event};
use serde_json::{Value, json};

use crate::console::{self, one_line};
use crate::control::Reporter;
use crate::{cdp, state};

/// The most bytes of one picture that are passed on; a model refuses larger pictures.
const LARGEST_PICTURE: usize = 3_500_000;

/// The most pixels, in CSS pixels, an area may cover before it counts as too large.
const LARGEST_AREA: f64 = 16_000_000.0;

/// The tallest part of a page the full page picture covers, in CSS pixels.
const TALLEST_PAGE: f64 = 16_000.0;

/// How long the page is given to paint again once the rectangle is gone, in milliseconds.
const REPAINT: i64 = 80;

/// The formats a picture is tried in: the protocol's name and the file's extension.
const FORMATS: [(&str, &str); 2] = [("png", "png"), ("jpeg", "jpg")];

/// The script that lets the reader drag a rectangle and reports it through the binding.
const SCRIPT: &str = include_str!("../assets/area.js");

/// The name of the scripting world the area script runs in.
const WORLD: &str = "pm-area";

/// The name of the function that world reports through.
const BINDING: &str = "__pmArea";

thread_local! {
    /// The folder pictures are saved into.
    static FOLDER: RefCell<PathBuf> = const { RefCell::new(PathBuf::new()) };
    /// The scripting context the area script runs in, by page, while the mode is on.
    static CONTEXTS: RefCell<HashMap<u32, i64>> = RefCell::new(HashMap::new());
    /// The number of the next picture file.
    static NEXT_PICTURE: Cell<u64> = const { Cell::new(1) };
}

/// A part of the page, in CSS pixels from its top left corner.
#[derive(Clone, Copy, Debug, PartialEq)]
struct Clip {
    /// Pixels from the left.
    x: f64,
    /// Pixels from the top.
    y: f64,
    /// Width.
    width: f64,
    /// Height.
    height: f64,
}

/// What the engine gave for a picture.
enum Taken {
    /// A picture small enough to pass on.
    Picture {
        /// Its file's bytes.
        bytes: Vec<u8>,
        /// Its file's extension.
        extension: &'static str,
    },
    /// Even the smallest format was too large.
    Large,
    /// The engine gave none.
    Nothing,
}

/// What a capture is made for: where it is reported and which page it is of.
#[derive(Clone)]
struct Job {
    /// Where the answer goes.
    reporter: Reporter,
    /// The page.
    page: u32,
}

impl Job {
    /// An empty capture of `kind` for the job's page, to fill in, with the page's address and title.
    fn begin(&self, kind: CaptureKind) -> Capture {
        let (url, title) = state::with(self.page, |state| (state.url.clone(), state.title.clone()));
        Capture {
            kind,
            url: one_line(&url, 500),
            title: one_line(&title, 200),
            ..Capture::default()
        }
    }

    /// Reports `capture` to the window.
    fn finish(&self, capture: Capture) {
        self.reporter.send(&Event::Captured {
            page: self.page,
            capture: Box::new(capture),
        });
    }
}

/// Sets the folder pictures are saved into.
pub fn set_folder(folder: &Path) {
    FOLDER.with(|kept| *kept.borrow_mut() = folder.to_path_buf());
}

/// Saves a picture of `page` and returns where it went; nothing when the file cannot be written.
fn save(page: u32, bytes: &[u8], extension: &str) -> Option<String> {
    let number = NEXT_PICTURE.with(|next| next.replace(next.get() + 1));
    let path = FOLDER.with(|folder| {
        folder
            .borrow()
            .join(format!("pick-{page}-{number}.{extension}"))
    });
    std::fs::write(&path, bytes).ok()?;
    Some(path.to_string_lossy().into_owned())
}

/// Asks for a picture of `page` in the format `format` of [`FORMATS`], going on to the next when the picture is too large.
fn attempt(
    page: u32,
    clip: Option<Clip>,
    beyond: bool,
    format: usize,
    done: Box<dyn FnOnce(Taken)>,
) {
    let (name, extension) = FORMATS[format];
    let mut params = json!({ "format": name });
    if name == "jpeg" {
        params["quality"] = json!(80);
    }
    if let Some(clip) = clip {
        params["clip"] = json!({
            "x": clip.x,
            "y": clip.y,
            "width": clip.width,
            "height": clip.height,
            "scale": 1,
        });
    }
    if beyond {
        params["captureBeyondViewport"] = json!(true);
    }
    cdp::send(page, "Page.captureScreenshot", &params, move |reply| {
        let bytes = reply
            .ok()
            .and_then(|reply| reply.get("data").and_then(Value::as_str).map(String::from))
            .and_then(|data| STANDARD.decode(data).ok());
        match bytes {
            None => done(Taken::Nothing),
            Some(bytes) if bytes.len() <= LARGEST_PICTURE => {
                done(Taken::Picture { bytes, extension });
            }
            Some(_) if format + 1 < FORMATS.len() => attempt(page, clip, beyond, format + 1, done),
            Some(_) => done(Taken::Large),
        }
    });
}

/// Takes a picture of `clip`, or of what is shown, and adds it to `capture` under `label`; calls `then` with the capture and whether a picture was added.
fn add(
    page: u32,
    mut capture: Capture,
    label: &'static str,
    clip: Option<Clip>,
    beyond: bool,
    then: impl FnOnce(Capture, bool) + 'static,
) {
    attempt(
        page,
        clip,
        beyond,
        0,
        Box::new(move |taken| match taken {
            Taken::Picture { bytes, extension } => match save(page, &bytes, extension) {
                Some(path) => {
                    capture.pictures.push(CapturedPicture {
                        label: label.to_string(),
                        path,
                    });
                    then(capture, true);
                }
                None => {
                    capture.note = format!(
                        "{} The {} picture could not be saved.",
                        capture.note,
                        label.to_lowercase()
                    )
                    .trim()
                    .to_string();
                    then(capture, false);
                }
            },
            Taken::Large => {
                capture.note = format!(
                    "{} The {} picture was too large to attach.",
                    capture.note,
                    label.to_lowercase()
                )
                .trim()
                .to_string();
                then(capture, false);
            }
            Taken::Nothing => then(capture, false),
        }),
    );
}

/// Takes the whole page, as far down as [`TALLEST_PAGE`] allows, and adds it to `capture`; calls `then` with the capture and whether a picture was added.
fn add_full_page(page: u32, mut capture: Capture, then: impl FnOnce(Capture, bool) + 'static) {
    cdp::send(page, "Page.getLayoutMetrics", &json!({}), move |reply| {
        let size = reply.ok().and_then(|reply| {
            reply
                .get("cssContentSize")
                .or_else(|| reply.get("contentSize"))
                .cloned()
        });
        let measured = size.as_ref().and_then(|size| {
            Some((
                size.get("width").and_then(Value::as_f64)?,
                size.get("height").and_then(Value::as_f64)?,
            ))
        });
        let Some((width, height)) = measured else {
            then(capture, false);
            return;
        };
        if height > TALLEST_PAGE {
            capture.note = format!(
                "{} The page is taller than {TALLEST_PAGE:.0} px; only its top is in the picture.",
                capture.note
            )
            .trim()
            .to_string();
        }
        let clip = Clip {
            x: 0.0,
            y: 0.0,
            width: width.ceil(),
            height: height.min(TALLEST_PAGE).ceil(),
        };
        add(page, capture, "Full page", Some(clip), true, then);
    });
}

/// Why nothing can be taken from `page`, when that is so.
fn refusal(page: u32) -> Option<&'static str> {
    state::with(page, |state| {
        if state.sealed {
            Some("Nothing can be taken from a sealed page.")
        } else if state.tools {
            Some("Nothing can be taken from developer tools.")
        } else {
            None
        }
    })
}

/// Takes what the reader asked for from `page` and reports it.
pub fn run(reporter: &Reporter, page: u32, kind: CaptureKind) {
    let job = Job {
        reporter: reporter.clone(),
        page,
    };
    let mut capture = job.begin(kind);
    if let Some(reason) = refusal(page) {
        capture.error = reason.to_string();
        job.finish(capture);
        return;
    }
    let failed = "No picture could be taken.";
    match kind {
        CaptureKind::Console => {
            capture.lines = console::recent(page, console::MOST_LINES);
            job.finish(capture);
        }
        CaptureKind::Screenshot => add(
            page,
            capture,
            "Visible",
            None,
            false,
            move |mut capture, ok| {
                if !ok {
                    capture.error = noted(&capture, failed);
                }
                job.finish(capture);
            },
        ),
        CaptureKind::FullPage => add_full_page(page, capture, move |mut capture, ok| {
            if !ok {
                capture.error = noted(&capture, failed);
            }
            job.finish(capture);
        }),
        CaptureKind::Area => pick_area(reporter, page, true),
    }
}

/// The note of `capture` when it has one, else `fallback`: what a capture that got nothing says.
fn noted(capture: &Capture, fallback: &str) -> String {
    if capture.note.is_empty() {
        fallback.to_string()
    } else {
        capture.note.clone()
    }
}

/// Takes the area the reader chose, or, when it is too large to pass on, what is shown and the whole page in its place, and says so.
fn take_area(job: Job, rect: Rect) {
    let capture = job.begin(CaptureKind::Area);
    let clip = Clip {
        x: rect.x + rect.scroll_x,
        y: rect.y + rect.scroll_y,
        width: rect.width,
        height: rect.height,
    };
    let page = job.page;
    let large = rect.width * rect.height > LARGEST_AREA;
    if large {
        fall_back(job, capture, true);
        return;
    }
    add(
        page,
        capture,
        "Area",
        Some(clip),
        false,
        move |capture, ok| {
            if ok {
                job.finish(capture);
            } else {
                fall_back(job, capture, false);
            }
        },
    );
}

/// Replaces an area that could not be attached with what is shown and the whole page, and says so; `large` tells that the area was too large.
fn fall_back(job: Job, mut capture: Capture, large: bool) {
    let why = if large || !capture.note.is_empty() {
        "it was too large to attach"
    } else {
        "it could not be taken"
    };
    capture.note =
        format!("Area skipped: {why}. The visible part and the whole page are attached instead.");
    capture.pictures.clear();
    let page = job.page;
    add(
        page,
        capture,
        "Visible",
        None,
        false,
        move |capture, shown| {
            add_full_page(page, capture, move |mut capture, whole| {
                if !shown && !whole {
                    capture.error = "No picture could be taken.".to_string();
                }
                job.finish(capture);
            });
        },
    );
}

/// A rectangle the reader dragged, in viewport pixels, and how far the page is scrolled.
#[derive(Clone, Copy, Debug, PartialEq)]
struct Rect {
    /// Pixels from the left of the viewport.
    x: f64,
    /// Pixels from the top of the viewport.
    y: f64,
    /// Width.
    width: f64,
    /// Height.
    height: f64,
    /// How far the page is scrolled to the right.
    scroll_x: f64,
    /// How far the page is scrolled down.
    scroll_y: f64,
}

/// The rectangle the area script reported in `payload`, or nothing when it reported none or a malformed one.
fn rect_of(payload: &str) -> Option<Rect> {
    let found: Value = serde_json::from_str(payload).ok()?;
    let rect = found.get("rect")?;
    let field = |name: &str| rect.get(name).and_then(Value::as_f64);
    Some(Rect {
        x: field("x")?,
        y: field("y")?,
        width: field("width")?,
        height: field("height")?,
        scroll_x: field("scrollX")?,
        scroll_y: field("scrollY")?,
    })
}

/// Reports that the area mode of `page` ended without a picture, with `error` when it is something to tell.
fn area_ended(job: &Job, error: &str) {
    let mut capture = job.begin(CaptureKind::Area);
    capture.error = error.to_string();
    job.finish(capture);
}

/// Turns on or off the mode in which the reader drags a rectangle over `page`; the area is reported as a capture, and ending the mode without one as a capture of nothing.
pub fn pick_area(reporter: &Reporter, page: u32, on: bool) {
    if !on {
        let context = CONTEXTS.with(|contexts| contexts.borrow_mut().remove(&page));
        if let Some(context) = context {
            cdp::fire(
                page,
                "Runtime.evaluate",
                &json!({
                    "contextId": context,
                    "expression": "window.__pmAreaMode && window.__pmAreaMode.stop();",
                }),
            );
        }
        return;
    }
    let job = Job {
        reporter: reporter.clone(),
        page,
    };
    if refusal(page).is_some() {
        area_ended(&job, "The page could not be read to choose an area.");
        return;
    }
    cdp::fire(
        page,
        "Runtime.addBinding",
        &json!({ "name": BINDING, "executionContextName": WORLD }),
    );
    cdp::send(page, "Page.getFrameTree", &json!({}), move |tree| {
        let frame = tree.ok().and_then(|tree| {
            tree.pointer("/frameTree/frame/id")
                .and_then(Value::as_str)
                .map(ToString::to_string)
        });
        let Some(frame) = frame else {
            area_ended(&job, "The page could not be read to choose an area.");
            return;
        };
        let params = json!({ "frameId": frame, "worldName": WORLD });
        cdp::send(page, "Page.createIsolatedWorld", &params, move |world| {
            let context = world
                .ok()
                .and_then(|world| world.get("executionContextId").and_then(Value::as_i64));
            let Some(context) = context else {
                area_ended(&job, "The page could not be read to choose an area.");
                return;
            };
            CONTEXTS.with(|contexts| contexts.borrow_mut().insert(page, context));
            let params = json!({ "contextId": context, "expression": SCRIPT });
            cdp::send(page, "Runtime.evaluate", &params, move |done| {
                let threw = done
                    .as_ref()
                    .map_or(true, |done| done.get("exceptionDetails").is_some());
                if threw {
                    CONTEXTS.with(|contexts| contexts.borrow_mut().remove(&page));
                    area_ended(&job, "The page could not be read to choose an area.");
                }
            });
        });
    });
}

/// Handles an event of `page`'s protocol: the area script reporting through its binding.
pub fn heard(reporter: &Reporter, page: u32, method: &str, params: &Value) {
    if method != "Runtime.bindingCalled"
        || params.get("name").and_then(Value::as_str) != Some(BINDING)
    {
        return;
    }
    let context = params.get("executionContextId").and_then(Value::as_i64);
    let waiting = CONTEXTS.with(|contexts| contexts.borrow().get(&page).copied());
    if context.is_none() || context != waiting {
        return;
    }
    CONTEXTS.with(|contexts| contexts.borrow_mut().remove(&page));
    let job = Job {
        reporter: reporter.clone(),
        page,
    };
    let rect = params
        .get("payload")
        .and_then(Value::as_str)
        .and_then(rect_of);
    match rect {
        None => job.finish(job.begin(CaptureKind::Area)),
        Some(rect) => post_later(REPAINT, move || take_area(job, rect)),
    }
}

/// Forgets the mode of `page`, which closed.
pub fn forget(page: u32) {
    CONTEXTS.with(|contexts| contexts.borrow_mut().remove(&page));
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A rectangle needs all six numbers; an empty report, as Escape sends, has none.
    #[test]
    fn rectangles_need_every_number() {
        let whole = r#"{"rect":{"x":1,"y":2,"width":30,"height":40,"scrollX":0,"scrollY":5}}"#;
        let rect = rect_of(whole).expect("a rectangle");
        assert!((rect.width - 30.0).abs() < f64::EPSILON);
        assert!((rect.scroll_y - 5.0).abs() < f64::EPSILON);
        assert!(rect_of("{}").is_none());
        assert!(rect_of(r#"{"rect":{"x":1}}"#).is_none());
        assert!(rect_of("not json").is_none());
    }

    /// A capture that got nothing says its note when it has one.
    #[test]
    fn nothing_taken_says_why() {
        let mut capture = Capture::default();
        assert_eq!(noted(&capture, "none"), "none");
        capture.note = "too large".to_string();
        assert_eq!(noted(&capture, "none"), "too large");
    }
}
