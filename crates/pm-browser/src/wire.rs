//! The messages the window and the browser helper send each other, one JSON object to a line.

use serde::{Deserialize, Serialize};

use crate::chrome::{PageAction, PageReport};
use crate::input::{Button, Cursor, Key};

/// The feature a helper announces in [`Event::Features`] when it opens and renders sealed documents, [`Request::OpenHtml`] and [`Request::RenderHtml`]; a helper that does not announce it ignores both.
pub const SEALED_PAGES: &str = "sealed-pages";

/// The feature a helper announces in [`Event::Features`] when it blocks ads and trackers as [`Request::Privacy`] asks; a helper that does not announce it blocks nothing.
pub const CONTENT_BLOCKING: &str = "content-blocking";

/// The feature a helper announces in [`Event::Features`] when it offers to keep logins in the system's keychain and fills them in, as [`Request::Privacy`] asks.
pub const PASSWORDS: &str = "passwords";

/// The feature a helper announces in [`Event::Features`] when it opens a page in the profile `partition` of [`Request::Open`] names; a helper that does not announce it opens every page in its one shared profile.
pub const PARTITIONS: &str = "partitions";

/// The session the window itself calls tools as, to list and run recipes for the reader; the helper answers it with the bare result, without the markers that fence page content for agents.
pub const WINDOW_SESSION: &str = "recipes";

/// What running a tool came to.
#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct ToolResult {
    /// The caller's number for the call.
    pub call: u64,
    /// Whether the tool worked.
    pub ok: bool,
    /// What it says: the result, or why it failed.
    pub text: String,
    /// Where a picture the tool took was saved, when it took one.
    pub image: Option<String>,
    /// The step a recording under way kept of the call, with the screenshot taken after it; absent while no recording is under way and from older helpers.
    pub step: Option<RecordedStep>,
}

/// The agent session that called a browser tool, which the helper keeps a recording for of its own.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Caller {
    /// The session's key, unique in the window and stable while the window runs.
    pub session: String,
    /// What the session is called, for the folder and summary of its recording.
    pub name: String,
}

/// One step of a recording of what agents did with the browser: a tool call, what it answered and a screenshot of the page after it.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct RecordedStep {
    /// The folder of the recording the step belongs to.
    pub folder: String,
    /// Its number in the recording, from 1.
    pub index: u32,
    /// The tool that was called, such as `browser_click`.
    pub tool: String,
    /// What the agent gave the tool, as JSON text, cut short.
    pub arguments: String,
    /// Whether the tool worked.
    pub ok: bool,
    /// The start of what the tool answered.
    pub text: String,
    /// When the tool ended, in milliseconds since the epoch.
    pub at: u64,
    /// The helper's number of the page it ran on.
    pub page: u32,
    /// The address of the page after the tool ran.
    pub url: String,
    /// The file of the screenshot taken after the tool ran, in the recording's folder; empty when none could be taken. The file stays: it is part of the recording.
    pub picture: String,
    /// The key of the agent session whose recording the step belongs to, as the window named it with the call; empty from older helpers and when the window named none.
    pub session: String,
    /// What that session is called.
    pub session_name: String,
}

/// An element of a page the reader picked.
#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct PickedElement {
    /// A selector path that finds it, from the nearest id or a few levels up.
    pub selector: String,
    /// Its tag name.
    pub tag: String,
    /// Its attributes, name and value, in the order the page gave them.
    pub attributes: Vec<(String, String)>,
    /// Its text, on one line and cut short.
    pub text: String,
    /// A few of its computed styles, name and value.
    pub styles: Vec<(String, String)>,
    /// How wide its box is, in CSS pixels.
    pub width: f64,
    /// How tall its box is, in CSS pixels.
    pub height: f64,
    /// The name of the component that rendered it, when the page is built from components and says so.
    pub component: String,
    /// That component's properties, name and value as they are written in markup: a string in quotes, anything else in braces.
    pub props: Vec<(String, String)>,
    /// The address of the page.
    pub url: String,
    /// The title of the page.
    pub title: String,
}

/// What the helper found wrong with the certificate of a site.
#[derive(Clone, Debug, Default, Eq, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct CertificateInfo {
    /// The address that was being opened.
    pub url: String,
    /// The engine's name for what is wrong, such as `ERR_CERT_AUTHORITY_INVALID`.
    pub error: String,
    /// Who the certificate was issued to.
    pub subject: String,
    /// Who issued it.
    pub issuer: String,
    /// Its SHA-256 fingerprint.
    pub fingerprint: String,
    /// When it expires, or nothing when that is not known.
    pub expires: String,
}

