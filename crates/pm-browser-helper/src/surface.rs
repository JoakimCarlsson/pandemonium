//! The two files a page paints into, written in turn, in the format of `pm_browser::surface`.
//!
//! Paint number `n` goes into file `n % 2`. Each file keeps the rows it still
//! lacks, because the two take turns: a paint writes the rows it changed joined
//! with those the other file's paints changed since this one was last written.
//! A paint of another size opens a new pair of files and retires the old pair,
//! which is removed after [`RETIRE_AFTER`] so the window can still map it.

use std::io;
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use hermit_engine::embed::DirtyRect;
use pm_browser::surface::SurfaceWriter;

/// How long files of an earlier size are kept after newer ones are announced.
pub const RETIRE_AFTER: Duration = Duration::from_millis(2000);

/// A band of whole rows of a picture.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct Rows {
    /// The first row in the band.
    top: usize,
    /// The row just past the band.
    bottom: usize,
}

impl Rows {
    /// The smallest band holding both `self` and `other`.
    fn join(self, other: Rows) -> Rows {
        Rows {
            top: self.top.min(other.top),
            bottom: self.bottom.max(other.bottom),
        }
    }
}

/// The open pair of files.
struct Files {
    /// Where the two files are.
    paths: [PathBuf; 2],
    /// The mapped files.
    writers: [SurfaceWriter; 2],
    /// The rows each file still lacks.
    pending: [Option<Rows>; 2],
}

/// A pair of files that was replaced and waits to be removed.
struct Retired {
    /// Where the two files are.
    paths: [PathBuf; 2],
    /// When they were replaced.
    at: Instant,
}

/// A new pair of files the window must be told about.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Opened {
    /// Width in pixels.
    pub width: u32,
    /// Height in pixels.
    pub height: u32,
    /// The two files.
    pub paths: [String; 2],
}

/// What one paint came to.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Written {
    /// The new pair of files this paint went into, when it opened one.
    pub opened: Option<Opened>,
    /// Which of the two files holds the picture.
    pub buffer: u8,
    /// How many paints the page has made.
    pub generation: u64,
    /// The part of the picture this paint changed: left, top, width and height in device pixels.
    pub dirty: [u32; 4],
}

/// The pair of files a page paints into.
pub struct Surface {
    /// The folder the window and the helper share.
    folder: PathBuf,
    /// The page the files belong to.
    page: u32,
    /// The open files.
    files: Option<Files>,
    /// Files of earlier sizes.
    retired: Vec<Retired>,
    /// The size of a picture in the open files, in pixels.
    size: (u32, u32),
    /// How many pictures were written.
    generation: u64,
}

/// The band of rows that `dirty` covers in a picture `height` rows tall; the whole picture when `dirty` is empty.
fn dirty_rows(dirty: &[DirtyRect], height: u32) -> Rows {
    let whole = Rows {
        top: 0,
        bottom: height as usize,
    };
    dirty
        .iter()
        .map(|rect| Rows {
            top: (rect.y.min(height)) as usize,
            bottom: (rect.y.saturating_add(rect.height).min(height)) as usize,
        })
        .reduce(Rows::join)
        .unwrap_or(whole)
}

/// The smallest rectangle holding every rectangle of `dirty`, as left, top, width and height; the whole picture when `dirty` is empty.
fn dirty_bounds(dirty: &[DirtyRect], width: u32, height: u32) -> [u32; 4] {
    let bounds = dirty.iter().fold(None, |held: Option<[u32; 4]>, rect| {
        let (left, top) = (rect.x.min(width), rect.y.min(height));
        let right = rect.x.saturating_add(rect.width).min(width);
        let bottom = rect.y.saturating_add(rect.height).min(height);
        Some(match held {
            None => [left, top, right, bottom],
            Some([l, t, r, b]) => [l.min(left), t.min(top), r.max(right), b.max(bottom)],
        })
    });
    match bounds {
        Some([left, top, right, bottom]) => [left, top, right - left, bottom - top],
        None => [0, 0, width, height],
    }
}

impl Surface {
    /// A surface in `folder` for `page`; no file exists until the first paint.
    pub fn new(folder: &Path, page: u32) -> Self {
        Self {
            folder: folder.to_path_buf(),
            page,
            files: None,
            retired: Vec::new(),
            size: (0, 0),
            generation: 0,
        }
    }

    /// Writes a painted picture, `width` by `height` BGRA pixels without padding, into the next file.
    ///
    /// Only the rows that changed go in: the rows of `dirty` joined with those of
    /// the paint before, since the two files take turns. A picture of another
    /// size than the last opens a new pair of files first.
    ///
    /// # Errors
    ///
    /// Returns the I/O error when a file cannot be created.
    pub fn write(
        &mut self,
        bgra: &[u8],
        width: u32,
        height: u32,
        dirty: &[DirtyRect],
    ) -> io::Result<Written> {
        let needed = width as usize * height as usize * 4;
        if width == 0 || height == 0 || bgra.len() < needed {
            return Err(io::Error::new(
                io::ErrorKind::InvalidInput,
                "a paint without pixels",
            ));
        }
        let mut opened = None;
        if self.files.is_none() || self.size != (width, height) {
            opened = Some(self.open(width, height)?);
        }
        self.sweep(false);
        let changed = dirty_rows(dirty, height);
        let files = self.files.as_mut().expect("files were opened above");
        for pending in &mut files.pending {
            *pending = Some(pending.map_or(changed, |held| held.join(changed)));
        }
        self.generation += 1;
        let buffer = (self.generation % 2) as usize;
        let rows = files.pending[buffer].take();
        let row_bytes = width as usize * 4;
        let (top, bottom) = rows.map_or((0, 0), |rows| (rows.top, rows.bottom));
        files.writers[buffer].write_rows(bgra, row_bytes, top, bottom);
        Ok(Written {
            opened,
            buffer: buffer as u8,
            generation: self.generation,
            dirty: dirty_bounds(dirty, width, height),
        })
    }

