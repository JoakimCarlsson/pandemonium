<p align="center">
  <img src="assets/brand/png/pandemonium-256.png" alt="Pandemonium" width="128">
</p>

# Pandemonium

**A GPU-native editor for conducting agents.**

Pandemonium is a code editor for working with several coding agents at once.
Each agent gets its own git worktree and branch, and you review its files, its
diff and its conversation side by side. Your job becomes reading what the
agents did, steering them and deciding what gets merged. The agents run in a
server that outlives the window, on your machine or on another one.

Most editors treat agents as a terminal bolted to the side of the real work.
Pandemonium treats them as the real work.

- **Many agents, one window.** Run agents in parallel across several
  repositories, each isolated in a worktree of its own.
- **Review, don't babysit.** Every session is a branch with a diff and a
  conversation you can read, question and merge.
- **One harness, many agents.** A harness of our own runs the agent loop and
  the tools, with Claude, Codex, GitHub Copilot, OpenRouter and Ollama built in.
- **Agents keep going.** Close the window, sleep the laptop or lose the
  connection, and the agents carry on. Reconnect and catch up.
- **Fast and native.** Rendered on the GPU with wgpu. No web view.

[Install](#installing) · [How it works](#how-it-works) ·
[Architecture](docs/architecture.md) · [Releases](https://github.com/JoakimCarlsson/pandemonium/releases)

## Status

Pandemonium is young and moving fast. It is usable every day, and it is still
being shaped, so expect rough edges, changes between releases and features that
land in the order they are needed. Linux is the primary platform; macOS and
Windows build and should work, but get less testing. Bug reports and ideas are
welcome as [issues](https://github.com/JoakimCarlsson/pandemonium/issues).

## How it works

- **Several projects, one window.** Projects are peers in the same window, each
  with its own branch, file tree and sessions, and each on one machine.
- **A session is a worktree you review.** Starting an agent cuts a fresh
  worktree and branch. Its files, its diff and its conversation are shown in
  panes, not in a terminal beside the editor.
- **Agents run in a harness.** The harness, `crab`, lives in the
  `oh-my-crab` repository and is built into the server. It runs the agent loop
  and the tools for each conversation on a thread of its own, so a failure in
  one conversation ends that conversation only. It works in the session's
  worktree.
- **A server owns the agents.** `pandemonium-server` starts the agents, makes
  their worktrees and runs git. The window is a client of it, so an agent keeps
  working when the window is closed, the laptop sleeps or the connection drops,
  and a client that reconnects catches up on what it missed.
- **Remote from the first commit.** The window reaches a server on this machine
  or on another one, over a direct connection on a trusted network such as
  Tailscale or through an ssh tunnel. A project added as `ssh://host/folder`
  lives on `host`. A phone is only another client: the app in
  [pandemonium-mobile](https://github.com/JoakimCarlsson/pandemonium-mobile)
  answers agents and reads their work, at home or from another network.
- **GPU-native.** Rendered with wgpu, windowed through rustle, and built as
  [rustle](https://github.com/JoakimCarlsson/rustle) composables. No web view.
- **Agents show, not only tell.** An agent can put a Mermaid diagram or a
  self-contained HTML prototype into the conversation, and give the answers of
  a question mockups that are shown side by side to compare. Diagrams are drawn
  by the window itself; prototypes and mockups are rendered by the optional
  embedded browser, sealed from the network (see
  [docs/browser.md](docs/browser.md#sealed-pages)).

The protocol between clients and a server is in [docs/protocol.md](docs/protocol.md).

## Agents and accounts

Every provider of the harness is an agent: Claude, Codex, GitHub Copilot,
OpenRouter and Ollama. The list comes from the harness, so a provider added
there shows up here without a change to the app. Model and mode pickers also
come from what the harness reports. Sign in from Settings, Agents and accounts:
the app opens the provider's login page and the harness keeps the credentials
in the account's folder. GitHub Copilot signs in with a code entered on
GitHub's device page, which the app shows until the sign-in finishes.

An agent whose sign-in names an account (Claude, Codex, GitHub Copilot) can
keep more than one login. OpenRouter takes an API key: add it on its card,
where it is saved on the server's machine, or set `OPENROUTER_API_KEY`, which
wins. Ollama needs no sign-in. The switch beside each agent in
Settings, Agents and accounts hides it from the new session page; a hidden
agent keeps its sessions and accounts. Each account is a folder under the
data directory that holds that account's credentials, and the harness is
started with it.

Limits:

- Showing who an agent is signed in as reads the files of the agent's own
  product and does not yet know the harness's logins.

## Extensions and languages

Nothing language-specific ships in the binary. Languages are extensions: install
them when opening a file that needs one, or from Settings or the Extensions
page in the sidebar. The server installs each one on the machine that holds
the project: its tree-sitter grammar, its queries and its language server.
A file of an installed language gets syntax
highlighting, indentation, bracket pairs and an outline in the window, and
completion, diagnostics and hover from its language server.

The editor works the way a code editor is expected to. The right-click menu
and its keys go to definitions, declarations, type definitions and
implementations, list references and incoming and outgoing calls, rename a
symbol across the project, format the file and show the code actions the
language server offers. It also copies a line's permalink, shows the file's
history and opens a terminal beside it. While writing, brackets and quotes
close themselves, the call the caret is in shows its signature, and the uses
of the name under the caret are marked. Lines can be commented, moved,
duplicated and deleted, and the selection grows along the syntax tree. Several
carets work at once (Ctrl+D, Ctrl+Shift+L, Alt+click). There is find and
replace (Ctrl+F, Ctrl+H) with regular expressions, an outline to jump through
(Ctrl+Shift+O), symbols of the whole project (Ctrl+T), a file finder (Ctrl+P),
search across the project's files (Ctrl+Shift+F), every problem the language
servers found in the project (Ctrl+Shift+M), go to line (Ctrl+G) and folding.
Indent guides are drawn, marks beside the line numbers show how each line
differs from the last commit, and the caret's line says who last changed it.
Settings → Editor changes how files look, are edited and saved, what the
language server shows while you write, and searching and scrolling. Settings →
Keymap starts the keys from Pandemonium's own, VS Code's, JetBrains' or
Sublime Text's, and any action can be given keys of your own by pressing them.

A language is a folder in [`languages/`](languages): a `config.toml` manifest,
tree-sitter queries (`highlights`, `indents`, `outline`, `injections`,
`brackets`, and `runnables`, `overrides`, `redactions`, `textobjects` and
`debugger` where it has them), `tasks.json` for the tasks its run buttons and
its projects get, and the icon its files are shown with, so no file icon ships
with the app either. A language can build on another with `inherits`, and its
language servers, and what you set for them, are data too; see
[docs/extensions.md](docs/extensions.md) for every file and key. The manifest pins the grammar and says how the language server is
found and installed: a program you already have is used first, in the project
(`.venv/bin`, `node_modules/.bin`) and then on your path; otherwise it is
downloaded, built with `go install` or installed with `npm ci`, into a folder
per version. `languages/languages.json` lists the folders with a checksum for
every file, every download is checked against the checksum it is pinned to,
an npm install is pinned by the lockfile in the language's folder and a Go one
by Go's checksum database. A
release build reads the list from this repository at its own release tag, and a debug build such as `make run`, or the preview that `make install` builds, from the checkout it was built from; point
`PANDEMONIUM_LANGUAGES` at a folder or address to read it from elsewhere, and
run `make languages` after changing a folder.

A language of your own needs no release: Install Extension… on the Extensions
page takes its folder and installs it, copying it into `local-languages`
in the server's data folder, where you can also put it by hand. It holds a
`config.toml` and its queries like any other, and either a `grammar.wasm` or a
`grammar_file` pinned by checksum. It is listed beside the others, marked as
your own, and takes the place of a listed language with the same name.

## Installing

Prebuilt binaries for Linux, macOS and Windows are attached to each
[release](https://github.com/JoakimCarlsson/pandemonium/releases).

On the machine you sit at, install the window. It starts a server of its own
on this machine when none is running, apart from itself so that it outlives it.

```sh
curl -fsSL https://raw.githubusercontent.com/JoakimCarlsson/pandemonium/main/install.sh | sh
```

```powershell
irm https://raw.githubusercontent.com/JoakimCarlsson/pandemonium/main/install.ps1 | iex
```

On a machine that should run agents while you are away, install only the
headless server, then start it with `pandemonium-server --listen ADDRESS`.

```sh
curl -fsSL https://raw.githubusercontent.com/JoakimCarlsson/pandemonium/main/install.sh | PANDEMONIUM_COMPONENT=server sh
```

Set `PANDEMONIUM_VERSION` to pin a release. The scripts check the download
against the release's `SHA256SUMS` and put the binary in `~/.local/bin`. The
window also adds a launcher entry on Linux or `Pandemonium.app` in
`~/Applications` on macOS.

The phone app for Android is released in
[pandemonium-mobile](https://github.com/JoakimCarlsson/pandemonium-mobile#installing).

### Preview

Pre-releases are a separate channel, Pandemonium Preview. It installs beside
the stable app as `pandemonium-preview`, with its own launcher entry, window
class, server and data folder, so it never replaces or reads from the stable
one. Without `PANDEMONIUM_VERSION` it installs the newest pre-release.

```sh
curl -fsSL https://raw.githubusercontent.com/JoakimCarlsson/pandemonium/main/install.sh | PANDEMONIUM_CHANNEL=preview sh
```

```powershell
$env:PANDEMONIUM_CHANNEL = "preview"; irm https://raw.githubusercontent.com/JoakimCarlsson/pandemonium/main/install.ps1 | iex
```

## Building

You need a recent stable Rust toolchain (edition 2024) and a GPU that wgpu is
happy with. Agents are fetched with `npx` on first run, so Node helps too. The
embedded browser's helper is a Rust program built on the Chromium Embedded
Framework, so building it needs CMake, Ninja and a C++ compiler, and the first
build downloads about 325 MB of the framework into `~/.cache/hermit/cef`; see
[docs/browser.md](docs/browser.md).

The interface is built on [rustle](https://github.com/JoakimCarlsson/rustle),
named by git URL in the manifests. Until rustle is published, clone it beside
this workspace and point Cargo at it with the git-ignored `.cargo/config.toml`
described under "Building against a local rustle" in [AGENTS.md](AGENTS.md).

```sh
git clone https://github.com/JoakimCarlsson/pandemonium.git
cd pandemonium
export CARGO_TARGET_DIR=build
make run
```

Other targets:

```sh
make fmt                     # cargo fmt --all
make lint                    # cargo clippy --workspace --all-targets -- -D warnings
make install                 # build this checkout and install it as pandemonium-local
make install preview         # the same, installed as pandemonium-preview
make install-server          # build and install only pandemonium-server
make uninstall               # remove pandemonium-local and everything it keeps; the stable app is left alone
make uninstall preview       # remove pandemonium-preview the same way
make release VERSION=0.2.0   # bump, tag and push; CI builds and publishes
make languages              # regenerate the language index after changing a language folder
make extension-sample       # build the sample extensions into build/extensions/hello and build/extensions/sample-server
```

Build output and snapshots go in the git-ignored `build/` directory. For direct
Cargo commands and make targets, set `CARGO_TARGET_DIR=build`.

The binary draws one frame to a PNG without opening a window:

```text
pandemonium --snapshot <path> [elapsed_ms [x y [focus [light|dark [screen [scale]]]]]]
```

`focus` names the control that holds focus: the control alone, such as `Prompt`
or `{"Session":2}`, or the whole target with its area, such as
`{"Sidebar":{"Session":2}}`, or `0` for none (`320` still names the prompt).

For example, after `CARGO_TARGET_DIR=build cargo build -p pandemonium`:

```sh
build/debug/pandemonium --snapshot build/workspace.png 0 0 0 0 dark workspace
```

Screen names are selected in `crates/pandemonium/src/main.rs`; their states are
built in `crates/pandemonium/src/snapshot.rs`. Settings sections have
`settings-<section>` shots and `settings-<section>-narrow` shots at 640 by 420.

## Crashes, bug reports and telemetry

Every panic of the window or of a server is recorded in `crashes.json` in the
app's data folder, which keeps the last five. The next window says so once, for
a crash of the last seven days, and offers a bug report. **Report a Bug** in the
command palette saves one too: a zip in the Downloads folder holding the
window's version and operating system, and the facts and crash log of every
server the window reaches, local and remote. Nothing is sent anywhere.

A build with `--features otlp` (`cargo build -p pandemonium --features otlp`)
has each server send the traces and metrics of its agents over OTLP, HTTP with
protobuf, when `OTEL_EXPORTER_OTLP_ENDPOINT` is set where the server runs.

## Architecture

See [docs/architecture.md](docs/architecture.md) for the client/server model,
transport options and crate responsibilities. See [AGENTS.md](AGENTS.md) for
repository rules and verification requirements.

## Contributing

Issues and pull requests are welcome. Read [AGENTS.md](AGENTS.md) first for the
layering rules and the checks a change has to pass, and
[docs/architecture.md](docs/architecture.md) to find the crate a change belongs
in.

## License

MIT. See [LICENSE](LICENSE).
