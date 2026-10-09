use std::future::Future;
use std::path::PathBuf;
use std::pin::Pin;
use std::sync::{Arc, Mutex};
use std::task::{Context, Poll};
use std::time::Duration;

use applemusicd_proto::{Method, PROTOCOL_VERSION, Topic};
use futures_lite::future;

use crate::{Client, Error, Event, connect};

const MIN_BACKOFF: Duration = Duration::from_millis(250);
const MAX_BACKOFF: Duration = Duration::from_secs(5);
const EVENT_BUFFER: usize = 256;

struct Inner {
    path: PathBuf,
    topics: Vec<Topic>,
    client: Mutex<Option<Client>>,
    events: async_broadcast::Sender<Event>,
    keepalive: async_broadcast::InactiveReceiver<Event>,
}

#[derive(Clone)]
pub struct Session {
    inner: Arc<Inner>,
}

pub struct SessionDriver {
    fut: Pin<Box<dyn Future<Output = ()> + Send>>,
}

impl Future for SessionDriver {
    type Output = ();

    fn poll(mut self: Pin<&mut Self>, cx: &mut Context<'_>) -> Poll<()> {
        self.fut.as_mut().poll(cx)
    }
}

impl Session {
    pub fn new(path: impl Into<PathBuf>, topics: &[Topic]) -> (Session, SessionDriver) {
        let (mut tx, rx) = async_broadcast::broadcast(EVENT_BUFFER);
        tx.set_overflow(true);
        tx.set_await_active(false);
        let inner = Arc::new(Inner {
            path: path.into(),
            topics: topics.to_vec(),
            client: Mutex::new(None),
            events: tx,
            keepalive: rx.deactivate(),
        });
        let driver = SessionDriver {
            fut: Box::pin(drive(inner.clone())),
        };
        (Session { inner }, driver)
    }

    pub fn events(&self) -> async_broadcast::Receiver<Event> {
        self.inner.keepalive.activate_cloned()
    }

    pub fn client(&self) -> Option<Client> {
        self.inner
            .client
            .lock()
            .unwrap()
            .clone()
            .filter(|c| !c.is_closed())
    }

    pub fn is_connected(&self) -> bool {
        self.client().is_some()
    }

    pub async fn call<M: Method>(&self, params: M::Params) -> Result<M::Result, Error> {
        match self.client() {
            Some(c) => c.call::<M>(params).await,
            None => Err(Error::Disconnected),
        }
    }
}

async fn drive(inner: Arc<Inner>) {
    let mut backoff = MIN_BACKOFF;
    loop {
        if let Ok((client, conn)) = connect(&inner.path).await {
            let mut rx = client.events();
            let mut incompatible = false;
            let session = async {
                match client.version().await {
                    Ok(v) if v.protocol != PROTOCOL_VERSION => {
                        incompatible = true;
                        let _ = inner.events.try_broadcast(Event::Incompatible(v.protocol));
                        return;
                    }
                    Ok(_) => {}
                    Err(_) => return,
                }
                if client.subscribe(&inner.topics).await.is_err() {
                    return;
                }
                *inner.client.lock().unwrap() = Some(client.clone());
                let _ = inner.events.try_broadcast(Event::Connected);
                loop {
                    match rx.recv().await {
                        Ok(ev) => {
                            let _ = inner.events.try_broadcast(ev);
                        }
                        Err(async_broadcast::RecvError::Overflowed(_)) => {}
                        Err(async_broadcast::RecvError::Closed) => return,
                    }
                }
            };
            future::or(
                async {
                    let _ = conn.await;
                },
                session,
            )
            .await;
            if inner.client.lock().unwrap().take().is_some() {
                let _ = inner.events.try_broadcast(Event::Disconnected);
                backoff = MIN_BACKOFF;
            }
            if incompatible {
                backoff = MAX_BACKOFF;
            }
        }
        async_io::Timer::after(backoff).await;
        backoff = (backoff * 2).min(MAX_BACKOFF);
    }
}
