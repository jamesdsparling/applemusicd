# applemusicd

A proof-of-concept Apple Music player for Linux, split into a daemon and its clients:

- `daemon/` — **applemusicd**, an Electron (castlabs, Widevine) process that plays through MusicKit JS in a
  hidden page, keeps a SQLite copy of your library, and serves a JSON-RPC 2.0 API on
  `$XDG_RUNTIME_DIR/applemusicd/socket`.
- `crates/amctl` — command-line client.
- `crates/gtk` — **applemusic-gtk**, a GTK4/libadwaita app with a Library / Apple Music sidebar, tabs and a play queue.
- `crates/proto` — the protocol types; `schema/protocol.json` is generated from them.
- `crates/client` — async client library (runtime agnostic) used by both front ends.
- `crates/testkit` — starts a fake daemon for the Rust tests.

Playback is gapless, and the daemon can be controlled through MPRIS, so desktop media controls work.

It needs an Apple Music subscription and an Apple Music developer token in the environment variable `DEV_TOKEN`. You
create one with a [MusicKit key](https://developer.apple.com/documentation/applemusicapi/generating-developer-tokens)
from a paid Apple developer account. MusicKit JS is loaded from Apple's server and is under Apple's own terms.

## Screenshots

With the theme set to GTK's own dark style; the app's default is a different dark palette.

![Favourite albums in the library](docs/screenshots/albums.png)

![An album with its complete track list](docs/screenshots/album.png)

## Running from the source tree

```sh
nix develop
export DEV_TOKEN=…                           # your developer token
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

## Home Manager

`homeModules.default` installs the app, runs the daemon as a user service and sets the app's settings (keys of
`crates/gtk/data/dev.applemusicd.Player.gschema.xml`, written to dconf on every activation):

```nix
imports = [ inputs.applemusicd.homeModules.default ];

programs.applemusicd = {
  enable = true;
  settings = {
    album-favourites = true;
    large-art = true;
  };
};
```

## Development notes

- `tools/check.sh` runs formatting, clippy and all tests; `tools/dev-daemon.sh` and `tools/fake-daemon.sh`
  start the real or fake daemon; `tools/rpc.js` and `tools/page-eval.js` talk to the daemon and its MusicKit
  page.
- `APPLEMUSICD_SOCKET` points a client at another socket.
- `APPLEMUSICD_DEBUG_PORT=9333` exposes DevTools on localhost for the playback page.
- `APPLEMUSICD_TOKEN_RELOAD_MARGIN_S` (default 3600) sets how long before the developer token expires the page
  is reloaded with a fresh one; set it high to exercise the reload.
- `docs/apple-music-api.md` records what the Apple Music API actually does for the library, favourites
  and sync.
- After changing protocol types, regenerate the schema with `UPDATE_SCHEMA=1 cargo test -p applemusicd-proto`.

Not affiliated with Apple.

## Licence

Copyright © 2026 James Sparling. Free software under the [GNU General Public License v3.0](LICENSE) only: you may use,
change and share it, and anything you publish that is based on it must be under the same licence, with its source.
