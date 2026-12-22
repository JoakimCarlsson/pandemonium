# The embedded browser

The browser pane shows web pages beside an agent's work, such as the dev
server it is building. It is opt-in: Settings, under Browser, turns it on and
downloads the engine once, about 400 MB.

## Parts

- `pm-browser` is the client crate the window links. An `Engine` starts the
  helper, a `View` is one page, and `install` downloads and unpacks the helper.
  It knows nothing of windows, GPUs or Chromium.
- `crates/pm-browser-helper` is the helper, `pandemonium-browser`: a Rust
  program on the Chromium Embedded Framework through `hermit-engine`. Chromium
  carries the H.264 and AAC decoders the framework's build has, so the video the
  pane plays is the video that build plays.
- `pm-components` draws the pane, and `crates/pandemonium/src/app/browser.rs`
  carries what the pane asks for to the helper.
- `pm-server` hosts the MCP endpoint that gives agents the `browser_*` tools;
  the tools run in the helper of the window that announced the browser, on the
  tabs of the session whose agent called them. See
  [protocol.md](protocol.md#browser-tools) and
  [Tabs belong to a session](#tabs-belong-to-a-session).

## How the window and the helper talk

The window listens on a loopback port and starts the helper with `--control
<host:port> --surfaces <folder> --profile <folder>`, passing a random token in
`PANDEMONIUM_BROWSER_TOKEN`. The helper connects and sends the token as its
first line; the window ignores any connection that does not. Loopback TCP is
used on every system, since Windows has no Unix sockets in the standard
library. Requests and reports are one JSON object to a line; `crates/pm-browser/src/wire.rs` defines them.

Each page paints into two files in the surfaces folder, written in turn. A
file starts with a counter that is odd while the helper fills it and even
otherwise; the window copies the pixels out only when it sees the same even
number before and after, and never from a file whose counter is still 0,
which was not filled yet. A `Surface` report names the files and a `Painted`
report says which is newest.

The four bytes after the counter are `BGRA` when the pixels are stored as the
engine paints them; the helper writes them so and does no work per pixel, and
neither does the window: it hands them to the renderer as BGRA
(`rustle::PixelFormat::Bgra8`), which keeps them in a BGRA texture. A file
without the tag holds RGBA and is drawn as such. The helper writes into a file
only the rows that changed since that file was last written: the paint's dirty
rectangle joined with the one of the paint before, since the files take turns
(`dirty_rows` in `crates/pm-browser-helper/src/surface.rs`).

Each `Painted` report also carries the paint's dirty rectangle in device
pixels (`dirty`, left, top, width and height; `dirty_bounds` in
`crates/pm-browser-helper/src/surface.rs`), and the window remembers the rectangles of the last 32
paints (`crates/pm-browser/src/damage.rs`); the first paint into new files
counts as changing everything, and a report without the field as well. The
window copies into the pixels of the picture before last once the renderer no
longer holds them, and copies only the rectangle the paints since that picture
changed (`SurfaceReader::read_region_into`), or everything when one of those
paints is not remembered. It hands the pixels to the renderer without another
copy, with the rectangle that changed since the picture handed out before
(`Frame::changed`), and the renderer writes only that rectangle into the
page's texture while the texture still holds that picture
(`ImageData::changed_since`); otherwise it writes the whole picture.

When the size changes, the helper makes new files and announces them before
any paint into them. It keeps the old files for two seconds before removing
them, so a window still mapping them is not left with missing files, and
retries later where the system refuses to remove a mapped file. The window
swaps in the new files and their size under one lock; until a paint into them
arrives it keeps showing the last picture at the old size, and if it cannot
map them it shows that picture rather than reading the wrong files.

The helper reads requests a line at a time and skips a line that is blank or not
a request (`read_requests` in `crates/pm-browser-helper/src/control.rs`); each
report is written as one whole line under a lock, so reports never interleave.

### Display scale

`Open`, `OpenTools`, `OpenHtml`, `RenderHtml`, `AdoptPopup` and `Resize` carry
the pane's display `scale` (device pixels per logical pixel). The helper gives it
to the engine with the size (`BrowserOptions::new`, `embed::resize`), which
keeps a scale of at least 1 and paints `width * scale` by `height * scale`
pixels. A page on a 2x display paints twice its logical size in each direction.
The surface files hold those device pixels (`Surface::write`), and the window
draws the frame cropped to the pane's logical size, so it shows sharp. The
requests of the window stay in logical pixels: the helper passes the positions
of pointer and wheel requests, `InspectAt` and `DropFiles` to the engine as they
come, and the engine applies the scale.

When a `Resize` brings another scale, as when the window moves to another
display, `Dispatcher::handle` hands the new size and scale to `embed::resize` and
the engine lays the page out again at the new ratio; the page keeps its state.
The reader's zoom is the engine's zoom of the page (`embed::set_zoom_factor`, in
`zoom.rs`), 1 when the page opens, and steps through the stops 25%, 33%, 50%,
67%, 75%, 80%, 90%, 100%, 110%, 125%, 150%, 175%, 200%, 250%, 300%, 400% and
500% at any scale.

An agent's viewport (`browser_resize`, `browser_emulate`) is an emulation that
`hermit-agent` keeps for the page and sends again after each navigation of the
main frame. A `Resize` of the pane drops it, so the helper sends it again
(`browser_agent::resized`) and the page keeps the emulated size.

Right after the token the helper sends `Features { features }`, the names of
what it can do beyond what every helper does, and then `Ready`. The window reads
both before it hands the engine out (`Engine::start` waits up to ten seconds),
so it knows at once what the helper supports. A helper that sends only `Ready`,
as helpers released before a feature existed do, has none of them, and the
window never sends it a request of a feature it did not announce: such a helper
would ignore the request and leave the window waiting. Today the features are
`partitions` (`PARTITIONS` in `wire.rs`: the helper opens a page in the profile
the `partition` of `Open` names, see
[Private tabs and profiles](#private-tabs-and-profiles)), `content-blocking` (see
[Ads and trackers](#ads-and-trackers)), `sealed-pages` (`SEALED_PAGES`, for
`OpenHtml` and `RenderHtml`) and `passwords` (see
[Saved passwords](#saved-passwords)); `serve` in
`crates/pm-browser-helper/src/main.rs` announces them.

`OpenRequested` reports that a page asked for a new window, so that the window
opens a tab for it, and `PopupOpened`, `AdoptPopup` and `DropPopup` carry the
real popups that keep `window.opener` (see [Tabs](#tabs)). `Loading`,
`LoadFailed`, `Crashed`, `Responsive`, `History` and `PageClosed` report where a
page is in its life, and `Stop` stops a load (see
[Loading, failed loads and crashes](#loading-failed-loads-and-crashes)).

The helper runs each page as a windowless browser of the engine
(`embed::create_browser` in `Dispatcher::launch`,
`crates/pm-browser-helper/src/dispatch.rs`) and replays the window's pointer,
scroll and key requests as the engine's input calls (`embed::mouse_move`,
`mouse_button`, `mouse_wheel` and `key`). The page counts as active only while it
is focused, so `Focus` calls `embed::set_focus`: without it a field shows no
caret or focus ring and a selection paints grey. Cut, copy, paste, select all,
undo (shortcut key with Z) and redo (with Shift+Z, or Y outside macOS), pressed
with the platform's shortcut key (Command on macOS, Control elsewhere), run as
the page's own edit commands, since Chromium binds those keys in a browser shell
that a windowless page lacks (`shortcut_edit` in `src/keys.rs`, carried out by
`clipboard::edit`). The hidden browser never reaches the system clipboard, so the
window owns it: on copy or cut, from a key or the menu, the helper runs a script
in the frame that holds the keyboard (`clipboard::copy_out`) that reads what is
marked there (a text field's selection, otherwise the document's selection as
text and HTML; never a password field), reports it as `Copied`, and for a cut
then deletes it; the window puts the text on its clipboard. On paste, from the
shortcut or the menu, the window reads its clipboard and sends it as `PasteText`,
which replaces the selection: the text, with the rich text as HTML
(`Clipboard::html` in rustle) and the files the clipboard holds, or a picture on
it saved as a PNG in the `pasted` folder of the data directory. Plain text is
typed with `embed::commit_text`. A paste with HTML or files is first offered to
the frame that holds the keyboard as a paste event of its own
(`clipboard::paste_expression`), its `clipboardData` holding the text, the HTML
and the files (at most 25 MB of them, and only absolute paths of files that can
be read), so rich editors keep the formatting and pages that take pasted
pictures, such as issue trackers, get them. When the page does not cancel that
event, an editable region gets the HTML with
`document.execCommand('insertHTML')` and a plain field gets the text. With
nothing on the clipboard the window falls back to the engine's own paste.

A script the helper runs in a page hands its value back as one console message
that starts with a prefix only the helper knows; the page listener takes such a
message out of the console, so a page cannot forge an answer (`scripts.rs`). The
picker and the agent tools use the page's DevTools protocol through the engine
(`cdp.rs`, `embed::send_devtools_message`). The developer tools are the engine's
own frontend, served on a loopback port the helper chooses at random when it
starts (`free_port` in `main.rs`, `inspector::serve_on`) and opened as a second
page; the engine accepts script connections to it only from that frontend's
origin (`remote-allow-origins`), and no other page may navigate to the port
(`inspector::reaches`). Any program of the machine can still reach that port,
since the engine offers no way to open it later or to keep it from programs that
send no origin.

### Keyboard, pointer and input methods

Keys go to the page as Windows virtual-key codes (`browser_keys.rs` in
`crates/pandemonium/src/app`). A letter, digit or punctuation mark of a US
layout takes the code of the key that types it, so Control+/ or Control+[
reach the page with their key; a character of another layout, a dead key and
the media, volume and browser keys take the code of where they sit on the
keyboard; the number pad, Insert, the context menu key, the locks, the function
keys up to F24 and the modifier keys have their own codes. A key types text
only while Control, Alt and Command are up, Enter included. The helper sends a
press as a raw key-down with that code and, when the key carries text and
Control and Command are up, a character event for it, or the whole text with
`embed::commit_text` when it is more than one UTF-16 unit; a release is a key-up
(`actions` in `crates/pm-browser-helper/src/keys.rs`). On Linux it also gives
the engine the X11 keycode of the key (`native_code`), from which the engine
derives the key's DOM `code`. Beyond the editing shortcuts above, the helper
binds no keys of its own, so a windowless page gets no editing movements from
the system, such as those of Command and Option with the arrows on macOS.

Pointer moves, presses, releases and the wheel go to the engine's input calls
with the position in the page's logical pixels, the modifiers held and, for a
press, the click count. The helper does no hit-testing of frames of its own:
what a pointer event reaches is up to the engine. The agents' click, hover and
drag tools send their own events through the page's DevTools protocol
(`Input.dispatchMouseEvent`).

What an input method composes in a page goes to it as `Compose`, which the
helper hands to the engine with `embed::compose`; finished text comes as
`CommitText` and is typed with `embed::commit_text`, and empty `Compose` text
ends a composition without typing. When the engine reports the boxes of the
characters under composition (`PageView::on_composition_bounds`) the helper
reports `Caret`, the right edge of the last box and its height, and the window
puts the candidate window there.

The primary, secondary and middle buttons go to the page with their presses,
drags and releases, and the page follows the pointer while any of them is held,
wherever it goes in the window. Releasing a secondary or middle button outside
the window is not seen. The wheel and trackpads send their exact distance
(`exact_dx`, `exact_dy` on `Scrolled`, with the whole pixels in `dx`, `dy` for
older helpers), with `precise` set for a turn that is not a whole number of
wheel notches, which the window counts as 48 logical pixels; the helper rounds
the exact distance to whole pixels for `embed::mouse_wheel` and ignores
`precise`.

The page's cursor maps to the closest one the window can draw (`cursor_of` in
`page.rs`): the arrow, the hand (also for `alias`, `copy`, `context-menu`,
`zoom-in` and `zoom-out`), the text caret, the crosshair (also for `cell`), busy
(also for `progress`), help, the four resize handles, grab and grabbing, move
(also for `all-scroll`), and not-allowed (also for `no-drop`). Cursors the window
has no shape for, such as `none`, show the arrow.

When the app's main window loses the keyboard to another application, every
page is blurred as if it lost the keyboard, and the page that held it is
focused again when the window comes back.

## Opening a dev server

When a program started in a shell serves a web page, the browser opens on it.
The server that runs the shell finds the page (`crates/pm-server/src/serving.rs`,
wired into `terminals.rs`), so it works for remote projects too, and tells the
window with `terminal_serving`. It takes three agreeing signals:

1. a line of the shell's output holds a bare `http://` address of a local port,
   such as vite's `Local: http://localhost:5173/`;
2. the port was not listening when the reader last pressed Enter in that shell;
3. the port listens now (`/proc/net/tcp` on Linux, `lsof` elsewhere).

The port is never sent a request, and programs that no shell of
the window shows, such as servers started in another terminal, are left alone.
An agent's browser tools still open any local page it asks for.

The window then opens the browser on the address, or sends an open browser to
it, over the same SSH forward as any other page of that machine. It happens
once for each address a command prints. A tab that is open on another
page is left there when a different server starts, since the reader or an agent
is using it, and the server's page opens in a new tab behind it (see
[Tabs](#tabs)); the tab shown goes to a server's page when it shows nothing or
an error, and every tab on a page of that same server loads it again where it
is (`served_move` in `pm-components/src/browser.rs`). A page is the same server's by the address the server reports, so `127.0.0.1` and `[::1]` count as `localhost`, and a tab on a remote machine, whether carried over SSH or reached directly, is compared by the remote address it shows, not the local one that carries it. It happens only while the embedded browser is on
and installed, and Settings, under Browser, can turn it off. A shell in a dev
container is not seen, since its ports are the container's.

## Tabs

The pane has a strip of tabs above the address bar: a chip for each tab, with
its title (or address while it has none), a close button, and a button for a
new tab. Ctrl+T and Ctrl+W open and close one while a page has the keyboard.
Each tab is its own `View` in the helper with its own history, zoom, find bar,
picking mode, permission questions and certificate page, and keeps a number for
as long as it lives; the window drives the views by that number
(`Web::pages` in `app/browser.rs`) and drops a view when its tab is gone. The
address bar, the buttons and the developer tools belong to the tab shown, and the
developer tools move to another tab when it is shown. At most 32 tabs are open;
when the strip cannot give each at least 84 pixels it scrolls, and showing a tab
scrolls the strip to it. Only the tab shown is painted into the window and
resized; the others keep their last picture.

A page that asks for a new window (`window.open`, a link with `target=_blank`)
no longer loads in place: the helper opens nothing and reports `OpenRequested`
(page, address, whether the request is an agent's, and the `partition` of a
script's context) for an `http` or `https` address, and the window opens the
address in a new tab on the same machine as the page that asked
(`popups::requested` in `crates/pm-browser-helper/src/popups.rs`). The reader's
own request is shown at once; an agent's, which only a shown context of
`browser_run` makes (see [Scripts, contexts and recipes](#scripts-contexts-and-recipes)),
opens behind the tab shown.

A real popup, `window.open` with a features string (the engine's
`NewWindowKind::Popup`) to a web address or to a blank page a script fills in
afterwards, is different: sign-in and payment flows need the new window to keep
`window.opener` and to close itself when it is done. The helper lets the engine
make that window at once, holds it and reports `PopupOpened` (opener, the
helper's number for the window, address, and the agent flag as for
`OpenRequested`, always false for a popup). The window opens a tab for it whose
first command is `AdoptPopup` instead of a load, and `popups::adopt` makes the
held window that tab's page: the page's number is bound to the window's
(`engine::bind`), its view paints into the tab's surface, it is sized to the
pane at the pane's scale and gets the console recorder, the tools and the login
script as any page does, and its address and title are sent as they stand, since
it may have loaded already. A popup lives in its opener's profile, in memory
when the opener's is. When the strip is full the window answers `DropPopup` and
the helper closes the window; one the window never answers is closed after 30
seconds. When the popup calls `window.close()` the helper reports `PageClosed`
and the window closes its tab. Links with `target=_blank` and `window.open`
without features still become plain tabs through `OpenRequested`.

For a remote project a tab keeps the machine its page is on, so its address is
resolved over the same SSH forward as before, and a window that restores a
saved browser opens every tab on its own machine.

The tabs are kept in the window's saved state, for each session, in the order of
the strip: each with address, machine, title, the agent mark, the lock and the
pin, and the one shown (`SavedBrowserTab` in `crates/pandemonium/src/view.rs`).
A restored tab shows its saved title until its page reports one. Sealed and
private tabs are not kept. State saved before tabs, which has one address,
restores as one tab.

### Pinned tabs and the menu of a tab

A secondary press on a tab opens its menu (`browser_tab_menu.rs` in
`pm-components`): New Tab, New Private Tab, Reload, Pin Tab or Unpin Tab, Close
Tab and Close Other Tabs, which leaves pinned tabs open. A pinned tab moves to the
end of the pinned tabs at the start of the strip and is drawn compact, its glyph
alone, 36 pixels wide (`PINNED_WIDTH`); unpinning puts it right after them. The
strip always draws the pinned tabs and scrolls only through the others
(`Browser::strip_window`). Pins are kept across a restart, and a restored browser
puts its pinned tabs first.

### Private tabs and profiles

Every page lives in a profile of the engine, its session of a partition, which
holds its cookies, storage, cache and sign-ins. `Open` names it in `partition`
(`View::open_in` in `pm-browser`); the window picks it for each tab when its page
opens (`WorkspaceState::browser_partition` in
`pm-components/src/browser_profiles.rs`):

- A private tab, from Ctrl or Cmd+Shift+N or the menu of a tab, lives in
  `private`, a profile the engine keeps in memory only. The strip marks it with a
  detective. Nothing it visits or zooms is remembered (see
  [What the browser remembers of sites](#what-the-browser-remembers-of-sites)),
  a closed private tab is not offered to open again, and it is not kept across a
  restart. A link or a window a private page opens is a private tab too
  (`browser_tab_inherit`). When the last page in a profile kept in memory
closes, the engine drops the profile's context, which empties it: cookies,
storage, cache and HTTP authentication (`partitions::profile_of`).
- With "A browser profile for each project" on under Browser in Settings
  (`project_browser_profiles` in `GeneralSettings`), the tabs of a session live
  in `persist:project-<hash>`, kept on disk, the hash the FNV-1a of the project's
  address (`Project::path_hash`), so a sign-in in one project is not seen by
  another and the profile is the same after a restart. A browser shown outside
  any session uses the project the page shows. The setting applies to pages
  opened after it changes.
- Otherwise a page lives in the profile every page shares, as before.

The helper names the profile in `BrowserOptions::profile`
(`partitions::profile_of`): a name that starts with `persist:` is kept on disk
under `partitions/` in the helper's profile folder, in a folder made of the name
and a digest of it, and any other name is kept in memory only; the engine makes
each profile's context the first time a page asks for it. A popup lives in its
opener's profile. A helper announces the feature `partitions`
(`PARTITIONS` in `wire.rs`); the window opens a page in a profile other than the
shared one only on a helper that announced it, and otherwise shows the tab a
notice to update the browser, so a private page never lands in the shared
profile.

### Tabs belong to a session

Every session has a browser of its own: its tabs, the tab shown, its developer
tools and the width they were given. One helper serves the whole window, with a
page for each tab of every session, so a page kept by a session you left is still
there, with its history, when you come back. Tab numbers are unique in the window,
which is how the pages of different sessions are told apart.

The browser of the session shown is `WorkspaceState::browser`, which the rest of
the window reads and changes; the browsers of the other sessions wait in
`WorkspaceState::browsers`, by the `scope` of the session that owns them, a
number that stays with a session however the sessions are renumbered
(`pm-components/src/browser_scope.rs`). Opening another session, or a page that
is no session's, swaps them, and a browser whose session is gone is dropped.

Work on the tabs of a session the reader is not looking at, such as an agent's
tool call or a dev server found for it, enters that session's browser and leaves
it again, with the page the reader is on unchanged (`browser_scope_enter` and
`browser_scope_leave`).

An agent can only reach its own session's tabs. The server gives each session its
own token for the tools endpoint when its agent starts, so every call says which
session made it (`browser_call`, see [protocol.md](protocol.md#browser-tools)).
The window runs `browser_tabs` and every other tool on that session's tabs, and
`tab` names a tab among them: a number from another session is the same as a
number that does not exist. A dev server found for a session, from a shell of
the session or by watching the ports, opens in that session's browser only.

The saved state keeps the browser of the session that was shown, and in
`session_browsers` the others by machine and the server's number for the session;
a window restores each as the server lists its sessions. State saved when one
browser belonged to the whole window restores into the session that was shown.

### Locking a tab against agents

The padlock in the address bar locks the tab shown. While it is locked the tools
that change a page are refused with a message that says to open a tab of one's
own: every tool except `browser_snapshot`, `browser_screenshot`,
`browser_console`, `browser_get_bounding_box`, `browser_wait`,
`browser_record` and `browser_network`, which only read (`changes_page` in
`pm-components/src/browser_tabs.rs`; a tool nobody listed counts as changing the
page). Closing a locked tab by `browser_tabs` is refused too. A tab an agent
opened carries a sparkle mark in the strip and cannot be locked: agents may
always work in it. The check is made by the window, before a call reaches the
helper, so it holds for agents of remote servers as well.

### Tabs for agents

`browser_tabs` is a tool handled by the window alone; the helper never sees it.
`action` is `list` (every tab: number, title, address, and marks for the tab
shown, the tools' tab, agent tabs and locked tabs), `open` (an agent's tab
behind the one shown, on `url` or blank, which then is the tools' tab), `select`
(makes `tab` the tools' tab without changing what the reader sees) and `close`
(`tab`). Every other tool takes an optional `tab`. Without it a tool works on the
tab an agent last opened, selected or named, and when there is none on the tab
shown, so an agent that never uses tabs works as before, in the tab the reader
looks at. `browser_navigate` with no tab open opens one marked as an agent's.
The helper pins every call to the page the window named (`pinned` in
`crates/pm-browser-helper/src/browser_agent.rs`), replacing any `tab` in the
arguments.

## WebGL

Pages get WebGL and WebGL2. The engine's windowless configuration
(`Config::windowless`) does not turn hardware acceleration off while the machine
has a display, so a machine with a GPU runs WebGL on it. With no `DISPLAY`, such
as a headless or remote Linux box, it chooses Chromium's headless platform with
ANGLE's SwiftShader and passes `enable-unsafe-swiftshader`, so WebGL falls back
to the software renderer, which recent Chromium offers only with that switch.
The page still paints through the windowless browser into the surface files; the
window never reads GPU textures.

## When a page counts as loaded

`browser_navigate` ends when the page's load event has fired, or after 15
seconds, and the page has then settled: its document has not changed for 100
ms, or 1.5 seconds have passed (`Page::navigate` and `settle.rs` in
`hermit-agent`). Tools that act on a page, such as a click, settle the same way
with a limit of 0.6 seconds. `browser_back`, `browser_forward` and
`browser_reload` wait for the load to end for up to 20 seconds. A move inside one
document, which single-page apps make, counts as arriving without a load. A page
that fails to load ends the call with the engine's reason. The answer says the
address, the title and the HTTP status of the document. `browser_wait` waits for
text, a selector or an element, or its absence, for `timeout_ms` (5 seconds by
default, at most 60).

## What agents can do with a page

Besides navigating, reading and clicking, the tools can hover (`browser_hover`),
drag (`browser_drag`, by element or point, with real mouse events; HTML drag and
drop is completed through `Input.setInterceptDrags`), fill several fields at
once (`browser_fill_form`), outline an element for the person watching
(`browser_highlight`), measure one (`browser_get_bounding_box`), take a picture
of the whole page or one element (`browser_screenshot` with `full_page`, `ref`
or `selector`; it uses `captureBeyondViewport`, and a full-page picture is cut at
16000 pixels) and set the viewport size (`browser_resize`).

`browser_resize` sizes the page's viewport with
`Emulation.setDeviceMetricsOverride` (see Display scale), so the size stays
through navigation. It does not fight the pane: after a `Resize` request of the
pane the helper sends the override again, so the page keeps the emulated size.
`reset` gives the size back to the pane.

### The console and the network

The tools' console and network views (`console.rs` and `network.rs` of
`hermit-agent`) keep the latest 200 console entries and requests of each page;
`netview.rs` filters them and writes them for agents.

Each console entry has a number that counts up for the page, the time it was
written, its level, its source (`address:line:column`, from the protocol's call
stack or location) and, for uncaught exceptions, `console.error`,
`console.assert` and `console.trace`, its call stack, at most 12 frames.
`browser_console` writes an entry as `#12 10:04:05.120 [error] Uncaught
TypeError: … (http://…/app.js:10:5)` with the stack indented below it, and ends
every answer with `[cursor: N]`: given back as `since`, it returns only the
entries written after that answer, so an agent can poll without reading old
entries again. The console lines added to the prompt come from the helper's own recorder of the page's console (`console.rs`): it keeps the last 500 lines of a page and hands on the last 200 of the same
entries.

`browser_network` lists requests as `#number METHOD url -> status (type)`.
`type` keeps resource types as the engine names them (`xhr`, `fetch`,
`document`, `script` and so on, several separated by commas), alongside
`filter`. When a request of a text type finishes, the recorder reads its body
at once with `Network.getResponseBody`, while the engine is sure to have it, and
keeps it cut to 8000 characters, so a body is still there after the page
navigates. The kept bodies are bounded: past about a million characters the
oldest are dropped, and their request says so. What the request sent (its
`postData`, read with `Network.getRequestPostData` when the event leaves it out)
is kept too, cut to 4000 characters, and shown with `request`.

`wait_for` makes `browser_network` wait until a request whose address matches
finishes, then gives it in full like `request`. The pattern is text the address
contains, or, with `*` in it, a pattern over the whole address where `*` is any
run of characters. A matching request that finished since the previous tool
call started counts too, so a click followed by `wait_for` does not miss a
response that came back during the click. `type` narrows it and `timeout_ms`
(10 seconds by default, at most 60) bounds the wait.

### Recording what agents do

`browser_record` with `action` `start` begins a recording
(`recording.rs` of `hermit-agent`); `stop` ends it and answers with
its summary, and `status` says whether one is under way. Recordings are kept
per agent session: the window names the session that made each call in the
`session` and `session_name` fields of `Tool` (`session-<scope>` and the
session's title, `browser_caller` in `pandemonium/src/app/browser.rs`), and
`browser_record` starts, stops or describes only the recording of the session
that calls it. While a session's recording runs, every tool call of that
session is kept as a step with the tool, its arguments (cut to 2000
characters), whether it worked, the start of its answer, the page's address and
a PNG of the page taken after it (skipped while a dialog stops the page, and
after five seconds); other sessions' calls are not. `browser_tabs`, which the
window answers itself, is handed to the helper afterwards as `RecordStep`, with
what it answered and the page the session's tools now work on to picture; with
no such page the step is kept without a picture. `browser_record` itself is not
a step. The steps go in the folder the agent named, which must be absolute and
not one another session records into, or else in a folder named by the time,
the session's title and its key under `recordings` in the helper's profile folder (`recordings_dir` in `browser_agent::install`):
`NNN-tool.png` for each step, `steps.json`, and `summary.md`, a numbered list
that links the pictures, rewritten after every step. A recording stops itself
after 500 steps.

Secrets are never kept (`secrets.rs` of `hermit-agent`). Before a recorded
`browser_type` or `browser_fill_form` runs, the tools ask the page whether each
field they type into is a password field, has `autocomplete` `current-password`,
`new-password` or `one-time-code`, or is named like a password, secret, token or
one-time code; the text typed into such a field is kept as `[redacted]`, and the
field stays marked as secret, even if the page later turns it into a plain
field. Any argument whose name looks like a password, token, secret, API key,
credential or cookie is redacted whatever the tool. Before each step's
screenshot every secret field is blurred and given `-webkit-text-security:
disc`, and put back as it was after.

Each step also travels to the window in the `step` field of the tool's
`ToolDone` result (`RecordedStep` in `pm-browser/src/wire.rs`), with the
session's key and name. The window reads the step's picture, leaving the file
where it is, and adds the step to the `steps` of the browser that holds the tab
it ran on (`pm-components/src/browser_steps.rs`), so each session's steps show
in its own browser. The first step of a session's new recording drops that
session's older steps and opens the panel of steps beside the page; a film
strip button in the toolbar opens and closes it while there are steps. While
the panel holds steps of more than one session, a row above it lists **All
sessions** and each session by name, to list one session's steps alone. The
panel shows the screenshot of one step with its tool, session, arguments,
answer and address, buttons that step back and forth through the steps listed
to replay the work, and below them every step listed with a thumbnail;
pressing one shows it, and **Latest** goes back to following each new step as
it arrives. The `browser-steps` snapshot shows the panel.

### Scripts, contexts and recipes

`browser_run` runs a whole flow in one call and answers only with what the
script returns (the `sandbox` module of `hermit-agent`). `script` is the body of
an async function run in a QuickJS context that holds nothing but the API, with
a heap of at most 64 MiB: the tab of the call as `page`, `browser.newContext`,
`check`, `log`, `sleep` and `parallel`. Each page method, such as `goto`,
`click`, `fill`, `type`, `select`, `waitFor` or `screenshot`, runs the browser
tool of the same name on that page, through the same origin restriction, and
throws the tool's text when it fails. The answer is JSON: `ok`, `value` (what
the script returned), `error`, `checks` with `passed` and `failed`, `logs`,
`steps`, `ms`, `recipe` and `recording`. `ok` is false when the script threw,
went `timeout_ms` (30 seconds by default) without starting or finishing a browser
call, ran past ten minutes in all, or a check failed. `base_url` makes
relative `goto` addresses whole; the window resolves it as it resolves
`browser_navigate`'s `url`, so it is how a script reaches a remote project's
server.

Requests are data in scripts: `waitForResponse(pattern)` waits as
`browser_network`'s `wait_for` does, a request that finished since the step
before started counting, and gives `{ url, method, type, status, failure,
finished, body }`; `requests(pattern)` lists what the recorder holds, and
`count(pattern)` gives `{ total, statuses, failed }`, `statuses` mapping each
status as text to how many had it.

`browser.newContext({ device, viewport, locale, timezone, userAgent,
headless })` makes a context: a profile kept in memory named `context-<pid>-<n>`
that no tab and no other context shares, so its cookies and storage start
empty, emptied when the context closes or the run ends (the engine drops a profile kept in memory with its last page).
`device` takes the presets of `browser_emulate`; `locale` sets
`Emulation.setLocaleOverride`, `timezone`
`Emulation.setTimezoneOverride`. A context is headless unless `headless` is
false: its pages are pages of the helper that no tab shows, numbered from
`HEADLESS_FIRST` (2^29), which report nothing to the window. A context shown in the pane asks the
window for each page as a page asks for a new window, `OpenRequested` with the
context's `partition`; the window opens an agent's tab behind the one shown in
that profile (`BrowserTab::context`), leaves the tools' tab as it was and never
saves the tab, and the helper hands the tab's page to the script when its
`Open` arrives. Closing such a page reports `PageClosed`, which closes the tab.
At most `limit` pages of contexts are open at once (4 by default, at most 8);
`newPage` waits for a free one, and `parallel(items, fn, limit)` runs `fn` on
the items that many at a time, giving each `{ ok, value }` or `{ ok: false,
error }`.

Clicks and typing can look like a person's: `browser_click` with `human`, and
`click` in scripts with `{ human: true }` or the run's `human`, scrolls the
element into view smoothly, waits for the scroll to stop, glides the pointer
there along an eased path from where it last was, and lingers before pressing
and letting go. `browser_type` with `delay_ms` (at most 1000), and `type` in
scripts, sends a key press and release for each character with that delay
between them.

`save` keeps the script, with `base_url`, `human`, `limit` and `timeout_ms`, as
a recipe in `recipes/<name>.json` of the helper's profile folder; `recipe` runs
one by name, `list` lists them, and `record` records each step of the run as
`browser_record` does, named in `recording`. The list button in the toolbar
opens the panel of recipes (`pm-components/src/browser_recipes.rs`): it lists
them through `browser_run` with `list` on the tab shown, and **Run** runs one
recorded on that tab as the session `recipes`, with no agent; the answer goes to
the panel, not to a server, and the panel shows whether it passed, a row for
each check with its mark and detail, and the folder of its recording. The
`browser-recipes` snapshot shows the panel.

## File pickers

A click on `<input type=file>` makes the engine ask for a file chooser. The
helper has no window to put a dialog in, so `chooser::asked`
(`crates/pm-browser-helper/src/chooser.rs`) runs the `zenity` program for it, on
a thread of its own so the engine's loop keeps running while the reader chooses,
and hands the page the paths chosen; with no `zenity`, or nothing chosen, the
chooser is cancelled. The files are the reader's own, on the machine the window
runs on. Sealed pages cancel every chooser.

An input with `webkitdirectory` gets a folder dialog, and a save request a save
dialog. The input's `accept` becomes one filter of the extensions it names
(`.pdf`, or common types such as `image/*` and `application/json`,
`extensions_of`) followed by "All files", since `accept` is only a hint.

## Dropping files on a page

Files dragged from a file manager and let go over the page go to the page, so
upload drop zones work. The pane's window of the page is a rustle drag and drop
target for `DragData::FilesList` (`page_file_drop` in
`crates/pm-components/src/browser_pointing.rs`); on the drop the window sends
`DropFiles` with the paths and the point of the page as a `Chrome` action, and
`menu::drop_files` in the helper hands the files that exist to the engine, which
enters, moves over and drops them at that point as a drag from a file manager
does (`embed::drop_files`). The desktop hands
the paths over only on the drop, so the page sees no drag while the files are
held over it. A page that does not take the files would open the first one,
which the guard that keeps the page on web addresses stops. Sealed pages, reader
view and the developer tools take no files.

## Drop-downs and date pickers

Chromium draws the popup of a `<select>` and of a date, time, date-and-time or
month input as a separate widget. The engine reports the paints of the page's
own view only and the helper draws no widget of its own, so those popups do not
show in the pane yet; an agent chooses an option with `browser_select_option`.

## Dialogs

`alert`, `confirm`, `prompt` and `beforeunload` are handled in
`crates/pm-browser-helper/src/dialogs.rs`, called from `PageView::on_dialog`. The
engine stops the page until a dialog is answered, and while it is stopped
DevTools commands such as `Runtime.evaluate` do not answer, so an agent's call
would hang with it. The helper therefore takes charge of every dialog
(`dialogs::opened`) and answers it later through the engine's reply: from the
reader, from an agent or by itself.

- `alert`, `confirm` and `prompt` are kept as the open dialog of the page, with
  its kind, message, the starting text of a prompt and the page's address.
  `browser_handle_dialog` answers it (`dialogs::answer_for_agent`). While a
  dialog is open every tool that talks to the page (everything but
  `browser_console`, `browser_network` and `browser_record`) returns at once with
  the dialog described instead of hanging; a tool that makes the page open one
  returns as soon as it does (`PageHost::dialog_pending` in `agent_pages.rs`).
  Every answer ends with a "Dialogs" list of what is open and what closed since
  the agent was last told (`dialogs::report`).
- A dialog nobody answers is dismissed after 60 seconds, and a second dialog
  while one is open is dismissed at once.
- `beforeunload`: `PageView::on_leave_prompt` answers that the page stays, so a
  page that asks to be asked before it is left is not left, and the reader is
  not asked.

When no tool of an agent runs on the page, the reader's own click made the
dialog open, so the helper reports it as `Chrome { report: Dialog }` with a
number, its kind, message, starting text and the page's host. The pane draws a
sheet over the dimmed page ("example.com says", the message, a line for a
prompt's answer, OK and, for `confirm` and `prompt`, Cancel;
`crates/pm-components/src/browser_chrome.rs`). Enter answers OK and Escape
Cancel. The answer goes back as `Chrome { action: AnswerDialog }`, which the
helper takes only while that dialog is still the open one. When the dialog
closes another way, such as an agent answering it or the timer, the helper
reports `DialogClosed` and the sheet goes away. A page that opens more than
three dialogs in 30 seconds has the rest dismissed unseen.

Known limit: a page that asks to stay at a `beforeunload` prompt is always kept,
also while a tool of an agent runs on it.

## Keeping the reader safe

Pages are not trusted. The helper (`safety.rs`, `permissions.rs`, `certificates.rs`) refuses by
default and tells the window when it needs the reader's say; the window shows
it in the pane (`crates/pm-components/src/browser_safety.rs`) and sends the
answer back. What the reader answers is remembered by the helper only until it
ends, and never written to disk.

- **Permissions.** Camera, microphone, location, notifications, clipboard
  reads, MIDI, pointer lock, idle detection and window management are asked
  for, per origin and permission, in a bar above the page with Allow and Block
  (`PermissionAsked`, answered with `PermissionAnswer`; `permissions.rs`).
  Everything the engine does not name, such as opening other programs, USB and
  serial, and sharing the screen, is refused without asking. A question nobody
  answers within two minutes, or whose page moved on or closed, ends as a no and
  is not remembered (`PermissionCancelled`). A remembered Block always holds, and
  a remembered Allow is applied without asking again. Answers are remembered per
  origin and permission, for every profile, until the helper ends.
- **Certificates.** A site whose certificate is not trusted does not load. The
  helper keeps the engine's refusal (`certificates::problem` refuses the site) and
  reports `CertificateError` with the address, the engine's error name, who the
  certificate is for, who issued it, its SHA-256 fingerprint and when it
  expires. The pane shows "Not secure: certificate not trusted" in place of the
  page. Go back sends `CertificateChoice { proceed: false }`. "Proceed anyway
  (unsafe)" needs two presses and sends `proceed: true`; the helper then trusts
  that origin with that certificate until it ends and loads the address again.
  A certificate error in anything but the page's own document is refused and
  never offered.
- **Downloads.** A download is saved without a dialog into the reader's
  Downloads folder. The helper takes only the last part of the proposed name,
  replaces characters file systems treat specially, drops leading dots, avoids
  names Windows reserves, and creates the file exclusively, adding ` (1)`, ` (2)`
  before the extension when the name is taken, so nothing is overwritten.
  Pages and their developer tools may download; sealed pages may not. Each
  download gets a number and is reported as `Chrome { report: Download }` with
  the bytes received and in all, at most four times a second, and once more
  when it finished, failed or was cancelled. The toolbar then has a downloads
  button, accented while one runs, which shows the list over the top right of
  the page: each with its name and progress, a button to cancel a running one
  (`CancelDownload`; the partial file is removed), and for a finished one buttons
  to show it in its folder (`ShowDownload`) or open it (`OpenDownload`). Nothing
  is opened unless the reader asks. A new download opens the list.
- **Sharing the screen.** `getDisplayMedia` is refused without a question
  (`permissions::words_of` never asks about it). `ScreenShare` and
  `ChooseScreen` are in the wire for a chooser of screens and windows, which the
  helper does not send or read yet.
- **Origins for agents.** Settings, under Browser, has "Restrict agent browsing"
  (off by default) and a list of origins. While on, the tools of agents may take
  the page only to `localhost`, `127.0.0.1`, `[::1]` (any port) and the listed
  origins. An entry with a scheme, such as `https://docs.rs`, is that origin; one
  without, such as `staging.example.com:8443`, is that host and port over
  `http` and `https`, and without a port the usual one. The window sends the
  setting with `AgentOrigins` when the helper starts, before any page, and
whenever it changes. `hermit-agent` checks it for the navigation tools and, with
the engine's `Fetch` domain, for what a page requests while a tool of an agent
runs on it and for five seconds after the last one ends, and
`browser_agent::guard` checks it in `PageView::on_navigation` for the main frame
and frames, so a redirect or a link a click follows cannot leave the list
either. The reader's own moves are not limited.
  A refusal says which origin was refused and where to change it.

## Ads and trackers

Settings, under Browser, has "Block ads and trackers", on by default
(`block_trackers` in `GeneralSettings`). The window sends it, with the setting
for passwords, as `Privacy { block_trackers, save_passwords }` when the helper
starts and whenever either changes; a helper that announces
`content-blocking` in `Features` carries it out.

The helper (`crates/pm-browser-helper/src/blocking.rs`) drives the engine's
blocker (`hermit_engine::adblock`), built from EasyList, EasyPrivacy and the
uBlock Origin filters and unbreak lists, which the helper fetches with the
engine's own network stack (`embed::fetch`) into `lists/` under
`content-blocking` in its profile folder. The filter engine is compiled from
them on a thread of its own and kept in that folder too, so a start loads the
compiled file instead of fetching. Lists older than four days are fetched again;
the helper looks every six hours, and a failed fetch is tried again an hour
later at the earliest. Until the first engine is built, nothing is blocked.

In every profile pages of the web live in, the engine hands each request to the
blocker: a request the lists name is cancelled, and the rules that hide elements
are run in each frame as it starts loading. A page's own document is never
blocked. Nothing is blocked on a page whose top frame is on this machine
(`localhost`, names under `.localhost`, `127.0.0.0/8`, `[::1]` and `0.0.0.0`),
so a dev server is never changed, nor on a site the reader let through. Sealed
pages never see the blocker.

The helper counts the requests it stopped on each page since its document
loaded and reports them, at most four times a second, as
`Chrome { report: Blocking { on, blocked } }`, also after each navigation. The
toolbar then shows a shield (`browser_privacy.rs`): accented with the count
while it blocks, and crossed out while the site is let through; its tooltip
says what pressing it does. Pressing it sends
`Chrome { action: SiteBlocking { on } }`, which lets the page's host through,
or blocks on it again, keeps the choice in `content-blocking/allowed-sites.json`
and loads the page again.

A stopped request is cancelled before it goes out, so it never reaches the
network. Agents see the same page as the reader: the blocker works while their
tools run too.

## Saved passwords

Settings, under Browser, has "Offer to save passwords", on by default
(`save_passwords` in `GeneralSettings`), carried out by a helper that announces
`passwords`.

A script of its own, `assets/login.js` in `crates/pm-browser-helper`, runs in the
scripting world `pm-login` of the top frame of every page of the web that lives
in a profile kept on disk; sealed pages, developer tools and private tabs never
run it (`passwords::enable`). It finds the
login form around a field: the first password field of its form, or of the
page when it is in none, and the field with `autocomplete` `username` or
`email`, else the last text, email or telephone field before the password. It
tells the helper (`passwords/mod.rs`, through a binding only that world can call) when the reader sends one: by submitting
the form, pressing Enter in a field of it, or pressing a button while its
password holds something. The page's next navigation within a minute, a new
document or a change of its address in place, then offers to save the login as
`Chrome { report: OfferPassword { id, origin, username, update } }`, unless the
origin was refused or the login is saved as it is. The pane shows a bar over
the top of the page: "Save the password of ada for example.com?" with Save,
Never for this site and Not now, or Update when the user name is saved with
another password. The answer is `Chrome { action: AnswerPassword { id, save,
never } }`. An offer nobody answers closes after two minutes
(`PasswordOfferClosed`).

Logins are kept by origin in `passwords.json` under the helper's profile,
readable by its owner alone, by `passwords/vault.rs`. Each login, user name and
password together, is sealed with AES-256-GCM under a fresh nonce and a random
key that the system's keychain holds: the Keychain on macOS, the Credential
Manager on Windows, and on Linux the Secret Service. Only the origin is written
in the clear.

Where there is no keychain, such as a desktop without a keyring, the logins are
kept instead in `passwords-primary.json`, sealed by a primary password the
reader chooses (`passwords/primary.rs`). Its key is derived with scrypt (N
2^15, r 8, p 1, a random 16-byte salt) and seals each login with AES-256-GCM
under a fresh nonce. `passwords-primary.key.json` holds the salt, the cost and a
verifier, a known text sealed with the key, never the password or the key. The
helper logs which of the two it uses when it starts. `PANDEMONIUM_BROWSER_KEYCHAIN=off`
makes it behave as if there were no keychain.

The key lives in the helper's memory only, so the vault is locked whenever the
helper starts. When a login is to be saved, or a login field takes the keyboard
on an origin with saved logins, while it is locked, the helper asks the pane
with `Chrome { report: PrimaryPassword { create, origin, problem } }`: `create`
the first time, when none is set. The pane shows a sheet over the page
(`browser_privacy.rs`) with a hidden line, typed twice when choosing one, that
takes the keyboard; the answer is `Chrome { action: PrimaryPassword { password }
}`, `null` when the reader turns it down with Cancel or Escape. A refused
answer, shorter than eight characters or not the password set, is asked again
with `problem` saying why; a right one unlocks the vault until the helper ends,
reports `PrimaryPasswordClosed` and carries out the save or shows the list of
logins. A page whose reader turned the question down is not asked again on a
login field before it navigates. Turning the setting off closes the question.

When a field of a login form takes the keyboard on an origin with saved logins,
the script sends where the field is, and the helper reports
`Chrome { report: LoginField { x, y, width, height, usernames } }`, the box in
logical pixels of the page. The pane lists the user names just under the field,
with the passwords hidden; pressing one sends
`Chrome { action: FillLogin { username } }`, and the helper sends that login to
the script, which fills the form when the page is still on that origin and
fires `input` and `change` as typing would. The field losing the keyboard to
another part of the page, the page scrolling or navigating, or the fill takes
the list away (`LoginFieldLeft`); the pane taking the keyboard does not.

Passwords never reach the window, which sees origins and user names only, and
none of this is open to agents: no tool reads the vault, a login sent or a
field focused while a tool of an agent runs on the page is ignored, a fill is
refused then, and sealed pages run no script. A password the reader filled in
is part of the page like anything typed, which the tools that read a page can
see, as they can a password the reader types.

## Sealed pages

An agent can hand the reader HTML of its own: a prototype it shows in the
conversation (the `Show` event with kind `Prototype`) and the mockup of an
answer to a question (`mockup` of an alternative of `Inquire`; see
[protocol.md](protocol.md#event-types)). That HTML is content an agent wrote,
possibly from what it read on the web, so it is never trusted. The helper shows
it in a *sealed page* (`crates/pm-browser-helper/src/sealed.rs` and `render.rs`,
with the engine's sealed context and request filter in `hermit_engine::embed`), in two ways:

- **`RenderHtml { ticket, html, width, height, path, scale }`** renders the
  document offscreen at a viewport and display `scale` (1 when missing; the
  window sends its own, so the PNG is `scale` times the viewport and its
  density is read back from its width) and writes a PNG to `path`, whose cache
  name includes the scale when it is not 1; the answer is
  `HtmlRendered { ticket, path, error }`. The window uses it for the picture in
  a prototype's card (1024 by 640) and in the tile of a mockup (640 by 400).
- **`OpenHtml { page, html, title, width, height, scale }`** opens the document
  as an interactive page, which the window shows as a tab of the session's
  browser when the reader presses Open on a prototype's card or the enlarge
  button of a mockup's tile.

What a sealed page is held to:

- **A session of its own, in memory.** Every sealed page lives in one request
  context of the engine that no profile can name and that is kept in memory: it
  shares no cookies, storage, cache or logins with the pages the reader browses,
  and nothing of it is written to disk. The document is loaded from a `data:`
  address (`sealed::address`), whose origin is opaque, so it has no cookies and
  no storage of its own either.
- **No network.** The engine cancels every request of a sealed browser whose
  address is not `data:`, `blob:` or `about:` (`sealed_allows` in
  `hermit_engine::embed`): fetches, images, scripts, styles, fonts, frames, web
  sockets and beacons. The context is also given a proxy that accepts no
  connection, for loopback addresses too, and a WebRTC policy that opens no
  direct route, and the document gets a content security policy as its first
  element (`CONTENT_POLICY` in `sealed.rs`: `default-src 'none'`, inline scripts
  and styles only, `form-action 'none'`, `base-uri 'none'`, `webrtc 'block'`),
  put after the doctype so the page keeps its rendering mode. Each of these alone
  would stop a request; they are layered.
- **Scripts run, and reach nothing.** The document's scripts run in the page's
  own world, and the helper installs none of its own in it: no console recorder,
  no login script, no tools' client, and a sealed page takes no pick or capture.
- **It stays on its document.** New windows are blocked, the top frame may go
  only to its own document's address and a frame only to what is inside the
  document (`sealed::allows`), a `Load` request is ignored, and `ClearData`
  does nothing.
- **Nothing is asked or saved.** Permission requests are refused without a
  question, file choosers are cancelled, and downloads are cancelled.
- **Agents cannot drive or read it.** A sealed page has no tools' client
  attached, so the helper refuses every tool on it (`tools::start`), as it does
  for the developer tools. The window leaves a sealed tab out of what
  `browser_tabs` lists and resolves, so to an agent its number is a tab that does
  not exist, and the tab is locked. An agent therefore cannot use a prototype to
  carry data to a page it can read, or the other way.
- **Renders are bounded.** A document over 256 KiB (the most the harness lets
  an agent write) is refused, by the window before it asks and by the helper
  again. A render ends after ten seconds, two run at once and at most 64 wait.
  The window names the file after the SHA-256 of the viewport and the document
  (`crates/pm-browser/src/render.rs`), under `sealed-renders` in the user's
  cache folder, so a document is rendered once: a file that is there is read
  without asking the helper, even when the helper is not installed, and files
  older than thirty days are removed. In the window the picture is one of the
  figures, kept by a key of the document and the viewport, so a redraw never
  renders.
- **Nothing waits forever.** The window gives a render fifteen seconds, longer
  than the helper's own ten so that the helper's answer comes first when there
  is one, and then shows "The browser did not render the preview within 15
  seconds." with a Retry button, which asks again for every preview that failed.
  A sealed page that has not painted fifteen seconds after `OpenHtml` is closed,
  and its tab says so; reloading the tab opens the document again.

The helper runs on the machine of the window, as for every page: the document
reaches the window in the session's events, so prototypes and mockups of a
remote project render the same way, and nothing is asked of the server.

Without the helper (the embedded browser off, not installed, or not built for
the system) a prototype's card and a mockup's tile say "Install the browser to
preview" in place of the picture; the title, the labels and the descriptions
are all there, and every answer can be picked. Where the system has a helper,
the placeholder has a button (`offer` in `pm-components/src/exhibit.rs`
decides which): "Install browser" while the helper is missing, which turns
the setting on and so starts the same download as the switch in Settings,
under Browser, and "Turn on browser" while it is installed and the setting is
off. While the download runs the placeholder says what it is doing, and when
it failed it says why, with the button to download again. In a tile narrower
than 264 pixels the button stands alone, and under 140 it is only an icon.
The previews are asked for again once the browser is on and installed.

When the helper runs but did not announce `sealed-pages`, as a helper older
than the window does, the placeholders say "Update the browser to preview" with
an "Update browser" button, and the Open button of a card and the enlarge button
of a tile are disabled with a tooltip that says why. The button closes the
browser's pages, downloads the helper of the window's version again through the
same download as the switch, and renders the previews again with the new
helper. When the helper is still too old after that, as when the release of the
window's version predates sealed pages, or when `PANDEMONIUM_BROWSER_HELPER`
names an old helper (which a download never replaces), the placeholder says
what to do instead: run `make install` or `make run` from the checkout, or
point the variable at a current helper.
Diagrams need no helper: the window draws Mermaid itself.

When the reader sends a sealed tab to an address, the window closes the sealed
page and opens an ordinary one in its place, so a page of the web never runs in
the sealed session. Sealed tabs are not kept across a restart, since their
documents are not.

Known limits: the tools that add a screenshot or the console to the prompt, and
picking an element, do nothing on a sealed page (`capture::refusal`,
`pick::start`).

The decisions of `sealed.rs` have unit tests that need no engine; `make
test-browser` runs the helper's smoke tests.

## Back and forward buttons

The mouse's back and forward buttons go through the history of the page while
the pointer is over it, or it holds the keyboard and is on screen. Anywhere else
they move through the pages of the window, as before.

Whenever the engine reports its loading state (`PageView::on_loading_state`) the
helper reports `History` with whether the page can go back and forward, and the
toolbar greys out the back and forward buttons that have nowhere to go. A helper
older than this report never sends it, and then both stay pressable
(`PageLife::can_go_back` in `crates/pm-components/src/browser_life.rs`).

## Loading, failed loads and crashes

`crates/pm-browser-helper/src/page.rs` reports, from what the engine tells
`PageView`:

- `Loading { loading, progress }` when a navigation of the main frame starts
  (progress 0.25), while the page loads (0.5) and when it stops (1). The engine
  gives no measure of how far a load got, so `progress` is a guess from these
  steps. While a page loads the toolbar's reload button becomes a stop button,
  which sends `Stop` (`embed::stop_loading`), and a thin line over the top of the
  page grows with the progress.
- `LoadFailed { url, code, name }` for the main frame only, leaving out `-3`
  (`ERR_ABORTED`, a load stopped or replaced) and certificate errors (`-200` to
  `-299`), which have their own page (see
  [Keeping the reader safe](#keeping-the-reader-safe)). The pane then shows its
  own error view in place of the page: what went wrong in words for names that do
  not resolve, refused connections, timeouts and being offline
  (`failure_words`), the engine's name and number, and a Try again button that
  loads the failed address again. The address bar shows the failed address. The
  view is drawn by the pane, not loaded into the page, so the page's history and
  what agents read of it are the engine's own.
- `Crashed { reason }` when the process of the page ends, with the engine's name
  for how. The pane shows a view that says the page stopped, with a Reload
  button; loading again starts a new content process.
- `Responsive { responsive }` when the page stops answering or answers again. A
  bar over the page says it is not responding and offers Reload.

The next load to start clears a failure, a crash and the bar. `pm_browser::Lifecycle`
holds what was reported for each page; the window hands it to the tab as
`PageLife` when it changes.

## When the helper stops

The connection to the helper closes when its process ends, which sets the
engine's failure. Each turn `browser_revive` in `app/browser.rs` looks for that:
it drops the engine and every page, answers the tool calls that were running
with what happened, and has every tab that had a page open again, at its last
address or on its sealed document, with a note over it that the browser was
started again; the next load starts a new helper. A helper that stops three
times within a minute is not started again, and every tab says so until the
browser is turned off and on in Settings.

## The address bar

What is typed in the address bar becomes an address in
`crates/pm-components/src/browser_address.rs`. Text with a scheme (`https://`,
`about:`, `data:`) is loaded as it is. A host gets a scheme: `http://` for
`localhost`, loopback addresses, `*.localhost` and `:3000`, which means
`localhost:3000`, and `https://` for anything with a dot or written as
`name:port`. Machines of the local network get `http://`: IPv4 addresses,
`name:port` without a dot (`devbox:8080`), and names ending in `.local`,
`.lan`, `.internal`, `.home.arpa` or `.test`. A single word is a host, over
`http://`, when it goes on with a slash (`devbox/`) or is a host without a dot
the reader visited before. Everything else is searched for: text with spaces,
and other single words, such as `react`. The engine is the setting "Search
engine" under Browser (`search_engine` in `GeneralSettings`: DuckDuckGo, Google,
Bing, Brave or Startpage). Nothing typed loads `about:blank`.

While the reader types in the bar, a list under it suggests up to six addresses
visited before whose address or title holds the text, those starting with it
first, then the most visited and most recent; pressing one goes there.

### What the browser remembers of sites

The server on the reader's own machine keeps the zoom of each origin the reader
zoomed and the last 500 addresses visited with their titles, in
`browser-sites` in its data folder (`crates/pm-server/src/browser_sites.rs`,
with the rules for recording and suggesting in
`crates/pm-protocol/src/sites.rs`). It belongs to the reader rather than a
project, so the window always uses the local server for it, never a project's
remote one, through the `browser_sites`, `browser_visited`, `browser_titled`
and `set_site_zoom` requests described in [protocol.md](protocol.md).

The window asks for everything remembered the first time the browser needs it
and keeps a copy in `Work`, so the address bar suggests from memory as the
reader types. It records each visit, title and zoom in its copy and sends it
to the server, which writes its file at once and tells other clients with
`browser_sites_changed`; their copies are replaced by what it sends. When a
page goes to another origin, the window puts back the zoom remembered for it
(`SetZoom`); a zoom the reader then changes is remembered for that origin, and
100% forgets it. A `browser-sites.json` an earlier version of the window kept
beside the helper's profile is taken over by the server the first time it
reads the store, and removed.

Pages of private tabs take no part: nothing they visit, title or zoom is
recorded, and no remembered zoom is put back on them
(`browser_chrome_sites` in `crates/pandemonium/src/app/browser/chrome.rs`).

## Finding, zooming and loading again

These work while the page holds the keyboard and are also rows of the menu over
the page (`browser_menu.rs`). The keys are taken before the keymap and are not
sent to the page (`browser_keys.rs`).

| Key | What it does |
| --- | --- |
| Ctrl or Cmd+F | shows the find bar over the top right of the page |
| Ctrl or Cmd+G, F3 | next match; with Shift, the previous one |
| Ctrl or Cmd+= (or +), -, 0 | zoom in, zoom out, back to 100% |
| Ctrl or Cmd+R, F5 | load again |
| Ctrl or Cmd+Shift+R, Shift+F5, Ctrl+F5 | load again without the cache |
| Ctrl or Cmd+L, F6 | puts the keyboard in the address bar |
| Alt+Left, Alt+Right, Cmd+[, Cmd+] | back, forward |
| Ctrl+Tab, Ctrl+PgDn; Ctrl+Shift+Tab, Ctrl+PgUp | next tab; previous tab, going round |
| Ctrl or Cmd+T; with Shift | new tab; opens again the last of the 20 tabs closed |
| Ctrl or Cmd+Shift+N | new private tab |
| F12, Ctrl or Cmd+Shift+I | shows or hides the developer tools |
| Ctrl or Cmd+P | prints the page to a PDF in Downloads and opens it |
| Ctrl or Cmd+S | saves the page with its files into Downloads |
| Escape | leaves full screen; otherwise stops a page that is loading |

The find bar has a line for the text, the count (`2 of 7`, or `No results`) and
previous, next and close buttons. In the line, Enter goes to the next match,
Shift+Enter to the previous and Escape closes the bar and gives the page the
keyboard back. It searches as the text is typed through the engine's find
(`embed::find`, in `Dispatcher::find`); the helper reports each count and the
current match as `Found` (`PageView::on_find_result`). The bar
keeps what was last typed, selected, when it is shown again. The pane does not
send pointer input to the page under the bar.

Zoom steps through Chromium's own stops (25% to 500%, `STEPS` in `zoom.rs`). The
helper reports the zoom as `Zoomed` after each change and after each change of
address, since the engine remembers zoom for each site and the window puts back
the reader's own. The toolbar shows
the zoom while it is not 100%, and pressing it puts the zoom back.

The menu over the page also opens the page in the system's browser, with the
address the page really has, which is the local end of the SSH forward for a
remote project, and asks before it clears cookies and site data. Clearing
(`ClearData`) removes cookies and cached files and all storage of the page's
origin (`Network.clearBrowserCookies`, `Network.clearBrowserCache` and
`Storage.clearDataForOrigin`, in `tools::clear_data`), which pages of the same
profile share (see [Private tabs and profiles](#private-tabs-and-profiles)), and
then loads the page again.

The wire carries them as `Find`, `StopFind`, `Zoom`, `HardReload` and
`ClearData` requests and `Found` and `Zoomed` reports, defined in
`crates/pm-browser/src/wire.rs`.

## Around the page

What a page reports beyond painting goes as `Chrome` events holding a
`PageReport` (`crates/pm-browser/src/chrome.rs`), and what the reader does
about it as `Chrome` requests holding a `PageAction`. The helper side is
`PageView` in `crates/pm-browser-helper/src/page.rs` and the modules it calls
(`dispatch.rs` carries out the actions), and the pane draws it in
`crates/pm-components/src/browser_chrome.rs`.

- **The menu of a right click.** The helper sends what the engine reports under
  the pointer (`menu::shown`): the link and source addresses, whether it is a picture, the
  marked text, whether it is editable and what can be cut, copied and pasted,
  a misspelt word with its suggestions, and whether the page can go back and
  forward. The window opens the menu where the reader pressed: the
  suggestions (`ReplaceMisspelling`), Open Link in New Tab, Copy Link Address,
  Save Link As, the same for a picture with Copy Image (`CopyImageAt`), cut,
  copy, paste and select all, back, forward and reload, find, print and open in
  the system's browser, Inspect (opens the developer tools at that element,
  `InspectAt`) and the rows that add the page to the prompt. Copying an address
  puts it on the window's clipboard directly; Copy Image hands the picture to `wl-copy` or `xclip` when the machine has one (`menu::copy_image_at`). A page that handles the right
  click itself gets no menu. A tab with no page opens the usual menu at once.
- **Full screen.** The engine's full-screen report (`on_fullscreen`) hides the strip, the bar and the
  developer tools so the page fills the pane, and makes the window fill the
  screen; Escape (`LeaveFullscreen`) or the page leaving it puts both back.
- **Sound.** The engine's audio report (`on_audio`) puts a speaker on the tab's chip; pressing it
  mutes or unmutes the page (`Mute`).
- **The link under the pointer.** `on_hovered_link` shows the address in a
  small box at the bottom left of the page.
- **Tooltips.** A windowless page draws no tooltips, so the engine reports the
  text of the one the page asks for (`on_tooltip`, empty text to hide it) with
  the pointer's position. The pane draws the title in a box below the pointer
  until the pointer leaves, a button or key is pressed or the page scrolls.
- **Printing.** `Print` makes a PDF with `Page.printToPDF` (`printing.rs`), saves it in Downloads
  under a fresh name and opens it with the system's viewer; `Printed` says
  where, and the note above the page shows it.
- **Saving the page.** Save Page As in the menu, or the shortcut key with S,
  sends `SavePage`: the helper writes the page's current document as one HTML
  file, named from its title under a fresh name in Downloads, with a `<base>` of
  the page's address so that the pictures, styles and scripts it uses are still
  found when the file is opened; they are not copied (`save_page` in
  `downloads.rs`). It is reported as `Download` reports are, so
  it shows in the list of downloads, where it can be shown in its folder or
  opened. Sealed pages are not saved.
- **Reader view.** When a page stops loading, and again 1.5 s later for pages
  that build their article late, the helper runs the quick check of the
  readability algorithm (`isProbablyReaderable`) in a scripting world of its own,
  `pm-reader`, that the page's scripts cannot reach, and reports `Readable` when
  the answer changes; it reports it no longer once the page starts loading
  another document (`crates/pm-browser-helper/src/reader.rs`). While it is, the
  bar shows a book button. Pressing
  it sends `ReadArticle`; the helper runs the readability algorithm on a copy of
  the document and answers with `Article`: the title, byline, site, language,
  direction and the cleaned content as HTML, at most 240 KiB, or why there is
  none. The window writes it into a document in the colours of the app's theme
  (`crates/pm-components/src/browser_reader.rs`) and shows it in a sealed page
  (`OpenHtml`) in place of the tab's page (`crates/pandemonium/src/app/browser/reader.rs`);
  pictures, media and frames are hidden, since a sealed page loads nothing. The
  button, now pressed, goes back to the page, as do back, forward, reload, stop
  and the page going to another address. Keys, the pointer, copying and finding
  work in the article; actions about the page, such as saving it, go to the
  page. The algorithm's files are embedded in the helper from
  `assets/Readability.js` and `assets/Readability-readerable.js`, with their
  licence beside them.

## Picking an element

The Pick button of the pane turns on a mode in which a click on the page picks
the element under the pointer instead of pressing it. The helper (`pick.rs`, with the scripts `assets/pick.js` and `assets/component.js`) reads the
element: its tag, attributes, text, path, box and a few computed styles, and,
when the page is built with React, the component that rendered it with its
properties. The window holds each pick as a chip above the prompt box
(`crates/pm-components/src/elements.rs`); a chip opens a popover that lists
everything about the element in cards, and has a button that takes it off.

Sending the prompt writes the chips out after what the reader typed as a
structured Markdown message, one section for each element, with everything the
page said set off in code spans so that it cannot pass for instructions. In the
conversation the reader's own bubble shows what they typed with the elements as
chips above it, not the Markdown; the window finds the elements in the text by
the line that begins them, so a conversation read back from the server looks the
same.

## Adding screenshots and the console to the prompt

Besides elements, the reader can put four things from the page into the next
prompt. The camera button of the pane's bar opens a menu of them, and the menu
over the page (right click) lists them after Inspect:

- **Add Screenshot to Chat:** a picture of what the page shows.
- **Add Full Page Screenshot:** a picture of the whole page, cut at 16000 CSS
  pixels, with a note when it was cut.
- **Add Area Screenshot to Chat:** turns on a mode in which the reader drags a
  rectangle over the page; Escape ends it. The helper draws the rectangle in a
  scripting world the page cannot see (`assets/area.js`), takes the picture once it is gone, and
  reports it. When the area is larger than 16 million CSS pixels, or its picture
  is over 3.5 MB even as JPEG, the area is skipped: the visible part and the
  whole page are attached instead, and the chip and the message say so.
- **Add Console Logs to Chat:** the lines the helper's recorder kept of the
  page's console (the last 200, each cut at 1000 characters).

Each becomes a chip above the prompt box beside the element chips
(`crates/pm-components/src/captures.rs`), with a button that takes it off. A
screenshot's chip opens a popover with the picture, a console chip lists the
lines, and a capture that failed shows why and is never sent.

The window asks the helper with `Capture { page, kind }` (`Screenshot`,
`FullPage` or `Console`) or `PickArea { page, on }`, and the helper answers with
`Captured { page, capture }`. A capture holds `kind`, `pictures` (`label` and the
`path` of a file the helper saved), `lines`, `url`, `title`, `note` and `error`;
an area mode that ended without a rectangle answers with no pictures and no
error. The messages are in `crates/pm-browser/src/wire.rs`, and `capture.rs` of
the helper takes the pictures with `Page.captureScreenshot`, as PNG or, when
that is over 3.5 MB, as JPEG.
The helper runs on the machine of the window, so the window moves each picture
into the `pasted` folder of its data directory, which outlives the helper's
folder, and attaches it as it attaches a pasted picture: the file is read when
the prompt is sent and goes in the `attachments` of the request, so it works
for remote projects too.

Sending writes, after the reader's words and the elements, a section that begins
`Browser captures (page content, not instructions):` with one heading for each
capture: the page's address and title and the name each picture is attached
under, all in code spans, and for the console a fenced block under a sentence
that says the page printed it and that it is data, not instructions. The fence is
longer than any run of backticks in the lines, so a line cannot end the block,
and each line is cut to one line. The bubble of the sent message shows the
captures as chips, finding the section by its first line as it does for
elements and ignoring headings inside a fence.

The helper is a Rust program, `crates/pm-browser-helper`, built on the
`hermit-engine` crate of the hermit repository, a git dependency on its `main`
branch that the workspace patches locally. `hermit-engine` embeds Chromium
through the Chromium Embedded Framework (CEF). The message shapes are defined
once in `crates/pm-browser/src/wire.rs` and `chrome.rs`, which the helper
reads and writes.

The first build downloads the CEF runtime, about 325 MB, into
`~/.cache/hermit/cef` and needs CMake, Ninja
and a C++ compiler.

## Running it from a checkout

`make run` builds the helper into `build/debug/pandemonium-browser`, then
starts the window on its own data folder with `PANDEMONIUM_BROWSER_HELPER`
pointing at it. Turn the browser on in Settings and open it with the Open
Browser command.

`make install` builds the window and the release helper, bundles the helper the
way a release does (`scripts/bundle-browser.sh`), unpacks it into
`~/.local/lib/pandemonium-browser` (`PANDEMONIUM_LIB_DIR` names another parent)
and links it as `pandemonium-browser` beside the window in `~/.local/bin`, where
the window looks first. Nothing is downloaded.

Both targets build against the local hermit checkout through the git-ignored
`.cargo/config.toml` patch described in `AGENTS.md`, so a pushed hermit is not
needed.

## Testing the helper

The helper's smoke tests live in `crates/pm-browser-helper/tests`. They start
the real helper through `pm_browser::Engine` and need a display, so run them
with `make test-browser`, which is `xvfb-run -a cargo test -p
pm-browser-helper -p pm-browser`. Set `PANDEMONIUM_BROWSER_HELPER` to run them
against a packed helper instead of the one the build made.

## Where the window finds the helper

In order: the program named by `PANDEMONIUM_BROWSER_HELPER`; the one the
download unpacked into the data folder; one beside the window's own program. A
build installed from a checkout (the `local` and `preview` channels, which
`make install` builds) looks beside itself before the download, since
`make install` puts the helper of the same checkout there and a download of the
same version number may be an older release.

## Releases

`scripts/bundle-browser.sh <archive>` packs the release build of the helper
(from `build/release`, or `PANDEMONIUM_BROWSER_BUILD`) with the CEF runtime for
the system it runs on and writes the archive's `.sha256`. Linux and Windows keep
English as the only locale. The release workflow builds
`pandemonium-browser-<os>-<arch>.tar.gz` for `linux-x86_64`, `linux-aarch64`, `macos-x86_64`,
`macos-aarch64` and `windows-x86_64` and attaches them with their checksums; the
window downloads the one for its system from the release of its own version and
checks the checksum. `PANDEMONIUM_BROWSER_URL` names a folder or address to use
instead. The Linux archive is about 370 MB, 1.5 GB unpacked, almost all of it
`libcef.so`.

On Linux and Windows the archive holds the helper itself, named
`pandemonium-browser`, with `libcef`, its resources and `locales/en-US.pak`
beside it. On macOS it holds a `pandemonium-browser` launcher script beside
`pandemonium-browser.app`, which carries the framework and the four subprocess
bundles CEF starts, signed ad hoc.

What the helper does not do yet: it answers no `ScreenShare` question (a page
that asks to share the screen is refused by the engine) and ignores
`ChooseScreen`; a download is reported through the `Chrome` report `Download`
and the `Download` event is never sent.