    /// Opens two files for pictures `width` by `height`, retiring the pair before.
    fn open(&mut self, width: u32, height: u32) -> io::Result<Opened> {
        self.retire();
        self.sweep(false);
        let millis = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map_or(0, |since| since.as_millis());
        let stamp = format!(
            "{}-{width}x{height}-{millis}-{}",
            self.page, self.generation
        );
        let paths = [0, 1].map(|index| self.folder.join(format!("page-{stamp}-{index}.rgba")));
        let first = SurfaceWriter::create(&paths[0], width, height)?;
        let second = match SurfaceWriter::create(&paths[1], width, height) {
            Ok(second) => second,
            Err(error) => {
                let _ = std::fs::remove_file(&paths[0]);
                return Err(error);
            }
        };
        let whole = Rows {
            top: 0,
            bottom: height as usize,
        };
        let announced = paths.clone().map(|path| path.display().to_string());
        self.files = Some(Files {
            paths,
            writers: [first, second],
            pending: [Some(whole), Some(whole)],
        });
        self.size = (width, height);
        Ok(Opened {
            width,
            height,
            paths: announced,
        })
    }

    /// Unmaps the open files and keeps their names to remove later, since the window may still be
    /// mapping them for pictures it was told of before newer files were announced.
    fn retire(&mut self) {
        if let Some(files) = self.files.take() {
            self.retired.push(Retired {
                paths: files.paths,
                at: Instant::now(),
            });
        }
    }

    /// Removes the retired files that have waited [`RETIRE_AFTER`], or all of them when `all` is set.
    fn sweep(&mut self, all: bool) {
        self.retired.retain(|entry| {
            if !all && entry.at.elapsed() < RETIRE_AFTER {
                return true;
            }
            for path in &entry.paths {
                let _ = std::fs::remove_file(path);
            }
            false
        });
    }

    /// Removes the open files and every retired pair.
    pub fn close(&mut self) {
        self.retire();
        self.sweep(true);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use pm_browser::surface::SurfaceReader;

    /// A scratch folder of its own under the repository's ignored `build/`.
    fn scratch(name: &str) -> PathBuf {
        let folder = Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../../build/pm-browser-helper-tests")
            .join(name);
        let _ = std::fs::remove_dir_all(&folder);
        std::fs::create_dir_all(&folder).expect("scratch folder");
        folder
    }

    /// A picture of one colour.
    fn picture(width: u32, height: u32, byte: u8) -> Vec<u8> {
        vec![byte; width as usize * height as usize * 4]
    }

    /// Reads the pixels of the file at `path`, which holds pictures `width` by `height`.
    fn read(path: &str, width: u32, height: u32) -> Vec<u8> {
        let reader = SurfaceReader::open(Path::new(path), width, height).expect("open");
        let mut out = vec![0; reader.len()];
        assert!(reader.read_into(&mut out));
        out
    }

    /// Paints alternate between the files; each file takes the rows that changed since it was last written, joined with its own.
    #[test]
    fn paints_alternate_and_write_only_dirty_rows() {
        let folder = scratch("alternate");
        let mut surface = Surface::new(&folder, 7);
        let first = surface
            .write(&picture(2, 4, 1), 2, 4, &[])
            .expect("first paint");
        let opened = first.opened.expect("files opened");
        assert_eq!((opened.width, opened.height), (2, 4));
        assert_eq!((first.buffer, first.generation), (1, 1));
        assert_eq!(first.dirty, [0, 0, 2, 4]);
        let row = |y| {
            [DirtyRect {
                x: 0,
                y,
                width: 2,
                height: 1,
            }]
        };
        let second = surface
            .write(&picture(2, 4, 2), 2, 4, &row(2))
            .expect("second paint");
        assert!(second.opened.is_none());
        assert_eq!((second.buffer, second.generation), (0, 2));
        assert_eq!(second.dirty, [0, 2, 2, 1]);
        assert!(read(&opened.paths[0], 2, 4).iter().all(|byte| *byte == 2));
        let third = surface
            .write(&picture(2, 4, 3), 2, 4, &row(0))
            .expect("third paint");
        assert_eq!((third.buffer, third.generation), (1, 3));
        let held = read(&opened.paths[1], 2, 4);
        assert!(held[..24].iter().all(|byte| *byte == 3));
        assert!(held[24..].iter().all(|byte| *byte == 1));
        let _ = std::fs::remove_dir_all(folder);
    }

    /// A paint of another size opens a new pair and keeps the old one until it is swept.
    #[test]
    fn a_new_size_opens_a_new_pair() {
        let folder = scratch("resize");
        let mut surface = Surface::new(&folder, 1);
        let first = surface.write(&picture(2, 2, 1), 2, 2, &[]).expect("paint");
        let old = first.opened.expect("opened").paths;
        let second = surface.write(&picture(3, 3, 1), 3, 3, &[]).expect("paint");
        let new = second.opened.expect("opened").paths;
        assert_ne!(old, new);
        assert!(Path::new(&old[0]).exists());
        surface.close();
        assert!(!Path::new(&old[0]).exists());
        assert!(!Path::new(&new[1]).exists());
        let _ = std::fs::remove_dir_all(folder);
    }

    /// A paint shorter than its size is refused.
    #[test]
    fn a_short_paint_is_refused() {
        let folder = scratch("short");
        let mut surface = Surface::new(&folder, 1);
        assert!(surface.write(&[0; 4], 2, 2, &[]).is_err());
        let _ = std::fs::remove_dir_all(folder);
    }
}
