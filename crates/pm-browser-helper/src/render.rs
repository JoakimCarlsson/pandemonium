//! Renders sealed documents to PNG files, a few at a time, each in a browser of its own that is closed afterwards.
//!
//! A render asked for by `RenderHtml` waits its turn, loads the sealed document at the viewport the window named,
//! lets it settle, and writes the last picture the browser painted. A render of a file that exists answers at once,
//! and a second request for a file already under way waits for the same render. Everything here runs on the
//! engine's UI thread.

use std::cell::{Cell, RefCell};
use std::collections::{HashMap, VecDeque};
use std::fs::{self, File};
use std::io::BufWriter;
use std::path::{Path, PathBuf};
use std::rc::Rc;

use hermit_engine::embed::{
    self, BrowserOptions, DirtyRect, LoadError, Navigation, PageId, PageListener,
};
use pm_browser::wire::Event;

use crate::control::Reporter;
use crate::sealed;

/// How many documents are rendered at once.
const RENDERS_AT_ONCE: usize = 2;

/// How many renders may wait for a turn.
const RENDERS_WAITING: usize = 64;

/// How long a document gets to load and paint, in milliseconds.
const RENDER_TIMEOUT: i64 = 10_000;

/// How long the picture of a loaded document is left to settle, in milliseconds.
const SETTLE: i64 = 250;

/// The engine number the first render's browser gets; far above any page the window numbers.
const FIRST_ENGINE_ID: u64 = 1 << 48;

/// A render waiting for its turn.
struct Job {
    /// The document.
    html: String,
    /// The viewport's width in CSS pixels.
    width: u32,
    /// The viewport's height in CSS pixels.
    height: u32,
    /// Where the picture goes.
    path: PathBuf,
    /// Device pixels per CSS pixel.
    scale: f32,
}

/// A picture the browser painted: BGRA rows, width and height in device pixels.
struct Picture {
    /// The pixels, four bytes each.
    bgra: Vec<u8>,
    /// The width in pixels.
    width: u32,
    /// The height in pixels.
    height: u32,
}

/// The listener of the browser that renders one document.
struct Painter {
    /// The address the document is loaded from.
    address: String,
    /// The picture's file.
    path: PathBuf,
    /// Where answers go.
    reporter: Reporter,
    /// The last picture painted.
    latest: RefCell<Option<Picture>>,
    /// Whether the render ended.
    done: Cell<bool>,
}

thread_local! {
    /// The renders waiting for a turn.
    static WAITING: RefCell<VecDeque<Job>> = const { RefCell::new(VecDeque::new()) };
    /// The tickets waiting for the picture of each file under way or queued.
    static TICKETS: RefCell<HashMap<PathBuf, Vec<u64>>> = RefCell::new(HashMap::new());
    /// The browsers rendering now, by engine number.
    static ACTIVE: RefCell<HashMap<u64, Rc<Painter>>> = RefCell::new(HashMap::new());
    /// The engine number of the next render's browser.
    static NEXT_ID: Cell<u64> = const { Cell::new(FIRST_ENGINE_ID) };
}

/// Tells the window how the render of `ticket` ended.
fn answer(reporter: &Reporter, ticket: u64, path: &Path, outcome: &Result<(), String>) {
    let (path, error) = match outcome {
        Ok(()) => (path.to_string_lossy().into_owned(), String::new()),
        Err(reason) => (String::new(), reason.clone()),
    };
    reporter.send(&Event::HtmlRendered {
        ticket,
        path,
        error,
    });
}

/// Why the render asked for cannot be done, if it cannot.
fn refusal(html: &str, width: u32, height: u32, path: &str) -> Option<&'static str> {
    if let Some(reason) = sealed::refusal(html) {
        return Some(reason);
    }
    if !sealed::usable_side(width) || !sealed::usable_side(height) {
        return Some("The viewport is not a usable size.");
    }
    if !Path::new(path).is_absolute() || !path.ends_with(".png") {
        return Some("The picture has nowhere to go.");
    }
    None
}

/// Takes a render of `html` at `width` by `height` CSS pixels and `scale` into the file `path`, and answers `ticket` when it ends.
pub fn request(
    reporter: &Reporter,
    ticket: u64,
    html: String,
    (width, height): (u32, u32),
    path: &str,
    scale: f32,
) {
    if let Some(reason) = refusal(&html, width, height, path) {
        answer(reporter, ticket, Path::new(path), &Err(reason.to_string()));
        return;
    }
    let path = PathBuf::from(path);
    if path.exists() {
        answer(reporter, ticket, &path, &Ok(()));
        return;
    }
    let joined = TICKETS.with(|tickets| {
        let mut tickets = tickets.borrow_mut();
        match tickets.get_mut(&path) {
            Some(waiting) => {
                waiting.push(ticket);
                true
            }
            None => false,
        }
    });
    if joined {
        return;
    }
    if WAITING.with(|waiting| waiting.borrow().len()) >= RENDERS_WAITING {
        let reason = "Too many documents are waiting to be rendered.".to_string();
        answer(reporter, ticket, &path, &Err(reason));
        return;
    }
    TICKETS.with(|tickets| tickets.borrow_mut().insert(path.clone(), vec![ticket]));
    let scale = if scale.is_finite() && scale >= 1.0 {
        scale
    } else {
        1.0
    };
    WAITING.with(|waiting| {
        waiting.borrow_mut().push_back(Job {
            html,
            width,
            height,
            path,
            scale,
        });
    });
    pump(reporter);
}

