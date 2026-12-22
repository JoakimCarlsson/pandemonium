//! Turns the window's requests into calls on the engine. Everything here runs on the engine's UI thread.

use std::rc::Rc;

use hermit_engine::embed::{self, BrowserOptions, MouseButton, PageListener, close_all_and_quit};
use pm_browser::chrome::{PageAction, PageReport};
use pm_browser::wire::{Caller, EditAction, Event, Request};
use pm_browser::{Button, Key};

use crate::control::Reporter;
use crate::keys::{KeyAction, actions};
use crate::page::PageView;
use crate::surface::Surface;
use crate::{
    blocking, capture, certificates, clipboard, dialogs, downloads, engine, inspector, menu,
    partitions, passwords, permissions, pick, popups, printing, reader, render, sealed, state,
    tools, zoom,
};
use std::path::PathBuf;

/// What the dispatcher needs to open pages.
pub struct Dispatcher {
    /// Where reports go.
    reporter: Reporter,
    /// The folder pictures are written into.
    surfaces: PathBuf,
    /// The folder the engine keeps its profile in, where kept partitions and what blocking keeps go.
    profile: PathBuf,
}

/// The engine's button for the window's.
fn button_of(button: Button) -> MouseButton {
    match button {
        Button::Left => MouseButton::Left,
        Button::Middle => MouseButton::Middle,
        Button::Right => MouseButton::Right,
    }
}

/// The engine's editing command for the window's.
fn edit_of(action: EditAction) -> embed::EditCommand {
    match action {
        EditAction::Cut => embed::EditCommand::Cut,
        EditAction::Copy => embed::EditCommand::Copy,
        EditAction::Paste => embed::EditCommand::Paste,
        EditAction::SelectAll => embed::EditCommand::SelectAll,
        EditAction::Undo => embed::EditCommand::Undo,
        EditAction::Redo => embed::EditCommand::Redo,
    }
}

impl Dispatcher {
    /// A dispatcher that reports through `reporter`, keeps page files in `surfaces` and the engine's profile in `profile`.
    ///
    /// Must be made on the engine's UI thread, where blocking keeps its state.
    #[must_use]
    pub fn new(reporter: Reporter, surfaces: PathBuf, profile: PathBuf) -> Self {
        blocking::install(profile.join(blocking::FOLDER));
        capture::set_folder(&surfaces);
        Self {
            reporter,
            surfaces,
            profile,
        }
    }

    /// A view of `page` that paints into the page's files.
    fn view(&self, page: u32) -> PageView {
        PageView::new(
            page,
            self.reporter.clone(),
            Surface::new(&self.surfaces, page),
        )
    }

    /// Creates the browser of `page` with `options` and `view`, which reports it.
    fn launch(&self, page: u32, view: PageView, mut options: BrowserOptions) {
        let private = options
            .profile
            .as_ref()
            .is_some_and(|profile| profile.path.is_none());
        state::with(page, |state| state.private = private);
        options.audio_events = true;
        let view: Rc<dyn PageListener> = Rc::new(view);
        match embed::create_browser(u64::from(page), &options, view) {
            Ok(()) => embed::set_zoom_factor(u64::from(page), 1.0),
            Err(error) => {
                state::forget(page);
                eprintln!("pandemonium-browser: cannot open page {page}: {error}");
            }
        }
    }

    /// Opens a browser for `page` at `url`, in the profile `partition` names, or the shared one.
    fn open(&self, page: u32, url: &str, size: (u32, u32), scale: f32, partition: Option<&str>) {
        let mut options = BrowserOptions::new(url, size.0, size.1, scale);
        options.profile = partitions::profile_of(partition, &self.profile.join(partitions::FOLDER));
        self.launch(page, self.view(page), options);
        crate::agent_pages::tab_opened(page, partition);
    }

    /// Opens a browser for `page` at `url` for the tools of agents, in the profile `partition` names, or the shared one.
    pub fn open_page(
        &self,
        page: u32,
        url: &str,
        size: (u32, u32),
        scale: f32,
        partition: Option<&str>,
    ) {
        self.open(page, url, size, scale, partition);
    }

