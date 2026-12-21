//! The command line the window starts the helper with.

use std::path::PathBuf;

/// What the window tells the helper when it starts it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Args {
    /// The loopback address, `host:port`, the window listens on.
    pub control: String,
    /// The folder the helper paints its shared files into.
    pub surfaces: PathBuf,
    /// The folder the engine keeps its cookies and caches in.
    pub profile: PathBuf,
}

impl Args {
    /// Reads `--control`, `--surfaces` and `--profile` from `arguments`, each followed by its value.
    /// Other arguments are ignored.
    ///
    /// # Errors
    ///
    /// Returns the name of the first flag that is missing or has no value.
    pub fn parse(arguments: impl IntoIterator<Item = String>) -> Result<Self, String> {
        let arguments: Vec<String> = arguments.into_iter().collect();
        let value = |flag: &str| {
            arguments
                .iter()
                .position(|argument| argument == flag)
                .and_then(|at| arguments.get(at + 1))
                .cloned()
                .ok_or_else(|| format!("{flag} is missing"))
        };
        Ok(Self {
            control: value("--control")?,
            surfaces: PathBuf::from(value("--surfaces")?),
            profile: PathBuf::from(value("--profile")?),
        })
    }
}

/// The environment variable that adds engine switches for diagnosis and tests.
pub const SWITCHES_VARIABLE: &str = "PANDEMONIUM_BROWSER_SWITCHES";

/// The environment variable that, when set to anything but `0` or nothing, lets the helper serve developer tools: the engine then listens for its DevTools frontend on a loopback port of its own.
///
/// Any program of the machine that can reach that port can read and drive every page of the helper, so it is off unless the window asks for it.
pub const DEVTOOLS_VARIABLE: &str = "PANDEMONIUM_BROWSER_DEVTOOLS";

/// Whether `value` of [`DEVTOOLS_VARIABLE`] asks for developer tools.
#[must_use]
pub fn devtools_wanted(value: Option<&str>) -> bool {
    value.is_some_and(|value| !value.is_empty() && value != "0")
}

/// A loopback port nothing listens on, for the engine's DevTools server, or nothing when none can be found.
#[must_use]
pub fn free_port() -> Option<u16> {
    let listener = std::net::TcpListener::bind((std::net::Ipv4Addr::LOCALHOST, 0)).ok()?;
    listener.local_addr().ok().map(|address| address.port())
}

/// The engine switches `text` names: each a name with or without `=value`, separated by semicolons; empty entries are left out.
#[must_use]
pub fn switches_from(text: &str) -> Vec<(String, Option<String>)> {
    text.split(';')
        .map(|entry| entry.trim().trim_start_matches("--"))
        .filter(|entry| !entry.is_empty())
        .map(|entry| match entry.split_once('=') {
            Some((name, value)) => (name.to_string(), Some(value.to_string())),
            None => (entry.to_string(), None),
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Developer tools are asked for by anything but an empty value or `0`.
    #[test]
    fn devtools_are_opt_in() {
        assert!(!devtools_wanted(None));
        assert!(!devtools_wanted(Some("")));
        assert!(!devtools_wanted(Some("0")));
        assert!(devtools_wanted(Some("1")));
    }

    /// A free port is a real, unprivileged one.
    #[test]
    fn a_free_port_is_found() {
        assert!(free_port().is_some_and(|port| port > 1023));
    }

    /// Turns words into owned arguments.
    fn words(words: &[&str]) -> Vec<String> {
        words.iter().map(ToString::to_string).collect()
    }

    /// The three flags are read wherever they stand among others.
    #[test]
    fn flags_are_found_among_others() {
        let args = Args::parse(words(&[
            "--ozone-platform=headless",
            "--control",
            "127.0.0.1:9",
            "--surfaces",
            "/s",
            "--profile",
            "/p",
        ]))
        .expect("parses");
        assert_eq!(args.control, "127.0.0.1:9");
        assert_eq!(args.surfaces, PathBuf::from("/s"));
        assert_eq!(args.profile, PathBuf::from("/p"));
    }

    /// Switches are split on semicolons, so a value may hold spaces.
    #[test]
    fn switches_keep_their_values() {
        assert_eq!(
            switches_from("--host-resolver-rules=MAP *.test 127.0.0.1; mute-audio;"),
            vec![
                (
                    "host-resolver-rules".to_string(),
                    Some("MAP *.test 127.0.0.1".to_string())
                ),
                ("mute-audio".to_string(), None),
            ]
        );
        assert!(switches_from("").is_empty());
    }

    /// A missing flag is named in the error.
    #[test]
    fn a_missing_flag_is_named() {
        let error = Args::parse(words(&["--control", "a:1", "--profile", "/p"])).unwrap_err();
        assert_eq!(error, "--surfaces is missing");
    }
}
