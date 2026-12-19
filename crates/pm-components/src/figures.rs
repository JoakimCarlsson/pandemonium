//! The pictures a markdown source shows: diagrams written as fenced mermaid code, formulas written in TeX and images it names, each drawn or fetched into pixels and kept under a key.

use crate::events;
use crate::target::Target;
use crate::theme;
use rustle::TextOverflow;
use rustle::{Alignment, row_arranged};
use std::cell::RefCell;
use std::collections::HashMap;
use std::hash::{DefaultHasher, Hash, Hasher};

use pm_markdown::{Block, Image};
use rustle::{Arrangement, FlowOptions, Modifier};

use crate::preview::linked_path;
use crate::state::{Outgoing, WorkspaceState};
use crate::theme::{Role, sp};

/// Pixels a figure was drawn into, and how many of them fall on one logical pixel.
#[derive(Clone, Debug, PartialEq)]
pub struct Drawing {
    /// The pixels.
    pub picture: rustle::ImageData,
    /// How many pixels fall on one logical pixel across: more than one for a picture drawn sharp for a dense screen.
    pub density: f32,
}

impl Drawing {
    /// How wide and tall the drawing is at its own size, in logical pixels.
    pub(crate) fn size(&self) -> (f32, f32) {
        (
            self.picture.width() as f32 / self.density,
            self.picture.height() as f32 / self.density,
        )
    }
}

/// The figures drawn or fetched so far, by their key, each a drawing or why there is none.
pub type Figures = HashMap<u64, Result<Drawing, String>>;

/// What has to be done for a figure to be shown.
#[derive(Clone, Debug, Eq, PartialEq)]
pub enum Wanted {
    /// A diagram drawn from what it is written as.
    Diagram(String),
    /// A formula set from the TeX it is written in.
    Formula(String),
    /// A file of the repository read, by its path from the root.
    File(String),
    /// A picture fetched from the web, by its address.
    Address(String),
    /// A picture of a document an agent wrote, rendered sealed from the network at a viewport.
    Prototype {
        /// The document, as HTML.
        html: String,
        /// The viewport's width, in CSS pixels.
        width: u32,
        /// The viewport's height, in CSS pixels.
        height: u32,
    },
}

/// Whether a fence naming `language` holds a diagram.
pub fn is_diagram(language: &str) -> bool {
    language.eq_ignore_ascii_case("mermaid")
}

/// `value` hashed into the key a figure is kept under.
pub(crate) fn key_of(value: impl Hash) -> u64 {
    let mut hasher = DefaultHasher::new();
    value.hash(&mut hasher);
    hasher.finish()
}

/// The key a diagram written as `source` is kept under.
pub fn diagram_key(source: &str) -> u64 {
    key_of(("diagram", source))
}

/// The key a formula written in TeX as `source` is kept under.
pub fn formula_key(source: &str) -> u64 {
    key_of(("formula", source))
}

/// The key the picture of the document `html`, rendered at a viewport of `width` by `height` CSS pixels, is kept under: the same document at the same viewport has the same key, so it is rendered once however often it is drawn.
pub fn prototype_key(html: &str, width: u32, height: u32) -> u64 {
    key_of(("prototype", html, width, height))
}

/// The key the image at `source`, named by a markdown file at `place` or by text in no file, is kept under.
pub fn image_key(place: Option<&str>, source: &str) -> u64 {
    key_of(("image", place, source))
}

/// What showing the image at `source` takes, named by a markdown file at `place` or by text in no file: a web address is fetched, and a path is read from the repository when there is a file to read it from.
fn wanted_image(place: Option<&str>, source: &str) -> Option<Wanted> {
    if source.starts_with("https://") || source.starts_with("http://") {
        return Some(Wanted::Address(source.to_owned()));
    }
    linked_path(place?, source).map(Wanted::File)
}

/// A parsed figure index, with its source retained to reject hash collisions.
struct FigureIndex {
    /// The exact markdown source.
    source: String,
    /// The base path used to resolve images.
    place: Option<String>,
    /// The figures discovered in that source.
    found: Vec<(u64, Wanted)>,
}

/// Two bounded generations of parsed figure indices.
#[derive(Default)]
struct FigureCache {
    /// Recently used indices.
    newer: HashMap<u64, FigureIndex>,
    /// Indices from the previous generation.
    older: HashMap<u64, FigureIndex>,
    /// Source bytes retained in the newer generation.
    bytes: usize,
}