    /// Opens a sealed browser for `page` that shows `html`, called `title` until the document names itself; a document that may not be shown is replaced by a line that says why.
    fn open_html(&self, page: u32, html: &str, title: &str, size: (u32, u32), scale: f32) {
        let document = sealed::refusal(html).map_or_else(|| html.to_string(), sealed::refused_page);
        state::with(page, |state| state.sealed = true);
        let address = sealed::address(&document);
        let mut options = BrowserOptions::new(&address, size.0, size.1, scale);
        options.sealed = true;
        let view = self.view(page).sealed(title.to_string(), address);
        self.launch(page, view, options);
    }

    /// Looks for `text` in `page`, or ends the search and reports no matches when `text` is empty.
    fn find(&self, page: u32, text: &str, forward: bool, again: bool) {
        if text.is_empty() {
            embed::stop_find(engine::id(page), true);
            self.reporter.send(&Event::Found {
                page,
                active: 0,
                total: 0,
            });
        } else {
            let first = (!again).then(|| (text.to_string(), forward));
            state::with(page, |state| state.first_match = first);
            embed::find(engine::id(page), text, forward, false, again);
        }
    }

    /// Carries out what the reader asked of `page` from the pane around it, as far as this helper can.
    fn chrome(&self, page: u32, action: PageAction) {
        match action {
            PageAction::SetZoom { factor } => zoom::set(&self.reporter, page, f64::from(factor)),
            PageAction::Mute { muted } => {
                let audible = state::with(page, |state| {
                    state.muted = muted;
                    state.audible
                });
                embed::set_audio_muted(engine::id(page), muted);
                self.reporter.send(&Event::Chrome {
                    page,
                    report: PageReport::Audio { audible, muted },
                });
            }
            PageAction::SiteBlocking { on } => blocking::set_site(&self.reporter, page, on),
            PageAction::LeaveFullscreen => embed::exit_fullscreen(engine::id(page)),
            PageAction::AnswerDialog { id, accept, text } => {
                dialogs::answer(&self.reporter, page, id, accept, &text);
            }
            PageAction::ReplaceMisspelling { word } => menu::replace_misspelling(page, &word),
            PageAction::CopyImageAt { .. } => menu::copy_image_at(page),
            PageAction::Save { url } => downloads::save_link(page, &url),
            PageAction::SavePage => downloads::save_page(page),
            PageAction::Print => printing::print(&self.reporter, page),
            PageAction::ReadArticle => reader::read(&self.reporter, page),
            PageAction::InspectAt { x, y } => inspector::inspect_at(page, x, y),
            PageAction::CancelDownload { id } => downloads::cancel(id),
            PageAction::ShowDownload { id } => downloads::show(id, false),
            PageAction::OpenDownload { id } => downloads::show(id, true),
            PageAction::DropFiles { x, y, paths } => menu::drop_files(page, x, y, &paths),
            PageAction::AnswerPassword { id, save, never } => {
                passwords::answer(id, save, never);
            }
            PageAction::FillLogin { username } => passwords::fill(page, username),
            PageAction::PrimaryPassword { password } => {
                passwords::primary_password(page, password);
            }
            _ => {}
        }
    }

    /// Sends the actions of a key to `page`.
    fn key(page: u32, key: &Key) {
        let id = engine::id(page);
        for action in actions(key) {
            match action {
                KeyAction::Edit(command) => clipboard::edit(page, command),
                KeyAction::Send(input) => embed::key(id, &input),
                KeyAction::Commit(text) => embed::commit_text(id, &text),
            }
        }
    }