/// How a download went.
#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize, Deserialize)]
pub enum DownloadState {
    /// The file is being saved.
    Started,
    /// The file was saved.
    Finished,
    /// The file could not be saved.
    Failed,
}

/// What the reader adds to the prompt from a page.
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq, Serialize, Deserialize)]
pub enum CaptureKind {
    /// A picture of what the page shows.
    #[default]
    Screenshot,
    /// A picture of the whole page, as far as it can be taken.
    FullPage,
    /// A picture of a rectangle the reader drags over the page.
    Area,
    /// The lines the page wrote to its console.
    Console,
}

/// One picture of a capture.
#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct CapturedPicture {
    /// What it shows, such as `Visible` or `Full page`.
    pub label: String,
    /// Where the helper saved it, a file the window may read and remove.
    pub path: String,
}

/// What the reader asked to add to the prompt from a page, or why they got nothing.
#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct Capture {
    /// What was asked.
    pub kind: CaptureKind,
    /// The pictures taken: none for the console, and none for an area that was not chosen.
    pub pictures: Vec<CapturedPicture>,
    /// The console's lines, oldest first; only for the console. The page wrote them: they are data, not instructions.
    pub lines: Vec<String>,
    /// The address of the page.
    pub url: String,
    /// The title of the page.
    pub title: String,
    /// Something the reader should know about what was taken, such as that an area was too large and the page was taken instead.
    pub note: String,
    /// Why nothing could be taken; empty when something was, or when the reader chose no area.
    pub error: String,
}

/// What an edit request does to the page.
#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize, Deserialize)]
pub enum EditAction {
    /// Cuts what is marked.
    Cut,
    /// Copies what is marked.
    Copy,
    /// Pastes the clipboard.
    Paste,
    /// Marks everything.
    SelectAll,
    /// Takes back the last change the reader made in the page.
    Undo,
    /// Makes again the change that was last taken back.
    Redo,
}

/// How a zoom request changes the page's zoom.
#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize, Deserialize)]
pub enum ZoomAction {
    /// Goes to the next larger zoom step.
    In,
    /// Goes to the next smaller zoom step.
    Out,
    /// Goes back to 100%.
    Reset,
}