thread_local! {
    /// Figure discovery survives prompt edits instead of reparsing every conversation reply.
    static FIGURE_CACHE: RefCell<FigureCache> = RefCell::default();
}

/// Every figure of the markdown `source`, named by a file at `place` or by text in no file, nested ones included, each with its key and what showing it takes, in the order they are written.
pub fn figures_of(source: &str, place: Option<&str>) -> Vec<(u64, Wanted)> {
    let key = key_of((source, place));
    FIGURE_CACHE.with_borrow_mut(|cache| {
        if let Some(index) = cache
            .newer
            .get(&key)
            .filter(|index| index.source == source && index.place.as_deref() == place)
        {
            return index.found.clone();
        }
        let previous = cache
            .older
            .remove(&key)
            .filter(|index| index.source == source && index.place.as_deref() == place);
        let index = previous.unwrap_or_else(|| {
            let mut found = Vec::new();
            collect(&pm_markdown::parse(source), place, &mut found);
            FigureIndex {
                source: source.to_owned(),
                place: place.map(str::to_owned),
                found,
            }
        });
        let found = index.found.clone();
        if source.len() <= 4 * 1024 * 1024 {
            if cache.bytes + source.len() > 4 * 1024 * 1024 || cache.newer.len() >= 256 {
                cache.older = std::mem::take(&mut cache.newer);
                cache.bytes = 0;
            }
            cache.bytes += source.len();
            cache.newer.insert(key, index);
        }
        found
    })
}

/// Adds the figures among `blocks` and the blocks inside them, named by a file at `place`, to `found`.
fn collect(blocks: &[Block], place: Option<&str>, found: &mut Vec<(u64, Wanted)>) {
    for block in blocks {
        match block {
            Block::Code { language, text } if is_diagram(language) => {
                found.push((diagram_key(text), Wanted::Diagram(text.clone())));
            }
            Block::Math(text) => found.push((formula_key(text), Wanted::Formula(text.clone()))),
            Block::Images { images, .. } => found.extend(images.iter().filter_map(|image| {
                wanted_image(place, &image.source)
                    .map(|wanted| (image_key(place, &image.source), wanted))
            })),
            Block::List { items, .. } => {
                for item in items {
                    collect(item, place, found);
                }
            }
            Block::Quote(inner) | Block::Details { blocks: inner, .. } => {
                collect(inner, place, found)
            }
            _ => {}
        }
    }
}

/// What `figures` holds for each figure of the markdown `source` named by a file at `place`, as one number each that changes when its drawing arrives or fails, so a layout kept of the source is made again then.
pub(crate) fn figure_marks(source: &str, place: Option<&str>, figures: &Figures) -> Vec<u64> {
    figures_of(source, place)
        .iter()
        .map(|(key, _)| match figures.get(key) {
            None => 0,
            Some(Ok(drawing)) => drawing.picture.id(),
            Some(Err(_)) => 1,
        })
        .collect()
}

/// What `figures` holds for each figure among the parsed `blocks` named by a file at `place`, as [`figure_marks`] gives it for the source they were parsed from, without parsing it again.
pub(crate) fn block_figure_marks<'b>(
    blocks: impl IntoIterator<Item = &'b Block>,
    place: Option<&str>,
    figures: &Figures,
) -> Vec<u64> {
    let mut found = Vec::new();
    for block in blocks {
        collect(std::slice::from_ref(block), place, &mut found);
    }
    found
        .iter()
        .map(|(key, _)| match figures.get(key) {
            None => 0,
            Some(Ok(drawing)) => drawing.picture.id(),
            Some(Err(_)) => 1,
        })
        .collect()
}

/// Emits `drawing` `across` by `down` logical pixels, with `modifier` around it.
#[track_caller]
fn drawn(modifier: Modifier, drawing: &Drawing, across: f32, down: f32) {
    rustle::image(
        modifier.width(across).height(down),
        &drawing.picture,
        rustle::ContentScale::Crop,
    );
}

/// Emits `drawing`, a drawn diagram or formula, at its own size or shrunk to `width` logical pixels, in the middle of a row that wide.
#[track_caller]
pub(crate) fn diagram_node(drawing: &Drawing, width: f32) {
    let (across, down) = drawing.size();
    let fit = (width / across.max(1.0)).min(1.0);
    row_arranged(
        Modifier::new().fill_max_width(),
        Arrangement::Center,
        Alignment::Start,
        || {
            drawn(Modifier::new(), drawing, across * fit, down * fit);
        },
    );
}

/// How many times larger than it is first shown a diagram can be zoomed.
const DIAGRAM_ZOOM_MOST: f32 = 16.0;

