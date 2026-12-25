# The server protocol

How a client talks to `pandemonium-server`. The window uses it, and so do any
other clients, such as the phone app. The types are in `crates/pm-protocol`; this
document says what they mean and how a client behaves.

- **Version:** `1` (`pm_protocol::VERSION`).
- **Revision:** `1` (`pm_protocol::REVISION`). See [Revisions](#revisions).
- **Transport:** a WebSocket on a TCP connection. Every message is one text
  message holding one JSON object. Server messages larger than 16 MiB use
  continuation frames, each carrying at most 16 MiB. Clients reassemble them
  before decoding JSON, with the existing 64 MiB message limit. Binary frames
  are not used.
- **Direction:** the client sends `ClientMessage`s, the server sends
  `ServerMessage`s.

## Connecting

A client reaches the server one of several ways. The protocol on the connection
is the same in each: only the way to the server's port differs.

| Way    | What the client does                                                                                                                                                                                         |
| ------ | ------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------ |
| Local  | Reads `server.json` from the data folder for the port and token, connects to `ws://127.0.0.1:<port>/`. If nothing answers, starts `pandemonium-server --listen 127.0.0.1:0` apart from itself and reads again. |
| Direct | Connects to `ws://<host>:<port>/` with a token it was given. The server must be started with `--listen <address> --token <token>`. The connection is not encrypted: use a trusted network such as Tailscale.    |
| ssh    | Reads the remote `server.json` with `ssh <host> cat …`, opens a local port, and for each connection runs `ssh -W 127.0.0.1:<port> <host>` and pipes the bytes through. The server must already be running.      |
| WSL    | On Windows, runs `wsl.exe -d <distro> --exec sh -c …` to read the distribution's `server.json`. When no server answers there, installs `pandemonium-server` with the installer if it is missing, starts it as a `wsl.exe` process of its own with `--listen 127.0.0.1:0`, so that it and the distribution outlive the client, and connects to `ws://127.0.0.1:<port>/` through WSL's localhost forwarding. |
| Dev container | Reads the folder's `devcontainer.json` (`image`, `build`, `workspaceFolder`, `containerEnv`, `mounts`, `runArgs`, `postCreateCommand`), builds or pulls the image, and runs one container per folder, found again by its `pandemonium.folder` label, with the folder mounted at the workspace folder and port 6868 published on `127.0.0.1`. Installs and starts the server in it with `docker exec -d … --listen 0.0.0.0:6868`, reads its `server.json` with `docker exec`, and connects to the published port. Progress is reported step by step while this happens. |
| Session container | A session started with `container` runs its agent and terminals through `docker exec` in the container of its worktree, made as above. The `devcontainer.json` is refused unless `runArgs` holds only `--init`, `--hostname` and `--env`, the workspace folder is an absolute path without `,`, `=`, quotes or control characters, a Dockerfile build reads only paths inside the worktree, and every entry of `mounts` is a volume, a tmpfs or a bind of a path inside the worktree after links are resolved, with no key besides `type`, `source`, `src`, `target`, `dst`, `destination` and `readonly`. The container is not a security boundary. |
| Phone | Scans a code a window shows, which names the server's addresses on the local network and on Tailscale, and connects to `ws://<address>:<port>/`. The server listens for phones on a port of its own, 6868 or any other when that is taken, on every network, and only while the reader allows phones. Nothing but a pairing code or the token of a paired phone lets a client in there (see [Phones](#phones)). This connection is not encrypted: use a trusted network. From any other network the phone comes to the same port over an encrypted connection (see [Phones on other networks](#phones-on-other-networks)). |
| Tunnel | Opens a local port and, for each connection, runs `cloudflared access tcp --hostname <hostname>` and pipes the bytes through it. The server's machine runs a named tunnel that points at the port the server listens on, so it only connects outward and opens no port. The token is the one the server was started with, kept by the client. |

A project on another machine is addressed `ssh://<destination>/<folder>` for
a server reached over ssh, `tcp://<host>:<port>/<folder>` for one reached
directly, `wsl://<distro>/<folder>` for one in a WSL distribution,
`devcontainer://<host folder>/<folder>` for one in the dev container of a folder
on this machine, and `tunnel://<hostname>/<folder>` for one behind a tunnel. The
host folder of a dev container is written with `/` as `%2F`, `%` as `%25` and
whitespace as `%XX`, so that it holds no slash; `<folder>` is the folder inside
the container. The window keeps the token of each direct or tunnelled server in
its own settings.

The WebSocket path is not checked; use `/`.

### `server.json`

Written by the server when it starts, in the app's data folder (on Linux
`~/.local/share/pandemonium/server.json`), readable by its owner only:

```json
{
  "port": 34407,
  "token": "94cca7ed…",
  "pid": 4171030,
  "build": { "program": "/usr/bin/pandemonium", "modified": 1791968806502 }
}
```

`build` is the program file the server runs and when that file was last
written, in milliseconds since the epoch. A client treats the file as stale
when nothing listens on the port. A local client stops the server (sending
`pid` a termination signal) and starts its own when `build` is missing, or names
the client's own program file with another `modified`: the program was rebuilt
since the server started.

## Handshake

The first message of every connection is `hello`, sent within 5 seconds.

```json
{ "type": "hello", "version": 1, "revision": 1, "token": "94cca7ed…" }
```

The server answers with one of:

```json
{ "type": "ready", "version": 1, "revision": 1, "server": "0.12.0" }
{ "type": "denied", "reason": "the token is wrong" }
```

### Revisions

A client and a server need not be of the same release. `version` changes only
when the two could not understand each other at all, and must be the same on
both ends. `revision` counts what has been added since, and may differ. Each end
says its own, and one that leaves it out is at 0.

- A client does not send a request that came with a later revision than the
  server's. It tells the reader that the server has to be updated.
- The server answers a request it does not know with `failed`. A server at
  revision 0 does not answer it at all.
- Both ignore fields, messages and events they do not know.

| Revision | Requests it added |
| -------- | ----------------- |
| 1        | `earlier`, `phones`, `allow_phones`, `pair_phone`, `forget_phone`, `set_phone_relay` |

### Phones

`pair_phone` makes a code, good for one phone and five minutes, and answers with
the link a window shows as a QR code:

```text
pandemonium://pair?code=f1a1a9e5…&at=192.168.1.5:6868&at=100.64.0.7:6868&key=b1ebdfb0…&relay=https%3A%2F%2Frelay.example%2F&name=desk
```

Each `at` is an address to try. `key` and `relay` say how to reach the server
from another network, and are left out when it cannot be. On the port for
phones, a phone that is not paired yet says `pair` in place of `hello`:

```json
{ "type": "pair", "version": 1, "revision": 1, "code": "f1a1a9e5…", "name": "Galaxy Z Fold" }
{ "type": "paired", "token": "5d0c11ab…" }
{ "type": "ready", "version": 1, "revision": 1, "server": "0.12.0" }
```

The phone keeps the token and says `hello` with it from then on. The server
keeps only its SHA-256, in `phones.json` in the data folder. `forget_phone`
closes the phone's connection, and its token is `denied` afterwards.
`allow_phones` with `allowed: false` closes the port and the connections of
every phone, which stay paired. A phone can make every request but `phones`,
`allow_phones`, `pair_phone`, `forget_phone` and `set_phone_relay`, which are
answered `failed`.

#### Phones on other networks