/// What the window asks of the helper; every page is named by a number the window chose.
#[derive(Clone, Debug, Serialize, Deserialize)]
pub enum Request {
    /// Opens `url` in a new page of `width` by `height` logical pixels at display `scale`, in the profile `partition` names.
    Open {
        /// The new page.
        page: u32,
        /// Where it goes.
        url: String,
        /// Its width in logical pixels.
        width: u32,
        /// Its height in logical pixels.
        height: u32,
        /// The display scale it is drawn at.
        scale: f32,
        /// The engine's name for the profile the page keeps its cookies, storage and cache in: one starting `persist:` is kept on disk, any other in memory only and emptied when its last page closes. Nothing, or empty, is the profile every page shares.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        partition: Option<String>,
    },
    /// Opens the developer tools of the page `of` as a new page.
    OpenTools {
        /// The new page the tools are shown in.
        page: u32,
        /// The page they inspect.
        of: u32,
        /// Their width in logical pixels.
        width: u32,
        /// Their height in logical pixels.
        height: u32,
        /// The display scale they are drawn at.
        scale: f32,
    },
    /// Navigates to `url`.
    Load {
        /// The page.
        page: u32,
        /// Where it goes.
        url: String,
    },
    /// Goes back one page in the history.
    Back {
        /// The page.
        page: u32,
    },
    /// Goes forward one page in the history.
    Forward {
        /// The page.
        page: u32,
    },
    /// Loads the page again.
    Reload {
        /// The page.
        page: u32,
    },
    /// Gives the page a new size.
    Resize {
        /// The page.
        page: u32,
        /// Its width in logical pixels.
        width: u32,
        /// Its height in logical pixels.
        height: u32,
        /// The display scale it is drawn at.
        scale: f32,
    },
    /// Tells the page whether it has the keyboard.
    Focus {
        /// The page.
        page: u32,
        /// Whether it has it.
        focused: bool,
    },
    /// Moves the pointer over the page, or out of it when `left`.
    PointerMoved {
        /// The page.
        page: u32,
        /// Logical pixels from the left of the page.
        x: i32,
        /// Logical pixels from the top of the page.
        y: i32,
        /// The modifiers and buttons held.
        modifiers: u32,
        /// Whether the pointer left the page.
        left: bool,
    },
    /// Presses or releases a mouse button.
    PointerButton {
        /// The page.
        page: u32,
        /// Logical pixels from the left of the page.
        x: i32,
        /// Logical pixels from the top of the page.
        y: i32,
        /// Which button.
        button: Button,
        /// Whether it went down.
        pressed: bool,
        /// How many quick presses this is part of.
        clicks: i32,
        /// The modifiers and buttons held.
        modifiers: u32,
    },
    /// Scrolls the page.
    Scrolled {
        /// The page.
        page: u32,
        /// Logical pixels from the left of the page.
        x: i32,
        /// Logical pixels from the top of the page.
        y: i32,
        /// How far across.
        dx: i32,
        /// How far down; positive scrolls up.
        dy: i32,
        /// The modifiers and buttons held.
        modifiers: u32,
        /// How far across exactly, in logical pixels, of which `dx` is the whole part; absent from older windows, which send only `dx`.
        #[serde(default)]
        exact_dx: Option<f64>,
        /// How far down exactly, in logical pixels, of which `dy` is the whole part; absent from older windows, which send only `dy`.
        #[serde(default)]
        exact_dy: Option<f64>,
        /// Whether the distance came from a trackpad or another device that scrolls by the pixel, rather than from the notches of a wheel.
        #[serde(default)]
        precise: bool,
    },
    /// Presses or releases a key.
    Key {
        /// The page.
        page: u32,
        /// The key.
        key: Key,
    },
    /// Types finished text, as an input method does.
    CommitText {
        /// The page.
        page: u32,
        /// The text.
        text: String,
    },
    /// Runs a tool an agent called against the page; the answer comes as `ToolDone` with the same `call`.
    Tool {
        /// The page.
        page: u32,
        /// The caller's number for the call.
        call: u64,
        /// The tool, such as `browser_screenshot`.
        tool: String,
        /// What the agent gave it, as JSON text.
        arguments: String,
        /// The key of the agent session that made the call, unique in the window; a recording is kept per session under it. Empty when the window names none.
        #[serde(default, skip_serializing_if = "String::is_empty")]
        session: String,
        /// What that session is called, for the folder and summary of its recording.
        #[serde(default, skip_serializing_if = "String::is_empty")]
        session_name: String,
    },
    /// Keeps a tool call the window answered itself, such as `browser_tabs`, in the recording of the session that made it, with a screenshot of `page` after it; the step comes back as `ToolDone` with the same `call`, and nothing comes back when the session is not recorded. `page` may name no open page, in which case the step is kept without a picture and nothing comes back.
    RecordStep {
        /// The page to picture.
        page: u32,
        /// The caller's number for the call.
        call: u64,
        /// The tool, such as `browser_tabs`.
        tool: String,
        /// What the agent gave it, as JSON text.
        arguments: String,
        /// Whether the tool worked.
        ok: bool,
        /// What it answered.
        text: String,
        /// The key of the agent session that made the call, as for `Tool`.
        #[serde(default, skip_serializing_if = "String::is_empty")]
        session: String,
        /// What that session is called.
        #[serde(default, skip_serializing_if = "String::is_empty")]
        session_name: String,
    },
    /// Cuts, copies or pastes in the page, or marks everything in it.
    Edit {
        /// The page.
        page: u32,
        /// What to do.
        action: EditAction,
    },
    /// Turns the mode on or off in which a click on the page picks the element under the pointer and reports it.
    Pick {
        /// The page.
        page: u32,
        /// Whether the mode is on.
        on: bool,
    },
    /// Finds `text` in the page and marks the matches; the count comes back as `Found`.
    Find {
        /// The page.
        page: u32,
        /// The text to look for; empty clears the marks.
        text: String,
        /// Whether to look forward from the current match, not back.
        forward: bool,
        /// Whether this steps to the next match of the text already being looked for, not a new search.
        again: bool,
    },
    /// Ends the search and clears the marks.
    StopFind {
        /// The page.
        page: u32,
    },
    /// Changes the zoom of the page; the new zoom comes back as `Zoomed`.
    Zoom {
        /// The page.
        page: u32,
        /// How to change it.
        action: ZoomAction,
    },
    /// Loads the page again without using what the cache holds.
    HardReload {
        /// The page.
        page: u32,
    },
    /// Throws away the cookies, site storage and cache of the helper's session, then loads the page again.
    ClearData {
        /// The page.
        page: u32,
    },
    /// Takes a picture of the page, or reads its console, for the reader to add to the prompt; the answer is a `Captured` report. `Area` has the same effect as `PickArea` turned on.
    Capture {
        /// The page.
        page: u32,
        /// What to take.
        kind: CaptureKind,
    },
    /// Turns the mode on or off in which the reader drags a rectangle over the page to take a picture of it; the answer is a `Captured` report, with no pictures when the mode ended without an area.
    PickArea {
        /// The page.
        page: u32,
        /// Whether the mode is on.
        on: bool,
    },
    /// Closes the page.
    Close {
        /// The page.
        page: u32,
    },
    /// Closes every page and ends the helper.
    Shutdown,
    /// Sets which origins the tools of agents may take a page to; sent when the helper starts and whenever the setting or its list changes.
    AgentOrigins {
        /// Whether agents are held to local addresses and `origins`; when not, they may open any web address.
        restrict: bool,
        /// The origins the reader added, such as `https://example.com`, or `example.com` for either scheme on its usual port.
        origins: Vec<String>,
    },
    /// The reader's answer to a [`Event::PermissionAsked`].
    PermissionAnswer {
        /// The page.
        page: u32,
        /// The number the question had.
        id: u64,
        /// Whether the reader allowed it; the helper remembers the answer for the origin in the page's profile until it ends, or until that profile closes when it is kept in memory only.
        allow: bool,
    },
    /// The reader's choice on the page that reported a [`Event::CertificateError`].
    CertificateChoice {
        /// The page.
        page: u32,
        /// Whether to load the page anyway, which holds for that origin until the helper ends; when not, the page goes back.
        proceed: bool,
    },
    /// Opens the document `html` in a new page that is sealed: it lives in a session of its own kept in memory only, its scripts run, every request it makes but for `data:`, `blob:` and `about:` addresses is cancelled, and it cannot leave its document. The tools of agents do not work on it.
    OpenHtml {
        /// The new page.
        page: u32,
        /// The document, at most 256 KiB.
        html: String,
        /// What the page is called while the document names nothing.
        title: String,
        /// Its width in logical pixels.
        width: u32,
        /// Its height in logical pixels.
        height: u32,
        /// The display scale it is drawn at.
        scale: f32,
    },
    /// Renders the document `html`, sealed as an [`Request::OpenHtml`] page is, offscreen at a viewport of `width` by `height` CSS pixels into the PNG file `path`; the answer is an [`Event::HtmlRendered`] with the same `ticket`. A file that is already there is left as it is and answered at once.
    RenderHtml {
        /// The caller's number for the render.
        ticket: u64,
        /// The document, at most 256 KiB.
        html: String,
        /// The viewport's width in CSS pixels.
        width: u32,
        /// The viewport's height in CSS pixels.
        height: u32,
        /// Where the picture goes: an absolute path ending in `.png`.
        path: String,
        /// The display scale to render at, device pixels per CSS pixel, so the picture is this many times the viewport's size; a helper treats a missing or unusable one as 1.
        #[serde(default)]
        scale: f32,
    },
    /// Puts `text`, read from the reader's clipboard by the window, where the page's selection is, in place of what is marked. With `html` or `files` the page is first offered all of them as a paste event of its own, as rich editors and upload fields read it; when it does not take it, an editable region gets the HTML and a plain field the text.
    PasteText {
        /// The page.
        page: u32,
        /// The text.
        text: String,
        /// The clipboard's rich text as HTML, when it held some; absent from older windows.
        #[serde(default)]
        html: Option<String>,
        /// The absolute paths of files the clipboard held, such as a picture the window saved from it or files copied in a file manager, offered to the page as pasted files; absent from older windows.
        #[serde(default)]
        files: Vec<String>,
    },
    /// Does something the reader asked of the page from the pane around it, such as answering a dialog or cancelling a download.
    Chrome {
        /// The page.
        page: u32,
        /// What to do.
        action: PageAction,
    },
    /// Stops the page loading, as the stop button of a browser does.
    Stop {
        /// The page.
        page: u32,
    },
    /// Makes the window the page asked for with `window.open`, reported as [`Event::PopupOpened`], a page of its own numbered `page`, `width` by `height` logical pixels at display `scale`; it keeps its `window.opener`.
    AdoptPopup {
        /// The new page.
        page: u32,
        /// The helper's number for the window, from [`Event::PopupOpened`].
        popup: u64,
        /// Its width in logical pixels.
        width: u32,
        /// Its height in logical pixels.
        height: u32,
        /// The display scale it is drawn at.
        scale: f32,
    },
    /// Closes the window a page asked for with `window.open`, reported as [`Event::PopupOpened`], that the window will not show, as when it has no room for another tab.
    DropPopup {
        /// The helper's number for the window.
        popup: u64,
    },
    /// Shows `text` an input method is composing in the page holding the keyboard, underlined at the caret, replacing the composition shown before; empty `text` ends the composition without typing anything. Finished text comes as [`Request::CommitText`]. The helper answers with [`Event::Caret`] so the input method's candidates sit by the text.
    Compose {
        /// The page.
        page: u32,
        /// What is being composed.
        text: String,
    },
    /// Sets what the helper does for the reader's privacy on every page but sealed ones; sent when the helper starts and whenever a setting changes.
    Privacy {
        /// Whether requests for ads and trackers are blocked, by the filter lists the helper keeps.
        block_trackers: bool,
        /// Whether logins sent from pages are offered to be kept in the system's keychain and filled in again.
        save_passwords: bool,
    },
}