    /// Carries out one request; requests this helper does not implement are ignored.
    pub fn handle(&self, request: Request) {
        match request {
            Request::Open {
                page,
                url,
                width,
                height,
                scale,
                partition,
            } => self.open(page, &url, (width, height), scale, partition.as_deref()),
            Request::OpenHtml {
                page,
                html,
                title,
                width,
                height,
                scale,
            } => self.open_html(page, &html, &title, (width, height), scale),
            Request::RenderHtml {
                ticket,
                html,
                width,
                height,
                path,
                scale,
            } => render::request(&self.reporter, ticket, html, (width, height), &path, scale),
            Request::Privacy {
                block_trackers,
                save_passwords,
            } => {
                blocking::set_enabled(&self.reporter, block_trackers);
                passwords::set_enabled(save_passwords);
            }
            Request::Close { page } => embed::close_browser(engine::id(page)),
            Request::Shutdown => close_all_and_quit(),
            Request::Resize {
                page,
                width,
                height,
                scale,
            } => {
                embed::resize(engine::id(page), width, height, scale);
                crate::browser_agent::resized(page);
            }
            Request::Focus { page, focused } => embed::set_focus(engine::id(page), focused),
            Request::Load { page, url } => {
                if !state::sealed(page) {
                    embed::load_url(engine::id(page), &url);
                }
            }
            Request::Back { page } => embed::go_back(engine::id(page)),
            Request::Forward { page } => embed::go_forward(engine::id(page)),
            Request::Reload { page } => embed::reload(engine::id(page)),
            Request::HardReload { page } => embed::reload_ignoring_cache(engine::id(page)),
            Request::ClearData { page } if !state::sealed(page) => {
                let url = state::with(page, |state| state.url.clone());
                tools::clear_data(page, &url);
            }
            Request::Zoom { page, action } => zoom::request(&self.reporter, page, action),
            Request::Find {
                page,
                text,
                forward,
                again,
            } => self.find(page, &text, forward, again),
            Request::StopFind { page } => embed::stop_find(engine::id(page), true),
            Request::PasteText {
                page,
                text,
                html,
                files,
            } => clipboard::paste(page, &text, html.as_deref(), &files),
            Request::Compose { page, text } => embed::compose(engine::id(page), &text),
            Request::Chrome { page, action } => self.chrome(page, action),
            Request::Stop { page } => embed::stop_loading(engine::id(page)),
            Request::PointerMoved {
                page,
                x,
                y,
                modifiers,
                left,
            } => embed::mouse_move(engine::id(page), x, y, modifiers, left),
            Request::PointerButton {
                page,
                x,
                y,
                button,
                pressed,
                clicks,
                modifiers,
            } => embed::mouse_button(
                engine::id(page),
                x,
                y,
                button_of(button),
                pressed,
                clicks,
                modifiers,
            ),
            Request::Scrolled {
                page,
                x,
                y,
                dx,
                dy,
                modifiers,
                exact_dx,
                exact_dy,
                ..
            } => {
                let along = |exact: Option<f64>, whole: i32| {
                    exact.map_or(whole, |value| value.round() as i32)
                };
                embed::mouse_wheel(
                    engine::id(page),
                    x,
                    y,
                    along(exact_dx, dx),
                    along(exact_dy, dy),
                    modifiers,
                );
            }
            Request::Key { page, key } => Self::key(page, &key),
            Request::CommitText { page, text } => embed::commit_text(engine::id(page), &text),
            Request::Tool {
                page,
                call,
                tool,
                arguments,
                session,
                session_name,
            } => tools::start(
                &self.reporter,
                page,
                call,
                &tool,
                &arguments,
                Caller {
                    session,
                    name: session_name,
                },
            ),
            Request::RecordStep {
                page,
                call,
                tool,
                arguments,
                ok,
                text,
                session,
                session_name,
            } => tools::start_record(
                &self.reporter,
                page,
                tools::Recorded {
                    call,
                    tool,
                    arguments,
                    ok,
                    text,
                },
                Caller {
                    session,
                    name: session_name,
                },
            ),
            Request::AgentOrigins { restrict, origins } => {
                crate::browser_agent::set_origins(restrict, origins);
            }
            Request::Edit { page, action } => clipboard::edit(page, edit_of(action)),
            Request::Pick { page, on } => {
                if on {
                    pick::start(&self.reporter, page);
                } else {
                    pick::stop(page);
                }
            }
            Request::Capture { page, kind } => capture::run(&self.reporter, page, kind),
            Request::PickArea { page, on } => capture::pick_area(&self.reporter, page, on),
            Request::OpenTools {
                page,
                of,
                width,
                height,
                scale,
            } => inspector::open(
                &self.reporter,
                &self.surfaces,
                page,
                of,
                (width, height),
                scale,
            ),
            Request::PermissionAnswer { id, allow, .. } => {
                permissions::answer(&self.reporter, id, allow);
            }
            Request::CertificateChoice { page, proceed } => {
                certificates::choose(&self.reporter, page, proceed);
            }
            Request::AdoptPopup {
                page,
                popup,
                width,
                height,
                scale,
            } => popups::adopt(
                &self.reporter,
                &self.surfaces,
                page,
                popup,
                (width, height),
                scale,
            ),
            Request::DropPopup { popup } => popups::drop_popup(popup),
            _ => {}
        }
    }
}
