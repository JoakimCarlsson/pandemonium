//! Downloads of pages: saved into the reader's Downloads folder under a safe, unused name, reported as they go, and shown or opened on request.
//!
//! Everything here runs on the engine's UI thread.

use std::cell::{Cell, RefCell};
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::time::{Duration, Instant};

use hermit_engine::embed::{
    self, DownloadDecision, DownloadStart, DownloadState, DownloadStatus, ScriptFrame,
};
use pm_browser::chrome::{DownloadItem, DownloadProgress, PageReport};
use serde_json::Value;

use crate::control::Reporter;
use crate::{engine, scripts};

/// The least time between two reports of a download that is running.
const PROGRESS_EVERY: Duration = Duration::from_millis(250);

/// The numbers of saved pages start here, above every number the engine gives a download.
const SAVED_PAGE_FIRST: u64 = 1 << 32;

/// The most characters of a file name.
const NAME_LIMIT: usize = 120;

/// The script that reads a page as a document that still finds its pictures and styles when opened from a file.
const SNAPSHOT: &str = "(() => { const root = document.documentElement.cloneNode(true); const head = root.querySelector('head'); if (head && !root.querySelector('base')) { const base = document.createElement('base'); base.href = location.href; head.insertBefore(base, head.firstChild); } return { title: document.title, html: '<!doctype html>\\n' + root.outerHTML }; })()";

/// A download this run of the helper started.
struct Saving {
    /// The window's page number.
    page: u32,
    /// Where the file is saved.
    target: PathBuf,
    /// The name it is saved under.
    name: String,
    /// When the window was last told it is running.
    told: Instant,
    /// Whether it finished.
    finished: bool,
}

/// The environment variable that, when set, keeps the helper from opening files and folders with the system's opener.
pub const NO_OPEN_VARIABLE: &str = "PANDEMONIUM_BROWSER_NO_OPEN";

thread_local! {
    /// The downloads by number.
    static SAVING: RefCell<HashMap<u64, Saving>> = RefCell::new(HashMap::new());
    /// The number of the next saved page.
    static NEXT_PAGE: Cell<u64> = const { Cell::new(SAVED_PAGE_FIRST) };
}

/// The folder downloads go into: the one `XDG_DOWNLOAD_DIR` names, or `Downloads` in the home folder.
#[must_use]
pub fn folder() -> PathBuf {
    if let Some(named) = std::env::var_os("XDG_DOWNLOAD_DIR").filter(|value| !value.is_empty()) {
        return PathBuf::from(named);
    }
    let home = std::env::var_os("HOME").map_or_else(|| PathBuf::from("."), PathBuf::from);
    home.join("Downloads")
}

/// `raw` as a file name that is safe on every system: no folders, no control or reserved characters, no leading or trailing dots and spaces, at most [`NAME_LIMIT`] characters, never empty.
#[must_use]
pub fn safe_name(raw: &str) -> String {
    let base = raw.rsplit(['/', '\\']).next().unwrap_or_default();
    let cleaned: String = base
        .chars()
        .map(|c| {
            if c.is_control() || "<>:\"|?*".contains(c) {
                '_'
            } else {
                c
            }
        })
        .collect();
    let mut name = cleaned
        .trim_matches(|c: char| c.is_whitespace() || c == '.')
        .to_string();
    let stem = name.split('.').next().unwrap_or_default().to_lowercase();
    let reserved = matches!(stem.as_str(), "con" | "prn" | "aux" | "nul")
        || ["com", "lpt"].iter().any(|prefix| {
            stem.strip_prefix(prefix)
                .is_some_and(|rest| rest.len() == 1 && rest.chars().all(|c| c.is_ascii_digit()))
        });
    if reserved {
        name.insert(0, '_');
    }
    if name.chars().count() > NAME_LIMIT {
        let extension: String = Path::new(&name)
            .extension()
            .map(|extension| format!(".{}", extension.to_string_lossy()))
            .unwrap_or_default()
            .chars()
            .take(20)
            .collect();
        let kept = NAME_LIMIT - extension.chars().count();
        name = name.chars().take(kept).collect::<String>() + &extension;
    }
    if name.is_empty() {
        "download".to_string()
    } else {
        name
    }
}