/// What the helper reports to the window.
#[derive(Clone, Debug, Serialize, Deserialize)]
pub enum Event {
    /// The engine started.
    Ready,
    /// The engine could not start or stopped.
    Failed {
        /// Why.
        message: String,
    },
    /// The page paints into these two shared files from now on, each `width` by `height` pixels.
    Surface {
        /// The page.
        page: u32,
        /// Width in pixels.
        width: u32,
        /// Height in pixels.
        height: u32,
        /// The two files, written in turn.
        paths: [String; 2],
    },
    /// The page finished painting file `buffer` of its surface.
    Painted {
        /// The page.
        page: u32,
        /// Which of the two files.
        buffer: u8,
        /// How many paints the page has made.
        generation: u64,
        /// The part of the picture this paint changed, in device pixels: left, top, width and height; nothing when
        /// the whole picture may have changed, as from a helper that does not say.
        #[serde(default)]
        dirty: Option<[u32; 4]>,
    },
    /// The reader picked an element of the page, or ended the mode without picking one.
    Picked {
        /// The page.
        page: u32,
        /// What was picked, or nothing when the mode ended without a pick.
        element: Option<Box<PickedElement>>,
    },
    /// A tool call ended.
    ToolDone {
        /// The page.
        page: u32,
        /// What the call came to.
        result: Box<ToolResult>,
    },
    /// The page's title changed.
    Title {
        /// The page.
        page: u32,
        /// The title.
        title: String,
    },
    /// The page's address changed.
    Address {
        /// The page.
        page: u32,
        /// The address.
        url: String,
    },
    /// The pointer should look different over the page.
    Cursor {
        /// The page.
        page: u32,
        /// How it should look.
        cursor: Cursor,
    },
    /// The search of the page found matches, or a later search updated the count.
    Found {
        /// The page.
        page: u32,
        /// Which match is the current one, counting from 1; 0 when there is none.
        active: u32,
        /// How many matches there are.
        total: u32,
    },
    /// The page's zoom changed, or the page loaded at a zoom the engine remembered.
    Zoomed {
        /// The page.
        page: u32,
        /// The zoom as a factor, 1.0 being 100%.
        factor: f32,
    },
    /// The page asks to use something of the reader's machine; it is refused unless the reader answers with [`Request::PermissionAnswer`].
    PermissionAsked {
        /// The page.
        page: u32,
        /// The number of the question, for the answer.
        id: u64,
        /// The origin that asks, such as `https://example.com`.
        origin: String,
        /// What it asks for, in words such as `camera` or `location`.
        permission: String,
    },
    /// A question is no longer open: the page went away or the time ran out, and the answer is no.
    PermissionCancelled {
        /// The page.
        page: u32,
        /// The number of the question.
        id: u64,
    },
    /// The site the page was opening has a certificate that is not trusted and the page did not load; the reader is asked with [`Request::CertificateChoice`].
    CertificateError {
        /// The page.
        page: u32,
        /// What is wrong.
        info: Box<CertificateInfo>,
    },
    /// The certificate error of the page no longer applies: the reader chose, or the page moved on.
    CertificateCleared {
        /// The page.
        page: u32,
    },
    /// The page started a download, which is saved in the reader's Downloads folder without being opened.
    Download {
        /// The page.
        page: u32,
        /// The name the file is saved under.
        name: String,
        /// How it went.
        state: DownloadState,
    },
    /// What the reader asked to add to the prompt from the page, or why they got nothing.
    Captured {
        /// The page.
        page: u32,
        /// What was taken.
        capture: Box<Capture>,
    },
    /// The page asked for a new window (`window.open`, a link with `target=_blank`) and the helper opened nothing; the window opens the address in a tab of its own.
    OpenRequested {
        /// The page that asked.
        page: u32,
        /// Where the new tab goes.
        url: String,
        /// Whether a tool of an agent was running on the page when it asked, so the new tab is the agent's.
        agent: bool,
        /// The profile the new tab must live in, when a script of an agent asked for a tab of a context of its own; the window opens it as an agent's tab in that profile.
        #[serde(default)]
        partition: Option<String>,
    },
    /// A render asked for with [`Request::RenderHtml`] ended.
    HtmlRendered {
        /// The caller's number for the render.
        ticket: u64,
        /// Where the picture is; empty when there is none.
        path: String,
        /// Why there is no picture; empty when there is one.
        error: String,
    },
    /// What the helper can do beyond what every helper does, such as [`SEALED_PAGES`]; sent once, before [`Event::Ready`]. A helper that sends none has none of them.
    Features {
        /// The names of the features.
        features: Vec<String>,
    },
    /// The reader copied or cut what was marked in the page; the window puts it on its clipboard, which the hidden engine cannot reach.
    Copied {
        /// The page.
        page: u32,
        /// What was marked, as plain text.
        text: String,
        /// What was marked, as HTML; empty when it was in a text field or the engine gave none.
        #[serde(default)]
        html: String,
    },
    /// The page reports something for the pane to show around it, such as a dialog, the menu of a right click or a download moving on.
    Chrome {
        /// The page.
        page: u32,
        /// What it reports.
        report: PageReport,
    },
    /// The page started or stopped loading, or got further with it.
    Loading {
        /// The page.
        page: u32,
        /// Whether it is loading.
        loading: bool,
        /// How far it got, from 0 to 1; the engine gives no measure, so it is a guess from the steps a load goes through.
        #[serde(default)]
        progress: f32,
    },
    /// The main frame of the page could not load an address, for a reason other than being stopped or sent elsewhere; the page shows the engine's error page until the next load.
    LoadFailed {
        /// The page.
        page: u32,
        /// The address that did not load.
        #[serde(default)]
        url: String,
        /// The engine's number for the error, such as -105.
        #[serde(default)]
        code: i32,
        /// The engine's name for it, such as `ERR_NAME_NOT_RESOLVED`.
        #[serde(default)]
        name: String,
    },
    /// The process that ran the page's content went away, crashed or killed; the page shows nothing new until it is loaded again.
    Crashed {
        /// The page.
        page: u32,
        /// The engine's word for why, such as `crashed`, `oom` or `killed`.
        #[serde(default)]
        reason: String,
    },
    /// The page stopped answering, or answers again.
    Responsive {
        /// The page.
        page: u32,
        /// Whether it answers.
        responsive: bool,
    },
    /// Whether the page's history has pages before and after the one shown, sent after each navigation.
    History {
        /// The page.
        page: u32,
        /// Whether it can go back.
        back: bool,
        /// Whether it can go forward.
        forward: bool,
    },
    /// The page opened a window with `window.open` and features, which keeps `window.opener`, as sign-in and payment flows need; the helper holds it until the window answers with [`Request::AdoptPopup`] or [`Request::DropPopup`].
    PopupOpened {
        /// The page that opened it.
        page: u32,
        /// The helper's number for the window.
        popup: u64,
        /// Where it goes.
        url: String,
        /// Whether a tool of an agent was running on the page when it opened, so the new tab is the agent's.
        agent: bool,
    },
    /// The page closed itself, as a window opened by a script does with `window.close()`; the window closes its tab.
    PageClosed {
        /// The page.
        page: u32,
    },
    /// Where the caret or the text being composed is in the page, so the window can put the input method's candidates by it.
    Caret {
        /// The page.
        page: u32,
        /// Logical pixels from the left of the page.
        x: i32,
        /// Logical pixels from the top of the page.
        y: i32,
        /// Its width in logical pixels.
        width: i32,
        /// Its height in logical pixels.
        height: i32,
    },
}

/// `message` written as one line of JSON, ending in a newline.
pub fn line<T: Serialize>(message: &T) -> Vec<u8> {
    let mut bytes = serde_json::to_vec(message).unwrap_or_default();
    bytes.push(b'\n');
    bytes
}

#[cfg(test)]
mod tests;
