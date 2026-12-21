//! Copying out of a page and pasting into it.
//!
//! The hidden engine cannot reach the system clipboard, so a copy is reported
//! to the window, which owns the clipboard, and a paste arrives from it with
//! the text, the rich text and the files the clipboard held. Both run a script
//! in the frame that holds the keyboard and take its answer from the console.

use std::path::Path;

use base64::Engine;
use base64::engine::general_purpose::STANDARD;
use hermit_engine::embed::{self, EditCommand, ScriptFrame};
use pm_browser::wire::Event;
use serde_json::{Value, json};

use crate::control::Reporter;
use crate::{engine, scripts};

/// The most bytes of files one paste carries into a page; files past it are left out.
const LARGEST_PASTE: u64 = 25 * 1024 * 1024;

/// The expression that reads what is marked in the frame: a text field's marked text, or the page selection as text and HTML.
const SELECTION: &str = r"(() => {
  let active = document.activeElement;
  while (active && active.shadowRoot && active.shadowRoot.activeElement) active = active.shadowRoot.activeElement;
  if (active && (active.tagName === 'TEXTAREA' || active.tagName === 'INPUT') && typeof active.selectionStart === 'number') {
    if (active.type === 'password') return { text: '', html: '' };
    return { text: active.value.slice(active.selectionStart, active.selectionEnd), html: '' };
  }
  const selection = window.getSelection();
  if (!selection || selection.rangeCount === 0) return { text: '', html: '' };
  const holder = document.createElement('div');
  for (let index = 0; index < selection.rangeCount; index += 1) holder.appendChild(selection.getRangeAt(index).cloneContents());
  return { text: selection.toString(), html: holder.innerHTML };
})()";

/// The media type of a file, from its extension; `application/octet-stream` when the extension says nothing known.
#[must_use]
pub fn media_type(file: &Path) -> &'static str {
    let extension = file
        .extension()
        .and_then(|extension| extension.to_str())
        .map(str::to_lowercase)
        .unwrap_or_default();
    match extension.as_str() {
        "png" => "image/png",
        "jpg" | "jpeg" => "image/jpeg",
        "gif" => "image/gif",
        "webp" => "image/webp",
        "bmp" => "image/bmp",
        "svg" => "image/svg+xml",
        "pdf" => "application/pdf",
        "txt" => "text/plain",
        "md" => "text/markdown",
        "csv" => "text/csv",
        "json" => "application/json",
        "html" => "text/html",
        "zip" => "application/zip",
        _ => "application/octet-stream",
    }
}

/// The files of a paste read for the page, in order, up to [`LARGEST_PASTE`] bytes in all, as the script takes them; a path that is not an absolute path to a readable file is left out.
#[must_use]
pub fn read_files(paths: &[String]) -> Vec<Value> {
    let mut files = Vec::new();
    let mut total = 0_u64;
    for text in paths {
        let path = Path::new(text);
        if !path.is_absolute() {
            continue;
        }
        let Ok(metadata) = std::fs::metadata(path) else {
            continue;
        };
        if !metadata.is_file() || total + metadata.len() > LARGEST_PASTE {
            continue;
        }
        let Ok(bytes) = std::fs::read(path) else {
            continue;
        };
        total += metadata.len();
        let name = path
            .file_name()
            .and_then(|name| name.to_str())
            .unwrap_or_default();
        files.push(json!({
            "name": name,
            "type": media_type(path),
            "data": STANDARD.encode(bytes),
        }));
    }
    files
}

/// The expression that offers the page a paste of `given`, and says what became of it: `taken` when the page handled the event itself, `html` when the HTML went into the editable region that holds the keyboard, and `text` when the plain text is still to be typed.
#[must_use]
pub fn paste_expression(given: &Value) -> String {
    format!(
        r"(() => {{
  const given = {given};
  let target = document.activeElement || document.body;
  while (target && target.shadowRoot && target.shadowRoot.activeElement) target = target.shadowRoot.activeElement;
  const done = (outcome) => ({{ outcome, text: given.text }});
  if (!target) return done('text');
  const data = new DataTransfer();
  if (given.text) data.setData('text/plain', given.text);
  if (given.html) data.setData('text/html', given.html);
  for (const file of given.files) {{
    const bytes = Uint8Array.from(atob(file.data), (c) => c.charCodeAt(0));
    data.items.add(new File([bytes], file.name, {{ type: file.type }}));
  }}
  const event = new ClipboardEvent('paste', {{ clipboardData: data, bubbles: true, cancelable: true, composed: true }});
  if (!target.dispatchEvent(event)) return done('taken');
  if (given.html && target.isContentEditable && document.execCommand('insertHTML', false, given.html)) return done('html');
  return done('text');
}})()"
    )
}

/// Reads what is marked in the focused frame of `page` and reports it as copied; for a cut it also deletes what was marked. The answer arrives through [`answered`].
pub fn copy_out(page: u32, cut: bool) {
    let kind = if cut { "cut" } else { "copy" };
    embed::execute_script(
        engine::id(page),
        ScriptFrame::Focused,
        &scripts::answering(kind, SELECTION),
    );
}

/// Pastes what the window's clipboard held into `page`: plain text is typed, and anything richer is offered to the focused frame as a paste event, which types the text when the page does not take it.
pub fn paste(page: u32, text: &str, html: Option<&str>, files: &[String]) {
    let html = html.unwrap_or_default();
    let files = read_files(files);
    if html.is_empty() && files.is_empty() {
        embed::commit_text(engine::id(page), text);
        return;
    }
    let given = json!({ "text": text, "html": html, "files": files });
    embed::execute_script(
        engine::id(page),
        ScriptFrame::Focused,
        &scripts::answering("paste", &paste_expression(&given)),
    );
}

/// Carries out an editing command on `page`: a copy or cut is reported to the window, any other goes to the engine.
pub fn edit(page: u32, command: EditCommand) {
    match command {
        EditCommand::Copy => copy_out(page, false),
        EditCommand::Cut => copy_out(page, true),
        other => embed::edit(engine::id(page), other),
    }
}

/// Handles an answer of a script this module started; returns whether it was one.
pub fn answered(reporter: &Reporter, page: u32, kind: &str, value: &Value) -> bool {
    match kind {
        "copy" | "cut" => {
            let text = value["text"].as_str().unwrap_or_default();
            if text.is_empty() {
                return true;
            }
            reporter.send(&Event::Copied {
                page,
                text: text.to_string(),
                html: value["html"].as_str().unwrap_or_default().to_string(),
            });
            if kind == "cut" {
                embed::edit(engine::id(page), EditCommand::Delete);
            }
            true
        }
        "paste" => {
            let text = value["text"].as_str().unwrap_or_default();
            if value["outcome"] == "text" && !text.is_empty() {
                embed::commit_text(engine::id(page), text);
            }
            true
        }
        _ => false,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Media types come from the extension in any case, and unknown ones are binary.
    #[test]
    fn media_types_follow_the_extension() {
        assert_eq!(media_type(Path::new("/a/b.PNG")), "image/png");
        assert_eq!(
            media_type(Path::new("/a/b.xyz")),
            "application/octet-stream"
        );
        assert_eq!(media_type(Path::new("/a/b")), "application/octet-stream");
    }

    /// Relative paths and missing files are left out of a paste.
    #[test]
    fn unreadable_files_are_left_out() {
        let files = read_files(&["relative.png".to_string(), "/no/such/file".to_string()]);
        assert!(files.is_empty());
    }
}
