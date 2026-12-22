//! File choosers of pages, such as the one of `<input type=file>`, answered through the system's own file dialog.
//!
//! The helper has no window to put a dialog in, so it asks the `zenity`
//! program, on a thread of its own so the engine's loop keeps running while
//! the reader chooses. A machine without it has every chooser cancelled.
//! Everything but the thread runs on the engine's UI thread.

use std::cell::{Cell, RefCell};
use std::collections::HashMap;
use std::path::PathBuf;
use std::process::{Command, Stdio};

use hermit_engine::embed::{self, FileDialog, FileDialogKind, FileReply};

/// The extensions each kind of file that an input may accept stands for.
const WILDCARD_EXTENSIONS: [(&str, &[&str]); 4] = [
    (
        "image/*",
        &[
            "png", "jpg", "jpeg", "gif", "webp", "svg", "bmp", "ico", "avif", "heic", "tif", "tiff",
        ],
    ),
    (
        "video/*",
        &["mp4", "webm", "mov", "mkv", "avi", "m4v", "ogv"],
    ),
    (
        "audio/*",
        &[
            "mp3", "wav", "ogg", "oga", "flac", "m4a", "aac", "opus", "weba",
        ],
    ),
    (
        "text/*",
        &[
            "txt", "csv", "md", "html", "htm", "css", "js", "json", "xml",
        ],
    ),
];

thread_local! {
    /// The choosers waiting for the reader, by number.
    static WAITING: RefCell<HashMap<u64, FileReply>> = RefCell::new(HashMap::new());
    /// The number of the next chooser.
    static NEXT: Cell<u64> = const { Cell::new(1) };
}

/// The extensions, in lower case without a dot, that the entries of an input's `accept` list stand for.
#[must_use]
pub fn extensions_of(accept: &[String]) -> Vec<String> {
    let mut found: Vec<String> = Vec::new();
    for entry in accept {
        let entry = entry.trim().to_ascii_lowercase();
        let named: Vec<String> = if let Some(extension) = entry.strip_prefix('.') {
            vec![extension.to_string()]
        } else if let Some((_, extensions)) = WILDCARD_EXTENSIONS
            .iter()
            .find(|(wildcard, _)| *wildcard == entry)
        {
            extensions.iter().map(ToString::to_string).collect()
        } else if let Some(extension) = entry.strip_prefix("image/") {
            vec![extension.to_string()]
        } else if entry == "application/pdf" {
            vec!["pdf".to_string()]
        } else {
            Vec::new()
        };
        for extension in named {
            let plain = !extension.is_empty()
                && extension
                    .chars()
                    .all(|c| c.is_ascii_alphanumeric() || "_+-".contains(c));
            if plain && !found.contains(&extension) {
                found.push(extension);
            }
        }
    }
    found
}

/// The arguments that make `zenity` ask for what `dialog` wants.
fn arguments_of(dialog: &FileDialog) -> Vec<String> {
    let mut arguments = vec!["--file-selection".to_string(), "--separator=\n".to_string()];
    if !dialog.title.is_empty() {
        arguments.push(format!("--title={}", dialog.title));
    }
    match dialog.kind {
        FileDialogKind::OpenMultiple => arguments.push("--multiple".to_string()),
        FileDialogKind::Folder => arguments.push("--directory".to_string()),
        FileDialogKind::Save => arguments.push("--save".to_string()),
        FileDialogKind::Open => {}
    }
    if !dialog.default_path.is_empty() {
        arguments.push(format!("--filename={}", dialog.default_path));
    }
    let extensions = extensions_of(&dialog.accept);
    if dialog.kind != FileDialogKind::Folder && !extensions.is_empty() {
        let patterns: Vec<String> = extensions.iter().map(|e| format!("*.{e}")).collect();
        arguments.push(format!(
            "--file-filter=Accepted files | {}",
            patterns.join(" ")
        ));
        arguments.push("--file-filter=All files | *".to_string());
    }
    arguments
}

/// Runs `zenity` with `arguments` and reads the paths the reader chose; nothing chosen, or no `zenity`, is an empty list.
fn run_dialog(arguments: &[String]) -> Vec<PathBuf> {
    let Ok(output) = Command::new("zenity")
        .args(arguments)
        .stdin(Stdio::null())
        .stderr(Stdio::null())
        .output()
    else {
        return Vec::new();
    };
    if !output.status.success() {
        return Vec::new();
    }
    String::from_utf8_lossy(&output.stdout)
        .lines()
        .filter(|line| !line.is_empty())
        .map(PathBuf::from)
        .collect()
}

/// Answers the chooser `id` with `paths`, or cancels it when there are none; runs on the UI thread.
fn answer(id: u64, paths: &[PathBuf]) {
    let Some(reply) = WAITING.with(|waiting| waiting.borrow_mut().remove(&id)) else {
        return;
    };
    if paths.is_empty() {
        reply.cancel();
    } else {
        reply.choose(paths);
    }
}

/// Opens the system's file dialog for `dialog`, whose answer goes to the page when the reader is done; always takes charge of the chooser.
pub fn asked(dialog: FileDialog) -> bool {
    let id = NEXT.with(|next| next.replace(next.get() + 1));
    let arguments = arguments_of(&dialog);
    WAITING.with(|waiting| waiting.borrow_mut().insert(id, dialog.reply));
    std::thread::spawn(move || {
        let paths = run_dialog(&arguments);
        embed::post(move || answer(id, &paths));
    });
    true
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Extensions, kinds of file and the common types all become plain extensions.
    #[test]
    fn accept_lists_become_extensions() {
        let accept = [
            ".PDF".to_string(),
            "image/png".to_string(),
            "audio/*".to_string(),
            "application/x-unknown".to_string(),
            ".bad ext".to_string(),
        ];
        let found = extensions_of(&accept);
        assert!(found.contains(&"pdf".to_string()));
        assert!(found.contains(&"png".to_string()));
        assert!(found.contains(&"mp3".to_string()));
        assert!(!found.iter().any(|e| e.contains(' ')));
        assert_eq!(found.iter().filter(|e| *e == "png").count(), 1);
    }

    /// An input that accepts nothing in particular has no extensions.
    #[test]
    fn no_accept_list_means_no_extensions() {
        assert!(extensions_of(&[]).is_empty());
    }
}