/// The first name in `folder` that is not taken, `name`, then `stem (1).ext`, `stem (2).ext` and so on; the folder is made when missing.
///
/// # Errors
///
/// Returns the I/O error when the folder cannot be made, or an error when a thousand names are taken.
pub fn reserve(folder: &Path, name: &str) -> std::io::Result<PathBuf> {
    std::fs::create_dir_all(folder)?;
    let path = Path::new(name);
    let extension = path
        .extension()
        .map(|extension| format!(".{}", extension.to_string_lossy()))
        .unwrap_or_default();
    let stem = name.strip_suffix(extension.as_str()).unwrap_or(name);
    let taken = |candidate: &Path| {
        candidate.exists()
            || SAVING.with(|saving| {
                saving
                    .borrow()
                    .values()
                    .any(|held| held.target == candidate)
            })
    };
    for n in 0..1000 {
        let candidate = folder.join(if n == 0 {
            name.to_string()
        } else {
            format!("{stem} ({n}){extension}")
        });
        if !taken(&candidate) {
            return Ok(candidate);
        }
    }
    Err(std::io::Error::other("no free file name"))
}

/// Tells the window how download `id` stands.
fn report(
    reporter: &Reporter,
    id: u64,
    saving: &Saving,
    progress: DownloadProgress,
    received: u64,
    total: u64,
) {
    reporter.chrome(
        saving.page,
        PageReport::Download(Box::new(DownloadItem {
            id,
            name: saving.name.clone(),
            received,
            total,
            progress,
        })),
    );
}

/// Chooses where the download `start` of `page` is saved and tells the window it runs; refuses it when no file can be made.
pub fn started(reporter: &Reporter, page: u32, start: &DownloadStart) -> DownloadDecision {
    let id = u64::from(start.id);
    let wanted = safe_name(&start.suggested_name);
    let Ok(target) = reserve(&folder(), &wanted) else {
        let failed = Saving {
            page,
            target: PathBuf::new(),
            name: wanted,
            told: Instant::now(),
            finished: false,
        };
        report(reporter, id, &failed, DownloadProgress::Failed, 0, 0);
        return DownloadDecision::Cancel;
    };
    let name = target
        .file_name()
        .map(|name| name.to_string_lossy().into_owned())
        .unwrap_or(wanted);
    let saving = Saving {
        page,
        target: target.clone(),
        name,
        told: Instant::now(),
        finished: false,
    };
    report(
        reporter,
        id,
        &saving,
        DownloadProgress::Running,
        0,
        start.total,
    );
    SAVING.with(|held| held.borrow_mut().insert(id, saving));
    DownloadDecision::Save(target)
}

/// Tells the window how far download `status` got, at most as often as [`PROGRESS_EVERY`] while it runs.
pub fn progressed(reporter: &Reporter, status: &DownloadStatus) {
    let id = u64::from(status.id);
    SAVING.with(|held| {
        let mut held = held.borrow_mut();
        let Some(saving) = held.get_mut(&id) else {
            return;
        };
        let progress = match status.state {
            DownloadState::Running => {
                if saving.told.elapsed() < PROGRESS_EVERY {
                    return;
                }
                saving.told = Instant::now();
                DownloadProgress::Running
            }
            DownloadState::Complete => {
                saving.finished = true;
                DownloadProgress::Finished
            }
            DownloadState::Cancelled => DownloadProgress::Cancelled,
            DownloadState::Interrupted => DownloadProgress::Failed,
        };
        if matches!(
            progress,
            DownloadProgress::Cancelled | DownloadProgress::Failed
        ) {
            let _ = std::fs::remove_file(&saving.target);
        }
        report(
            reporter,
            id,
            saving,
            progress,
            status.received,
            status.total,
        );
    });
}

/// Stops download `id`.
pub fn cancel(id: u64) {
    if let Ok(id) = u32::try_from(id) {
        embed::cancel_download(id);
    }
}

/// Opens `path` with the system's opener, or does nothing when the environment variable named by [`NO_OPEN_VARIABLE`] is set.
pub fn open_path(path: &Path) {
    if std::env::var_os(NO_OPEN_VARIABLE).is_some() {
        return;
    }
    let _ = Command::new("xdg-open")
        .arg(path)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn();
}

