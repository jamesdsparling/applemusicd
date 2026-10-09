use std::path::{Path, PathBuf};
use std::process::{Child, Command, Output, Stdio};
use std::time::{Duration, Instant};

struct Daemon {
    child: Child,
    socket: PathBuf,
}

impl Daemon {
    fn start(name: &str) -> Daemon {
        let root = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../..");
        let dir = std::env::temp_dir().join(format!("amctl-{}-{name}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let socket = dir.join("socket");
        let child = Command::new("node")
            .arg(root.join("daemon/src/fake-main.js"))
            .arg("--socket")
            .arg(&socket)
            .stdout(Stdio::null())
            .spawn()
            .expect("node must be on PATH (run inside `nix develop`)");
        let deadline = Instant::now() + Duration::from_secs(10);
        while !socket.exists() {
            assert!(Instant::now() < deadline, "fake daemon did not start");
            std::thread::sleep(Duration::from_millis(20));
        }
        Daemon { child, socket }
    }
}

impl Drop for Daemon {
    fn drop(&mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}

fn amctl(socket: &Path, args: &[&str]) -> Output {
    Command::new(env!("CARGO_BIN_EXE_amctl"))
        .arg("--socket")
        .arg(socket)
        .args(args)
        .output()
        .unwrap()
}

fn ok(socket: &Path, args: &[&str]) -> String {
    let out = amctl(socket, args);
    assert!(
        out.status.success(),
        "amctl {args:?} failed: {}",
        String::from_utf8_lossy(&out.stderr)
    );
    String::from_utf8(out.stdout).unwrap()
}

#[test]
fn queue_and_transport() {
    let d = Daemon::start("transport");
    let s = &d.socket;
    assert_eq!(ok(s, &["queue"]), "queue is empty\n");
    let added = ok(
        s,
        &[
            "add",
            "11",
            "am:song:22",
            "https://music.apple.com/gb/album/x/9?i=33",
        ],
    );
    assert_eq!(
        added,
        "added 1  Fake Artist – Song 11\nadded 2  Fake Artist – Song 22\nadded 3  Fake Artist – Song 33\n"
    );
    let played = ok(s, &["play"]);
    assert!(played.contains("Fake Artist – Song 11"), "{played}");
    let paused = ok(s, &["pause"]);
    assert!(paused.starts_with("⏸ Fake Artist – Song 11"), "{paused}");
    assert!(paused.contains("[paused]"), "{paused}");
    let seeked = ok(s, &["seek", "1:30"]);
    assert!(seeked.contains("1:30 / 3:00"), "{seeked}");
    let back = ok(s, &["seek", "-30"]);
    assert!(back.contains("1:00 / 3:00"), "{back}");
    assert!(ok(s, &["next"]).contains("Song 22"));
    assert!(ok(s, &["vol", "40"]).contains("vol 40%"));
    assert!(ok(s, &["vol", "-15"]).contains("vol 25%"));
    let q = ok(s, &["queue"]);
    assert_eq!(
        q,
        "  1  Fake Artist – Song 11  3:00\n▶ 2  Fake Artist – Song 22  3:00\n  3  Fake Artist – Song 33  3:00\n"
    );
    ok(s, &["add", "--next", "44"]);
    ok(s, &["add", "--next", "55"]);
    let q = ok(s, &["queue"]);
    assert!(
        q.contains("▶ 2  Fake Artist – Song 22  3:00\n  5  Fake Artist – Song 55  3:00\n  4  Fake Artist – Song 44"),
        "{q}"
    );
    ok(s, &["rm", "4", "5"]);
    assert!(ok(s, &["repeat", "all"]).contains("vol 25%  repeat all\n"));
    assert!(ok(s, &["shuffle", "on"]).contains("repeat all  shuffle\n"));
    ok(s, &["shuffle", "off"]);
    ok(s, &["repeat", "off"]);
    assert_eq!(
        ok(s, &["search", "x"]).lines().next(),
        Some("am:song:1  Fake Artist – x 1")
    );
    let album = ok(
        s,
        &["add", "--next", "https://music.apple.com/gb/album/y/7"],
    );
    assert_eq!(album.lines().count(), 3, "{album}");
    ok(s, &["rm", "6", "7", "8"]);
    ok(s, &["mv", "3", "0"]);
    ok(s, &["rm", "1"]);
    assert!(ok(s, &["queue"]).starts_with("  3  Fake Artist – Song 33"));
    assert!(ok(s, &["stop"]).contains("[stopped]"));
    let mut lib = ok(s, &["library"]);
    for _ in 0..50 {
        if lib.contains("90 songs") {
            break;
        }
        std::thread::sleep(std::time::Duration::from_millis(20));
        lib = ok(s, &["library"]);
    }
    assert!(
        lib.starts_with("library idle, synced 20")
            && lib.contains("90 songs, 30 albums, 6 artists, 2 playlists"),
        "{lib}"
    );
    ok(s, &["clear"]);
    assert_eq!(ok(s, &["queue"]), "queue is empty\n");
}

#[test]
fn json_output() {
    let d = Daemon::start("json");
    let v: serde_json::Value =
        serde_json::from_str(&ok(&d.socket, &["--json", "add", "5"])).unwrap();
    assert_eq!(v["ids"], serde_json::json!([1]));
    let v: serde_json::Value = serde_json::from_str(&ok(&d.socket, &["--json", "status"])).unwrap();
    assert_eq!(v["state"], "stopped");
    assert_eq!(v["volume"], 100);
}

#[test]
fn errors_and_exit_codes() {
    let d = Daemon::start("errors");
    let out = amctl(&d.socket, &["add", "spotify:track:1"]);
    assert_eq!(out.status.code(), Some(2));
    assert!(String::from_utf8_lossy(&out.stderr).contains("expected a catalog song id"));
    let out = amctl(&d.socket, &["seek", "+10"]);
    assert_eq!(out.status.code(), Some(1));
    assert!(String::from_utf8_lossy(&out.stderr).contains("nothing is playing"));
    let out = amctl(&d.socket, &["rm", "99"]);
    assert_eq!(out.status.code(), Some(1));
    let out = amctl(Path::new("/nonexistent/socket"), &["status"]);
    assert_eq!(out.status.code(), Some(2));
    assert!(String::from_utf8_lossy(&out.stderr).contains("is applemusicd running?"));
}

#[test]
fn watch_streams_events() {
    let d = Daemon::start("watch");
    let mut watcher = Command::new(env!("CARGO_BIN_EXE_amctl"))
        .arg("--socket")
        .arg(&d.socket)
        .args(["--json", "watch"])
        .stdout(Stdio::piped())
        .spawn()
        .unwrap();
    std::thread::sleep(Duration::from_millis(300));
    ok(&d.socket, &["add", "1"]);
    ok(&d.socket, &["vol", "50"]);
    std::thread::sleep(Duration::from_millis(300));
    let _ = watcher.kill();
    let out = watcher.wait_with_output().unwrap();
    let methods: Vec<String> = String::from_utf8(out.stdout)
        .unwrap()
        .lines()
        .map(|l| {
            serde_json::from_str::<serde_json::Value>(l).unwrap()["method"]
                .as_str()
                .unwrap()
                .to_string()
        })
        .collect();
    assert!(
        methods.contains(&"queue.changed".to_string()),
        "{methods:?}"
    );
    assert!(
        methods.contains(&"mixer.changed".to_string()),
        "{methods:?}"
    );
}