/// How many times smaller than it is first shown a diagram can be zoomed.
const DIAGRAM_ZOOM_LEAST: f32 = 0.25;

/// How much one press of a zoom button zooms a diagram in or out.
const DIAGRAM_ZOOM_STEP: f32 = 1.25;

/// How much one logical pixel of the wheel turned with Ctrl zooms a diagram, as the power of e it multiplies the zoom by.
const DIAGRAM_WHEEL_ZOOM: f32 = 0.002;

/// How long a diagram glides to the zoom and place a wheel turn or a button asked for, in milliseconds.
const DIAGRAM_GLIDE: u64 = 140;

/// How many times its own size a diagram is first shown at most, when the room it is given is larger than it.
const DIAGRAM_GROWTH_MOST: f32 = 3.0;

/// How far a diagram is zoomed and panned in its frame: the zoom over the size it is first shown at, and how far its top left is moved from where it is first shown, in logical pixels.
#[derive(Clone)]
struct DiagramView {
    /// The zoom, 1 for the size it is first shown at.
    zoom: rustle::State<f32>,
    /// How far the diagram's top left is moved from where it is first shown.
    pan: rustle::State<rustle::Offset>,
    /// Whether the last change glides there rather than following the pointer at once.
    glide: rustle::State<bool>,
    /// Where in the window the pointer dragging the diagram was last, while it is held down.
    held: std::rc::Rc<std::cell::Cell<Option<rustle::Offset>>>,
}

impl DiagramView {
    /// Remembers the view of a diagram at this call site, as it is first shown.
    #[track_caller]
    fn remember() -> Self {
        Self {
            zoom: rustle::remember(|| 1.0),
            pan: rustle::remember(rustle::Offset::default),
            glide: rustle::remember(|| false),
            held: rustle::remember(|| std::rc::Rc::new(std::cell::Cell::new(None))).get(),
        }
    }

    /// Zooms by `factor`, kept within the zooms allowed, about `at`, a point of the frame measured from where the diagram's top left is first shown, so the part of the diagram under it stays there.
    fn zoom_about(&self, factor: f32, at: rustle::Offset) {
        let before = self.zoom.get();
        let after = (before * factor).clamp(DIAGRAM_ZOOM_LEAST, DIAGRAM_ZOOM_MOST);
        let change = after / before;
        self.glide.set(true);
        self.zoom.set(after);
        self.pan.update(|pan| {
            pan.x = at.x - (at.x - pan.x) * change;
            pan.y = at.y - (at.y - pan.y) * change;
        });
    }

    /// Back to the size and place the diagram is first shown at.
    fn reset(&self) {
        self.glide.set(true);
        self.zoom.set(1.0);
        self.pan.set(rustle::Offset::default());
    }

    /// Reads one event of the pointer on the frame, whose diagram is first shown with its top left at `origin` in it: the primary button held down drags the diagram, and the wheel turned with Ctrl or the logo key zooms it about the pointer. A plain wheel goes on to scroll what holds the frame. Returns whether the event was used.
    fn handle(&self, event: &rustle::PointerInput, origin: rustle::Offset) -> bool {
        match event.phase {
            rustle::PointerInputPhase::Scroll if event.modifiers.ctrl || event.modifiers.meta => {
                let at =
                    rustle::Offset::new(event.position.x - origin.x, event.position.y - origin.y);
                self.zoom_about((event.scroll_delta.y * DIAGRAM_WHEEL_ZOOM).exp(), at);
                true
            }
            rustle::PointerInputPhase::Down => {
                self.held.set(Some(event.window_position));
                false
            }
            rustle::PointerInputPhase::Move => {
                let Some(last) = self.held.get() else {
                    return false;
                };
                let now = event.window_position;
                self.held.set(Some(now));
                self.glide.set(false);
                self.pan.update(|pan| {
                    pan.x += now.x - last.x;
                    pan.y += now.y - last.y;
                });
                true
            }
            rustle::PointerInputPhase::Up | rustle::PointerInputPhase::Cancel => {
                self.held.set(None);
                false
            }
            rustle::PointerInputPhase::Scroll => false,
        }
    }
}

