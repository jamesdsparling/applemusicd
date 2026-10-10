# applemusicd

A proof-of-concept Apple Music player for Linux, split into a daemon and its clients:

- `daemon/` — **applemusicd**, an Electron (castlabs, Widevine) process that plays through MusicKit JS in a
  hidden page, keeps a SQLite copy of your library, and serves a JSON-RPC 2.0 API on
  `$XDG_RUNTIME_DIR/applemusicd/socket`.
- `crates/amctl` — command-line client.
- `crates/gtk` — **applemusic-gtk**, a GTK4/libadwaita app with a Library / Apple Music sidebar.
- `crates/proto` — the protocol types; `schema/protocol.json` is generated from them.
- `crates/client` — async client library (runtime agnostic) used by both front ends.

It needs an Apple Music subscription. It currently borrows Cider's developer token; set `DEV_TOKEN` to use your own.

## Running from the source tree

```sh
nix develop
(cd daemon && npm install && npm start)     # first run opens an Apple sign-in window
cargo run -p applemusic-gtk                  # in another shell
cargo run -p amctl -- search daft punk
```

State (sign-in, Widevine, `library.sqlite`) lives in `daemon/.state` when run from the tree.

## Nix packages

- `nix build .#applemusicd` — the daemon, with `share/systemd/user/applemusicd.service`. State goes to
  `$APPLEMUSICD_STATE_DIR`, defaulting to `$XDG_DATA_HOME/applemusicd`.
- `nix build .#applemusic-gtk` — the GTK app and `amctl`.
- `nix flake check` — builds both and runs the Rust, daemon and formatting checks.

## Workflow

Issues, changes and feature requests live in `issues/` and are managed with `tools/issue`. Each one is worked on in its
own git worktree and branch (`tools/issue claim <id>`), either by hand or by an unattended worker started with
`tools/dispatch`. Changes to the GTK app wait for James's approval before they are merged; everything else merges once
`tools/check.sh` passes. A supervisor session checks each worker's result before it reaches James, answers or unblocks
workers where it can, and keeps the list of what waits for James (`tools/actions`). `CLAUDE.md` and the `issue` and
`supervise` skills (`.claude/skills/`) have the details.

## Development notes

- `tools/check.sh` runs formatting, clippy and all tests; `tools/dev-daemon.sh` and `tools/fake-daemon.sh`
  start the real or fake daemon; `tools/rpc.js` and `tools/page-eval.js` talk to the daemon and its MusicKit
  page. `CLAUDE.md` has the full working notes.

- `APPLEMUSICD_DEBUG_PORT=9333` exposes DevTools on localhost for the playback page.
- `APPLEMUSICD_TOKEN_RELOAD_MARGIN_S` (default 3600) sets how long before the developer token expires the page
  is reloaded with a fresh one; set it high to exercise the reload.
- `docs/apple-music-api.md` records what the Apple Music API actually does for the library, favourites
  and sync.
- After changing protocol types, regenerate the schema with `UPDATE_SCHEMA=1 cargo test -p applemusicd-proto`.
