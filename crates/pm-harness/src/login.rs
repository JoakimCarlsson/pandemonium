//! Signing an agent in: the harness runs the login and says which address the reader opens.

use std::path::PathBuf;
use std::time::{Duration, Instant};

use omc_wire::{Command, Event, Opening};

use crate::inprocess::{Harness, Heard};

use crate::agent::Agent;

/// How long a login in a browser has to finish.
const BROWSER: Duration = Duration::from_secs(300);

/// How long the harness has to say it is ready to sign in.
const OPENING: Duration = Duration::from_secs(30);

impl Agent {
    /// Signs the agent in with its credentials kept in `home`, or in the harness's own folder when there is none, opening the login page in the reader's browser and returning once the login is over.
    ///
    /// When the provider signs in with a code entered on a web page, `code` is told the page and the code, so that the reader can be shown them.
    ///
    /// # Errors
    ///
    /// Fails with the reason when the conversation cannot be started, or the login fails.
    pub fn sign_in_in(
        self,
        home: Option<PathBuf>,
        code: &dyn Fn(&str, &str),
    ) -> Result<(), String> {
        let mut harness = Harness::start()?;
        let directory = home
            .clone()
            .or_else(std::env::home_dir)
            .unwrap_or_else(|| ".".into());
        harness.send(&Command::Open(Opening {
            directory,
            home,
            provider: self.provider.to_owned(),
            model: None,
            yolo: false,
            tools: Vec::new(),
            denied: Vec::new(),
            disabled: Vec::new(),
            conversation: None,
            history: None,
            keep: None,
            before: None,
            defaults: Vec::new(),
            languages: false,
            navigation: false,
            exhibits: false,
            files: false,
            terminals: false,
            additional_directories: Vec::new(),
            system_prompt: None,
        }))?;
        harness.send(&Command::Login {
            provider: self.provider.to_owned(),
        })?;
        let deadline = Instant::now() + BROWSER.max(OPENING);
        let mut opening = true;
        while let Some(left) = deadline.checked_duration_since(Instant::now()) {
            let event = match harness.listen(left) {
                Heard::Event(event) => event,
                Heard::Silence => continue,
                Heard::Closed(reason) => return Err(reason),
            };
            match step(&mut opening, event) {
                Step::Wait => {}
                Step::Open(address) => crate::web::open(&address)?,
                Step::Code { url, shown } => {
                    code(&url, &shown);
                    crate::web::open(&url)?;
                }
                Step::Over(outcome) => return outcome,
            }
        }
        Err("the login did not finish in time".to_owned())
    }
}

/// What one event from the harness asks of a sign-in.
#[derive(Debug, Eq, PartialEq)]
enum Step {
    /// Nothing; the sign-in goes on.
    Wait,
    /// The page to open in the reader's browser.
    Open(String),
    /// The page to open and the code to show the reader, who enters it there.
    Code {
        /// The page the code is entered on.
        url: String,
        /// The code.
        shown: String,
    },
    /// The sign-in is over, and how it ended.
    Over(Result<(), String>),
}

/// What `event` asks of a sign-in whose conversation is still being opened while `opening` holds, which the event that ends the opening clears.
///
/// The conversation is opened before the login starts, and an opening that cannot have the stored credentials, such as ones that expired and can no longer be renewed, ends by failing or by saying the reader is signed out. That is what the login is there to mend, so it does not end the sign-in; only a failure after the opening does.
fn step(opening: &mut bool, event: Event) -> Step {
    match event {
        Event::LoginUrl(address) => Step::Open(address),
        Event::LoginCode { url, code } => Step::Code { url, shown: code },
        Event::SignedIn => Step::Over(Ok(())),
        Event::Commands(_) | Event::SignedOut { .. } if *opening => {
            *opening = false;
            Step::Wait
        }
        Event::Failed(reason) => {
            if std::mem::take(opening) {
                Step::Wait
            } else {
                Step::Over(Err(reason))
            }
        }
        _ => Step::Wait,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Stored credentials that can no longer be renewed fail the opening, and the login still runs: its page is opened and its end is the sign-in's.
    #[test]
    fn a_failed_opening_does_not_end_the_sign_in() {
        let mut opening = true;
        let refused = Event::Failed("token endpoint rejected the refresh token".to_owned());
        assert_eq!(step(&mut opening, refused), Step::Wait);
        assert!(!opening);
        let page = "https://example.com/authorize".to_owned();
        assert_eq!(
            step(&mut opening, Event::LoginUrl(page.clone())),
            Step::Open(page)
        );
        assert_eq!(step(&mut opening, Event::SignedIn), Step::Over(Ok(())));
    }

    /// An opening that says the reader is signed out leaves the sign-in running, and a failure after it is the login's own.
    #[test]
    fn a_failure_after_the_opening_ends_the_sign_in() {
        for ending in [
            Event::Commands(Vec::new()),
            Event::SignedOut {
                reason: "not logged in".to_owned(),
                account: None,
            },
        ] {
            let mut opening = true;
            assert_eq!(step(&mut opening, ending), Step::Wait);
            assert!(!opening);
            let reason = "cannot bind port 54545".to_owned();
            assert_eq!(
                step(&mut opening, Event::Failed(reason.clone())),
                Step::Over(Err(reason))
            );
        }
    }
}