/// Emits `drawing`, a drawn diagram, set in text `width` logical pixels wide, and lets it be explored: dragged to pan, zoomed with Ctrl and the wheel about the pointer or with the buttons in its corner, gliding to each zoom, and put back as first shown by a double click or the reset button.
///
/// Without `stage` its frame is `width` wide and shows it at its own size or shrunk to fit. With `stage`, the room across and down of the view the text is set in, its frame spreads past the text to that room's width, set in the middle of the text, and first shows it as large as fits that room, up to [`DIAGRAM_GROWTH_MOST`] times its own size.
#[track_caller]
pub(crate) fn diagram_viewer(drawing: &Drawing, width: f32, stage: Option<(f32, f32)>) {
    let (across, down) = drawing.size();
    let (across, down) = (across.max(1.0), down.max(1.0));
    let (width, fit) = match stage {
        Some((wide, tall)) => (
            wide.max(width),
            (wide.max(width) / across)
                .min(tall / down)
                .min(DIAGRAM_GROWTH_MOST),
        ),
        None => (width, (width / across).min(1.0)),
    };
    let (shown_across, shown_down) = (across * fit, down * fit);
    let height = shown_down;
    let origin = rustle::Offset::new((width - shown_across) / 2.0, 0.0);
    let view = DiagramView::remember();
    let spec = rustle::tween(if view.glide.get() { DIAGRAM_GLIDE } else { 0 });
    let target = view.pan.get();
    let zoom = rustle::animate_float_as_state(view.zoom.get(), spec).get();
    let pan_x = rustle::animate_float_as_state(target.x, spec).get();
    let pan_y = rustle::animate_float_as_state(target.y, spec).get();
    let picture = drawing.picture.clone();
    let (handling, resetting) = (view.clone(), view.clone());
    rustle::stack_aligned(
        Modifier::new()
            .wrap_content_width(rustle::BoxAlignment::TopCenter, true)
            .width(width)
            .height(height)
            .clip()
            .cursor(rustle::CursorIcon::Grab)
            .pointer_input(move |event| handling.handle(event, origin))
            .on_double_tap(move |_| resetting.reset()),
        rustle::BoxAlignment::TopEnd,
        || {
            rustle::canvas(Modifier::new().fill_max_size(), move |canvas| {
                canvas.image(
                    &picture,
                    origin.x + pan_x,
                    origin.y + pan_y,
                    shown_across * zoom,
                    shown_down * zoom,
                    0.0,
                    1.0,
                );
            });
            let middle = rustle::Offset::new(shown_across / 2.0, shown_down / 2.0);
            row_arranged(
                Modifier::new().padding(sp(1)),
                Arrangement::SpacedBy(sp(0.5)),
                Alignment::Center,
                || {
                    let inward = view.clone();
                    diagram_button(rustle::phosphor::MAGNIFYING_GLASS_PLUS, move || {
                        inward.zoom_about(DIAGRAM_ZOOM_STEP, middle)
                    });
                    let outward = view.clone();
                    diagram_button(rustle::phosphor::MAGNIFYING_GLASS_MINUS, move || {
                        outward.zoom_about(1.0 / DIAGRAM_ZOOM_STEP, middle)
                    });
                    let back = view.clone();
                    diagram_button(rustle::phosphor::ARROW_COUNTER_CLOCKWISE, move || {
                        back.reset()
                    });
                },
            );
        },
    );
}

/// Emits a small square button in the corner of a diagram's frame showing `icon`, which runs `on_press` when pressed.
#[track_caller]
fn diagram_button(icon: rustle::Icon, on_press: impl Fn() + 'static) {
    rustle::stack_aligned(
        Modifier::new()
            .size(sp(6), sp(6))
            .background_rounded(theme::color(Role::Surface), sp(1))
            .border(1.0, theme::color(Role::Border), sp(1))
            .cursor(rustle::CursorIcon::Pointer)
            .clickable(on_press),
        rustle::BoxAlignment::Center,
        || crate::icons::icon(icon, 4.0, Role::Muted),
    );
}

/// How big `image` is drawn from `drawing`: the size the source asks for, the other side following the picture's shape when only one is asked, or else the drawing's own size, shrunk to `width` logical pixels.
fn image_size(image: &Image, drawing: &Drawing, width: f32) -> (f32, f32) {
    let (across, down) = drawing.size();
    let shape = down / across.max(1.0);
    let (across, down) = match (image.width, image.height) {
        (Some(wide), Some(tall)) => (wide as f32, tall as f32),
        (Some(wide), None) => (wide as f32, wide as f32 * shape),
        (None, Some(tall)) => (tall as f32 / shape.max(f32::EPSILON), tall as f32),
        (None, None) => (across, down),
    };
    let fit = (width / across.max(1.0)).min(1.0);
    (across * fit, down * fit)
}

