use std::path::PathBuf;
use std::process::{Child, Command, Stdio};
use std::time::{Duration, Instant};

use applemusicd_client::proto::{PlaybackState, SeekParams, Topic, error_codes};
use applemusicd_client::{Client, Error, Event, connect};
use futures_lite::future;

struct Daemon {
    child: Child,
    socket: PathBuf,
}

impl Daemon {
    fn start(name: &str) -> Daemon {
        let root = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../..");
        let dir = std::env::temp_dir().join(format!("amd-rs-{}-{name}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let socket = dir.join("socket");
        let child = Command::new("node")
            .arg(root.join("daemon/src/fake-main.js"))
            .args(["--socket"])
            .arg(&socket)
            .args(["--tick-ms", "20"])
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

fn run<T>(daemon: &Daemon, f: impl AsyncFnOnce(Client) -> T) -> T {
    future::block_on(async {
        let (client, conn) = connect(&daemon.socket).await.unwrap();
        let work = async { Ok(f(client).await) };
        let conn = async {
            conn.await?;
            Err(Error::Disconnected)
        };
        future::or(work, conn).await.unwrap()
    })
}

#[test]
fn full_api_round_trip() {
    let d = Daemon::start("api");
    run(&d, async |c| {
        c.ping().await.unwrap();
        assert_eq!(c.version().await.unwrap().protocol, 0);

        let added = c
            .add(
                vec!["am:song:1".into(), "am:song:2".into(), "am:song:3".into()],
                None,
            )
            .await
            .unwrap();
        assert_eq!(added.ids, vec![1, 2, 3]);
        let q = c.queue().await.unwrap();
        assert_eq!(q.items[1].title, "Song 2");

        let s = c.play(None).await.unwrap();
        assert_eq!(s.current_id, Some(1));
        let s = c
            .seek(SeekParams::Absolute {
                position_ms: 60_000,
            })
            .await
            .unwrap();
        assert_eq!(s.position_ms, 60_000);
        assert_eq!(c.pause().await.unwrap().state, PlaybackState::Paused);
        assert_eq!(c.toggle().await.unwrap().state, PlaybackState::Playing);
        assert_eq!(c.next().await.unwrap().current_id, Some(2));
        assert_eq!(c.previous().await.unwrap().current_id, Some(1));
        assert_eq!(c.set_volume(30).await.unwrap().volume, 30);
        assert_eq!(c.move_item(3, 0).await.unwrap().version, 2);
        assert_eq!(c.remove(vec![2]).await.unwrap().version, 3);
        assert_eq!(c.stop().await.unwrap().state, PlaybackState::Stopped);
        assert_eq!(c.clear().await.unwrap().version, 4);
    });
}

#[test]
fn errors_map_to_codes() {
    let d = Daemon::start("errors");
    run(&d, async |c| {
        match c.add(vec!["nope".into()], None).await {
            Err(Error::Rpc(e)) => assert_eq!(e.code, error_codes::NOT_FOUND),
            other => panic!("{other:?}"),
        }
        match c.set_volume(200).await {
            Err(Error::Rpc(e)) => assert_eq!(e.code, error_codes::INVALID_PARAMS),
            other => panic!("{other:?}"),
        }
        match c.seek(SeekParams::Relative { offset_ms: 5 }).await {
            Err(Error::Rpc(e)) => assert_eq!(e.code, error_codes::PLAYBACK),
            other => panic!("{other:?}"),
        }
    });
}

#[test]
fn events_follow_playback_to_the_end() {
    let d = Daemon::start("events");
    run(&d, async |c| {
        c.subscribe(&[Topic::Player, Topic::Queue]).await.unwrap();
        let mut events = c.events();
        c.add(vec!["am:song:7".into()], None).await.unwrap();
        c.play(None).await.unwrap();
        c.seek(SeekParams::Absolute {
            position_ms: 179_900,
        })
        .await
        .unwrap();
        let mut seen = Vec::new();
        loop {
            let ev = future::or(async { events.recv().await.ok() }, async {
                sleep(Duration::from_secs(5)).await;
                None
            })
            .await;
            let Some(ev) = ev else {
                panic!("timed out; saw {seen:?}")
            };
            seen.push(ev.clone());
            if let Event::Player(s) = &ev
                && s.state == PlaybackState::Stopped
            {
                break;
            }
        }
        assert!(matches!(seen[0], Event::Queue(_)));
        assert!(
            seen.iter()
                .any(|e| matches!(e, Event::Player(s) if s.state == PlaybackState::Playing))
        );
    });
}

async fn sleep(d: Duration) {
    let (tx, rx) = async_channel::bounded::<()>(1);
    std::thread::spawn(move || {
        std::thread::sleep(d);
        let _ = tx.send_blocking(());
    });
    let _ = rx.recv().await;
}

#[test]
fn calls_fail_after_daemon_exits() {
    let mut d = Daemon::start("exit");
    future::block_on(async {
        let (client, conn) = connect(&d.socket).await.unwrap();
        let driver = std::thread::spawn(move || future::block_on(conn));
        client.ping().await.unwrap();
        let _ = d.child.kill();
        let _ = d.child.wait();
        let _ = driver.join();
        assert!(matches!(
            client.ping().await,
            Err(Error::Disconnected | Error::Io(_))
        ));
    });
}

#[test]
fn every_listener_sees_every_event() {
    let d = Daemon::start("fanout");
    run(&d, async |c| {
        c.subscribe(&[Topic::Queue, Topic::Mixer]).await.unwrap();
        let a = c.events();
        let b = c.clone().events();
        c.add(vec!["am:song:1".into()], None).await.unwrap();
        c.set_volume(10).await.unwrap();
        c.ping().await.unwrap();
        for mut rx in [a, b] {
            let mut got = Vec::new();
            while let Ok(ev) = rx.try_recv() {
                got.push(ev);
            }
            assert!(
                matches!(got[..], [Event::Queue(_), Event::Mixer(_), ..]),
                "{got:?}"
            );
        }
    });
}
