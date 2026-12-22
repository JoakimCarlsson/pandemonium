//! The menu of a right click and what the reader does from it, and files dropped on a page.
//!
//! The engine shows no menu of its own: the helper reports what is under the
//! pointer and the window draws the menu. Everything here runs on the
//! engine's UI thread.

use std::cell::RefCell;
use std::collections::HashMap;
use std::io::Write;
use std::path::Path;
use std::process::{Command, Stdio};

use hermit_engine::embed::{self, ContextMenuInfo};
use pm_browser::chrome::{ContextMenu, PageReport};

use crate::control::Reporter;
use crate::engine;

/// The programs that put a picture on the clipboard, and the arguments that make them read a PNG from their input.
const CLIPBOARD_PROGRAMS: [(&str, &[&str]); 2] = [
    ("wl-copy", &["--type", "image/png"]),
    ("xclip", &["-selection", "clipboard", "-t", "image/png"]),
];

thread_local! {
    /// What was under the pointer at the last right click, by the window's page number.
    static LAST: RefCell<HashMap<u32, ContextMenuInfo>> = RefCell::new(HashMap::new());
}

/// Reports to the window what is under the pointer of `page`, and keeps it for [`copy_image_at`].
pub fn shown(reporter: &Reporter, page: u32, info: &ContextMenuInfo) {
    LAST.with(|last| last.borrow_mut().insert(page, info.clone()));
    reporter.chrome(
        page,
        PageReport::ContextMenu(Box::new(ContextMenu {
            x: info.x,
            y: info.y,
            link_url: info.link_url.clone(),
            src_url: info.source_url.clone(),
            is_image: info.is_image,
            selection_text: info.selection_text.clone(),
            editable: info.editable,
            can_cut: info.can_cut,
            can_copy: info.can_copy,
            can_paste: info.can_paste,
            misspelled: info.misspelled.clone(),
            suggestions: info.suggestions.clone(),
            can_back: info.can_back,
            can_forward: info.can_forward,
        })),
    );
}

/// Puts `word` in place of the misspelt word under the caret of `page`.
pub fn replace_misspelling(page: u32, word: &str) {
    embed::replace_misspelling(engine::id(page), word);
}

/// Hands `png` to the first program that puts a picture on the clipboard, when the machine has one.
fn put_on_clipboard(png: &[u8]) {
    for (program, arguments) in CLIPBOARD_PROGRAMS {
        let spawned = Command::new(program)
            .args(arguments)
            .stdin(Stdio::piped())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .spawn();
        let Ok(mut child) = spawned else { continue };
        if let Some(mut input) = child.stdin.take() {
            let _ = input.write_all(png);
        }
        return;
    }
}

/// Copies the picture the last right click of `page` was over to the system's clipboard; does nothing when that was not a picture.
pub fn copy_image_at(page: u32) {
    let source = LAST.with(|last| {
        last.borrow()
            .get(&page)
            .filter(|info| info.is_image && !info.source_url.is_empty())
            .map(|info| info.source_url.clone())
    });
    let Some(source) = source else { return };
    embed::fetch_image(engine::id(page), &source, |png| {
        if let Some(png) = png {
            std::thread::spawn(move || put_on_clipboard(&png));
        }
    });
}

/// The paths of `paths` that are absolute and name files that exist.
#[must_use]
pub fn existing_files(paths: &[String]) -> Vec<String> {
    paths
        .iter()
        .filter(|path| Path::new(path).is_absolute() && Path::new(path).is_file())
        .cloned()
        .collect()
}

/// Drops the files `paths` on `page` at `x`, `y` logical pixels, as dragging them from a file manager and letting go there does; paths that are not files that exist are left out.
pub fn drop_files(page: u32, x: i32, y: i32, paths: &[String]) {
    let files = existing_files(paths);
    if !files.is_empty() {
        embed::drop_files(engine::id(page), x, y, &files);
    }
}

/// Drops what is kept about the menu of `page`, which closed.
pub fn forget(page: u32) {
    LAST.with(|last| last.borrow_mut().remove(&page));
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Relative paths and missing files are not dropped.
    #[test]
    fn only_existing_absolute_files_are_dropped() {
        let here = env!("CARGO_MANIFEST_DIR").to_string() + "/Cargo.toml";
        let found = existing_files(&[
            here.clone(),
            "relative.txt".to_string(),
            "/no/such/file".to_string(),
        ]);
        assert_eq!(found, vec![here]);
    }
}
