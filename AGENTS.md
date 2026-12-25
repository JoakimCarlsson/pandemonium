# AGENTS.md

## Architecture rules

- Read project files and run processes, git, agents and worktree operations on
  the server. Route client actions through state outboxes and protocol
  requests. Every feature must work with remote projects from its first
  implementation.
- Keep agents running when a client closes, sleeps or disconnects. Reconnecting
  clients must be able to catch up on missed session events.
- Treat projects as peers within one window, each belonging to one machine.
  Resolve `ssh://host/folder` on `host`. A session is an agent's worktree with
  files, a diff and a conversation to review.
- Keep dependencies pointing down the layers. Pages use components; components
  never depend on pages. Keep domain work on the server and the `pandemonium`
  binary limited to wiring the layers together.
- Build interface elements as rustle composables and rustle widgets themed
  through rustle's theme (`pm-components/src/theme` provides it), with plain
  rustle modifiers, text styles and interaction support and the existing
  component APIs; the binary runs them in rustle's own event loop
  (`rustle::run_with`, with `rustle::window` for the windows beside the main
  one) and reads the windows only through rustle's API, never winit itself.
  Use wgpu, through rustle, for portability.
- Give each operation one implementation. Reuse the same path for session
  creation, project resolution and worktree teardown wherever it is called.
- When a control is repeated or needed by a second page, extract it into
  `pm-components` with a builder, variant and size. Pages belong in `pm-pages`.

## Rust conventions

- Keep `lib.rs` as a facade: module declarations, public re-exports and the
  crate's `//!` documentation only.
- Split files by responsibility, not line count.
- Document every item, including private items, with rustdoc. Use `//!` for
  modules and `///` for other items. Put explanations in names, structure and
  documentation; keep function bodies code only.
- Complete renames in one pass, including every use.
- Add dependencies with `cargo add`; do not edit manifests by hand to add them.

## Contracts and generated files

- Keep `pm-protocol` and `pm-plugin-api` append-only. Add fields and variants;
  never remove or repurpose existing ones.
- Update [docs/protocol.md](docs/protocol.md) in the same change as
  `pm-protocol`, and `apps/mobile/src/wire/types.ts` when the phone app uses
  what changed. Update [docs/extensions.md](docs/extensions.md) when changing
  the extension package format.
- Run `make languages` after changing a language folder to regenerate
  `languages/languages.json` and its checksums.
- Clients and servers of different versions work together. When adding a
  request, raise `REVISION` in `pm-protocol`, once per release, and give the
  request that number in `Request::revision`. Never raise `VERSION` for an
  addition: it shuts out every client and server that has another.

## Building against a local oh-my-crab

`pm-harness` and `pm-agent-library` depend on oh-my-crab's crates by git tag.
To build against the oh-my-crab checkout next to this repository instead,
create `.cargo/config.toml`, which git ignores:

```toml
[patch."https://github.com/JoakimCarlsson/oh-my-crab"]
omc-session = { path = "../oh-my-crab/crates/omc-session" }
omc-wire = { path = "../oh-my-crab/crates/omc-wire" }
omc-context = { path = "../oh-my-crab/crates/omc-context" }
```

While it exists, Cargo rewrites oh-my-crab's entries in `Cargo.lock` to the
local paths. Never commit those lines; CI builds with `--locked` and fails on
them. To keep them out of `git status`, tell git to ignore local changes to
the lock:

```sh
git update-index --skip-worktree Cargo.lock
```

Undo that before committing a real lock change, pulling one, or releasing,
since git then also leaves out lock changes you want.

A release always builds against a published oh-my-crab tag, never the local
checkout. To release pandemonium with unreleased oh-my-crab work:

1. Release oh-my-crab with a new tag (see its `docs/development.md`).
2. Turn the override off and restore the committed lock:
   `rm -r .cargo && git update-index --no-skip-worktree Cargo.lock && git checkout Cargo.lock`.
3. Change `tag` in `crates/pm-harness/Cargo.toml` and
   `crates/pm-agent-library/Cargo.toml`, then build once so `Cargo.lock`
   follows the new tag.
4. Commit, then run `scripts/release.sh`.
5. Create `.cargo/config.toml` again, and run the `--skip-worktree` command
   again, to go back to developing against the local checkout.

`scripts/release.sh` stops when the crates name different tags, when the tag
is not published on GitHub, or when any `omc-*` entry in `Cargo.lock` does not
come from that tag, which catches a local override and a stale lock. It checks
rustle's tag and its `rustle*` entries the same way, and hermit's tag and its
`hermit-*` entries.

## Building against a local rustle

