//! Finding the web page that a program started in a shell serves: the address it prints and the port it listens on. The port is never sent a request.

use std::collections::BTreeSet;

/// How many bytes of a line that has not ended are kept for the next output.
const PENDING: usize = 4 * 1024;

/// A web page a shell's program says it serves.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Found {
    /// The address, which is the page at the root of a local port.
    pub(crate) url: String,
    /// The port.
    pub(crate) port: u16,
}

/// Takes the text out of what a shell printed: the escape sequences that colour and move the cursor go, and the lines are told apart by line feeds only.
pub(crate) fn plain_text(bytes: &[u8]) -> String {
    let text = String::from_utf8_lossy(bytes);
    let mut plain = String::with_capacity(text.len());
    let mut chars = text.chars().peekable();
    while let Some(c) = chars.next() {
        match c {
            '\u{1b}' => match chars.next() {
                Some('[') => {
                    for next in chars.by_ref() {
                        if ('\u{40}'..='\u{7e}').contains(&next) {
                            break;
                        }
                    }
                }
                Some(']') => {
                    while let Some(next) = chars.next() {
                        if next == '\u{7}' {
                            break;
                        }
                        if next == '\u{1b}' {
                            chars.next();
                            break;
                        }
                    }
                }
                _ => {}
            },
            '\r' => {
                if chars.peek() != Some(&'\n') {
                    plain.push('\n');
                }
            }
            c => plain.push(c),
        }
    }
    plain
}

/// The page `line` says is served, when it holds a bare address of a local port, such as `Local: http://localhost:5173/`; an address with a path, a query, a login or another machine is not one.
pub(crate) fn found_in(line: &str) -> Option<Found> {
    let start = line.find("http://")?;
    let word = line[start..]
        .split(char::is_whitespace)
        .next()?
        .trim_end_matches([')', ']', ',', '.', ';', '\'', '"']);
    let rest = word.strip_prefix("http://")?;
    let (authority, path) = match rest.find('/') {
        Some(cut) => (&rest[..cut], &rest[cut..]),
        None => (rest, ""),
    };
    if !(path.is_empty() || path == "/") || authority.contains('@') {
        return None;
    }
    let (host, port) = authority.rsplit_once(':')?;
    let port: u16 = port.parse().ok().filter(|port| *port != 0)?;
    if !matches!(
        host,
        "localhost" | "127.0.0.1" | "0.0.0.0" | "[::1]" | "[::]"
    ) {
        return None;
    }
    Some(Found {
        url: format!("http://localhost:{port}/"),
        port,
    })
}

/// Adds `data`, what a shell printed, to the text `pending` that has not ended its line yet, and returns the page the last line that ended says is served, if any.
pub(crate) fn scan(pending: &mut String, data: &[u8]) -> Option<Found> {
    pending.push_str(&plain_text(data));
    let found = pending.rfind('\n').and_then(|end| {
        let found = pending[..end].lines().rev().find_map(found_in);
        pending.drain(..=end);
        found
    });
    if pending.len() > PENDING {
        let mut cut = pending.len() - PENDING;
        while !pending.is_char_boundary(cut) {
            cut += 1;
        }
        pending.drain(..cut);
    }
    found
}

/// The ports something on this machine listens on, or nothing when the system cannot say.
pub(crate) fn listening_ports() -> Option<BTreeSet<u16>> {
    if cfg!(target_os = "linux") {
        let mut ports = BTreeSet::new();
        let mut read = false;
        for table in ["/proc/net/tcp", "/proc/net/tcp6"] {
            if let Ok(text) = std::fs::read_to_string(table) {
                read = true;
                ports.extend(proc_ports(&text));
            }
        }
        return read.then_some(ports);
    }
    let output = std::process::Command::new("lsof")
        .args(["-nP", "-iTCP", "-sTCP:LISTEN", "-Fn"])
        .output()
        .ok()
        .filter(|output| output.status.success())?;
    Some(lsof_ports(&String::from_utf8_lossy(&output.stdout)))
}

/// The ports a table of `/proc/net/tcp` lists as listening.
fn proc_ports(table: &str) -> BTreeSet<u16> {
    table
        .lines()
        .skip(1)
        .filter_map(|row| {
            let mut columns = row.split_whitespace().skip(1);
            let local = columns.next()?;
            let state = columns.nth(1)?;
            if state != "0A" {
                return None;
            }
            u16::from_str_radix(local.rsplit_once(':')?.1, 16).ok()
        })
        .collect()
}

/// The ports `lsof -F n` lists as listening.
fn lsof_ports(text: &str) -> BTreeSet<u16> {
    text.lines()
        .filter_map(|line| line.strip_prefix('n')?.rsplit_once(':')?.1.parse().ok())
        .collect()
}
#[cfg(test)]
mod tests;