/// Shows the file of the finished download `id` in the system's file manager, or opens it when `open` is set.
pub fn show(id: u64, open: bool) {
    let target = SAVING.with(|held| {
        held.borrow()
            .get(&id)
            .filter(|saving| saving.finished && saving.target.exists())
            .map(|saving| saving.target.clone())
    });
    let Some(target) = target else { return };
    let shown = if open {
        Some(target)
    } else {
        target.parent().map(Path::to_path_buf)
    };
    if let Some(shown) = shown {
        open_path(&shown);
    }
}

/// Downloads `url` through the browser of `page`.
pub fn save_link(page: u32, url: &str) {
    embed::start_download(engine::id(page), url);
}

/// Starts saving the document of `page`; the answer arrives at [`answered`].
pub fn save_page(page: u32) {
    embed::execute_script(
        engine::id(page),
        ScriptFrame::Main,
        &scripts::answering("save-page", SNAPSHOT),
    );
}

/// Handles the answer of a script this module started; returns whether it was one.
pub fn answered(reporter: &Reporter, page: u32, kind: &str, value: &Value) -> bool {
    if kind != "save-page" {
        return false;
    }
    let id = NEXT_PAGE.with(|next| next.replace(next.get() + 1));
    let html = value["html"].as_str().unwrap_or_default();
    let title = value["title"].as_str().unwrap_or_default().trim();
    let wanted = safe_name(&format!(
        "{}.html",
        if title.is_empty() { "page" } else { title }
    ));
    let saving = reserve(&folder(), &wanted).ok().map(|target| Saving {
        page,
        name: target
            .file_name()
            .map(|name| name.to_string_lossy().into_owned())
            .unwrap_or_else(|| wanted.clone()),
        target,
        told: Instant::now(),
        finished: false,
    });
    let Some(mut saving) = saving.filter(|_| !html.is_empty()) else {
        let failed = Saving {
            page,
            target: PathBuf::new(),
            name: wanted,
            told: Instant::now(),
            finished: false,
        };
        report(reporter, id, &failed, DownloadProgress::Failed, 0, 0);
        return true;
    };
    report(reporter, id, &saving, DownloadProgress::Running, 0, 0);
    let written = std::fs::write(&saving.target, html.as_bytes());
    let size = u64::try_from(html.len()).unwrap_or(0);
    if written.is_ok() {
        saving.finished = true;
        report(
            reporter,
            id,
            &saving,
            DownloadProgress::Finished,
            size,
            size,
        );
    } else {
        let _ = std::fs::remove_file(&saving.target);
        report(reporter, id, &saving, DownloadProgress::Failed, 0, 0);
    }
    SAVING.with(|held| held.borrow_mut().insert(id, saving));
    true
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Folders, control characters and reserved names do not survive into a file name.
    #[test]
    fn names_are_safe() {
        assert_eq!(safe_name("../../etc/passwd"), "passwd");
        assert_eq!(safe_name("a<b>:c.txt"), "a_b__c.txt");
        assert_eq!(safe_name("  ..hidden. "), "hidden");
        assert_eq!(safe_name("con.txt"), "_con.txt");
        assert_eq!(safe_name("COM1"), "_COM1");
        assert_eq!(safe_name(""), "download");
        assert_eq!(safe_name("..."), "download");
    }

    /// A long name is cut but keeps its extension.
    #[test]
    fn long_names_keep_their_extension() {
        let name = safe_name(&format!("{}.pdf", "a".repeat(300)));
        assert_eq!(name.chars().count(), NAME_LIMIT);
        assert!(name.ends_with(".pdf"));
    }

    /// A taken name is numbered and a free one is used as it is.
    #[test]
    fn taken_names_are_numbered() {
        let folder = Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../../build")
            .join(format!("helper-reserve-{}", std::process::id()));
        std::fs::create_dir_all(&folder).unwrap();
        assert_eq!(reserve(&folder, "a.bin").unwrap(), folder.join("a.bin"));
        std::fs::write(folder.join("a.bin"), b"x").unwrap();
        assert_eq!(reserve(&folder, "a.bin").unwrap(), folder.join("a (1).bin"));
        std::fs::remove_dir_all(&folder).unwrap();
    }
}