`pm-components`, `pm-pages` and the `pandemonium` binary depend on rustle by
git tag, as the crates above depend on oh-my-crab. To build against the rustle
checkout beside this workspace instead, the same git-ignored
`.cargo/config.toml` points every rustle crate at it:

```toml
[patch."https://github.com/JoakimCarlsson/rustle"]
rustle = { path = "../../rustle/crates/rustle" }
rustle-animation = { path = "../../rustle/crates/rustle-animation" }
rustle-charts = { path = "../../rustle/crates/rustle-charts" }
rustle-foundation = { path = "../../rustle/crates/rustle-foundation" }
rustle-geometry = { path = "../../rustle/crates/rustle-geometry" }
rustle-graphics = { path = "../../rustle/crates/rustle-graphics" }
rustle-icons = { path = "../../rustle/crates/rustle-icons" }
rustle-icons-macros = { path = "../../rustle/crates/rustle-icons-macros" }
rustle-macros = { path = "../../rustle/crates/rustle-macros" }
rustle-navigation = { path = "../../rustle/crates/rustle-navigation" }
rustle-runtime = { path = "../../rustle/crates/rustle-runtime" }
rustle-shaders = { path = "../../rustle/crates/rustle-shaders" }
rustle-text = { path = "../../rustle/crates/rustle-text" }
rustle-ui = { path = "../../rustle/crates/rustle-ui" }
rustle-unit = { path = "../../rustle/crates/rustle-unit" }
rustle-wgpu = { path = "../../rustle/crates/rustle-wgpu" }
rustle-widgets = { path = "../../rustle/crates/rustle-widgets" }
```

The rules for `Cargo.lock` and for releasing are the ones above: never commit
its local-path lines, and to release pandemonium with unreleased rustle work,
release rustle with a new tag first, turn the override off, change `tag` in
`crates/pm-components/Cargo.toml`, `crates/pm-pages/Cargo.toml` and
`crates/pandemonium/Cargo.toml`, and build once so `Cargo.lock` follows the
new tag. When the interface needs something rustle lacks, add it to rustle by its
own rules, never as a framework of our own here. Icons are rustle's
Phosphor constants (`rustle::phosphor::X`) used directly, never through a
name enum of our own; only artwork that arrives while the app runs is
rasterised here.

## Building against a local hermit

`pm-browser-helper` depends on `hermit-engine` and `hermit-agent` by git tag,
as the crates above depend on oh-my-crab. To build against the hermit checkout
instead, the same git-ignored `.cargo/config.toml` points both crates at it:

```toml
[patch."https://github.com/JoakimCarlsson/hermit"]
hermit-agent = { path = "../../assisant/hermit/crates/hermit-agent" }
hermit-engine = { path = "../../assisant/hermit/crates/hermit-engine" }
```

The rules for `Cargo.lock` and for releasing are the ones above: never commit
its local-path lines, and to release pandemonium with unreleased hermit work,
release hermit with a new tag first, turn the override off, change `tag` in
`crates/pm-browser-helper/Cargo.toml`, and build once so `Cargo.lock` follows
the new tag.

## Verification

- Put build output and snapshots in the git-ignored `build/` directory. Set
  `CARGO_TARGET_DIR=build` for Cargo and make commands.
- For Rust changes, build the affected targets, run the relevant tests, and
  run `make fmt` and `make lint`. Fix failures caused by the change.
- For UI changes, build first, render the affected state with `--snapshot`,
  and inspect the resulting image. Add a `Shot` in
  `crates/pandemonium/src/snapshot.rs` when the state has none. A draw list or
  successful compilation alone does not verify rendering.
- For settings UI changes, inspect both `settings-<section>` and
  `settings-<section>-narrow`; the narrow window is 640 by 420.
- For changes in `apps/mobile`, run `npm run fmt`, `npm run lint` and `npm test`
  there, and look at the changed screen on an emulator or a phone.
- For documentation-only changes, check links and the diff; builds and UI
  snapshots are unnecessary.

## Reference docs

- Use [README.md](README.md) for setup, build commands and snapshot usage, and
  [apps/mobile/README.md](apps/mobile/README.md) for the phone app.
- Use [docs/architecture.md](docs/architecture.md) when choosing a crate or
  changing layer boundaries.
- Use [docs/protocol.md](docs/protocol.md) for requests, events and reconnects;
  [docs/extensions.md](docs/extensions.md) for extension packages;
  [docs/browser.md](docs/browser.md) for the embedded browser and its helper;
  [docs/agent-sessions.md](docs/agent-sessions.md) for the tools that let
  agents start sessions; and [docs/performance.md](docs/performance.md) for
  performance work.
- Keep project instructions in `AGENTS.md`. Keep project descriptions, crate
  inventories and long explanations in the reference docs.