/// Starts waiting renders while fewer than [`RENDERS_AT_ONCE`] are under way.
fn pump(reporter: &Reporter) {
    while ACTIVE.with(|active| active.borrow().len()) < RENDERS_AT_ONCE {
        let Some(job) = WAITING.with(|waiting| waiting.borrow_mut().pop_front()) else {
            return;
        };
        start(reporter, job);
    }
}

/// Opens the sealed browser that renders `job`.
fn start(reporter: &Reporter, job: Job) {
    let id = NEXT_ID.with(|next| next.replace(next.get() + 1));
    let address = sealed::address(&job.html);
    let painter = Rc::new(Painter {
        address: address.clone(),
        path: job.path.clone(),
        reporter: reporter.clone(),
        latest: RefCell::new(None),
        done: Cell::new(false),
    });
    let mut options = BrowserOptions::new(&address, job.width, job.height, job.scale);
    options.sealed = true;
    ACTIVE.with(|active| active.borrow_mut().insert(id, Rc::clone(&painter)));
    let listener: Rc<dyn PageListener> = painter;
    if let Err(error) = embed::create_browser(id, &options, listener) {
        ACTIVE.with(|active| active.borrow_mut().remove(&id));
        complete(reporter, &job.path, &Err(error.to_string()));
        return;
    }
    embed::post_later(RENDER_TIMEOUT, move || expire(id));
}

/// Answers everyone waiting for the picture of `path`, and starts the next render.
fn complete(reporter: &Reporter, path: &Path, outcome: &Result<(), String>) {
    let tickets = TICKETS
        .with(|tickets| tickets.borrow_mut().remove(path))
        .unwrap_or_default();
    for ticket in tickets {
        answer(reporter, ticket, path, outcome);
    }
    pump(reporter);
}

/// Ends the render in browser `id` with `outcome`, closes the browser, and answers; does nothing when it ended already.
fn finish(id: u64, outcome: &Result<(), String>) {
    let Some(painter) = ACTIVE.with(|active| active.borrow().get(&id).cloned()) else {
        return;
    };
    if painter.done.replace(true) {
        return;
    }
    ACTIVE.with(|active| active.borrow_mut().remove(&id));
    embed::close_browser(id);
    complete(&painter.reporter, &painter.path, outcome);
}

/// Gives up on the render in browser `id` when it is still going.
fn expire(id: u64) {
    finish(
        id,
        &Err("The document took too long to render.".to_string()),
    );
}

/// Writes the last picture of browser `id` as the render's file, once the document had its moment to settle; paints it again first when nothing was painted.
fn settle(id: u64, again: bool) {
    let Some(painter) = ACTIVE.with(|active| active.borrow().get(&id).cloned()) else {
        return;
    };
    let picture = painter.latest.borrow_mut().take();
    match picture {
        Some(picture) => finish(id, &write_png(&picture, &painter.path)),
        None if again => {
            embed::invalidate(id);
            embed::post_later(SETTLE, move || settle(id, false));
        }
        None => finish(id, &Err("The document painted nothing.".to_string())),
    }
}

/// Writes `picture` as a PNG file at `path`, through a partial file beside it so a reader never sees half of it.
fn write_png(picture: &Picture, path: &Path) -> Result<(), String> {
    let failed = |error: &dyn std::fmt::Display| error.to_string();
    if let Some(folder) = path.parent() {
        fs::create_dir_all(folder).map_err(|error| failed(&error))?;
    }
    let partial = path.with_extension(format!("{}.part", std::process::id()));
    let mut rgba = picture.bgra.clone();
    for pixel in rgba.as_chunks_mut::<4>().0 {
        pixel.swap(0, 2);
    }
    let written = (|| -> Result<(), String> {
        let file = File::create(&partial).map_err(|error| failed(&error))?;
        let mut encoder = png::Encoder::new(BufWriter::new(file), picture.width, picture.height);
        encoder.set_color(png::ColorType::Rgba);
        encoder.set_depth(png::BitDepth::Eight);
        let mut writer = encoder.write_header().map_err(|error| failed(&error))?;
        writer
            .write_image_data(&rgba)
            .map_err(|error| failed(&error))?;
        writer.finish().map_err(|error| failed(&error))
    })();
    match written {
        Ok(()) => fs::rename(&partial, path).map_err(|error| failed(&error)),
        Err(reason) => {
            let _ = fs::remove_file(&partial);
            Err(reason)
        }
    }
}

impl PageListener for Painter {
    /// Keeps the picture, which replaces the one before it.
    fn on_paint(&self, _page: PageId, bgra: &[u8], width: u32, height: u32, _dirty: &[DirtyRect]) {
        *self.latest.borrow_mut() = Some(Picture {
            bgra: bgra.to_vec(),
            width,
            height,
        });
    }

    /// Leaves the document a moment to settle, then writes the picture.
    fn on_load_end(&self, page: PageId, _http_status: i32) {
        embed::post_later(SETTLE, move || settle(page, true));
    }

    /// Ends the render when the document could not load.
    fn on_load_error(&self, page: PageId, error: &LoadError) {
        finish(
            page,
            &Err(format!("The document could not load: {}", error.text)),
        );
    }

    /// Lets the document stay where it is.
    fn on_navigation(&self, _page: PageId, navigation: &Navigation) -> bool {
        sealed::allows(navigation, &self.address)
    }
}
