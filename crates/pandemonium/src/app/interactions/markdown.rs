//! Markdown set as rustle's annotated text: a link pressed follows its address, and
//! selecting across inline code and across a line the wrapping broke copies the words as
//! the source says them.

use rustle::{Key, Modifiers};

use crate::app::headless::{Rig, SIZE};
use crate::snapshot::{Shot, previewing};

/// Control held.
const CONTROL: Modifiers = Modifiers {
    shift: false,
    ctrl: true,
    alt: false,
    meta: false,
};

/// A markdown file whose links lead to other files, one of them set in code.
const LINKED: &str = "# Links\n\nRead [the protocol](docs/protocol.md) before changing `pm-protocol`.\n\nThe [`extensions`](docs/extensions.md) guide comes next.\n";

/// How wide `words` are set in running markdown text 14 pixels tall.
fn width_of(words: &str) -> f32 {
    rustle::layout_text(words, &pm_components::theme::text_style(14, 1.57), None)
        .size()
        .width
}

/// The workspace previewing [`LINKED`] as `README.md`.
fn linked() -> Rig {
    Rig::new(previewing("README.md", LINKED), SIZE)
}

/// The path of the file shown.
fn shown(rig: &Rig) -> Option<String> {
    rig.state(|state| state.shown_viewer().map(|viewer| viewer.path.clone()))
}

/// Where the paragraph holding `words` starts, a little inside its first line.
fn start_of(rig: &Rig, words: &str) -> (f32, f32) {
    let (x, y) = rig.text_at(None, words).expect("the words are drawn");
    (x + 1.0, y + 8.0)
}

/// Pressing a link of a markdown file's preview opens the file it leads to.
#[test]
fn pressing_a_link_of_the_preview_follows_it() {
    let mut rig = linked();
    let (x, y) = start_of(&rig, "Read the protocol");
    rig.click((x + width_of("Read ") + 12.0, y));
    assert_eq!(shown(&rig).as_deref(), Some("docs/protocol.md"));
}

/// Pressing a link set in code, on its chip, follows it.
#[test]
fn pressing_a_link_set_in_code_follows_it() {
    let mut rig = linked();
    let (x, y) = start_of(&rig, "guide comes next");
    rig.click((x + width_of("The ") + 20.0, y));
    assert_eq!(shown(&rig).as_deref(), Some("docs/extensions.md"));
}

/// Pressing beside a link follows nothing.
#[test]
fn pressing_beside_a_link_follows_nothing() {
    let mut rig = linked();
    let (x, y) = start_of(&rig, "Read the protocol");
    rig.click((x + 4.0, y));
    assert_eq!(shown(&rig).as_deref(), Some("README.md"));
}

/// Dragging across inline code selects the code with the words around it, and Ctrl+C
/// copies them as the source says them.
#[test]
fn selecting_across_inline_code_copies_it() {
    let mut rig = Rig::shot(Shot::Workspace);
    let (x, y) = start_of(&rig, "again undoes it");
    let past = width_of("Restoring before again und");
    rig.drag((x, y), (x + past, y), 6);
    let picked = rig.app.borrow().selected_text();
    assert!(picked.starts_with("Restoring before again"), "{picked:?}");
    rig.chord(CONTROL, Key::Character("c".into()));
    assert_eq!(rig.clipboard.text.borrow().clone(), Some(picked));
}

/// Text selected across a line the wrapping broke is copied as one line.
#[test]
fn selecting_across_a_wrapped_line_copies_one_line() {
    let mut rig = Rig::shot(Shot::Workspace);
    let (x, y) = start_of(&rig, "again undoes it");
    rig.drag((x, y), (x + 40.0, y + 22.0), 6);
    let picked = rig.app.borrow().selected_text();
    assert!(
        picked.starts_with("Restoring before again") && picked.contains("the way keeps the"),
        "{picked:?}"
    );
    assert!(!picked.contains('\n'), "{picked:?}");
}

