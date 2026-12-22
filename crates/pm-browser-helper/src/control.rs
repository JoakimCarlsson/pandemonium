//! The control connection to the window: the handshake, reports out and requests in.

use std::io::{self, BufRead, BufReader, Write};
use std::net::TcpStream;
use std::sync::{Arc, Mutex};

use pm_browser::chrome::PageReport;
use pm_browser::wire::{Event, Request, line};

/// Whether the line `bytes` is an event about a page that no tab shows.
fn concerns_headless(bytes: &[u8]) -> bool {
    let Ok(parsed) = serde_json::from_slice::<serde_json::Value>(bytes) else {
        return false;
    };
    parsed
        .as_object()
        .and_then(|event| event.values().next())
        .and_then(|fields| fields.get("page"))
        .and_then(serde_json::Value::as_u64)
        .and_then(|page| u32::try_from(page).ok())
        .is_some_and(crate::agent_pages::is_headless)
}

/// Sends reports to the window; cheap to clone, usable from any thread.
#[derive(Clone)]
pub struct Reporter {
    /// The connection, written one whole line at a time.
    stream: Arc<Mutex<TcpStream>>,
}

impl Reporter {
    /// Sends `event` as one line, unless it concerns a page no tab shows, which the window does not know. A broken connection is not an error here: the reader side notices it and the helper exits.
    pub fn send(&self, event: &Event) {
        let bytes = line(event);
        if crate::agent_pages::any_headless() && concerns_headless(&bytes) {
            return;
        }
        if let Ok(mut stream) = self.stream.lock() {
            let _ = stream.write_all(&bytes);
        }
    }

    /// Sends `report`, which concerns `page`, for the pane around the page to show.
    pub fn chrome(&self, page: u32, report: PageReport) {
        self.send(&Event::Chrome { page, report });
    }
}

/// Connects to the window at `address` and proves who the helper is by sending `token` as the first line.
///
/// # Errors
///
/// Returns the I/O error when the connection or the first write fails.
pub fn connect(address: &str, token: &str) -> io::Result<(Reporter, BufReader<TcpStream>)> {
    let stream = TcpStream::connect(address)?;
    stream.set_nodelay(true)?;
    let reader = BufReader::new(stream.try_clone()?);
    let reporter = Reporter {
        stream: Arc::new(Mutex::new(stream)),
    };
    if let Ok(mut stream) = reporter.stream.lock() {
        stream.write_all(format!("{token}\n").as_bytes())?;
    }
    Ok((reporter, reader))
}

/// Reads requests from `reader` until the connection ends, handing each to `handle`.
/// Lines that are blank or not a request are skipped. Returns when the window hangs up.
pub fn read_requests(reader: impl BufRead, mut handle: impl FnMut(Request)) {
    for text in reader.lines() {
        let Ok(text) = text else { return };
        if text.trim().is_empty() {
            continue;
        }
        match serde_json::from_str::<Request>(&text) {
            Ok(request) => handle(request),
            Err(error) => eprintln!("pandemonium-browser: unknown request: {error}"),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Requests are parsed line by line; blank and unknown lines are skipped.
    #[test]
    fn requests_are_read_per_line() {
        let text = "\"Shutdown\"\n\n{\"Nonsense\":{}}\n{\"Back\":{\"page\":3}}\n";
        let mut seen = Vec::new();
        read_requests(text.as_bytes(), |request| seen.push(request));
        assert_eq!(seen.len(), 2);
        assert!(matches!(seen[0], Request::Shutdown));
        assert!(matches!(seen[1], Request::Back { page: 3 }));
    }
}
