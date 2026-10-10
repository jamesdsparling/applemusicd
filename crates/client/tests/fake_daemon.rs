use std::time::Duration;

use applemusicd_testkit::{Daemon, timeout};

use applemusicd_client::proto::{PROTOCOL_VERSION, PlaybackState, SeekParams, Topic, error_codes};
use applemusicd_client::{Client, Error, Event, connect};
use futures_lite::future;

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
        assert_eq!(c.version().await.unwrap().protocol, PROTOCOL_VERSION);
        c.check_protocol().await.unwrap();

        let added = c
            .add(
                vec!["am:song:1".into(), "am:song:2".into(), "am:song:3".into()],
                None,
            )
            .await
            .unwrap();
        assert_eq!(added.ids, vec![1, 2, 3]);
        let q = c.queue().await.unwrap();
        assert_eq!(q.items[1].song.title, "Song 2");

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
            let ev = timeout(Duration::from_secs(5), events.recv())
                .await
                .and_then(Result::ok);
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

#[test]
fn calls_fail_after_daemon_exits() {
    let mut d = Daemon::start("exit");
    future::block_on(async {
        let (client, conn) = connect(&d.socket).await.unwrap();
        let driver = std::thread::spawn(move || future::block_on(conn));
        client.ping().await.unwrap();
        d.kill();
        let _ = driver.join();
        assert!(client.is_closed());
        assert!(matches!(client.ping().await, Err(Error::Disconnected)));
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

#[test]
fn catalog_and_queue_set() {
    let d = Daemon::start("catalog");
    run(&d, async |c| {
        let r = c.search("abba".into(), Some(2)).await.unwrap();
        assert_eq!(r.songs[1].title, "abba 2");
        let album = c
            .album(r.albums[0].catalog_id.clone().unwrap())
            .await
            .unwrap();
        assert_eq!(album.tracks.len(), 3);
        let artist = c.artist("1".into()).await.unwrap();
        assert_eq!(artist.albums[0].uri, "am:album:3");
        let s = c
            .set_queue(vec![album.album.uri.clone()], Some(1), None)
            .await
            .unwrap();
        assert_eq!(s.current.unwrap().song.uri, album.tracks[1].uri);
        let lib = c.library_album("l.4".into()).await.unwrap();
        assert_eq!(lib.album.library_id.as_deref(), Some("l.4"));
        match c.album("0".into()).await {
            Err(Error::Rpc(e)) => assert_eq!(e.code, error_codes::NOT_FOUND),
            other => panic!("{other:?}"),
        }
    });
}