/// The name of the link numbered `target` from one, counted from `links` when links can be pressed; nothing for no link.
pub(crate) fn link_target(links: Option<Target>, target: impl Into<usize>) -> Option<Target> {
    match (links, target.into()) {
        (Some(base), target) if target > 0 => Some(base.offset(target - 1)),
        _ => None,
    }
}

/// The modifier of an image that is the face of the link numbered `target` from one, which answers to the link's name counted from `links` when links can be pressed; an empty modifier for no link.
pub(crate) fn link_press(links: Option<Target>, target: impl Into<usize>) -> Modifier {
    match link_target(links, target) {
        Some(id) => events::pressed(Modifier::new(), id),
        None => Modifier::new(),
    }
}

/// Emits `images` side by side, wrapping onto more rows within `width` logical pixels and set in the middle when `centered`, each drawn as `figures` holds it under `key`, and its words in `pixels` tall type in its place until then; an image that is the face of a link answers to the link's name from `links` up.
pub(crate) fn images_node(
    images: &[Image],
    centered: bool,
    figures: Option<&Figures>,
    key: impl Fn(&Image) -> u64,
    (links, pixels, width): (Option<Target>, u32, f32),
) {
    let arrangement = if centered {
        Arrangement::Center
    } else {
        Arrangement::Start
    };
    rustle::flow_row_with(
        Modifier::new().fill_max_width(),
        FlowOptions::new(sp(1.5), sp(1.5))
            .arrangement(arrangement)
            .item_alignment(rustle::Alignment::End),
        || {
            for image in images {
                let modifier = link_press(links, image.target);
                match figures.and_then(|figures| figures.get(&key(image))) {
                    Some(Ok(drawing)) => {
                        let (across, down) = image_size(image, drawing, width);
                        drawn(modifier, drawing, across, down);
                    }
                    _ if image.alt.is_empty() => {}
                    _ => rustle::basic_text(
                        modifier,
                        &image.alt,
                        theme::line(pixels.saturating_sub(1), Role::Subtle),
                        TextOverflow::Ellipsis,
                    ),
                }
            }
        },
    );
}

impl WorkspaceState {
    /// Asks for each of the figures `wanted` that is neither drawn nor asked for yet; a file of a repository is read from the folder of the session at `session`, and not asked for without one.
    pub(crate) fn ask_figures(&mut self, wanted: Vec<(u64, Wanted)>, session: Option<usize>) {
        for (key, wanted) in wanted {
            if self.figures.contains_key(&key) || self.figures_asked.contains(&key) {
                continue;
            }
            let asked = match (wanted, session) {
                (Wanted::Diagram(source), _) => Outgoing::DrawDiagram { key, source },
                (Wanted::Formula(source), _) => Outgoing::DrawFormula { key, source },
                (Wanted::Address(address), _) => Outgoing::FetchFigure { key, address },
                (Wanted::File(path), Some(session)) => Outgoing::ReadFigure { key, session, path },
                (Wanted::File(_), None) => continue,
                (
                    Wanted::Prototype {
                        html,
                        width,
                        height,
                    },
                    _,
                ) => {
                    self.figures_asked.insert(key);
                    self.exhibits.wanted.push(crate::exhibit::PreviewRequest {
                        key,
                        html,
                        width,
                        height,
                    });
                    continue;
                }
            };
            self.figures_asked.insert(key);
            self.outbox.push(asked);
        }
    }

    /// Asks for the figures of the last reply of the session at `session`, once it is finished.
    pub(crate) fn ask_reply_figures(&mut self, session: usize) {
        let wanted = self
            .sessions
            .get(session)
            .and_then(|held| {
                held.messages
                    .iter()
                    .rev()
                    .find(|message| !message.from_user)
            })
            .map(|message| {
                message
                    .chunks()
                    .into_iter()
                    .flat_map(|(_, piece)| figures_of(piece, None))
                    .collect()
            })
            .unwrap_or_default();
        self.ask_figures(wanted, None);
    }

    /// The state after the figure kept under `key` was drawn or fetched, or could not be.
    pub fn with_figure(mut self, key: u64, drawn: Result<Drawing, String>) -> Self {
        self.figures_asked.remove(&key);
        self.figures.insert(key, drawn);
        self
    }

    /// The state with every figure let go, as when the colours diagrams are drawn in change, and those of the file shown, of the exhibits and of the mockups of open questions asked for again.
    pub fn without_figures(mut self) -> Self {
        self.figures.clear();
        self.figures_asked.clear();
        self.ask_shown_figures();
        self.ask_all_exhibit_figures();
        self
    }
}
