//! `pandemonium-browser`: the browser helper of the window, built on the hermit engine.
//!
//! The window starts it with `--control host:port --surfaces folder --profile
//! folder` and the secret in `PANDEMONIUM_BROWSER_TOKEN`. The helper connects,
//! sends the secret, the features it has and `Ready`, then serves requests
//! until the connection closes. The engine's message loop runs on the main
//! thread; a second thread reads the connection and hands each request to it.
//! The executable is also the engine's own subprocess executable.

mod address;
mod agent_pages;
mod args;
mod blocking;
mod browser_agent;
mod capture;
mod cdp;
mod certificates;
mod chooser;
mod clipboard;
mod console;
mod control;
mod dialogs;
mod dispatch;
mod downloads;
mod engine;
mod inspector;
mod keys;
mod menu;
mod page;
mod partitions;
mod passwords;
mod permissions;
mod pick;
mod popups;
mod printing;
mod reader;
mod render;
mod safety;
mod scripts;
mod sealed;
mod state;
mod surface;
mod tools;
mod zoom;

use std::io::BufReader;
use std::net::TcpStream;
use std::path::PathBuf;
use std::process::ExitCode;
use std::sync::Arc;

use hermit_engine::embed::{self, Config};
use pm_browser::wire::{CONTENT_BLOCKING, Event, PARTITIONS, PASSWORDS, SEALED_PAGES};

use crate::args::{
    Args, DEVTOOLS_VARIABLE, SWITCHES_VARIABLE, devtools_wanted, free_port, switches_from,
};
use crate::control::{Reporter, connect, read_requests};
use crate::dispatch::Dispatcher;

/// The environment variable that holds the secret the window expects first.
const TOKEN_VARIABLE: &str = "PANDEMONIUM_BROWSER_TOKEN";

/// Runs the helper and returns its exit status.
fn main() -> ExitCode {
    if let Some(code) = embed::run_subprocess() {
        return u8::try_from(code).map_or(ExitCode::FAILURE, ExitCode::from);
    }
    let args = match Args::parse(std::env::args().skip(1)) {
        Ok(args) => args,
        Err(error) => {
            eprintln!("pandemonium-browser: {error}");
            return ExitCode::from(2);
        }
    };
    let token = std::env::var(TOKEN_VARIABLE).unwrap_or_default();
    let (reporter, reader) = match connect(&args.control, &token) {
        Ok(connection) => connection,
        Err(error) => {
            eprintln!("pandemonium-browser: cannot reach the window: {error}");
            return ExitCode::FAILURE;
        }
    };
    let mut config = Config::windowless(&args.profile);
    config.switches.push(("no-zygote".to_string(), None));
    let devtools_port = devtools_wanted(std::env::var(DEVTOOLS_VARIABLE).ok().as_deref())
        .then(free_port)
        .flatten();
    if let Some(port) = devtools_port {
        config.remote_debugging_port = port;
        config.switches.push((
            "remote-allow-origins".to_string(),
            Some(format!("http://127.0.0.1:{port}")),
        ));
        inspector::serve_on(port);
    }
    config.switches.extend(switches_from(
        &std::env::var(SWITCHES_VARIABLE).unwrap_or_default(),
    ));
    let serving = reporter.clone();
    let surfaces = args.surfaces.clone();
    let profile = args.profile.clone();
    let started = embed::run(&config, move || serve(&serving, surfaces, profile, reader));
    match started {
        Ok(()) => ExitCode::SUCCESS,
        Err(error) => {
            reporter.send(&Event::Failed {
                message: error.to_string(),
            });
            eprintln!("pandemonium-browser: {error}");
            ExitCode::FAILURE
        }
    }
}

/// Announces the helper to the window and starts reading requests on a thread of their own.
///
/// Runs on the engine's UI thread once the engine is ready. Each request is
/// posted back to that thread; when the connection ends, every page is closed
/// and the message loop stops.
fn serve(reporter: &Reporter, surfaces: PathBuf, profile: PathBuf, reader: BufReader<TcpStream>) {
    reporter.send(&Event::Features {
        features: [PARTITIONS, CONTENT_BLOCKING, SEALED_PAGES, PASSWORDS]
            .map(String::from)
            .to_vec(),
    });
    reporter.send(&Event::Ready);
    let dispatcher = Arc::new(Dispatcher::new(
        reporter.clone(),
        surfaces.clone(),
        profile.clone(),
    ));
    passwords::install(reporter.clone(), profile.clone());
    browser_agent::install(
        Arc::clone(&dispatcher),
        reporter.clone(),
        surfaces,
        &profile,
    );
    std::thread::spawn(move || {
        read_requests(reader, |request| {
            let dispatcher = Arc::clone(&dispatcher);
            embed::post(move || dispatcher.handle(request));
        });
        embed::post(embed::close_all_and_quit);
    });
}