While phones are allowed, the server also waits for them at a relay, through
[iroh](https://docs.rs/iroh) (`crates/pm-reach`). `key` is the server's public
key, 64 hexadecimal digits, whose secret is kept in `phones.json`, and `relay`
the `https://` address of the relay, with the password it asks for in it:
`https://:password@relay.example/`.

The phone tries each `at` first. When none answers, it connects to `key` at
`relay` with the ALPN `pandemonium/phones/1` and opens one bidirectional stream.
The server joins that stream to its port for phones, so the same WebSocket and
the same `pair` or `hello` follow, and a phone is let in by nothing less than on
the local network.

The connection is encrypted between the phone and the server, and the phone
checks that the server holds the secret of `key`. The relay tells the two of
each other, and they then connect straight to each other when their networks
allow it. When they do not, the relay carries what is sent: it cannot read it,
but sees both addresses and keys, when something is sent and how much. No
connection from another network can be made while the relay is down.

None of this happens until `set_phone_relay` names a relay; without one the
link has no `key` and no `relay`. `packaging/relay` holds a relay to run. A
relay must offer QUIC address discovery, or most networks allow no straight
connection.

After `ready`, and again when the relay changes, the server tells a phone where
to reach it from then on. The phone keeps this in place of what its link said:

```json
{ "type": "phone_ways", "addresses": ["192.168.1.5:6868"], "key": "b1ebdfb0…", "relay": "https://:password@relay.example/" }
```

`key` and `relay` are null when the server cannot be reached from other
networks. Nothing is sent while the server is not connected to the relay that is
set, so a relay that does not work never takes the place of one that does. The
relay before is kept for 15 seconds after a change, so that phones connected
through it hear of the new one.

### Being turned away

`denied` is sent for a protocol version that differs and for a wrong or missing
token, and the server then closes the connection. The server sends nothing
else, and answers no request, before `ready`.

## Requests and responses

A request carries an `id` chosen by the client. The server answers every
request with exactly one `response` carrying the same `id`.

```json
{ "type": "request", "id": 7, "request": { "request": "attach", "session": 1, "after": 4 } }
{ "type": "response", "id": 7, "response": { "response": "done" } }
```

- Requests are carried out concurrently, so responses can arrive in any order.
- A client should not reuse an `id` that has no response yet. The window uses
  `id` 0 for the `attach` it sends on its own, and ignores the response.
- Any request can be answered `failed` instead of its normal response:
  `{ "response": "failed", "message": "…" }`.
- A path that starts with `~/` is taken as the home folder of the user the
  server runs as.

### Requests

| `request`      | Fields                                                                                           | Normal response |
| -------------- | ------------------------------------------------------------------------------------------------ | --------------- |
| `discover`     | `agent`                                                                                          | `discovery`     |
| `files`        | `directory`, `limit`, `expanded` (optional)                                                      | `files`         |
| `branches`     | `directory`                                                                                      | `branches`      |
| `submodules`   | `directory`                                                                                      | `submodules`    |
| `dev_container` | `directory`                                                                                    | `dev_container` |
| `submodule_heads` | `directory`                                                                                   | `submodule_heads` |
| `identity`     | `agent`, `login` (optional): a login id whose folder answers `selected`, instead of the one in use | `identity`      |
| `set_accounts` | `logins`: `[{agent, id, name}]`, `in_use`: `[[agent, id]]`, `removed_defaults` (optional): `[agent]` | `done`          |
| `set_session_account` | `session`, `login` (a login id, or `null` for the agent's own)                            | `done`          |
| `sign_in`      | `agent`, `login` (optional): a login id, signed in under its own folder and never the agent's default one; without it, the agent's default login, whichever is in use | `done`          |
| `sign_in_session` | `session` | `done` |
| `save_key`     | `agent`, `key` (optional), `login` (optional): the API key to keep for an agent signed in with one, or `null` to forget it, in the folder of the added login `login` or the agent's default one; a key in the agent's environment variable still wins | `done` |
| `sign_out`     | `agent`: signs the agent out of its default login, forgetting the login or key the harness keeps for it | `done` |
| `start_session`| `agent`, `repository`, `directory`, `title`, `base`, `settings`, `text`, `attachments`, `submodule`, `container`, `scratch` (optional, `false` by default) | `started`       |
| `prompt`       | `session`, `text`, `attachments`, `now` (optional, `false` by default)                           | `done`          |
| `remove_queued` | `session`, `queued`                                                                            | `done`          |
| `hold_queue`   | `session`, `held`                                                                                | `done`          |
| `edit_queued`  | `session`, `queued`, `text`                                                                      | `done`          |
| `hurry`        | `session`, `queued`                                                                              | `done`          |
| `rewind`       | `session`, `turn`                                                                                | `done`          |
| `restore`      | `session`, `turn`                                                                                | `done`          |
| `turn_changes` | `session`, `turn`                                                                                | `revision_changes` |
| `undo_turn`    | `session`, `turn`, `paths` (optional)                                                            | `done`          |
| `fork_session` | `session`, `turn`                                                                                | `sessions`      |
| `continue_chat`| `session`, `repository`, `base`, `title`                                                         | `done`          |
| `choose`       | `session`, `ticket`, `option`                                                                    | `done`          |
| `answer`       | `session`, `ticket`, `replies`                                                                   | `done`          |
| `trust`        | `session`, `ticket`, `verdict`                                                                   | `done`          |
| `cancel`       | `session`                                                                                        | `done`          |
| `stop_subagent`| `session`, `subagent`                                                                            | `done`          |
| `stop_background`| `session`, `background`                                                                        | `done`          |
| `close_session`| `session`, `discard`?                                                                           | `done`, or `uncommitted` |
| `delete_session`| `session`                                                                                      | `done`          |
| `rename_session`| `session`, `title`                                                                              | `done`          |
| `set`          | `session`, `setting`, `value`                                                                    | `done`          |
| `attach`       | `session`, `after`, `recent` (optional)                                                          | `done`, or `attached` with `recent` |
| `earlier`      | `session`, `before`, `items`                                                                     | `earlier`       |
| `inspect`      | `directory`, `base`                                                                              | `inspected`     |
| `standing`     | `directory`                                                                                      | `standing`      |
| `diffs`        | `directory`, `paths`                                                                             | `diffs`         |
| `projects`     | none                                                                                             | `projects`      |
| `save_projects`| `paths`                                                                                          | `done`          |
| `choices`      | none                                                                                             | `choices`       |
| `save_choices` | `choices`: `[[agent, setting, value]]`                                                           | `done`          |
| `mcp_servers`  | none                                                                                             | `mcp_servers`   |
| `save_mcp_servers`| `servers`: `[{name, target, env, description, website, enabled, extension}]`, `env`: `[[name, value]]`                                     | `done`          |
| `model_servers` | none                                                                                            | `model_servers` |
| `save_model_server` | `server`: `{id, label, base_url, wire, api_key_env, api_key, has_api_key, headers, default_model, models, replay_reasoning}` | `model_servers` |
| `remove_model_server` | `id`                                                                                      | `model_servers` |
| `find_models`  | `server`: as in `save_model_server`                                                              | `found_models`  |
| `model_slots`  | `session`: number or null, `change`: `SlotChange` or null                                        | `model_slots`   |
| `phones`       | none                                                                                             | `phones`        |
| `allow_phones` | `allowed`                                                                                        | `phones`        |
| `pair_phone`   | none                                                                                             | `phone_pairing` |
| `forget_phone` | `phone`                                                                                          | `phones`        |
| `set_phone_relay` | `address`: as the reader writes it, empty for none, `password` (optional)                     | `phones`        |
| `browser_sites` | none                                                                                          | `browser_sites` |
| `browser_visited` | `url`, `title` (optional, empty keeps the title remembered), `id` (optional)                | `done`          |
| `browser_titled` | `url`, `title`                                                                                | `done`          |
| `set_site_zoom` | `url`, `percent`                                                                               | `done`          |
| `library`      | `agent`, `directory`                                                                             | `library`       |
| `tool_sets`    | `agent`                                                                                          | `tool_sets`     |
| `save_withheld`| `keys`: `[string]`                                                                               | `done`          |
| `create_prompt_file` | `file` (`replace` or `append`), `scope` (`workspace` or `user`), `directory` (empty when no project is open) | `created`, with `path` |
| `create_customization` | `kind` (`skill`, `instruction` or `agent`), `scope` (`workspace` or `user`), `name`, `description`, `directory` | `created`, with `path` |
| `watch_folders`| `directories`: `[string]`                                                                       | `done`          |
| `machine_settings`| none                                                                                          | `machine_settings` |
| `save_machine_settings`| `settings`: `{git, history, agents, shell, languages, workspace, extensions, servers, security}`              | `done`          |
| `diagnostics`| none                                                                                          | `diagnostics`   |
| `insights`   | `directory`: the project's folder                                                                | `insights`      |
| `all_insights` | none                                                                                          | `insights`      |
| `trace_sessions` | none                                                                                        | `trace_sessions` |
| `trace_spans`  | `session`                                                                                        | `trace_spans`   |
| `export_traces` | `sessions`: numbers; every session with a trace when empty                                      | `exported_traces` |
| `delete_traces` | `sessions`: numbers; every session with a trace when empty. Deletes the traces, never the histories | `done`        |
| `rate_turn`    | `session`, `turn` (by how many of the reader's turns came before it), `good`, `note` (optional). Writes a `rated_good` or `rated_bad` outcome to the session's trace, whether or not its agent runs | `done` |
| `latest_release`| `channel`: `stable` or `preview`                                                                 | `latest_release` |
| `download_update`| `channel`, `version`                                                                            | `update_staged` |
| `cancel_update`| none                                                                                              | `done`          |
| `search_tools` | `query`                                                                                          | `tool_listings` |
| `accounts`     | none                                                                                             | `accounts`      |
| `usage_report` | `days`                                                                                           | `usage_report`  |
| `sessions`     | none                                                                                             | `sessions`      |
| `stage`        | `directory`, `paths`, `stage`                                                                    | `done`          |
| `commit`       | `directory`, `message`, `tracked` (optional), `amend` (optional)                                 | `done`          |
| `log`          | `directory`, `limit`, `all`                                                                      | `log`           |
| `sync`         | `directory`, `operation`                                                                         | `done`          |
| `branch_info`  | `directory`, `branch` (optional)                                                                 | `branch_info`   |
| `branch_operation` | `directory`, `action`, `branch`, `target` (optional), `remote` (optional), `with_remote` (default false) | `done`      |
| `pull_request` | `directory`, `branch`                                                                           | `pull_request`  |
| `pull_request_action` | `directory`, `branch`, `action`, `base` (optional), `title` (optional), `plan` (optional) | `pull_request_acted` |
| `cherry_pick`  | `directory`, `commit`                                                                            | `done`          |
| `stashes`      | `directory`                                                                                      | `stashes`       |
| `stash`        | `directory`, `action`, `index`, `message`                                                        | `done`          |
| `step`         | `directory`, `action`, `message` (optional)                                                      | `done`          |
| `discard`      | `directory`, `paths`                                                                             | `done`          |
| `ignore`       | `directory`, `paths`                                                                             | `done`          |
| `checkout`     | `directory`, `branch`                                                                            | `done`          |
| `create_branch`| `directory`, `name`                                                                              | `done`          |
| `create_entry` | `directory`, `path`, `folder`                                                                    | `done`          |
| `rename_entry` | `directory`, `from`, `to`                                                                        | `done`, or `edited` |
| `copy_entry`   | `directory`, `from`, `into`                                                                      | `done`          |
| `remove_entry` | `directory`, `path`                                                                              | `done`          |
| `import_file`  | `directory`, `path`, `data` (base64)                                                             | `done`          |
| `write_file`   | `directory`, `path`, `text`                                                                      | `done`          |
| `read_file`    | `directory`, `path`, `head`, `revision` (optional)                                               | `file`          |
| `read_bytes`   | `directory`, `path`, `head`                                                                      | `bytes`         |
| `fetch_bytes`  | `url`: an `http` or `https` address                                                              | `bytes`         |
| `open_terminal`| `directory`, `columns`, `rows`, `session` (optional)                                             | `terminal`      |
| `terminal_input`| `terminal`, `data` (base64)                                                                     | `done`          |
| `resize_terminal`| `terminal`, `columns`, `rows`                                                                  | `done`          |
| `close_terminal`| `terminal`                                                                                      | `done`          |
| `claim_terminal`| `terminal`, `session`: makes the shell belong to the session, so `close_session` ends it        | `done`          |
| `pin_terminal`| `terminal`, `project` (optional): pins the shell to the project folder, so `close_session` leaves it running; no `project` unpins it | `done`          |
| `attach_terminal`| `terminal`, `after`                                                                            | `done`          |
| `terminals`    | none                                                                                             | `terminals`     |
| `tasks`        | `directory`                                                                                      | `tasks`         |
| `run_task`     | `directory`, `project` (optional), `task`: a [task](#tasks), `columns`, `rows`, `session` (optional) | `terminal`      |
| `runnable_tasks` | `directory`, `project` (optional), `path`, `tags`, `variables`, `position` (optional)       | `runnable_tasks` |
| `run_runnable` | `directory`, `project` (optional), `path`, `kind` and `name` (optional, for clients that predate tags), `tags`, `variables`, `position` (optional), `task` (optional), `columns`, `rows`, `session` (optional) | `terminal`      |
| `toolchains`   | `directory`, `project` (optional)                                                                | `toolchains`    |
| `select_toolchain`| `project`, `language`, `toolchain` (optional)                                                 | `done`          |
| `debug_scenarios`| `directory`, `file` (optional)                                                                 | `debug_scenarios` |
| `debug_processes`| none                                                                                           | `debug_processes` |
| `debug_start`  | `directory`, `file` (optional), `scenario`, `files`: `[{path, breakpoints}]`, `project` (optional) | `debug`      |
| `debug_attach` | `directory`, `adapter`, `pid`, `files`                                                           | `debug`         |
| `debug_do`     | `debug`, `action`: `{action, ...}`                                                               | `done`          |
| `debug_watch`  | `debug`                                                                                          | `debug`         |
| `debugs`       | none                                                                                             | `debugs`        |
| `owners`       | none                                                                                             | `owners`        |
| `repositories` | `owner`, `organization`                                                                          | `repositories`  |
| `folders`      | `path`                                                                                           | `folders`       |
| `clone`        | `url`, `under` (optional)                                                                        | `directory`     |
| `browser_available` | `available`                                                                                  | `done`          |
| `browser_result` | `call`, `ok`, `text`, `image` (PNG bytes, optional)                                              | `done`          |
| `extensions`   | none                                                                                             | `extensions`    |
| `install_extensions` | `ids`                                                                                       | `done`          |
| `remove_extension` | `id`                                                                                          | `done`          |
| `install_extension` | `path`, `grants` (optional)                                                                 | `done`          |
| `inspect_extension` | `path`                                                                                      | `extension_preview` |
| `grant_extension` | `id`, `capability`, `granted`                                                                 | `done`          |
| `extension_assets` | none                                                                                         | `extension_assets` |
| `run_extension_command` | `extension`, `command`, `argument` (optional), `directory` (optional)                   | `extension_command` |
| `grammar`      | `language`                                                                                       | `grammar`       |
| `open_document`| `directory`, `path`, `language`, `version`, `text`                                               | `opened`        |
| `change_document` | `directory`, `path`, `version`, `changes`: `[{span, text}]`                                   | `done`          |
| `close_document` | `directory`, `path`                                                                            | `done`          |
| `completion`   | `directory`, `path`, `version`, `position`, `trigger` (optional), `scope` (optional)             | `completions`   |
| `resolve_completion` | `directory`, `path`, `item`: a completion's `resolve`                                      | `completion_resolved` |
| `hover`        | `directory`, `path`, `version`, `position`                                                       | `hovered`       |
| `format`       | `directory`, `path`, `version`, `range` (optional)                                               | `formatted`     |
| `format_on_type` | `directory`, `path`, `version`, `position`, `character`                                        | `formatted`     |
| `folding_ranges` | `directory`, `path`, `version`                                                                 | `folding_ranges` |
| `linked_ranges` | `directory`, `path`, `version`, `position`                                                      | `linked_ranges` |
| `semantic_tokens` | `directory`, `path`, `version`, `rules`, `range` (optional)                                          | `semantic_tokens` |
| `inlay_hints`  | `directory`, `path`, `version`, `span`                                                           | `inlay_hints`   |
| `document_links` | `directory`, `path`, `version`                                                                 | `document_links` |
| `colors`       | `directory`, `path`, `version`                                                                   | `colors`        |
| `resolve_link` | `directory`, `path`, `link`: a link's `unresolved` target                                       | `link_resolved` |
| `color_presentations` | `directory`, `path`, `version`, `span`, `color`: `[red, green, blue, alpha]`, each 0 to 255 | `color_presentations` |
| `inline_values` | `directory`, `path`, `version`, `span`, `frame`, `stopped`                                      | `inline_values` |
| `code_lenses`  | `directory`, `path`, `version`                                                                   | `code_lenses`   |
| `press_code_lens` | `directory`, `path`, `index`                                                                  | `lens_pressed`  |
| `definition`   | `directory`, `path`, `version`, `position`, `seek` (optional)                                    | `definitions`   |
| `workspace_symbols` | `directory`, `path`, `query`                                                                | `definitions`   |
| `search_files` | `directory`, `query`, `regex` (optional), `case` (optional)                                      | `definitions`   |
| `search_chats` | `query`, `limit` (optional)                                                                     | `chats_found`, with `hits` |
| `problems`     | `directory`                                                                                      | `problems`      |
| `dependency_audit` | `directory`                                                                                  | `dependency_audit` |
| `blame`        | `directory`, `path`, `line`                                                                      | `blamed`        |
| `highlights`   | `directory`, `path`, `version`, `position`                                                       | `highlights`    |
| `signature`    | `directory`, `path`, `version`, `position`                                                       | `signature`     |
| `prepare_rename` | `directory`, `path`, `version`, `position`                                                     | `rename_target` |
| `rename`       | `directory`, `path`, `version`, `position`, `name`                                               | `edited`        |
| `code_actions` | `directory`, `path`, `version`, `span`, `only` (optional)                                        | `code_actions`  |
| `take_code_action` | `directory`, `path`, `index`                                                                 | `edited`, or `action_taken` |
| `file_history` | `directory`, `path`                                                                              | `file_history`  |
| `local_history`| `directory`, `path`                                                                              | `local_history` |
| `read_version` | `directory`, `path`, `version`                                                                   | `file`          |
| `read_conflict`| `directory`, `path`                                                                              | `conflict`      |
| `resolve_conflict`| `directory`, `path`, `text`                                                                   | `done`          |
| `revision_changes`| `directory`, `from` (optional), `to`                                                          | `revision_changes` |
| `permalink`    | `directory`, `path`, `line` (optional), `end_line` (optional)                                    | `address`       |

`agent` is an agent's id: `claude-code` or `codex`.

`files` lists ignored folders without walking them. Its optional `expanded`
array names repository-relative ignored folders whose immediate files and
subfolders are included, all marked ignored; a folder inside an ignored folder
is listed only when the folder holding it is expanded too. It defaults to an
empty array. These contents do not consume the base listing's `limit`. Clients
list again when an ignored folder is unfolded and when notified of changes.
The window asks for every file by sending a `limit` of 4294967295. Whatever
the `limit`, the server cuts a listing whose paths pass 40 MiB, folders kept
first, then files, then ignored entries, so the answer stays inside the
client's message limit.

A `directory` that is no repository but has repositories as direct children
(each with a `.git` entry, hidden and bulky folders such as `node_modules`,
`target`, `build` and `dist` not looked into) is a **folder of repositories**,
and every request that works on a repository works across them. Paths stay
relative to `directory`, so `api/src/main.rs` is `src/main.rs` of the child
`api`. A path is acted on by the child that holds it: `stage`, `discard`,
`ignore`, `read` of the last commit, `file_history`, `blame`, `permalink` and
`read_conflict` run there, and fail for a path in none of them (a file that
sits directly in the folder). `files` and `search_files` list the children's
files under their paths from `directory`. `branches` lists the branches every
child has before those only some have; `checkout`, `create_branch`, `commit`
(only in children with something to commit, as staged or, with `tracked`,
changed) and every `sync` operation run in each child, all of them even when
one fails, and the `failed` message names each child that did, as `name: why`.
`log` and `stashes` list nothing, and `stash`, `cherry_pick` and
`revision_changes` fail, for such a folder: they need one repository. Such a folder is one even when it sits inside another
repository; a folder with a `.git` entry of its own is a repository. A child that has submodules keeps
everything said of them, its submodules' paths written from `directory`.
`submodule_heads` names each child, then its submodules, and says
`folder: true` for such a folder (`false`, or absent from older servers,
otherwise).

- **`discover`:** starts the agent briefly and returns what it lets the reader
  change (models, modes, effort) and the commands it offers behind a slash.
  It can take several seconds.
- **`start_session`:** with `scratch: true` the session is a chat that belongs
  to no project: the server makes a folder of its own for it under its data
  folder, in `chats/<number>/`, which only the user running the server can
  open, and the agent works there. `repository`, `directory`, `base`,
  `submodule` and `container` are then not used; `started` gives the folder
  as `directory`, with no `branch` and no `head`, and the session's
  `SessionInfo` has `chat: true` and an empty `repository`. The client never
  names the folder, so a chat works the same on a remote server. Otherwise,
  if `base` is given, the server looks it up in the
  repository at that moment, fails with `<base> does not exist` when it is
  gone, and otherwise makes a git worktree under
  `<repository>/.pandemonium/worktrees` with that commit checked out on a
  detached head, so no branch is made. The agent works there. Without `base`
  the agent works in `directory` itself. The machine settings change where and
  how: with `git.worktree_root` the worktree goes in
  `<worktree_root>/<repository name>` instead, and with `git.branch_template`
  it is checked out on a new branch named by the template, `{title}` standing
  for the title made into a name (a template without it gets `/<title>` after
  it), numbered on when that branch is taken; `started` then gives the branch.
  `git.worktree_include` lists ignored files and folders of the repository, as
  paths from its root separated by commas or lines (`*` stands for part of one
  name; `.env, .env.*, target/, node_modules/, .build/, build/, dist/, .venv/` by
  default), that are copied into the new worktree, sharing blocks where the
  filesystem allows; one that could not be copied is named in `skipped` with
  why, and does not fail the request.
  `settings` is a list of `[setting, value]` pairs applied before the first
  prompt; when it names no `mode` and `agents.permission_mode` is set, that mode
  is asked for too. The response gives the session number, the folder the agent works in
  and, for a worktree, the abbreviated commit it has checked out (`head`). The connection is attached to the session already.
  A worktree has every submodule checked out at the commit it records, nested
  ones included; a submodule that cannot be fetched is left out and named in
  `skipped` with why, and the session starts all the same. With `submodule`, a
  path from the root of the project, the agent works in that submodule's folder
  of the worktree (or of `directory`). When the worktree has a branch, every
  submodule it checked out is put on a branch of the same name; one that cannot
  be is named in `skipped` too.
  With `container`, set only for a folder that holds a `devcontainer.json`
  (`dev_container` answers `configured`), the agent and the session's
  terminals run in a dev container of their own for that session, started
  before the agent: the same container path as a dev container machine, but
  owned by the session's folder instead of the project folder, so two such
  sessions of one project have two containers. The session's worktree gets a
  copy of the git-ignored `.devcontainer` configuration, is mounted at the
  workspace folder, and the container is removed with the session. Build and
  start steps arrive as `Container` events; the agent keeps running when the
  client disconnects. A folder without a `devcontainer.json` fails the request.
  For a folder of repositories the worktree is a folder holding one worktree
  per child, laid out under the child's name (`<worktree>/api`,
  `<worktree>/web`), all checked out from `base` and, when the settings give a
  branch, all on the same new branch; the agent works in the folder, and files
  that sit directly in the project are not copied. `head` is the first child's.
  When a child cannot be made the request fails naming it (`web: <why>`) and
  the worktrees made before it are removed again, or named when they cannot
  be; `skipped` names a child's submodules and files as `<child>/<path>`.
- **`close_session`:** stops the session's agent and waits for its process to exit, drops its queued prompts and marks it `closed`. The
  log is kept, so the session still shows in `sessions` (with `closed: true`)
  and can be opened with `attach`. A session that has a worktree of its own
  has the worktree removed, unless another open session works in the same
  folder; while the worktree has changes that are not committed the request
  is answered `uncommitted` and the session stays open, unless `discard` is `true`.
  The branch the worktree was made on is deleted with it when every commit on
  it is also on the session's base or a remote, and kept otherwise. For a
  folder of repositories every child's worktree and its branch are removed,
  whatever commits the branch has, a child that fails does not stop the rest and is named in the
  failure, and the folder goes when they are all removed. A chat's scratch folder is kept when the chat is closed, so that it can be
  opened again; with `discard: true` the shells in it are ended and the folder
  is removed with everything in it, unless another open session works in it. A later `prompt` opens a closed session
  again, and fails when its folder was removed. Other clients are told with `session_closed`.
- **`delete_session`:** deletes a session for good, which cannot be undone. It does what `close_session` does with `discard: true`: stops
  the session's agent and waits for its process to exit, ends its shells, removes its worktree (and the branch when
  nothing would be lost), its dev container and a chat's scratch folder, unless another open session works in the same folder. A
  session that was closed already has only a chat's scratch folder left to remove. It then has the harness delete the saved conversation with
  everything the harness keeps for it, removes the folder the server keeps the session in with its log, its trace
  and its title, removes the files attached to its prompts and forgets the session, so that `sessions` no longer lists it. What the
  session cost stays in the usage ledger, and new sessions are numbered after it so that its number is never used again. Sessions it
  started keep their `started_by` and load as before. Fails with the reason, the session then closed but still listed, when the
  worktree, the container or the saved conversation cannot be removed. Other clients are told with `session_deleted`.
- **`rename_session`:** keeps `title` as the session's title, trimmed, and fails when it is empty.
  Every client watching the session is told with a `Titled` event, the one that asked included. The
  title belongs to the conversation: the server hands it to the harness, which saves it with the
  conversation, and reads it back from there when it starts. An agent that finds its conversation
  unnamed may name it once; a name the reader gave always wins.
- **`prompt`:** hands the agent its next turn. If the agent has stopped (after
  a `failed` event) the server starts it again first. A prompt sent while a
  turn is running waits in the session's queue, which the server keeps, and is
  announced with a `Queued` event. When the turn ends, the prompt that has
  waited longest is handed over: an `Unqueued` event, then `Prompted`. With
  `now: true` the prompt goes to the front of the queue and the running turn is
  stopped, so it is handed over as soon as the agent ends the turn.
  A prompt that starts with `/btw` asks the agent the question after it on
  the side: it is handed over at once, turn or not, is neither queued nor
  noted as a turn, and its files are dropped; the answer comes as an `Aside`
  event. `/retry`, `/fresh` and `/handoff [goal]` are prompts like any other:
  the agent answers the last prompt again, starts its conversation afresh, or
  hands the work over to a new conversation (a `HandedOff` event, then the new
  conversation's first turn). When the agent refuses one of them the turn ends
  with a `Finished` carrying the reason, and the agent keeps running.
- **`hurry`:** moves the queued prompt whose `Queued` event gave it the id
  `queued` to the front of the queue and stops the running turn, as `now`
  does for a new prompt. Fails when no prompt waits under that id.
- **`remove_queued`:** discards the waiting prompt identified by `queued` and
  deletes its uploaded files. Announces `Unqueued` so connected and reconnecting
  clients remove the row. Other waiting prompts keep their order. If the prompt
  has already left the queue, succeeds without doing anything.
- **`hold_queue`:** with `held: true`, stops the session's queue from handing
  a waiting prompt to the agent when its turn ends, so a prompt can be edited
  without the ones behind it going first. The prompts stay queued and the
  running turn is not stopped. With `held: false` the hold ends and the queue
  goes on at once if the agent is between turns. Only the client that holds the
  queue can let it go, and the hold ends when that client disconnects. A second
  client asking to hold a queue already held is ignored.
- **`edit_queued`:** replaces the text of the waiting prompt identified by
  `queued` with `text`. The prompt keeps its place in the queue, its id and its
  files, and the agent is handed the new text when its turn comes. Announces a
  second `Queued` event under the same `id` carrying the new text, so connected
  and reconnecting clients replace the row they hold instead of adding one. A
  `text` that is empty after trimming, on a prompt without files, is ignored. If
  the prompt has already left the queue, succeeds without doing anything.
  Also ends the hold of `hold_queue` if the client that asked holds the queue, so
  the queue goes on once the edit is applied.
- **`rewind`:** takes the conversation back to before the reader's turn
  `turn`, counted from 0 among the `Prompted` events a rewind has not
  dropped. The turn and everything after it are dropped, announced with a
  `Rewound` event, and the agent stops. The next `prompt` starts it again on the
  conversation the harness saved, cut back to before that turn by the turn's
  id. Files are left as they are.
  Fails while a turn is running.
- **`restore`:** puts the files of the session's folder back as they were
  before the reader's turn `turn`, counted as for `rewind`, and announces it
  with a `Restored` event. The harness keeps the files, tracked or not but
  not ignored, before and after every turn in a git repository, under git
  references of its own, and does the putting back; the server asks the
  session's agent, starting it when it is not running, and answers once the
  agent has. Neither the branch, the head nor the index changes. The harness
  tells the agent with its next prompt that the files were put back. Fails
  while a turn is running, when no files were kept before the turn, or when
  the agent gives no answer.
- **`turn_changes`:** the files the agent changed during the reader's turn
  `turn`, counted as for `rewind`, with their diffs, as `revision_changes`
  answers them: the files as they were when the turn ended set against the
  files as they were before it, so the answer holds what shell commands,
  formatters and generators wrote as well as the agent's own edits, and
  nothing done after the turn. A turn that is still running is set against
  the files as they are now. The server asks the session's agent, as for
  `restore`. Fails when no files were kept before the turn, or none after it.
- **`undo_turn`:** takes what the reader's turn `turn` changed, as
  `turn_changes` answers it, back out of the files `paths`, from the root of
  the repository, or out of every file it changed when `paths` is absent or
  empty, and announces it with an `Undone` event. Only that change is taken
  out: what was done to the same files since stays. The server asks the
  session's agent, as for `restore`, and the harness tells the agent with its
  next prompt which files changed. Fails, changing nothing, while a turn is
  running, and when lines the turn changed were changed again since. A file
  the turn renamed is put back only when both its names are among `paths`.
- **`continue_chat`:** continues the chat `session` as a session in a project.
  The server hands the chat's agent a fixed prompt as an ordinary turn of the
  chat, so it shows in the chat's events: it asks for a handoff summary written
  for a reader with none of the conversation, covering the goal, the decisions
  made and why, what was found, the files in the scratch folder worth reading
  with their absolute paths, and the next steps. The request is answered `done`
  once the agent was asked. It fails when `session` is not a chat, when its
  agent is on a turn or has prompts waiting, when the chat is being continued
  already, when its scratch folder was removed, or when `repository` holds no
  git repository. When the turn ends, the server takes the agent's final
  message, what it said after the last tool it used, and starts a session as
  `start_session` does: with the chat's agent and the settings that agent last
  reported, in a worktree of `repository` made from `base`, called `title`,
  its `text` the line `Continued from the chat "<chat title>".`, an empty line
  and the message. Nothing of the chat's history or scratch folder is copied.
  `repository` is a folder on the server that holds the chat, since the
  summary names files in the chat's scratch folder. The server does all of
  this whether or not the client that asked is still connected: that client
  is sent `chat_continued`, or every client connected when it has gone, the
  others `session_added`, and a client that connects later finds the session
  in `sessions`. No session is started when
  the turn was stopped, failed, or ended with the agent having said nothing,
  or when the chat was closed meanwhile; `chat_continued` then says why. The
  chat stays as it was and can be prompted and continued again.
- **`fork_session`:** starts a session that branches off the conversation
  of `session` after the reader's turn `turn`, counted as for `rewind`, and
  the agent's reply to it. The new session works in the same folder, so the
  files are shared, and is titled after the source with ` (branch)`. Its log
  starts with the source's latest `Settings` and `Commands` and the events of
  those turns, numbered from 1, with no files kept before them. Its agent is
  not started until the first `prompt`, and then carries on from a copy of the
  conversation the harness saved, cut at the branch point. The response is `sessions` holding the new
  session; the connection is attached to it, and other clients are told with
  `session_added`. Fails while the agent is still writing that reply.
- **`cancel`:** stops the running turn and drops the prompts queued behind it,
  each with an `Unqueued` event. A question the agent was waiting on is
  declined. When the agent is no longer running but its log leaves a turn open,
  the turn is ended with `Halted` and a `Finished` that says why.
- A turn the server was working on when it stopped is ended the same way the
  next time it loads its sessions, so no session stays working after a restart.
- **`stop_subagent`:** stops one subagent of the session's agent, named by the
  `id` its `Subagent` event gave it, and the subagents that one started. The
  turn and the other subagents go on, and the agent is told the reader stopped
  it. A `Subagent` event in the `Stopped` state follows for each one stopped.
  Fails when the session's agent is not running. Stopping a subagent that has
  just ended is answered `done` and changes nothing.
- **`stop_background`:** stops one command or task the session's agent left
  running in the background, named by the `id` its `Background` event gave it;
  a command is killed with the processes it started. Any turn goes on, and a
  `Background` event with `running` false follows once it has ended. Fails when
  the session's agent is not running.
- **`choose`:** answers an `ask` event. `ticket` is the ticket of the question
  and `option` is the `id` of one of its choices.
- **`answer`:** answers an `Inquire` event. `ticket` is the ticket of the form
  and `replies` holds one `{picks, other}` for each question, in order: `picks`
  are the `label`s of the alternatives chosen and `other` is what the reader
  typed, both possibly empty to skip the question. A null `replies` abandons the
  form, which aborts the agent's use of the tool.
- **`trust`:** answers a `Trust` event. `ticket` is the ticket of the request
  and `verdict` is `Always` to trust the project's repository for good, `Allow`
  to trust it for this session's conversation only, or `Reject` to record that
  it is not trusted. What a trusted project brings is used from the agent's
  next turn. The server notes a `Trusted` event with the verdict. Since `Always`
  and `Reject` are recorded for the whole repository, the server answers every
  other session of the same repository that waits on a request the same way,
  each with a `Trusted` event of its own; `Allow` answers this session alone.
- **`attach`:** subscribes the connection to a session and replays the events
  numbered after `after`. With `after: 0` and `recent`, only the newest page of
  the conversation is replayed, `recent` items long. See [Events](#events).
- **`earlier`:** the page of `items` items before the event numbered `before`,
  which is the `start` of the page the client has. See [Events](#events).
- **`standing`:** where a folder stands, answered from git's refs alone and so
  at once however many files differ: the branch, the abbreviated head, what the
  branch follows, the operation it is stopped in, and whether the folder is a
  repository or holds some. A client asks for it beside `inspect` and shows the
  branch from it without waiting for the files.
- **`diffs`:** the diffs of the files `paths` names, each as `inspect` named it,
  for a client to show only the files in view. Each answer is `{path, diff,
  words}`, a file's lines from its first hunk on, at most 2000 of them, and for a
  file git does not track all its lines as added.
- **`inspect`:** the files that differ from the last commit, listed with the
  lines they change but without their diffs (`lazy`), and, when `base` is
  given, the messages of the commits the branch has that `base` has not, plus the branch and abbreviated head commit the folder is on.
  Each change's `words` is `[{line, ranges}]`: for a removed or added line of its
  diff, counted from 0 among the lines of `diff`, the `[start, end]` bytes of the
  line, without its marker, that differ from the line paired with it in the same
  run of changes.
- **`set_accounts`:** keeps the logins and the login in use for each agent on
  the server's machine, and points the agents at them. `accounts` reads them
  back. The login in use for an agent is the one new sessions of it start
  with; a session keeps its own login after that. `removed_defaults` lists the
  agents whose default account the reader removed; clients leave it out of
  their account lists.
- **`set_session_account`:** has the session run as `login`, or as the agent's
  own login when it is `null`, without touching any other session or the login
  new sessions start with. The server keeps it with the session; a running
  agent is started again under the new login before the session's next turn,
  on the same saved conversation.
- **`projects`, `choices`:** what the reader set up, kept by the server so that
  every client sees the same. `projects` says `saved: false` when the list was
  never saved, which means the app has not been set up yet. A project is an
  address of a folder on the server's machine, such as `~/code/app`.
- **`mcp_servers`, extensions:** `mcp_servers` also lists the tool servers the extensions installed on the machine bring, each with `extension` set to the extension's folder name; `save_mcp_servers` leaves those out of what it keeps, and they go when the extension does. A tool server started as a program is `enabled: false` while its extension is not allowed to run programs, and one reached by address while it is not allowed to download.
- **`mcp_servers`:** the tool servers every agent is started with, kept by the
  server and replaced whole by `save_mcp_servers`. A tool server's `target` is an address
  when it begins with `http://` or `https://`, and `env` is then the headers it
  is sent; otherwise it is the command that starts it, and `env` its environment.
  Every new session is started with the tool servers saved at that moment that are `enabled`; `description` and `website` are optional and `enabled` is true when missing.
- **`model_servers`:** the OpenAI-compatible servers declared on the server's
  machine, such as a company gateway or a local vLLM, kept in the harness's
  `providers.json`. Each is offered as an agent whose id is the server's `id`,
  after the built-in ones, so `discover`, `start` and the model picker treat it
  as any other agent. `wire` is `chat_completions` or `responses`; `models` is
  the fixed list offered, or empty to ask the server. A key is never sent back:
  `has_api_key` says whether one is saved. `save_model_server` keeps the saved
  key when `api_key` is null and removes it when it is empty, and answers with
  the servers as they then stand, as `remove_model_server` does; a server that is
  not valid, or an `id` no server has, answers `failed`. `find_models` asks a
  server, saved or not, for its models (with the saved key when `api_key` is
  null) and answers `found_models`, with `error` set and `models` empty when it
  could not be reached.
- **`model_slots`:** the harness's model slots, the named jobs a conversation
  asks a model for (`main`, `fast`, `review`, `vision`,
  `routine` and any the reader adds), and its presets. With `change` it first makes that
  change, one of `{"set": {name, scope, model, backups, provider}}`,
  `{"clear": {name, scope, provider}}`,
  `{"save_preset": {name, effort}}`,
  `{"apply_preset": {name, scope}}` or `{"delete_preset": {name}}`, where
  `scope` is `User` or `Project` and `model` and each backup is a selector such
  as `claude/haiku:low`. `provider`, optional, names the provider id whose
  assignment changes, such as `codex`; left out or null, the change is to the
  assignment every provider without its own uses. Setting a model for
  `routine`, `review` and `fast` gives the conversation setting `fusion` the
  models of its roles: `routine` writes cheap drafts, `review` judges and
  critiques them, and `fast` plans each prompt; each left unset uses the
  conversation's own model. With the `session` of a running agent it goes through
  that agent's conversation, which also sees the trusted project's file, and the
  agent then sends a `Slots` event; otherwise only the user's file and the
  environment are seen and a `Project` change answers `failed`. Answers
  `model_slots`, or `failed` with the harness's reason when a change is refused.
- **`browser_sites`, `browser_visited`, `browser_titled`, `set_site_zoom`:**
  what the embedded browser remembers of sites, which
  belongs to the reader rather than a project, so the window sends these only
  to the server on its own machine. The server keeps the zoom of each origin
  (scheme, host and port) the reader zoomed, in percent, and the last 500 web
  addresses visited with their titles, visit counts and last visit times, in
  `browser-sites` in its data folder. `browser_visited` records a visit to an
  `http` or `https` address, `browser_titled` gives a remembered visit the title
  its page reported later, and `set_site_zoom` remembers the zoom of the origin
  of `url`, 100 forgetting it; each answers `done`, and a change is sent to every
  other client as `browser_sites_changed`. `browser_sites` answers everything
  remembered, which a window copies so that its address bar suggests as the
  reader types, asking again whenever it reaches the server anew; changes the
  reader makes before the answer comes are made again on top of it and only
  then sent. A window keeps each change it sent until the server answers
  `done`, and after reaching the server anew makes the unanswered ones again
  on top of the new answer and sends them again. A `browser_visited` with an
  `id`, the client's name for the visit, is counted once however often it is
  sent, among the last 1024 ids the server saw since it started. When the
  server first reads the store and `browser-sites` is missing, it takes over
  the `browser-sites.json` windows kept in the same folder before, with each
  zoom a factor, and removes it.
- **`create_customization`:** writes a new skill, instruction file or agent
  definition on the server's machine from a short template, and answers
  `created` with the `path` written. `name` is lowercase letters, digits and
  hyphens. It goes in the harness's own folders, never Claude Code's or
  Codex's: a `workspace` one under the project's `.oh-my-crab` folder and a
  `user` one under crab's config folder (`~/.config/oh-my-crab`, or
  `OMC_CONFIG_DIR`): `skills/<name>/SKILL.md`, `rules/<name>.md` or
  `agents/<name>.md`, with `description` in its front matter, or as its first
  line for instructions. It fails, writing nothing, when the file is already
  there; hooks cannot be created this way.
- **`create_prompt_file`:** makes crab's `SYSTEM.md` (`replace`), whose text
  takes the place of crab's built-in instructions, or `APPEND_SYSTEM.md`
  (`append`), added to the end of every prompt, in the same folders, empty
  when it is not there yet, and answers `created` with its `path`. An empty
  file changes nothing until something is written in it.
- **`library`, `tool_sets`, `save_withheld`:** what an agent is given in a
  project, read on the server's machine from the folders the agent's product
  keeps it in, so a remote project lists the remote machine's files. `library`
  answers with `product` (`claude`, `codex`, or null), the
  `items` found (`[{kind, scope, name, description, path, applies, model, tools,
  command}]`, `kind` one of `skill`, `instruction`, `agent`, `hook` and `scope`
  one of `workspace`, `user`, `built_in`) and `withheld`. `tool_sets` answers
  with `product`, `sets` (`[{id, name, source, plugin, tools: [{name,
  description}], error}]`, `source` one of `built_in`, `server`, `plugin`): the
  agent's own tools under the id `built-in`, then each tool server's, listed by
  starting it, under the server's name. `withheld` is every key turned off: an
  item's `<kind>/<scope>/<name>` (the scope written `built-in`), a whole set's
  `tools/<id>` and one tool's `tool/<id>/<tool>`; `save_withheld` replaces it
  whole and the server keeps it. A session started afterwards is not given what
  is turned off where its product can leave it out: a tool server turned off
  whole is left out of the tool servers given to the harness, and the harness is
  told the names of the tools turned off (its own lowercase names, and
  `mcp__<server>__<tool>` for a server's) and the instruction files (by path),
  skills and agent definitions (by name) turned off; `skills` leaves out the
  skills turned off. The
  files on disk are never changed.
- **`search_tools`:** what the public registry of tool servers offers, read by
  the server so that a client needs no access to the internet.
  `search_tools` with a blank `query` lists the well known servers; `asks` says
  that installing a listing has to ask for something first.
- **`sessions`:** every session the server holds, running or not, with enough
  to list it. To open one, send `attach` with `after: 0`: the log replays the
  whole conversation.
- **`usage_report`:** what the sessions of the server used over the last
  `days` days, today included (0 reads as 1), in the server's time zone. The
  server keeps a ledger in its data folder, `usage.jsonl`: each time a
  session's agent reports what its conversation has cost so far, the server
  adds one line for each model that was asked more since the last report,
  `{day, at_ms, session, project, model, requests, input, output, cache_read,
  cache_write, cost, missed}`, holding only what was added. The last report of
  each session is kept beside it in `usage-baselines.jsonl`, so a report heard
  again, or after the server started again, adds nothing; one that went down,
  as after a rewind, only becomes the new starting point. A session that was
  there before the ledger is entered once from the cost saved with its
  conversation, on the day it was last worked in. The answer's `report` is
  `{days, models, sessions, total}`. `days` is `[{day, models}]`, one for every
  day of the run, oldest first, `day` as `YYYY-MM-DD` and `models` empty when
  nothing was used. `models` is `[{model, totals}]`, the costliest first.
  `sessions` is `[{session, title, project, updated, totals}]`, the costliest
  first and at most fifty: `title` is empty for a session the server no longer
  holds, `project` is the project's folder and empty for a chat, and `updated`
  is when it last used something in the run, in milliseconds since the epoch.
  `total` and every `totals` are `{requests, input, output, cache_read,
  cache_write, cost, missed}`: counts of requests and tokens, `cost` in
  millionths of a US dollar at list prices, null when no model asked has known
  prices, and `missed` the part of it paid for cache misses. A client
  connected to several servers asks each and adds the reports up itself.
- **`watch_folders`:** the server tells this connection with `folder_changed`
  whenever a file in one of `directories` changes, or what git keeps about it
  (the index, `HEAD`, the references, also where a worktree keeps them outside
  its folder). It replaces the folders the connection watched before; an empty
  list watches nothing, and the watches end with the connection. Changes inside
  `.pandemonium`, `node_modules`, `target`, `.git/objects` and `.git/logs` are
  left out, and changes coming close together are told once, at most every
  1.5 seconds while the folder keeps changing.
  While `security.dependency_audit` is on in the machine settings, the server
  also keeps the dependencies of each watched folder audited, and tells every
  connection watching it with `dependency_audit`.
- **`dependency_audit`:** what the last audit of a folder's dependencies found,
  for a client that connects again after missing the `dependency_audit`
  message; `null` while auditing is off or before the folder's first audit
  ended.
- **`diagnostics`:** the files the server keeps about its own health, for a
  bug report the window saves on its own machine: `facts.json`, with the
  server's name (`pandemonium-server`), version, operating system and
  architecture, then `crashes.json`, the last five panics the window and the
  server of that machine recorded, when there are any. The window asks every
  server it reaches and puts each one's files in a folder of its own in the
  zip.
- **`machine_settings`, `save_machine_settings`:** what the reader set up for
  the work the server does on its machine, kept by the server, replaced whole by
  the save and put to work at once. `git` is `{auto_fetch, fetch_minutes,
  branch_template, worktree_root, worktree_include, hosts}`: `hosts` maps the host name of a
  self-hosted git server to the layout its web addresses use (`github`,
  `gitlab`, `bitbucket`, `gitea`, `azure`, `sourcehut` or `gitee`), which
  `permalink` follows for a host whose name does not give it away; while `auto_fetch` is set the server runs
  `git fetch --all --prune` every `fetch_minutes` in the repositories of its
  open sessions and of the projects saved on its machine. `history` is
  `{enabled, days, megabytes}`: whether the server keeps a state of a file each
  time it is written with `write_file`, how many days it keeps it and how many
  megabytes of states one project may take up (30 days and 256 megabytes when
  not set). `agents` is
  `{default_agent, permission_mode, hidden, effort, memory, checkpoints, cache, cache_warming, plan_model, plan_autosave, subagent_budget}`,
  each optional: the agent a client offers
  first for new work, by id, the mode new sessions start in, and the ids of the
  agents a client leaves out when a new session is started; a hidden agent still
  runs its sessions and keeps its accounts. `effort` (`low`, `medium`, `high`,
  `xhigh` or `max`; the harness's own when not set), `memory` (default `true`),
  `checkpoints` (default `true`), `cache` (`5m` or `1h`, default `5m`),
  `cache_warming` (default `true`), `plan_autosave` (default `false`) and
  `subagent_budget` (`off`, the default, or a dollar amount such as `5`; a
  subagent whose cost passes it is stopped)
  are the settings every agent's conversation
  starts with; a choice saved with a conversation wins over them. `plan_model`
  is no longer used and is ignored. `shell` is
  `{program, arguments}`, the shell `open_terminal` starts when `program` is not
  empty. `extensions` maps an extension's folder name to `{granted}`, the
  capabilities it was allowed; `save_machine_settings` does not change it, only
  `install_extension` and `grant_extension` do. `languages` maps a language's id to `{tab_size, hard_tabs,
  format_on_save, server_off, server_command, servers}`: the first three are for
  clients to edit with and are optional; `server_off` keeps the language server
  from reading the language, and a `server_command` is started in place of the
  one the language comes with. `servers` lists the language servers that read
  the language, by id and in order: the first is the language's server and the
  rest run beside it, `...` stands for the servers that run when nothing is
  chosen, and a server that is opt-in for the language is started only when it
  is named. `servers` at the top maps a server's id to what is set for it,
  whichever language it reads: `{binary, arguments, env, initialization_options,
  workspace_configuration}`, each over what the language says. Files already
  open move to the new servers at once, and a server whose settings changed is
  stopped and started again.
  `organize_imports_on_save` and `fix_all_on_save` are optional too, for
  clients to decide whether saving first asks the language server for the
  `source.organizeImports` and `source.fixAll` changes.
  `workspace` is `{attach_repositories, folders}`: the folders besides a
  project's own that its language servers work on. The server sends a language
  server all of them as `workspaceFolders` when it starts it, the project's
  folder first, and tells a running server which came and went with
  `workspace/didChangeWorkspaceFolders` when the settings change, for a server
  that says it follows them. `folders` are written `folder` for every project
  or `project=folder` for one, a project named by its folder or that folder's
  name, a folder that is not a full path taken from the project's root.
  `attach_repositories` adds the folders inside the project that are
  repositories of their own and the submodules of its repository. All of it is
  resolved on the machine that holds the project, so a project on another
  machine takes the folders of that machine's settings. A definition in an
  attached folder comes as a file outside the project, with its text, and
  `workspace_symbols` lists up to 25 symbols of attached folders in the same
  way after those inside the project.
  The window sends the settings the server on its own machine keeps to every
  other server it reaches, as it reaches it and whenever they change, so a
  project on another machine works by the same settings.
- **`latest_release`:** the newest release of the app on `channel`, looked up
  on the project's releases: the latest made for everyone for `stable`, the
  newest pre-release for `preview` (`nightly`, from a client older than the rename, is read as `preview`).
- **`download_update`:** downloads the build of `version` made for the
  server's platform from the release on `channel`, checks it against the
  release's `SHA256SUMS` and unpacks it into the server's cache folder.
  Progress is told to the asking client as `update_progress` messages
  (`received` and `total` bytes, `total` zero when unknown); the answer is
  `update_staged`, or `done` when `cancel_update` stopped it.
- **`open_terminal`:** starts the user's shell (`$SHELL`, with `TERM=xterm-256color`)
  in a pseudo-terminal in `directory`, with a window of `columns` by `rows`. The
  connection is attached to the shell already. The shell keeps running when no
  client is connected, until it exits or is closed. With `session`, the shell
  belongs to that session and `close_session` ends it, as it does the shells of
  `run_task` and `run_runnable` given one. See [Terminals](#terminals).
- **`owners`:** the GitHub account `gh` is signed in to on the server's
  machine, then the organizations it belongs to, as `{login, organization}`.
  Fails with what `gh` complained of when it is not installed or signed in.
- **`repositories`:** the repositories of `owner` the account can reach, by
  name, each with the address to clone it from (over ssh when `gh` is set to
  use ssh).
- **`folders`:** the folders inside `path` on the server's machine, for choosing
  one: a leading `~` is the home folder, and an empty `path` is the home folder
  itself. The response gives the folder as an absolute path and the names of
  the folders inside it, hidden ones left out. Fails when `path` is not a
  folder that can be read.
- **`clone`:** fetches the repository at `url` into a folder named after it, in
  `under` (a leading `~` is the home folder; made when it is not there) or in
  the first of `~/Documents/repos`, `~/repos`, `~/code` and `~/projects` that
  exists, or `~/projects`. The response names the folder. Fails when
  that folder is taken.
- **`stage`:** stages the `paths` (from the repository root) or, when `stage`
  is `false`, unstages them. A path inside a submodule is staged in the
  submodule; a submodule's own path stages the commit it is at in the
  repository around it.
- **`commit`:** commits what is staged under `message`. With nothing staged and
  `tracked` set, it takes the changes of every tracked file instead. It commits
  in the repository `directory` is, so a submodule's folder commits in the
  submodule. Fails on an empty message.
- **`log`:** the most recent `limit` commits, newest first, as `{id, refs,
  summary, lanes}`. `refs` are the branches and tags pointing at the commit as
  git decorates them (`HEAD -> main`, `tag: v1`). `lanes` lays the commit out in
  a graph: its `lane` and `color`, the `edges` crossing its row (`half`
  `Upper` or `Lower`, `from` and `to` lanes, `color`) and the `width` in lanes.
  Without `all` it lists what the checked out branch reaches; with it, every
  reference.
- **`sync`:** `operation` is `fetch` (all remotes, pruning), `pull`,
  `pull_rebase`, `push` (publishing the branch when it follows nothing, after
  pushing each submodule on a branch with commits no remote has),
  `force_push` (`--force-with-lease`) or `sync` (pull, then push).
- **`cherry_pick`:** applies `commit` to the checked out branch.
- **`stashes`:** the stashes, newest first, as `{index, message, when}`.
- **`stash`:** `action` is `push` (untracked files included, named `message`
  when given), or `apply`, `pop` or `drop` for the stash at `index`.
- **`step`:** takes the next step of the merge, rebase or cherry-pick the folder
  is stopped in: `action` is `continue` (a merge or cherry-pick finishes under
  `message` when given), `skip` or `abort`. Fails when nothing is stopped.
- **`commit` with `amend`:** rewrites the last commit in place of making another.
- **`discard`:** puts the `paths` back as they are in the last commit, in the
  index and in the files; a path that is not in the last commit is deleted. A
  path inside a submodule is put back in the submodule; a submodule's own path
  is checked out again at the commit recorded.
- **`ignore`:** adds each of the `paths` to the `.gitignore` at the root of the
  repository, anchored with a leading slash, unless it is in it already.
- **`checkout`:** checks out the local branch `branch`; a remote branch such as
  `origin/main` gets a local branch that follows it. Fails when git refuses,
  for instance while the branch is checked out in another worktree.
- **`branch_info`:** lists the repository's `remotes` and their branches, and,
  for the local `branch` when given, the commits it has that the checked out
  branch has not (`unmerged`), the commits it has that the branch it follows,
  or any remote when it follows none, has not (`unpushed`), the other
  worktree it is checked out in (`elsewhere`), and the remote branch it follows
  (`follows`). In a folder of repositories the
  remotes and branches every child has, with the counts added up.
- **`branch_operation`:** `action` is `publish` (push the checked out branch
  to `remote` as the branch `target` and make it follow it), `set_upstream`
  (the checked out branch follows the remote branch `target`, such as
  `origin/main`), `unset_upstream`, `rename` (the local `branch` becomes
  `target`, and with `with_remote` the branch it follows on its remote is
  renamed too and followed), `delete` (the local `branch`, and with
  `with_remote` the one it follows on its remote), `merge` or `rebase` (the
  local or remote `branch` into the checked out one). A merge or rebase that
  stops on conflicts answers `done`; the stopped operation is then reported by
  `standing` and `inspected` and finished with `step`. The checked out branch
  cannot be deleted, and a branch checked out in another worktree can be neither
  renamed nor deleted. A folder of repositories runs it in each child.
- **`pull_request`:** the newest pull request of `branch`, open or not, as
  the code host of the folder's publishing remote (`origin`, or the first
  remote) lists it, or null when it has none, the host is not supported, or
  its program is missing or signed out. GitHub, on github.com or a GitHub
  Enterprise server, is the one supported host today; it is read through `gh`.
- **`pull_request_action`:** `action` is `push` (push `branch`, publishing it
  when it follows nothing), `create` or `create_draft` (push, then open a pull
  request into `base`, without its remote's name, or update the body of the
  open one), `update` (push and redraft the body of the open one; its title is
  left alone), `ready` (mark the open draft ready for review), `merge`,
  `squash` or `rebase` (merge the open one that way, only while its head is
  the commit last seen), `reopen` (the closed one) or `delete_branch` (delete
  `branch` from its remote, leased to the commit last fetched, refused while
  an open pull request needs it). A drafted body lists the steps of `plan`,
  the subjects of the commits since `base` and then the repository's pull
  request template, from where the host keeps it. The title is `title`, or the
  first commit's subject. When the host's program cannot open the pull request,
  `pull_request_acted` carries `compare`, the host's page for opening one
  filled in with the draft, for the client to open. A branch named like an
  option, or the same as `base`, is refused. On a host that is not supported,
  only `push` is done; every other action fails with "this code host is not
  supported yet".
- **`create_branch`:** makes the branch `name` at the commit the folder is at
  and checks it out.
- **`create_entry`:** makes an empty file, or a folder when `folder`, at
  `path` (from the root of `directory`) and the folders above it; a name that
  is taken is refused.
- **`rename_entry`:** renames or moves `from` to `to`, both from the root of
  `directory`; a name that is taken is refused. Language servers running for
  the folder are asked first for the edits the rename calls for, such as the
  imports that name the file; the answer is `edited` when some of them are to
  files a client has open, and `done` otherwise.
- **`copy_entry`:** copies `from` into the folder `into` (empty for the root of
  `directory`), under `name copy.ext`, `name copy 2.ext` and so on when the name
  is taken.
- **`remove_entry`:** takes `path` and everything in it off the disk.
- **`import_file`:** writes `data`, a file of the client's machine, as a new
  file at `path` and makes the folders above it; a name that is taken is
  refused. A client brings a folder in one file at a time, and keeps each
  request within the 16 MiB a frame may hold. Every path of these five must
  stay inside `directory`.
- **`write_file`:** replaces the contents of `path` (from the root of
  `directory`, which must stay inside it) with `text`, making the file when it is
  not there. A folder is refused. When the write succeeds and `directory` is in a
  repository, the server keeps `text` as one more state of the file (see
  `local_history`).
- **`local_history`, `read_version`:** every `write_file` keeps the text it wrote
  in the git folder of the worktree `directory` is in, beside the worktree, so
  the states outlive the client that saved them and any other client reaches
  them. `local_history` lists the states kept of `path`, newest first, after
  removing those older than `history.days` of the machine settings;
  `read_version` answers `file` with the state `version` names, which is the
  `id` the list gave. A folder that is in no repository keeps no states and
  answers `failed`. Past `history.megabytes`, or `history.days`, the server
  removes the oldest states of the project, when a state is kept, when one is
  listed and every ten minutes; with `history.enabled` off it keeps none.
- **`read_conflict`, `resolve_conflict`:** while a merge, a rebase or a
  cherry-pick is stopped on a conflicted `path`, `read_conflict` answers
  `conflict` with the versions the index keeps, which are the common ancestor
  (`base`), the branch being worked on (`ours`) and the incoming side
  (`theirs`), and with `merged`, what the working folder holds. It fails for a
  file that is not in conflict, not text or larger than a client reads whole.
  `resolve_conflict` writes `text` as the file, as `write_file` does, and
  stages it, which is what concludes the conflict for that file.
- **`revision_changes`:** the files a commit changed with their diffs, when
  `from` is not given: `to` against its first parent, or against nothing for a
  commit that has none. With `from`, the files `to` changed since it left
  `from`, as `git diff from...to` says; `to` and `from` are names of commits or
  branches.
- **`read_file`:** reads `path` from the working folder or, when `head`, from
  the last commit, or from the commit `revision` names by its object name. The response holds no text for a file that is not text, and
  names the installed language the file is written in, by the endings, names
  and name patterns of files its manifest lists.
- **`extensions`:** every extension the list offers, then those
  installed on the server's machine that it does not, each as `{id, name,
  kind, version, description, icon, color, hidden, suffixes, names, patterns,
  installed, busy, problem, server, local}`. `kind` is what the extension is; `language` is the
  only kind so far. `icon` is the SVG an installed language's files are shown
  with and `color` its tint as `#rrggbb`; a client shows a file of no installed
  language as a plain file. `hidden` languages are
  installed only as part of another and left out of what a reader picks from;
  `busy` says what installing it is doing now, `problem` why installing it or
  its language server last failed, and `server` what the machine has of its
  language server, in words. `update` says what is newer than what is
  installed, the language as the list now has it or its language server, and
  installing the language again, which a failed download leaves as it was,
  brings it up to date. An extension package's `status` is what its
  module last said it was doing, such as the release of a language server it
  fetched, and its `problem` includes why its module was refused something. The
  list is `languages.json` read from
  `https://raw.githubusercontent.com/JoakimCarlsson/pandemonium/<tag>/languages`,
  where the tag is the server's own release (`v<version>`); a debug
  build, and the preview channel, read the `languages` folder of their checkout instead, and
  `PANDEMONIUM_LANGUAGES` names another folder or address for either. It is fetched again only
  when it changed, and the copy kept is used when it cannot be fetched. The
  language folders in `local-languages` in the server's data folder are listed
  as well, with `local: true`, each in place of a listed language with the same
  name; their files are not checked against `languages.json`, and a folder may
  hold its own `grammar.wasm` in place of a pinned `grammar_file`.
- **`install_extensions`:** installs each extension of `ids`, the extensions it
  `requires` first, and their language servers, on a thread of the server's
  own, and answers at once. Every file of a language's folder is checked against
  the checksum `languages.json` gives it, and the grammar and a downloaded
  language server against the checksums the language's `config.toml` gives
  them. A language server is looked for in the project's own folders and on the
  machine's path first; one that is missing is installed into the data folder
  under its version, by download, `go install` or `npm ci` as the manifest
  says, and a version installed before is used when that fails. `npm ci` runs
  from the `package-lock.json` in the language's folder, which pins the
  checksum of every package, and `go install` runs with Go's checksum database
  enforced. Every client is
  told how it goes with `extensions_changed`.
- **`install_extension`:** installs the folder at `path` on the server's
  machine. A folder holding an `extension.toml` is an extension package, which
  [`docs/extensions.md`](extensions.md) describes: its folder is kept under
  `extensions` in the server's data folder, each language it carries is
  installed through the language index as `<extension>-<folder>`, and `grants`,
  the names of the capabilities it asks for that the reader allows
  (`process`, `download`, `read-project`), are saved in the machine settings.
  Everything else a package carries is read from the kept folder when it is
  used. A language that has to download its grammar or its language server is
  not installed unless `download` is granted, and the reason comes back as the
  extension's `problem`. A folder holding only a `config.toml` that reads as a
  language is copied into `local-languages` under the folder's name, in place of
  one of the same name, and installed as `install_extensions` does.
- **`inspect_extension`:** reads the folder at `path` on the server's machine
  without installing it, to show the reader what it `provides` and what it
  `requests` before they allow it anything. A language folder answers with no
  requests.
- **`grant_extension`:** allows the installed extension `id` the capability
  `capability`, or takes it back when `granted` is false; it must be one the
  extension's manifest asks for. Every client is told with
  `extensions_changed`. Allowing `download` installs what the extension could
  not before.
- **`extension_assets`:** what the installed extensions bring that a client uses
  itself: themes, icon themes and commands. A theme is a colour as `#rrggbb` or
  `#rrggbbaa` for each role it names, by the role's name such as
  `surface-hover`, in a dark and a light variant; roles it leaves out keep the
  default theme's. An icon theme gives an SVG, and a tint, for the endings of
  file names.
- **`run_extension_command`:** runs the command `command` of the extension
  `extension` in the folder `directory` when there is one, and answers what it
  came to: a `prompt` for the client to put in its prompt box and a `message` for
  the reader. A command whose code asks to do something its extension was not
  allowed is not stopped from finishing: the thing is refused, and the refusal
  is what the code does with it.
- **`remove_extension`:** takes the extension off the machine, with the
  languages it installed and what was allowed it; a language's server stays, for
  other languages that use it.
- **`grammar`:** the grammar and queries of an installed language, found by its
  folder name or a name a code fence calls it, as `{id, symbol, aliases, wasm,
  highlights, indents, outline, injections, brackets, runnables, overrides,
  redactions, textobjects, debugger, indent, tabs, line_comment, pairs,
  scopes, tags, word_characters, bracket_pairs, increase_indent_pattern,
  decrease_indent_pattern, decrease_indent_patterns}`. A language that builds on
  another (`inherits`) is sent with the queries and grammar it takes from it.
  `wasm` is the tree-sitter grammar compiled to
  WebAssembly, in base64; a client parses and highlights with it itself.
  `pairs` lists what the editor closes as it is opened, each the opening and
  the closing character, such as `"()"`. `scopes` names parts of a file that are
  edited differently, each as `{nodes, line_comment, block_comment, emmet}`:
  `nodes` are the grammar's node kinds the scope is made of, the caret is in the
  scope of the innermost of them it is strictly inside, `line_comment` replaces
  the language's (an empty one means there are none inside), `block_comment` is
  the `[open, close]` marks used when there is no line comment, and `emmet`
  says whether abbreviations expand there; a language that sets `emmet` in any
  scope expands them only in those that set it true; a scope the language's
  `overrides` query captures is one without `nodes`. `word_characters` are the
  characters besides letters, digits and the underscore that are part of a
  word, `bracket_pairs` are `{start, end, close, not_in}` for the pairs that
  are not closed in some scopes, and the three `*_indent_pattern*` keys are the
  language's line patterns for indentation. `tags` names the node kinds
  of `element`, `open`, `close` and tag `names`, with which the editor writes
  the closing tag when the `>` of an opening tag is typed.
- **`open_document`:** opens `path` of the folder `directory` for the language
  server of `language`, holding `text` at `version`, and starts that server for
  the folder when it is not running, which can take a while. The response gives
  the characters after which the server offers completions. The connection is
  told what the server finds wrong with the file with `diagnostics`.
- **`change_document`:** edits an open file the way the client did. `changes`
  take the text from the version before to `version`, each a `span` (absent for
  the whole text) and the `text` that replaces it. Requests are carried out
  concurrently, so changes that arrive ahead of the ones before them wait for
  those, and ones already taken in are ignored.
- **`close_document`:** closes the file for this connection; the server closes
  it for its language server once no connection has it open, and stops the
  server once no open file of the folder uses it. A connection that goes away
  closes what it had open.
- **`completion`, `hover`:** wait until the open file reaches `version`, then
  ask its language server, and the companion servers the language names for the
  project, whose answers are added to its own: a language's `[[companion]]` is a
  second server that reads the same file, started only where its `detect` finds
  a dependency in the root `package.json` or a file at the root, such as the
  Tailwind CSS server for a project with `tailwindcss`. `scope` is the name of
  the scope of the language the place is in; a companion that names `scopes` is
  asked for completions only inside those. Companion servers' diagnostics are
  not published. `completions` holds `[{label, detail, kind, text,
  span, filter, sort, documentation}]`, the best match for the word before
  `position` first, with snippets made plain text; `span`, when given, is what
  choosing it replaces, and `documentation` is markdown when the server sent
  it with the list. Each item also holds `additional_edits`, `[{span, text}]`
  that choosing it makes besides writing its text, such as the line that
  imports it, and `resolve`, the item as its own server wrote it, set while
  that server has more to say about it and never on a companion's items.
  `resolve_completion` hands `resolve` back to the server that listed the item
  and answers `completion_resolved` with the item completed: its
  documentation, detail and `additional_edits`. `hovered` holds `{text, span}`
  in markdown, or null.
- **`format`:** the edits that format the open file at `version`, as its
  language server gives them; only the stretch `range` of it when that is
  given, and none when the server formats whole files only.
- **`format_on_type`:** the edits that format what was just typed, `character`
  having been typed to reach `position`, as `formatted`; none when the server
  does not format as one types.
- **`folding_ranges`:** the blocks of the open file at `version` that can be
  folded, as the language server gives them; none when it does not say.
- **`linked_ranges`:** the stretches of the open file at `version` that are
  edited together with the one at `position`, the one at `position` among
  them, as the language server gives them; none when it knows of none.
- **`semantic_tokens`:** what each name of the open file at `version` is, as
  the language server says, one token to a stretch of a line; none when it
  does not say. `rules` are the reader's own rules for what the types of tokens
  look like, `{token_type, token_modifiers, style}`, which come before those of
  the language's `semantic_token_rules.json`.
  With a `range` (a span of whole lines) the server asks the
  language server only for the names within it when the language server says
  it can (`opened` tells `semantic_ranges`), and the answer has `partial` set;
  otherwise, or without a `range`, the answer holds every name of the file and
  `partial` is not set. A client with a long file asks for the lines in view
  first and for the whole file after, and asks for a further `range` while the
  whole file has not arrived and the view moves past the lines it holds.
- **`document_links`:** which stretches of the open file at `version` lead
  somewhere when pressed, as the language server says: web addresses, and
  files inside the folder with the place they name. Links to anywhere else are
  left out, and so are links the server gives no address for.
- **`resolve_link`:** where a link the server gave without an address leads,
  asked of the server that listed it when the link is pressed. `link_resolved`
  holds `target`, a link target as in `document_links`, or null.
- **`color_presentations`:** the ways the language server offers to write
  `color` in place of `span`, such as `#rrggbb` or `rgb(…)`; `span` is the
  stretch the colour is written in.
- **`colors`:** which stretches of the open file at `version` spell a colour, as
  the language server says; none when it does not say.
- **`inlay_hints`:** what to show inside the lines of the open file at
  `version` within `span`, as the language server says; none when it does not
  say.
- **`inline_values`:** which stretches of the open file at `version` within
  `span` to show the values of while the program is paused at `stopped`, in
  the debugger's `frame`, as the language server says; none when it does not
  say.
- **`code_lenses`:** what to show with stretches of the open file at
  `version`, as the language server says, each already filled in by the
  server. The server keeps the list as given, and `press_code_lens` takes one
  by its place in it. With `dependencies` set, the lenses of the language
  server are followed by one for each dependency the file lists, when its
  language says how and the registry names a newer release; pressing one
  answers with the change that writes the version, and the lookups are
  cached on the server. A client that does not send it gets none of these.
- **`press_code_lens`:** presses one of the lenses last given for the open
  file: the places it points to when it counts uses, and otherwise the
  changes the language server made carrying out its command, as for
  `take_code_action`.
- **`definition`:** the places `seek` looks for from `position`: `definition`
  (the default), `declaration`, `type_definition`, `implementation`,
  `references`, `incoming_calls`, `outgoing_calls`, `supertypes` or `subtypes`. A file inside the folder
  is named by its path from the root; one outside it by its absolute path, with
  the whole text it holds for the first four, to be shown read only.
- **`prepare_rename`:** asks the language server what can be renamed at
  `position`. `rename_target` holds `target`: `{span, placeholder}`, each null
  when the server leaves it to the word at the place, or null when nothing
  there can be renamed.
- **`rename`, `take_code_action`:** carry out an edit across the folder. Files
  no connection has open are changed on disk by the server; the changes to the
  open ones come back in `edited` for the client to make, each a stretch of
  the file as it is before any of them. `code_actions` lists what the language
  server offers for `span`, and `take_code_action` takes one by its place in
  the latest list for that file. `only` limits the list to the kinds of change
  named, such as `source.organizeImports` or `source.fixAll`, which the
  language server is asked for in `context.only`; every kind when it is empty
  or not given. A client organizes the imports of a file by asking for that
  kind over the whole file and taking the one the server prefers.
- **`search_files`:** the lines of the files of the folder's repository,
  tracked or not but not ignored, that hold `query`, as typed or as a regular
  expression when `regex`, matching case only when `case`; as `definitions`
  with `line` holding each line, at most 500 of them.
- **`search_chats`:** the sessions the server holds, closed ones included,
  whose titles or conversations hold every word of `query`, ignoring case, as
  `chats_found` with `hits`, best first and at most `limit` of them (50 when
  not given). Each hit names the `session`, the `field` its best match was in
  (`title`, `prompt` for a message the reader sent, or `reply` for what the
  agent said), a one-line `preview` of the text around the match, and a
  `score`, higher being better: a title beats a message, a phrase found whole
  beats words found apart, words found at their start beat words found inside
  others, and a newer session wins a tie. A session is listed once, by its
  best match. An empty query finds nothing.
- **`workspace_symbols`:** the symbols of the folder whose names match
  `query`, as the language server of the open file `path` finds them, those
  defined inside the folder, or in a folder attached to its language server's
  workspace (see `machine_settings`), as `definitions` with `name` naming each.

A **position** is `{line, character}`, counted from 0, `character` in UTF-16
code units as language servers count; a **span** is `{start, end}`.

An **attachment** is `{ "name": "a.txt", "data": "<base64>" }`. The file is
sent whole, so the server needs no access to the client's disk. The server
keeps it under its data folder. A picture goes to the agent as bytes when the
agent takes images, a small text file as its contents when the agent takes
embedded context, and anything else as a link to the stored file.

### Responses

| `response`   | Fields                                                    |
| ------------ | --------------------------------------------------------- |
| `done`       | none                                                      |
| `failed`     | `message`                                                 |
| `discovery`  | `settings`, `commands`                                    |
| `files`      | `paths`: repository-relative, tracked or not ignored plus the immediate files in expanded ignored folders, `folders` (optional): untracked folders, ignored folders and the immediate subfolders of expanded ignored folders, which may hold no file yet, `ignored` (optional): which of `paths` and `folders` git ignores, listed so a tree can dim them |
| `branches`   | `names`: local branches, the current one first, then remote ones such as `origin/main`; read from git at each request. Of a folder of repositories, those every child has, then the rest |
| `submodules` | `paths`: every submodule's path from the root of the repository, nested ones included, initialised or not; in a folder of repositories, each child followed by its submodules, from the folder, so a child is listed like a submodule |
| `branch_info` | `remotes`: remote names, `remote_branches`: their branches such as `origin/main`, `unmerged`, `unpushed`: counts, `elsewhere`: the folder of the other worktree that has the asked branch, or null, `follows`: the remote branch the asked branch follows such as `origin/main`, or null |
| `submodule_heads` | `heads`: `[[path, head]]` for each checked out submodule, nested ones included (in a folder of repositories each child first, then its submodules): its branch, or `@ <commit>` on a detached head. `branches`, `checkout` and `create_branch` on a submodule's or a child's folder act on that repository alone |
| `stashes`    | `stashes`: `[{index, message, when}]`, newest first |
| `log`        | `commits`: `[{id, refs, summary, lanes}]`, newest first |
| `file`       | `text`: string or null for a file that is not text, `truncated`: whether it was cut short, `language` (optional): the installed language it is written in |
| `bytes`      | `bytes` (base64): what a file holds, `truncated`: whether it was cut short |
| `identity`   | `default`, `selected`: who the agent is signed in as, or null |
| `started`    | `session`, `directory`, `branch` (always null for now), `head` (null without a worktree), `skipped`: `[[path, reason]]` for submodules the worktree could not check out, `tree`: the working tree as in `SessionInfo` |
| `attached`   | `start`: the `seq` of the event the page starts at, or null when nothing came before it, `turns`: how many of the reader's turns came before the page, `working`: whether the agent was on a turn where it starts |
| `earlier`    | `events`: `[[seq, event]]` in order, and `start`, `turns` and `working` as in `attached` |
| `standing`   | `branch`: string or null, `head`: string or null, `tracking`: `{upstream, ahead, behind, remotes}`, `operation`: as in `inspected`, `repositories`: `[{path, branch, head, tracking}]`, `repository`: whether the folder is a repository or holds some |
| `diffs`      | `files`: `[{path, diff, words}]`, one for each of the files asked for that a repository of the folder holds |
| `inspected`  | `changes`: `[{path, diff, words, staged, untracked, index, worktree, conflicted, from, submodule, repository, moved, added, removed, lazy}]`, `added` and `removed` the lines the file puts in and takes out, counted over the whole file, and `lazy` true when `diff` and `words` are left out because the file's diff is asked for with `diffs` (an older server leaves `lazy` false and sends them), files inside submodules listed under their paths from the root with `submodule` the submodule's path, files of a folder of repositories listed under their paths from the folder with `repository` the child's folder name and null for one repository, and a submodule checked out at another commit than the one recorded as its own path with `moved`: `{from, to, commits, back}` (abbreviated commits, the subjects between them oldest first, `back` when it went back past them) and an empty `diff`, `commits`: `[string]` or null, `branch`: string or null, `head`: string or null, `tracking`: `{upstream, ahead, behind, remotes}`, `operation`: `Merge`, `Rebase` or `CherryPick` with what git prepared, or null, `repositories` (optional): `[{path, branch, head, tracking}]` for each child of a folder of repositories, empty for one repository; `branch`, `head` and `tracking` then sum up the children: the one branch they are all on or the branches joined by ` · `, the first child's commit, and the commits ahead and behind added up, following something only when every child does |
| `projects`   | `paths`, `saved`                                          |
| `choices`    | `choices`: `[[agent, setting, value]]`                    |
| `mcp_servers` | `servers`: `[{name, target, env, description, website, enabled, extension}]`          |
| `usage_report` | `report`: `{days: [{day, models}], models: [{model, totals}], sessions: [{session, title, project, updated, totals}], total}`, each `totals` and `total` being `{requests, input, output, cache_read, cache_write, cost, missed}` |
| `model_servers` | `servers`: `[{id, label, base_url, wire, api_key_env, api_key, has_api_key, headers, default_model, models, replay_reasoning}]`, `api_key` always null |
| `phones` | `access`: `{allowed, addresses, phones: [{id, name, paired, seen, connected}], problem, relay: {address, password, connected, problem}}`; `addresses` are where phones reach the server, `paired` and `seen` milliseconds since the Unix epoch, `problem` why the server cannot listen for phones, or null, and `relay` the one set with `set_phone_relay` and how the server stands with it, or null |
| `phone_pairing` | `link`: what to show as a QR code, `seconds`: how long its code is good for, `access`: as of `phones` |
| `browser_sites` | `sites`: `{zoom: {origin: percent}, visits: [{url, title, count, last}]}`, the visits most recent last, `last` in seconds since the Unix epoch |
| `found_models` | `models`: `[string]` in the server's order, `error`: why the server could not be asked, or null |
| `model_slots` | `slots`: `[{name, model, backups, resolved, source, inherited, recommended, providers}]`, built-in slots first; `model` and `backups` are the any-provider assignment, `resolved` and `source` are for the conversation's provider (for no provider before a conversation is open), and `source` is `Environment`, `Project`, `User`, `Recommended` or `Main`; `recommended` is the model the harness recommends for the slot; `providers`: `[{provider, model, backups, resolved, source, recommended}]`, one per signed-in provider and per provider with an assignment of its own, where `resolved` and `source` say what a conversation of that provider uses and where it comes from (`Main` when it falls to the conversation's model), filled with no conversation open too; a page showing one provider reads its entry; `presets`: `[{name, slots: [{name, model, backups, providers}], effort}]` |
| `library`    | `product`, `items`, `withheld`, as described under `library` above |
| `tool_sets`  | `product`, `sets`, `withheld`, as described under `library` above |
| `machine_settings` | `settings`: `{git, history, agents, shell, languages, workspace, extensions, servers, security}`, as `save_machine_settings` takes them; `security.dependency_audit` turns the dependency audit on, off by default |
| `diagnostics` | `files`: `[{name, text}]`, in the order they go into the report |
| `insights` | `report`: `{sessions, turns, failed_turns, tools, failed, requests, failed_requests, model_millis, tool_millis, compactions, permission_asks, permission_denied, reverted_turns, test_runs, test_failures, cost, kinds: [{kind, calls, failed, millis}], findings: [{kind, severity, title, detail, sessions: [{session, title, count}], prompt}], costly: [{session, title, cost, turns}], slowest: [{tool, target, millis, session}]}`, worked out by the agent's harness from the traces it keeps beside the history of each session the server holds whose project is the folder (`history.spans.jsonl`), without asking a model; sessions without a trace are left out. `kind` of a finding is `failing_command` (one command failing again and again, its last error as `detail`), `retries` (the same command, or edits of one file, failing three or more times in one turn), `repeated_prompt` (the same instruction typed in three or more sessions), `turn_errors` (turns ending with the same error), `always_allowed` (a call the reader allowed three or more times when asked), `reverted_turns` (turns whose files the reader put back or undid) or `slow_command` (a command taking a minute or more on average); `severity` runs from 1 to 3; `prompt` is what to ask an agent so it is fixed for good. `cost` and `costly[].cost` are in millionths of a US dollar at list prices, `cost` null when nothing was priced |
| `insights` (`quality`) | The report also holds `quality`: `{turns, groups: [{dimension, value, counts}], failure_classes: [{class, turns, sessions}], bad_turns: [{session, title, turn, prompt, why, note, ended, cost}]}`, each `counts` (and `turns`) `{turns, accepted, failed, corrected, reverted, retried, rated_good, rated_bad, tool_calls, failed_tools, cost, millis}`. A turn is accepted when it answered and the reader neither corrected it, took it back, ran it again nor rated it bad; `dimension` is `version`, `model`, `mode`, `effort` or `project`; `why` holds the turn's failure class and what the reader did to it |
| `trace_sessions` | `sessions`: `[{session, title, repository, turns, spans, failed, cost, started, ended, bytes}]`, every session the server holds whose history has a trace (`history.spans.jsonl`), the last active first; `cost` in millionths of a US dollar or null, `started` and `ended` in milliseconds since the epoch, `bytes` the size of the trace |
| `trace_spans` | `session`, `spans`: `[{trace_id, span_id, parent, name, operation, start, end, failed, message, attributes}]` in the order they ended, `start` and `end` in nanoseconds since the epoch, `attributes` a JSON object as text; none when the session keeps no trace |
| `exported_traces` | `text`: JSON lines, each a span as the harness writes it with the number of its session as `session` |
| `latest_release` | `version`: the version, or null when none was found; `url`: its page; `name`, `published`, `body` (markdown notes): each null when absent; `assets`: `[{name, url, size}]` |
| `update_staged` | `path`: where the checked and unpacked update is, to install from |
| `tool_listings` | `listings`: `[{id, title, description, name, target, env, inputs, asks, website}]` |
| `accounts`   | `logins`: `[{agent, id, name}]`, `in_use`: `[[agent, id]]`, `removed_defaults`: `[agent]` |
| `sessions`   | `sessions`: `[SessionInfo]`                               |
| `terminal`   | `terminal`: the number of the shell that was started      |
| `terminals`  | `terminals`: `[{terminal, directory, columns, rows, pinned}]`, oldest first; `directory` is the address `open_terminal` was given; `pinned` is the project folder a pinned shell is kept with, or `null` |
| `tasks`      | `tasks`: `[Task]`, those the project writes first; `problem`: why its own file could not be read, when it could not |
| `runnable_tasks` | `tasks`: `[{name, command}]` that can run the place, the one `run_runnable` runs by default first |
| `toolchains` | `toolchains`: `[{language, id, name, detail, selected, language_name}]`, grouped by language; `language_name` is what the manifest of a language of the family calls it, such as `Node.js` |
| `debug_scenarios` | `scenarios`: `[{label, adapter, installed, attach, source, task}]`, the order `debug_start` chooses by; `task` is the task the scenario names to run first |
| `debug_processes` | `adapters`: `[{id, name, attach_names}]` installed, where `attach_names` are the starts of the names of the programs an adapter attaches to, an empty one standing for any, `processes`: `[{pid, name, command}]`, newest first |
| `debug`      | `debug`: the number of the session, `view`: the [view](#debugging) of it now |
| `debugs`     | `debugs`: `[{debug, directory, label}]`, oldest first      |
| `owners`     | `owners`: `[{login, organization}]`                       |
| `repositories` | `repositories`: `[{name, description, private, url}]`   |
| `folders`    | `path`: absolute, `names`: the folders inside it           |
| `directory`  | `path`: a `clone` made   |
| `extensions` | `extensions`: `[{id, name, kind, version, description, icon, color, hidden, suffixes, names, patterns, installed, busy, problem, server, local, owner, provides, requests, granted, status}]` |
| `extension_preview` | `extension`: one entry as `extensions` lists them, not installed, with what it `provides` and `requests` |
| `extension_assets` | `themes`: `[{extension, name, dark, light}]`, `icon_themes`: `[{extension, name, icons: [{suffix, svg, color}]}]`, `commands`: `[{extension, id, title, description}]` |
| `extension_command` | `prompt`: the text to put in the prompt box, `message`: a line to tell the reader; each is optional |
| `grammar`    | `{id, symbol, aliases, wasm, highlights, indents, outline, injections, brackets, runnables, overrides, redactions, textobjects, debugger, indent, tabs, line_comment, pairs, scopes, tags, word_characters, bracket_pairs, increase_indent_pattern, decrease_indent_pattern, decrease_indent_patterns}` |
| `opened`     | `triggers`: the characters after which the server offers completions; `signature`: those after which it tells what the call the caret is in looks like; `format`: those after which it formats what was typed; `formats_ranges`, `folds`, `links`, `semantic_tokens`, `inlay_hints`, `code_lens`, `inline_values`, `document_links`, `colors`, `semantic_ranges`: whether it formats a stretch, says what can be folded, says what is edited together, says what each name is, says what to show inside lines, says what to show with stretches and says which names to show the values of while a program is paused, says which stretches lead somewhere when pressed and says which stretches spell a colour and says what the names of a stretch are |
| `completion_resolved` | `item`: a completion, as in `completions`, with what its server added when asked |
| `completions`| `items`: `[{label, detail, kind, text, span, filter, sort, documentation, additional_edits, resolve}]`, `kind` one of `function`, `variable`, `type`, `module`, `keyword`, `constant`, `snippet`, `other` |
| `hovered`    | `hover`: `{text, span}` or null |
| `formatted`  | `edits`: `[{span, text}]` |
| `folding_ranges` | `ranges`: `[{start, end}]`, the first and last line of each block, counted from 0 |
| `linked_ranges` | `spans`: the stretches edited together |
| `semantic_tokens` | `tokens`: `[{line, start, length, kind}]`, `start` and `length` in UTF-16 code units, `kind` one of `keyword`, `function`, `type`, `string`, `constant`, `comment`, `property`, `operator`, `variable` Also `partial`, set when the tokens are those of the requested `range` alone. |
| `document_links` | `links`: `[{span, target}]`, `target` one of `{kind: "url", address}`, `{kind: "file", path, position}` with `position` null when the link names none, or `{kind: "unresolved", link}` for a link the server says where it leads only when asked |
| `link_resolved` | `target`: a link target as in `document_links`, or null |
| `color_presentations` | `presentations`: `[{label, span, text, additional_edits}]`, `additional_edits` as in `completions` |
| `colors` | `colors`: `[{span, red, green, blue, alpha}]`, each channel from 0 to 255 |
| `inlay_hints` | `hints`: `[{position, label, kind, pad_left, pad_right}]`, `kind` one of `type`, `parameter`, `other`, `value` |
| `inline_values` | `values`: `[{span, kind, text}]`, `kind` one of `text` (`text` is the text), `variable` (`text` the name, or none for the one the span spells), `expression` (`text` the expression, or none for the one the span spells) |
| `code_lenses` | `lenses`: `[{span, title, pressable}]` |
| `lens_pressed` | `places`: as `locations` of `definitions`; `files`: as of `edited` |
| `definitions`| `locations`: `[{path, span, inside, text, language, name, line}]`; `name` names a calling or called function, `line` is the line the span starts on |
| `code_actions` | `actions`: `[{title, kind, preferred, disabled}]` |
| `highlights` | `spans`: the stretches of the file where the thing at `position` is used |
| `blamed`     | `blame`: `{id, author, when, summary}`, who last changed the line as the file is on disk; `id` is empty for a line not committed, `when` seconds since the Unix epoch |
| `problems`   | `problems`: `[{path, diagnostic}]`, what the language servers last said is wrong with each file of the folder, open or not, the worst first |
| `dependency_audit` | `audit`: what the last audit of the folder's dependencies found, as the `dependency_audit` message carries it, or null |
| `signature`  | `signature`: `{label, active, documentation, others}` or null; `active` is the byte range of `label` naming the parameter the place is at, `others` how many more signatures there are |
| `edited`     | `files`: `[{path, changes: [{span, text}]}]` |
| `action_taken` | `files`: as of `edited`; `shown`: the documents the language server asked to have shown while it carried the change out, each a link target as in `document_links`, a web address to open or a file to go to; sent instead of `edited` when there are any, such as the page of documentation a command opens. A page the server serves on its own machine is only reachable from a client on that machine |
| `file_history` | `commits`: `[{object, id, author, when, time, summary, path}]`, newest first, following the file back through moves; `path` is what it was called in that commit and `time` when it was written, in seconds since the Unix epoch |
| `local_history` | `versions`: `[{id, size}]`, the states the file was kept in each time it was saved, newest first; `id` is when it was kept, in milliseconds since the Unix epoch, and `size` how many bytes it held |
| `conflict`   | `files`: `{ours, theirs, base, merged, language}`: what each side of a conflicted file holds, each text or null for a side that has no such file, `merged` the file as the working folder holds it with the markers git wrote, `language` as of `file` |
| `revision_changes` | `changes`: `[{path, diff, staged, untracked, index, worktree, conflicted, from}]`, as of `inspected`, for each file a commit or a branch changed |
| `address`    | `url`: the web address of the file, at the line when one is given, on the host of the repository's remote, at the commit checked out |
| `pull_request` | `request`: `{number, title, state, url, draft, review, checks, head, base, checks_url}` or null; `state` is `OPEN`, `CLOSED` or `MERGED`, whatever the host, `review` is `None`, `Required`, `Approved` or `ChangesRequested`, `checks` is `[{name, state, url}]` with `state` `Pending`, `Passed`, `Failed` or `Skipped`, `head` is the commit the pull request's head is at, and `checks_url` (optional, empty when the host has no such page) the page of its checks; `host` (optional, missing from older servers): `{kind, name, review_noun, supported}`, the code host of the remote, `kind` its stable name such as `github` (empty when not supported), `name` its name, or the remote's machine when not supported, `review_noun` what it calls a pull request, and `supported` false when only pushing can be offered |
| `pull_request_acted` | `request`: as of `pull_request`, how it stands afterwards; `compare`: the host's page for opening a pull request, to open in a browser, or null |

## Changes other clients make

These messages tell a client about changes it did not make itself. None is
sent to the client that made the change, except `session_stands` and
`phones_changed`, which go to every client they concern.

```json
{ "type": "session_added", "info": { "session": 2, "agent": "codex", … } }
{ "type": "session_closed", "session": 2 }
{ "type": "session_deleted", "session": 2 }
{ "type": "projects_changed", "paths": ["~/code/app", "~/code/lib"] }
{ "type": "session_stands", "session": 2, "standing": "waiting", "title": "Fix the parser", "updated": 1791968806502 }
{ "type": "browser_sites_changed", "sites": { "zoom": {}, "visits": [] } }
{ "type": "phones_changed", "access": { "allowed": true, "addresses": ["192.168.1.5:6868"], "phones": [], "problem": null, "relay": null } }
```

- `session_added`: another client started or branched a session. `info` is a
  `SessionInfo`. The client lists it and sends `attach` with `after: 0` to open
  it.
- `session_closed`: another client closed a session. The client takes it out of
  what is going on.
- `session_deleted`: another client deleted a session for good. The client takes it
  out of the sidebar, the history and every tab, and forgets it.
- `projects_changed`: another client saved the projects. The client adds the
  ones it does not have. Removing a project is not sent yet.
- `browser_sites_changed`: another client changed what the browser remembers
  of sites. `sites` is everything remembered now, as in the `browser_sites`
  answer, and replaces the client's copy.
- `phones_changed`: whether phones may connect changed, the relay or how the
  server stands with it did, a phone was paired or
  forgotten, or one connected or left, whoever caused it. `access` is as in the
  `phones` answer. It is not sent to phones.
- `session_stands`: a session stands differently, whoever caused it. `standing`
  is `idle` when its agent is not on a turn, `working` when it is, and
  `waiting` when it is on a turn and waits for the reader to answer an `Ask`,
  an `Inquire` or a `Trust`. It is sent whether or not the client is attached to
  the session, so a client can list sessions without replaying them.

A client that was disconnected misses these, so after every connect it asks
`sessions` and `projects` again.

## How continuing a chat went

```json
{ "type": "chat_continued", "chat": 3, "started": { "session": 4, … }, "failure": null }
```

Sent to the client that asked with `continue_chat` when the chat's summary
turn is over. `started` is the `SessionInfo` of the session that continues the
chat `chat`, whose events the asking connection already receives, or `null`
with `failure` saying why no session was started. When the connection that
asked has gone by then, the message goes to every client connected instead, so
that the one that asked hears of it once it has connected again; a client that
connects later still finds the session in `sessions`.

## Events

What an agent does arrives as an `event`, not as a response:

```json
{ "type": "event", "session": 1, "seq": 3, "event": { "Said": "Hello" } }
```

- `session` is the number `started` gave.
- `seq` counts the events of one session from 1, with no gaps.
- The server keeps every event of a session in memory and on disk (under its
  data folder, in `sessions/<number>/`), so sessions and their logs survive a
  restart of the server. After `start_session`
  the connection receives that session's events. A client that connects later,
  or reconnects, sends `attach` with the `seq` of the last event it has, and the
  server sends the ones after it, then keeps sending new ones. `attach` with
  `after: 0` replays the whole session.
- Events can arrive before the `started` response of the request that made the
  session. A client should hold them until it knows the session.
- A client drops an event whose `seq` it already has, so replays are safe.
- A client that shows the end of a long conversation first sends `attach` with
  `after: 0` and `recent`, the number of items it wants: a prompt, a reply, a
  thought, a plan, a tool call and a note are one each. The server sends that
  page's events and then `attached`. A server that predates `recent` replays
  the whole session and answers `done`.
- While `start` is not null, `earlier` with `before: start` gives the page
  before. A page also holds events numbered lower than its `start`: what still
  stands there, such as the settings, waiting prompts and open questions, and
  the first word of tool calls the page says more about. When the page before
  arrives, a client drops those of the later page and tells the conversation
  again from the events of both. `turns` is what a `Rewound` counts on from.

A **SessionInfo** is `{session, agent, repository, directory, branch, head,
base, title, closed, updated, last_seq, running, login, submodule, chat, tree, standing}`. `updated` is milliseconds since the epoch,
`last_seq` is the number of the session's latest event, `running` says
whether its agent is running now, and `login` is the id of the login the
session runs as, `null` for the agent's own. `submodule` is the path of the
submodule its agent works in, `null` for the project itself; `directory` is
still the folder of the whole worktree. `chat` is `true` for a chat started
with `scratch`: it belongs to no project, so `repository` is empty,
`directory` is the scratch folder the server made for it, and `branch`,
`head`, `base` and `submodule` are `null`. A server that predates chats leaves
`chat` out, which reads as `false`. `tree` is the working tree the agent
works in, as a canonical path on the server: the nearest folder above its
folder that holds `.git`, or the folder itself outside a repository, so each
worktree of a repository has its own. Two sessions with the same `tree` write
to the same checkout. It is `null` when the server could not resolve the
folder, and a server that predates it leaves it out. `standing` is how the
session stands, as `session_stands` tells it; a server that predates it leaves
it out.

### Signing in again during a session

`sign_in_session { session }` runs the agent's existing login flow on the server
that owns the session, using that session's account folder rather than the
account selected for new work. It answers `done` or `failed`.

`{"SignedOut": {"reason", "account"}}` ends a turn that failed because the harness has no valid login for the agent's provider. `account` names the session's account
on its server, or is null for the default account. It replaces `Finished` for that turn;
clients show a sign-in notice and action, not an assistant message. The server
stops the expired agent and drops queued prompts without sending them.
`"SignedIn"` clears the notice after a successful `sign_in_session`; login
failure sends `SignedOut` with its reason instead. Both events are numbered,
persisted, and replayed like other session events. The next prompt uses the
same session and its conversation history with refreshed credentials.

### Signing in with a code

Some providers sign in with a short code the reader enters on a web page rather
than with a page that hands back by itself. While `sign_in` or `sign_in_session`
waits for such a login, the server sends the asking client

```json
{"type": "sign_in_code", "agent": "copilot", "url": "https://github.com/login/device", "code": "ABCD-1234"}
```

and opens the page. Show the code until the request is answered with `done` or
`failed`.

### Event types

Events use serde's default form, one key naming the type.

| Event                         | Meaning                                                                                                   |
| ----------------------------- | --------------------------------------------------------------------------------------------------------- |
| `{"Settings": [Setting]}`     | What can be changed and how it stands now. Replaces the earlier list.                                     |
| `{"Commands": [Slash]}`       | The commands and skills offered behind a slash, named alike, which the agent loads when a prompt starts with the name. Replaces the earlier list. |
| `{"Used": {"used", "size"}}`  | How many tokens the context holds and how many it takes in all. Replaces the earlier count.               |
| `{"Spent": {"models": [ModelSpend]}}` | What the conversation has cost so far, whole, for each model it asked, subagents included. Replaces the earlier figures. Not kept on disk: the harness saves it with the conversation. |
| `{"Said": "text"}`            | More of the agent's reply. Append it to the reply so far.                                                 |
| `{"Thought": "text"}`         | More of the agent's reasoning. Append it.                                                                 |
| `{"Tool": Tool}`              | A tool the agent is using. Later events with the same `id` update it.                                     |
| `{"Background": {id, label, running}}` | A command or task went on running beyond its call (`running` true), or ended (false). `id` is the handle the agent knows it by; for a command left running by a turn it is the `id` of its `Tool`. The agent is still at work while any runs, though the turn is over. |
| `{"Subagent": {id, call, agent, label, model, background, state, spent}}` | A subagent started (`state` is `Running`), was answered again while running (`Running` again, with `spent`), or ended (`Finished`, `Failed` or `Stopped`). `id` names it for `stop_subagent`; `call` is the `id` of the `Tool` of the call that started it. When that call started several, `id` ends in `/` and its place, and its own `Tool` is `call`, `:` and that place. A subagent in the background, such as a long-lived one an `agent_spawn` call started, outlives its call: show the call as at work until the subagent ends. `model` is what the model it asks is called, when that is known; show it on the subagent's row. `spent`, left out until its first answered request, is `{requests, input, output, cache_read, cache_write, cost}` for the subagent, the subagents below it and its follow-ups, with `cost` in millionths of a US dollar and left out when unpriced; keep the latest for each `id`, and never add it to `Spent`, which already counts it. Not kept on disk, so it is not replayed after the server restarts. |
| `{"Halted": null}`            | The turn was stopped or failed: nothing the agent had running goes on. A `Finished`, `SignedOut` or `Failed` follows.              |
| `{"Plan": [PlanStep]}`        | The agent's plan, whole. Replaces the earlier one.                                                        |
| `{"Ask": Permission}`         | The agent waits for an answer: send `choose` with the `ticket` and the `id` of a choice.                  |
| `{"Inquire": Inquiry}`      | The agent waits for answers to a form of questions: send `answer` with the `ticket` and a reply for each question. |
| `{"Answered": [[question, answer]]}` | A client answered a form of questions. `answer` is null for a question that was skipped. |
| `{"Settled": ticket}`       | The `Ask` or `Inquire` under `ticket` stopped waiting: a client answered it or abandoned the form. Clear it when it is shown. A question also stops waiting when its turn ends, without this event. |
| `{"Trust": TrustRequest}`    | The agent left out what the project folder brings until the reader trusts the project, and goes on without it: send `trust` with the `ticket`. Sent when the agent starts and again when what is left out changes; a later request replaces an earlier one. |
| `{"Trusted": {ticket, verdict}}` | The trust request under `ticket` stopped waiting: a client answered it with `verdict`, or it was dropped (`verdict` null) because the agent it came from stopped. Clear it when it is the one shown. |
| `{"Finished": null}`          | The turn ended. A string instead of null means it failed with that reason.                                |
| `{"SignedOut": {"reason", "account"}}` | The turn ended because the session account needs signing in again. Send `sign_in_session`; do not append the reason as an assistant reply. |
| `"SignedIn"` | The session account was signed in again. Clear its sign-in notice. |
| `{"Failed": "reason"}`        | The agent could not be started or stopped. A `Halted` comes before it, and it ends an open turn. The next `prompt` starts it again. |
| `{"Container": "step"}`       | The dev container of the session is coming up: what it is doing now. Cleared when the agent starts.      |
| `{"Titled": "text"}`          | The session was named, by the reader or by the agent. The server keeps it as the session's `title`.      |
| `{"Prompted": {text, files, checkpoint, turn, saved}}` | A client handed the agent a turn. Sent to every client watching the session, the one that sent it included. `files` are names. `checkpoint` (absent means `false`) says the session's folder is in a git repository, so the harness keeps the files before and after the turn and `restore`, `turn_changes` and `undo_turn` work on it. `turn` (absent or 0 means a turn from before turns had ids, which goes by the number of this event) is the id the harness saves the turn under; it names the files kept before the turn, and a rewind or a branch goes back to before a turn by it. `saved` (absent or null on a turn a client handed over) is the id the harness itself gave a turn it started toward the goal, which `turn` is then 0 for; the server uses it in place of `turn`, so such a turn is rewound to, shown, undone and restored like any other. |
| `{"Queued": {id, text, files}}` | A client wrote while a turn was running, so the prompt waits under `id`, counted per session. `files` are names. Sent again under the same `id` when `edit_queued` changed the text: a client holding that `id` replaces its row. |
| `{"Unqueued": id}`            | The prompt queued under `id` stopped waiting: it is handed over (a `Prompted` event follows) or dropped.  |
| `{"Rewound": {turn}}`         | The conversation went back to before the reader's turn `turn`: drop that turn and everything after it.   |
| `{"Restored": {turn, files}}` | The files were put back as they were before the reader's turn `turn`. `files` are the paths that changed, from the root of the repository. |
| `{"Undone": {turn, files}}`   | What the reader's turn `turn` changed was taken back out of the files, what was done to them since left in. `files` are the paths that changed, from the root of the repository. |
| `{"Aside": {question, answer, failed}}` | The agent answered `question`, asked on the side with a `/btw` prompt, with `answer`. It is not part of the conversation: show it beside the turns, and it is never told to the agent again. `failed` (absent means `false`) says there is no answer, `answer` saying why, and `question` is then empty. Kept on disk. |
| `{"HandedOff": {prompt, turn}}` | The agent handed the work over to a new conversation after a `/handoff` prompt: its conversation started afresh, and the turn that follows, which starts with `prompt`, is the new conversation's first; `turn` is the id the harness saved it under. Show a mark between the two. Part of the turn it came in. |
| `{"Slots": [slot]}`           | The conversation's model slots as they stand, each as in the `model_slots` answer; sent when the agent starts and after a change made through it. Offer each slot but `main` in the model picker as `@name`. Not kept on disk. |
| `{"ModelFallback": {slot, from, to, reason}}` | The model `from` of `slot` kept failing in a way another model may not, such as being overloaded, so the rest of the turn asks the slot's backup `to`; `reason` is the provider's first line. Show a small notice in the conversation. Part of the turn it came in. |
| `{"Routed": {routine, model}}` | Sent by harnesses before fusion, once per prompt rated while routing was on. No harness sends it now; a client ignores it. |
| `{"Fusion": {pattern, legs, rule?, level?, sticky?}}` | The conversation setting `fusion` (`off`, `standard`, `high` or `max`; `off` by default) planned how a prompt is answered, or one leg of that plan changed state; sent once when the plan is made and again with every leg as it stands whenever one changes. `pattern` is `single`, `cascade` or `critique`. Each leg is `{role, model, state, note?, effort?}`: `role` is `solver`, `drafter`, `judge`, `critic`, `repairer` or `reviser`; `state` is `pending`, `running`, `done`, `skipped` or `failed`; `note`, when present, is what came of it, such as `score 2/5`; `effort`, when present, is the reasoning effort the leg's model thinks at, such as `high`. `rule`, when present, is the id of the policy rule the plan came from, such as `high.codegen-cascade`, `fallback.root` or `health.single`; `level`, when present, is the level the plan was made at; `sticky`, `false` when absent, says the plan was kept from the previous prompt because the task did not change. `effort`, `rule`, `level` and `sticky` were added later and are absent from older harnesses. Show one progress line at the start of the turn and replace it with each event of the same turn; the window shows each leg's effort and ends the line with the rule and `kept`. The window sets the level from the Fusion selector at the top of the model menu, and the model chip of the prompt box reads `Fusion` while it is on. Part of the turn it came in. |
| `{"ToolSignIn": "address"}`   | A tool server the agent uses wants the reader to sign in to it with OAuth. Show the address in the conversation and, when the event is live rather than replayed history, open it in the reader's browser. The server's tools come with the next prompt once signed in. |
| `{"Show": Exhibit}`          | The agent put a visual in front of the reader with its `show` tool, without waiting on them: show it in the conversation where it came, under its title. The harness does not tell it again when a conversation is resumed, so it is kept on disk, and a log rebuilt from what the harness saved puts it straight after the `Tool` events of the call that showed it (`id`), or drops it when that call's turn is gone. |

Shapes used above:

- **ModelSpend:** `{model, requests, input, output, cache_read, cache_write, cost, missed}`.
  The four token counts are sums over the model's `requests`. `cost` is in
  millionths of a US dollar at the model's list prices, null when its prices
  are not known; `missed` is how much of it was paid for cache misses.
- **Setting:** `{id, category, name, current, picks: [{value, name, description}]}`.
  `category` is `model`, `mode`, `thought_level` or something else. Change one
  with `set` and a `value` from `picks`.
- **Tool:** `{id, title, kind, state, target, diff, output, parent, agent, worktree}`,
  each but `id` possibly null. `agent`, when set, says the call starts a
  subagent of that kind; `parent` is the `id` of the subagent call whose work
  this is. Both may be absent in older logs. `kind` is `Read`, `Edit`, `Search`, `Execute`, `Fetch` or
  `Other`. `state` is `Running`, `Done` or `Failed`. `diff` is
  `{path, old, new}`. `worktree`, absent in older logs, is set on a call that
  starts a subagent working in a git worktree of its own: `{path, merge}`,
  where `path` is the folder it works in and `merge` is null while it works,
  then `{"Applied": {files}}`, `"Unchanged"`, `{"Conflicted": {patch, files}}`
  or `{"Held": {reason, patch}}` once its changes were applied to the session's
  worktree, were none, did not apply cleanly and were saved to `patch`, or were
  not applied for `reason`.
- **PlanStep:** `{text, progress}` with `progress` one of `Pending`, `Doing`,
  `Done`.
- **Permission:** `{ticket, title, command, plan?, choices: [{id, name, verdict}]}`
  with `verdict` one of `Allow`, `Always`, `Reject`.

- **Hook:** `{key, event, matcher, command, source, hash, changed}`. `key` is
  what Codex keeps the hook's trust under, `event` the event it runs on as Codex
  names it (`preToolUse`), `matcher` what the event must match (possibly null),
  `command` what it runs, `source` the file it is read from, `hash` what Codex
  makes of it as it stands, and `changed` whether it was trusted before and has
  changed since rather than new.
- **Inquiry:** `{ticket, questions: [{header, text, multiple, alternatives: [{label, description, mockup?}]}]}`.
  Send the answers to the questions with `answer`. `mockup`, absent in older
  logs and when the agent drew none, is a self-contained HTML document that
  pictures the alternative: a client may render it, sandboxed and with the
  network denied, beside those of the other alternatives so the reader can
  compare them. It is content the agent wrote, never markup to trust.
- **Exhibit:** `{id, title, kind, content}`. `id` is the id of the tool call
  that showed it, as in that call's `Tool` events. `kind` is `Diagram`, with
  Mermaid source in `content`, or `Prototype`, with a self-contained HTML
  document of at most 256 KiB in `content`, which a client renders sandboxed
  with the network denied (see [browser.md](browser.md#sealed-pages)). A
  client that cannot render a prototype still shows its title.
- **TrustRequest:** `{ticket, root, standing, skipped: [{kind, name, path}]}`.
  `root` is the folder trust is recorded for: the repository's main checkout,
  which its worktrees share, or the folder outside a repository. `standing` is
  `Unknown` (never decided), `Changed` (trusted, but a hook was added or changed
  since, so only the hooks are left out) or `Declined`. `kind` is `Hook`,
  `Instruction`, `Skill` or `Agent`; `name` is a skill's or agent's name, an
  instruction file's path, or a hook's event, matcher and command; `path` is the
  file it is defined in.

## Terminals

A shell is a process in a pseudo-terminal that the server runs. The server
does not interpret what it prints: it passes the bytes on, and each client
keeps its own emulator for them.

```json
{ "type": "terminal_output", "terminal": 1, "offset": 0, "data": "<base64>" }
{ "type": "terminal_exited", "terminal": 1 }
{ "type": "terminal_serving", "terminal": 1, "url": "http://localhost:5173/" }
```

- `terminal_output`: bytes the shell printed. `offset` is how many bytes it had
  printed before these, so a client drops what it already has and notices a gap.
  A connection gets output from `open_terminal`, and from `attach_terminal`
  until it ends. Output is not sent to a connection that has not attached.
- `attach_terminal` sends what the shell printed after the byte `after`. The
  server keeps the latest 256 KiB; a client that is further behind gets the
  oldest it still has, from its `offset`. A client attaches again after every
  reconnect with the number of bytes it has, and after a restart of the window
  with `after: 0` for each shell `terminals` lists.
- `terminal_exited` is sent to every client when the shell's process ends, and
  the shell is forgotten.
- `terminal_serving` is sent to the connections attached to a shell when a
  program started in it serves a web page. The server finds one when a line of
  output holds a bare `http://` address of a local port (`localhost`,
  `127.0.0.1`, `0.0.0.0` or `[::1]`, with no path), the port was not listening
  when the reader last pressed Enter in that shell and is now. The port is never
  sent a request. It is sent once for each address a
  command prints. `url` is the address on the server's machine, so a client
  carries it to that machine's port as it does for any page. A shell in a dev
  container is not seen, since its ports are the container's.
- `terminal_input` carries what a terminal sends the shell for a key or a paste
  (`"\r"` for Enter, `"\u001b[A"` for the up arrow), and the answers an
  emulator gives to the shell's queries.
- A shell started in a session's folder belongs to that session in the window.
- A pinned shell (`pin_terminal`) is not ended when its session closes or its
  folder is removed. The window keeps it with the project whose folder
  `pinned` names, so it shows on that project's page after its session is
  gone, and again after a restart of the window.

## Tasks

A task is what a project can be told to do: build, test, run. It is a value, so
that the command palette, the gutter and the debugger share one way of running
one.

```json
{ "name": "cargo test", "command": "cargo test", "folder": "", "env": {}, "group": "test", "language": "rust", "source": "Cargo.toml" }
```

- `name` is what the task is called, and what a debug scenario names the task it
  needs first by. `command` is typed into a shell. `folder` is where it runs,
  from the root of the project, and may not leave it. `env` is added to the
  shell's environment. `group` is `build`, `test`, `run` or empty. `language` is
  the family of the toolchain it runs with (`rust`, `javascript`, `python`,
  `go`) or empty. `source` is where it was found. Only `name` and `command` are
  required when a client sends one. `tags` are the tags of the places of a file
  the task is run from; a task of the project with a tag is run from a place
  with it in place of the tasks the languages ship for the tag.
- `tasks` lists them: those written in `.pandemonium.tasks.json` in the root of
  the folder, `{"tasks": [{"name", "command", …}]}`, then those its manifests
  imply, which the `tasks.json` of each installed language makes of them:
  Cargo (`build`, `check`, `test`, `clippy`, `run`), the scripts of a
  `package.json` run with the package manager its lockfile names (a Next.js
  app lists its `dev`, `build`, `start` and `lint` scripts), the targets of
  a Makefile, Go modules and Python projects. A detected task a written one has
  the name of is left out, and so is a written task that reads a variable of a
  place in a file.
- `run_task` starts the user's shell in the task's folder with the task's
  environment and the toolchain chosen for its language, types the command into
  it, and answers `terminal` as `open_terminal` does: the connection is attached
  and the shell is one the server keeps, listed by `terminals`, until it exits or
  is closed. `project` is the project the folder belongs to, which the toolchain
  choice is kept for; the repository the folder is a worktree of when it is
  missing, and the folder itself when it is not in one.
- `run_runnable` does the same for a place a language marks as runnable in the
  file `path`, such as a `main`, a test function or a service of a compose
  file. The client sends what its copy of the language's `runnables.scm` found:
  the place's `tags` (`kind` is the one tag of a client that sends none, as it was when kinds were fixed),
  what each of its captures matched as `variables` (`name` is the one
  `name` variable of a client that sends none) and its `position`, a line and a
  column from zero. The server runs the first task tied to any of the tags: the
  project's own task with a tag, when it has one, or else a template of an
  installed language's `tasks.json`; `task` names another of those tied to the
  place. The command has the variables of the file, the place and its captures
  put in, and its shell is started with them in its environment as
  `PM_CUSTOM_<name>` and the `PM_` variables of the extensions document. The
  nearest folder above the file that holds a template's `marker` file is the
  folder the command runs in.
- `runnable_tasks` lists the tasks that can run a place, as `run_runnable` would pick them, so that a client can let the reader choose one; the name of the chosen one is `run_runnable`'s `task`.
- `toolchains` lists what is installed on the server's machine, and the virtual
  environments the project keeps, for each language, in the places the
  `toolchain_source` tables of its installed language folders name. `system` is the one the machine's own path finds. `selected`
  marks the one the project's language is set to, which is `system` until one is
  chosen. `select_toolchain` chooses `toolchain` for `language` in `project`, or
  clears the choice when it is missing. The choice is kept by the server and used
  for the tasks it runs, including the one a debug scenario names, and for the
  language servers it starts for the project.
- A debug scenario that names a task, `preLaunchTask` in a `launch.json`, shows it as `task` in `debug_scenarios`. `debug_start`
  runs that task to its end first and fails, with what the task printed last,
  without starting the adapter when the task is not one of the project's or does
  not succeed.

## Debugging

A program is debugged by a debug adapter the server runs beside the folder, over
the Debug Adapter Protocol. The server keeps the session going when no client is
attached, and tells the connections watching it what it looks like after it
moves on. Which adapters there are, and what a file can be debugged as with
nothing written, is the `debug_adapter` and `debug_scenario` tables of the
installed languages' `config.toml` and the `debug_adapters` of the installed
extensions, described in [`docs/extensions.md`](extensions.md).

```json
{ "type": "debug", "debug": 1, "view": { "label": "Python: Current File", "standing": "stopped", "reason": "breakpoint", "threads": [], "thread": 1, "frames": [], "frame": 7, "scopes": [], "variables": [], "watches": [], "watched": [], "lines": [], "line_count": 0, "placed": [] }, "events": [{ "paused": { "id": 7, "name": "main", "path": "/home/me/app/main.py", "line": 11, "column": 0 } }] }
```

- `debug_scenarios` lists what a folder can be debugged as: the configurations
  of `.pandemonium.launch.json`, and `.vscode/launch.json`, and what the file in front can
  be run as without any written. `debug_start` chooses one by its place in that
  list, with `file` the same as it was asked for, and sets `files` as the
  breakpoints, lines counted from zero, before the program runs.
- `debug_attach` joins the process `pid` with the adapter `adapter` names, one of
  those `debug_processes` lists.
- `debug` (message): sent to the connection that started the session, and to
  those that `debug_watch` it, whenever the session moved on. Messages that come
  close together are told once. `view` is everything a window draws: `standing`
  (`starting`, `running`, `stopped` or `ended`), the threads, the stack of the
  thread paused with the frame being looked at, its scopes and the `variables`
  asked about as `[reference, [variable]]`, the watch expressions and their last
  results, the last 500 lines of the console and where the adapter put each
  file's breakpoints. `events` says what the window acts on: `paused` with the
  frame, `start_refused` with the adapter's reason, or `ended`.
- `debug_do` takes `action`: `continue`, `pause`, `step_over`, `step_in`,
  `step_out`, `stop`, `select_frame` with `frame`, `expand` with `reference`,
  `evaluate` with `expression`, `set_watches` with `watches` and
  `set_breakpoints` with `path` and `breakpoints`
  (`[{line, condition, hits, log}]`).
- A session ends when the program does or `stop` is sent; the last message has
  `standing: "ended"` and the server forgets it.
- `debugs` lists the sessions the server holds, for a client that attaches after
  a restart of the window; `debug_watch` subscribes to one and answers its view.

## Browser tools

A window that has the embedded browser turned on lets the agents of a server
look at and use its browser. Agents reach the tools as an MCP server the
server hosts on its loopback address; the server hands each call to a window.

```json
{ "type": "browser_call", "call": 7, "session": 3, "tool": "browser_screenshot", "arguments": "{}" }
```

- `browser_available` tells the server whether this connection can run the
  tools. Send it with `available: true` after connecting and again from time
  to time; the server uses the connection that said so most recently, and
  forgets it when the connection ends.
- An agent is given the tools when it starts, once any connection has said it
  can run them, and keeps them while no connection can: a call then fails with
  a message saying so. An agent that was started before any window could run
  them does not have them until it is started again.
- `browser_call` is sent to that connection when an agent calls a tool.
  `session` is the number of the session whose agent made the call. The server
  gives each session its own token for the tools, so a call is always known to
  come from one session and an agent cannot name another; the window runs the
  tool on the tabs of that session only, and refuses a `tab` that belongs to
  another. `session` is zero from a server that predates it, and a window then
  refuses the call. The
  tools are `browser_navigate`, `browser_snapshot`, `browser_screenshot`,
  `browser_click`, `browser_type`, `browser_select_option`, `browser_press_key`, `browser_scroll`,
  `browser_back`, `browser_forward`, `browser_reload`, `browser_evaluate`,
  `browser_console`, `browser_network`, `browser_wait`, `browser_handle_dialog`,
  `browser_hover`, `browser_drag`, `browser_fill_form`, `browser_highlight`,
  `browser_get_bounding_box`, `browser_resize`, `browser_record` and `browser_run`; `arguments` is the JSON the
  agent gave. `browser_screenshot` also takes `full_page`, or `ref` or
  `selector` for one element. The schema of each tool is in
  `crates/pm-server/src/browser_tools.rs`; how the helper runs them is in
  [browser.md](browser.md#what-agents-can-do-with-a-page). The tools add no
  message: they travel in `browser_call` and `browser_result` as before.
  `browser_run` runs a whole script in one call and may take up to ten minutes,
  so the server waits up to 660 seconds for its `browser_result` instead of 90
  (see [browser.md](browser.md#scripts-contexts-and-recipes)).
- Tabs add a tool and an argument, not a message. `browser_tabs` (`action` is
  `list`, `open`, `select` or `close`, with `url` and `tab`) and an optional
  integer `tab` on every other tool travel in `arguments` of `browser_call` as
  before; the window resolves the tab, refuses the tools that change a tab the
  reader locked with `browser_result` `ok` false, and answers `browser_tabs`
  itself. A window that predates tabs ignores `tab` and fails `browser_tabs` as an
  unknown tool. See [browser.md](browser.md#tabs).
- `browser_result` answers a call with the text the tool produced and, for
  `browser_screenshot`, the PNG it took. The server answers the agent with it,
  or with an error when no connection answers within a minute and a half or
  none can run the tools.
- The window may refuse where a tool takes the page. With Settings, General,
  "Restrict agent browsing" on, `browser_navigate`, `browser_back`,
  `browser_forward` and `browser_reload`, and any move the page makes by itself
  or by a redirect while a call runs, are limited to `localhost`, `127.0.0.1`,
  `[::1]` and the origins the reader listed. The refusal comes back as a
  `browser_result` with `ok` false whose `text` names the origin and says why;
  a call that only clicked appends the same sentence when the click was
  kept from moving the page. The setting belongs to the window and is enforced
  by its browser helper, so it adds nothing to the messages above and the server
  does not know of it. See [browser.md](browser.md#keeping-the-reader-safe).

What the reader adds to a prompt from the browser pane, screenshots of the page
and its console, adds nothing to this protocol. The window carries the pictures
in the `attachments` of `start_session` and `prompt`, as it carries a pasted
picture, and writes the console lines into `text`, as a fenced block under a
sentence that says the page wrote it. The messages between the window and the
browser helper that take them are in [browser.md](browser.md#adding-screenshots-and-the-console-to-the-prompt).

## Extensions

```json
{ "type": "diagnostics", "directory": "~/code/app", "path": "src/main.rs", "version": 4, "diagnostics": [{ "span": { "start": { "line": 3, "character": 8 }, "end": { "line": 3, "character": 12 } }, "severity": "error", "message": "…", "source": "rustc" }] }
{ "type": "extensions_changed", "extensions": [{ "id": "rust", "name": "Rust", "kind": "language", "installed": true, … }] }
{ "type": "folder_changed", "directory": "~/code/app" }
{ "type": "dependency_audit", "directory": "~/code/app", "audit": { "files": ["Cargo.lock"], "packages": 214, "vulnerable": [{ "ecosystem": "crates.io", "name": "smallvec", "version": "1.6.0", "direct": true, "files": ["Cargo.lock"], "advisories": [{ "id": "GHSA-43w2-9j62-hq99", "cves": ["CVE-2021-25900"], "summary": "Buffer overflow in SmallVec::insert_many", "severity": "CRITICAL", "fixed": ["1.6.1"] }] }], "outdated": [{ "ecosystem": "crates.io", "name": "time", "current": "0.1.43", "latest": "0.3.41", "major": true, "deprecated": null }], "notes": [], "failed": null } }
```

- `folder_changed`: a folder the connection watches with `watch_folders`
  changed, named as the connection named it. The window reads the git panel of
  the session shown again when it gets one.
- `dependency_audit`: the dependencies of a folder the connection watches were
  audited, while `security.dependency_audit` is on: when the folder was first
  watched or the setting was turned on, and whenever a lockfile in it changed.
  It lists the lockfiles read (`Cargo.lock`, npm, Yarn, pnpm and Bun
  lockfiles, pip requirements, Poetry, uv, PDM and Pipenv lockfiles, `go.mod`,
  `Gemfile.lock`, `composer.lock`, NuGet's `packages.lock.json`,
  `gradle.lockfile`, `pubspec.lock`, `mix.lock`), the package versions with
  advisories in the OSV database, most severe first, and the direct
  dependencies behind their newest release or deprecated. `failed` says why an
  audit could not be made.

- `diagnostics`: what a language server finds wrong with a file the connection
  opened, replacing what it found before. `severity` is `error`, `warning`,
  `information` or `hint`; `version` is the version of the text it is about,
  when the server says.
- `extensions_changed`: sent to every client when a language or an extension
  was installed, removed or allowed something, or installing one moved on,
  with every extension as `extensions` lists them. A client that uses what
  extensions bring asks for `extension_assets` again.

## Compatibility

- The protocol is append-only. Add fields (optional on read) and new variants.
  Never remove, rename or repurpose one.
- A client ignores a message or an event variant it does not know. A server
  that gets a request it does not know closes nothing and sends no response
  for it, so a client should time out a request.
- A change that older clients cannot live with raises `VERSION`. A server and
  a client with different versions refuse each other at the handshake.

## Not in the protocol yet

- After a restart the server holds the sessions but not their agents. The
  conversation itself, its turns, its title and the settings chosen for it, is
  kept by the harness, not the server: the server reads it back from the
  harness when it starts, and the next `prompt` starts the agent again on the
  same saved conversation. Only a session from before the harness kept
  conversations is handed what was said before as text ahead of the prompt. A
  turn that was stopped, failed or interrupted is kept by the harness as a
  turn the model never sees, so it still shows in the session after a restart.
  The harness also keeps what can be set and the choices made, the commands
  it offers, how full the context is and the files each tool call changed, so
  the server keeps none of those. What the server keeps itself is what the
  harness cannot know: which turns have files kept, queued prompts, and
  restore and rewind notes. A session from before the harness kept
  conversations is handed to the harness the first time the server loads it,
  as its prompts and what the agent said, without the tools it used, and the
  copy is then cut from its log.
  Queued prompts are not kept: the server drops them when it starts again,
  with an `Unqueued` event for each.
- The log of events is never trimmed while the server runs.
- Shells do not survive a restart of the server.
- There are no requests for file contents, file watching,
  listing checkpoints or deleting a session, and no message says that a project was
  removed or a session renamed or deleted.
- A client that reconnects to a server restarted on another port has to read
  `server.json` again itself.
- TLS is not built. Direct connections send the token in the clear; only phones
  on other networks connect encrypted.

## What a phone client needs

1. A WebSocket client and JSON.
2. The `hello` handshake and the token, from a pairing link or a setting.
3. A table of pending request ids, and one place that takes in `response`s.
4. A store of events per session with the last `seq`, and `attach` with that
   `seq` after every reconnect. At first connect, `projects` and `sessions`
   say what there is, and `attach` with `after: 0` opens a session.
5. Drawing of the event types above.
6. Reaching the server: direct (the local network or Tailscale), and from other
   networks with iroh, as in
   [Phones on other networks](#phones-on-other-networks).
