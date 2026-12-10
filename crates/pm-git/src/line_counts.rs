//! How many lines the untracked files of a repository have, counted on several threads and remembered while a file keeps its size and modification time, so a refresh reads only the files that changed.

use std::collections::HashMap;
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::{Mutex, OnceLock};
use std::time::SystemTime;

/// What a file looked like when its lines were counted: its size, when it was last changed, and how many lines it had.
#[derive(Clone, Copy, PartialEq, Eq)]
struct Counted {
    /// How long the file was, in bytes.
    size: u64,
    /// When the file was last changed.
    modified: Option<SystemTime>,
    /// How many lines it had.
    lines: usize,
}

/// The counts remembered for each repository, by its folder, then by file path from it.
type Remembered = HashMap<PathBuf, HashMap<String, Counted>>;

/// The counts remembered since the server started.
fn remembered() -> &'static Mutex<Remembered> {
    static REMEMBERED: OnceLock<Mutex<Remembered>> = OnceLock::new();
    REMEMBERED.get_or_init(Mutex::default)
}

/// How many lines each of `paths`, files of the repository at `directory` given from it, has, in their order; a file that is not text, or cannot be read, has none.
///
/// Files whose size and modification time match the last count are not read again. What is remembered for the repository afterwards is only `paths`, so files that went away are forgotten.
pub(crate) fn line_counts(directory: &Path, paths: &[&str]) -> Vec<usize> {
    let known = remembered()
        .lock()
        .map(|mut held| held.remove(directory).unwrap_or_default())
        .unwrap_or_default();
    let threads = std::thread::available_parallelism()
        .map_or(1, usize::from)
        .min(paths.len().div_ceil(256))
        .max(1);
    let share = paths.len().div_ceil(threads).max(1);
    let found: Vec<Counted> = std::thread::scope(|scope| {
        let workers: Vec<_> = paths
            .chunks(share)
            .map(|chunk| {
                let known = &known;
                scope.spawn(move || {
                    chunk
                        .iter()
                        .map(|path| counted(directory, path, known.get(*path)))
                        .collect::<Vec<_>>()
                })
            })
            .collect();
        workers
            .into_iter()
            .flat_map(|worker| worker.join().unwrap_or_default())
            .collect()
    });
    let counts = found.iter().map(|held| held.lines).collect();
    let now = paths
        .iter()
        .map(|path| (*path).to_owned())
        .zip(found)
        .collect();
    if let Ok(mut held) = remembered().lock() {
        held.insert(directory.to_owned(), now);
    }
    counts
}

/// The file at `path` from `directory` as it is now, its lines taken from `before`, its last count, when its size and modification time still match it, and read from the file otherwise.
fn counted(directory: &Path, path: &str, before: Option<&Counted>) -> Counted {
    let file = directory.join(path);
    let (size, modified) =
        fs::metadata(&file).map_or((0, None), |meta| (meta.len(), meta.modified().ok()));
    let lines = match before {
        Some(held) if held.size == size && held.modified == modified => held.lines,
        _ => lines_of(&file),
    };
    Counted {
        size,
        modified,
        lines,
    }
}

/// How many lines the file at `path` has, or none when it is not text.
fn lines_of(path: &Path) -> usize {
    let Ok(held) = fs::read(path) else {
        return 0;
    };
    if held.iter().take(8000).any(|byte| *byte == 0) {
        return 0;
    }
    let breaks = held.iter().filter(|byte| **byte == b'\n').count();
    breaks + usize::from(held.last().is_some_and(|last| *last != b'\n'))
}
