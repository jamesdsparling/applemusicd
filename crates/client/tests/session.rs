use std::time::Duration;

use applemusicd_client::proto::{AddParams, Topic, methods};
use applemusicd_client::{Error, Event, Session};
use applemusicd_testkit::{Daemon, socket_path, timeout};
use futures_lite::future;

async fn next_matching(
    rx: &mut async_broadcast::Receiver<Event>,
    want: impl Fn(&Event) -> bool,
) -> Event {
    timeout(Duration::from_secs(10), async {
        loop {
            match rx.recv().await {
                Ok(ev) if want(&ev) => return ev,
                Ok(_) | Err(async_broadcast::RecvError::Overflowed(_)) => {}
                Err(async_broadcast::RecvError::Closed) => panic!("session events closed"),
            }
        }
    })
    .await
    .expect("timed out waiting for event")
}

fn add_params(n: u32) -> AddParams {
    AddParams {
        uris: vec![format!("am:song:{n}")],
        at: None,
    }
}

#[test]
fn reconnects_and_resubscribes() {
    let socket = socket_path("session");
    let (session, driver) = Session::new(&socket, &[Topic::Queue]);
    std::thread::spawn(move || future::block_on(driver));
    let mut rx = session.events();

    future::block_on(async {
        assert!(!session.is_connected());
        assert!(matches!(
            session.call::<methods::Ping>(Default::default()).await,
            Err(Error::Disconnected)
        ));

        let mut daemon = Daemon::start_at(&socket);
        next_matching(&mut rx, |e| matches!(e, Event::Connected)).await;
        session
            .call::<methods::QueueAdd>(add_params(1))
            .await
            .unwrap();
        next_matching(&mut rx, |e| matches!(e, Event::Queue(v) if v.version == 1)).await;

        daemon.kill();
        next_matching(&mut rx, |e| matches!(e, Event::Disconnected)).await;
        assert!(!session.is_connected());
        assert!(matches!(
            session.call::<methods::Ping>(Default::default()).await,
            Err(Error::Disconnected)
        ));

        let _daemon = Daemon::start_at(&socket);
        next_matching(&mut rx, |e| matches!(e, Event::Connected)).await;
        session
            .call::<methods::QueueAdd>(add_params(2))
            .await
            .unwrap();
        next_matching(&mut rx, |e| matches!(e, Event::Queue(v) if v.version == 1)).await;
    });
}

#[test]
fn incompatible_daemons_are_reported_not_connected() {
    let d = Daemon::start_with("incompatible", &["--protocol", "0"]);
    future::block_on(async {
        let (session, driver) = Session::new(&d.socket, &[Topic::Player]);
        let mut events = session.events();
        let first = future::or(async { Some(events.recv().await.unwrap()) }, async {
            driver.await;
            None
        });
        let ev = timeout(Duration::from_secs(5), first).await.flatten();
        assert!(matches!(ev, Some(Event::Incompatible(0))), "{ev:?}");
        assert!(!session.is_connected());
    });
}
