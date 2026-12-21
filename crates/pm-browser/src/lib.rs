//! An embedded Chromium that paints web pages offscreen, run in a helper program of its own.
//!
//! The engine is large, so it is not linked into the window: `pandemonium-browser`
//! (the Rust program in `crates/pm-browser-helper`, which embeds the Chromium Embedded Framework) holds it, and the reader
//! downloads it when they turn the browser on. An [`Engine`] starts that helper; a [`View`] is
//! one page the helper paints into shared files, handed back as [`Frame`]s the
//! renderer can show as a picture. This crate knows nothing of windows, GPUs or
//! Chromium: it takes sizes and input and hands back pictures.

pub mod chrome;
mod damage;
mod engine;
mod error;
mod frame;
mod input;
pub mod install;
pub mod life;
mod link;
pub mod render;
pub mod surface;
mod view;
pub mod wire;

pub use engine::Engine;
pub use error::Error;
pub use frame::{Frame, Region};
pub use input::{Button, Cursor, Key, Modifiers};
pub use life::{Lifecycle, LoadFailure, Popup};
pub use link::{Copied, Notice};
pub use render::Rendered;
pub use view::View;
pub use wire::{
    Caller, Capture, CaptureKind, CapturedPicture, CertificateInfo, DownloadState, EditAction,
    PickedElement, RecordedStep, ToolResult, ZoomAction,
};