/// Dragging across the words of a markdown file's preview selects them, and Ctrl+C copies them.
#[test]
fn selecting_text_of_the_preview_copies_it() {
    let mut rig = linked();
    let (x, y) = start_of(&rig, "Read the protocol");
    rig.drag((x, y), (x + width_of("Read the prot"), y), 6);
    let picked = rig.app.borrow().selected_text();
    assert!(picked.starts_with("Read the prot"), "{picked:?}");
    rig.chord(CONTROL, Key::Character("c".into()));
    assert_eq!(rig.clipboard.text.borrow().clone(), Some(picked));
    rig.move_to((x + 20.0, y));
    assert_eq!(rig.cursor(), rustle::CursorIcon::Text);
}

/// The split button shows a markdown file's source with its rendering beside it.
#[test]
fn the_split_button_shows_source_and_rendering() {
    let mut rig = linked();
    let (x, y) = rig
        .text_at(None, "Split")
        .expect("the split button is drawn");
    rig.click((x + 4.0, y + 6.0));
    assert!(rig.shows("# Links"), "the source is shown");
    assert!(
        rig.text_at(None, "before changing").is_some(),
        "the rendering is shown"
    );
}

/// A markdown file holding nothing but a diagram.
const DIAGRAMMED: &str = "# Diagram\n\n```mermaid\nflowchart LR\n    A --> B\n```\n";

/// The workspace previewing [`DIAGRAMMED`] as `README.md`, once its diagram is drawn and
/// the work has nothing left in flight. The diagram is drawn on threads, and is asked for
/// again when the colours it is drawn in are first set, so a second drawing of it arrives
/// after the first and replaces it, which puts the view of it back as first shown; this
/// waits for that, for a minute at most, which a loaded machine can need.
fn diagrammed() -> Rig {
    let mut rig = Rig::new(previewing("README.md", DIAGRAMMED), SIZE);
    for _ in 0..2400 {
        if drawn_diagram(&rig).is_some() && !rig.app.borrow().work.busy() {
            break;
        }
        std::thread::sleep(std::time::Duration::from_millis(25));
        rig.wait(25);
    }
    rig
}

/// Where the diagram of [`DIAGRAMMED`] is drawn in the window, the only picture of the file, once it is.
fn drawn_diagram(rig: &Rig) -> Option<rustle::Rect> {
    rig.commands().iter().find_map(|command| match command {
        rustle::DrawCommand::Image { rect, .. } => Some(*rect),
        _ => None,
    })
}

/// Where the diagram of [`DIAGRAMMED`] is drawn in the window.
fn diagram(rig: &Rig) -> rustle::Rect {
    drawn_diagram(rig).expect("the diagram is drawn")
}

/// A diagram is dragged to pan it, zoomed about the pointer by the wheel with Control held, and put back by a double click.
#[test]
fn a_diagram_pans_and_zooms() {
    let mut rig = diagrammed();
    let first = diagram(&rig);
    let band = pm_components::shadow_margin();
    let at = (
        first.origin.x + first.size.width / 2.0 - band,
        first.origin.y + first.size.height / 2.0 - band,
    );
    rig.drag(at, (at.0 + 50.0, at.1 - 20.0), 5);
    rig.wait(300);
    let dragged = diagram(&rig);
    assert_eq!(dragged.origin.x - first.origin.x, 50.0);
    assert_eq!(dragged.origin.y - first.origin.y, -20.0);
    rig.move_to(at);
    rig.hold(CONTROL);
    rig.wheel(-200.0);
    rig.hold(Modifiers::NONE);
    rig.wait(300);
    let zoomed = diagram(&rig);
    assert!(zoomed.size.width > dragged.size.width * 1.2, "{zoomed:?}");
    rig.click(at);
    rig.click(at);
    rig.wait(300);
    assert_eq!(diagram(&rig), first);
}
