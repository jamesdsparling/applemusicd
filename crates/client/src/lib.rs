use std::collections::HashMap;
use std::future::Future;
use std::path::{Path, PathBuf};
use std::pin::Pin;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Mutex};
use std::task::{Context, Poll};
use std::time::Duration;

use applemusicd_proto::rpc::{Incoming, Request, RpcError};
use applemusicd_proto::{methods, notifications, *};
use async_net::unix::UnixStream;
use futures_lite::io::BufReader;
use futures_lite::{AsyncBufReadExt, AsyncWriteExt};
use serde_json::Value;

mod session;

pub use applemusicd_proto as proto;
pub use async_broadcast::RecvError;
pub use session::{Session, SessionDriver};

#[derive(Debug)]
pub enum Error {
    Io(std::io::Error),
    Rpc(RpcError),
    Protocol(String),
    Disconnected,
    Timeout,
}

impl std::fmt::Display for Error {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Error::Io(e) => write!(f, "{e}"),
            Error::Rpc(e) => write!(f, "{e}"),
            Error::Protocol(m) => write!(f, "protocol error: {m}"),
            Error::Disconnected => write!(f, "disconnected from daemon"),
            Error::Timeout => write!(f, "the daemon did not reply in time"),
        }
    }
}

impl std::error::Error for Error {}

impl From<std::io::Error> for Error {
    fn from(e: std::io::Error) -> Self {
        Error::Io(e)
    }
}

#[derive(Debug, Clone, PartialEq)]
pub enum Event {
    Connected,
    Disconnected,
    Player(Box<PlayerStatus>),
    Queue(QueueVersion),
    Mixer(MixerState),
    Library(Box<LibraryChanged>),
    Incompatible(u32),
}

impl Event {
    fn from_notification(method: &str, params: Value) -> Option<Result<Self, serde_json::Error>> {
        use notifications::*;
        fn parse<N: Notification>(params: Value) -> Result<N::Params, serde_json::Error> {
            serde_json::from_value(params)
        }
        Some(if method == PlayerChanged::NAME {
            parse::<PlayerChanged>(params).map(|s| Event::Player(Box::new(s)))
        } else if method == QueueChanged::NAME {
            parse::<QueueChanged>(params).map(Event::Queue)
        } else if method == LibraryChangedNote::NAME {
            parse::<LibraryChangedNote>(params).map(|c| Event::Library(Box::new(c)))
        } else if method == MixerChanged::NAME {
            parse::<MixerChanged>(params).map(Event::Mixer)
        } else {
            return None;
        })
    }
}

type Reply = async_channel::Sender<Result<Value, RpcError>>;

struct Shared {
    writer: async_lock::Mutex<UnixStream>,
    pending: Mutex<HashMap<u64, Reply>>,
    next_id: AtomicU64,
    closed: AtomicBool,
    timeout_ms: AtomicU64,
}

const EVENT_BUFFER: usize = 256;
pub const DEFAULT_TIMEOUT: Duration = Duration::from_secs(30);

#[derive(Clone)]
pub struct Client {
    shared: Arc<Shared>,
    events: async_broadcast::InactiveReceiver<Event>,
}

pub struct Connection {
    fut: Pin<Box<dyn Future<Output = Result<(), Error>> + Send>>,
}

impl Future for Connection {
    type Output = Result<(), Error>;

    fn poll(mut self: Pin<&mut Self>, cx: &mut Context<'_>) -> Poll<Self::Output> {
        self.fut.as_mut().poll(cx)
    }
}

pub fn default_socket_path() -> PathBuf {
    let base = std::env::var_os("XDG_RUNTIME_DIR")
        .map(PathBuf::from)
        .unwrap_or_else(|| PathBuf::from(format!("/tmp/applemusicd-{}", uid())));
    base.join("applemusicd").join("socket")
}

fn uid() -> u32 {
    std::fs::metadata("/proc/self")
        .map(|m| std::os::unix::fs::MetadataExt::uid(&m))
        .unwrap_or(0)
}

pub async fn connect(path: impl AsRef<Path>) -> Result<(Client, Connection), Error> {
    let stream = UnixStream::connect(path.as_ref()).await?;
    let shared = Arc::new(Shared {
        writer: async_lock::Mutex::new(stream.clone()),
        pending: Mutex::new(HashMap::new()),
        next_id: AtomicU64::new(1),
        closed: AtomicBool::new(false),
        timeout_ms: AtomicU64::new(DEFAULT_TIMEOUT.as_millis() as u64),
    });
    let (mut event_tx, event_rx) = async_broadcast::broadcast(EVENT_BUFFER);
    event_tx.set_overflow(true);
    event_tx.set_await_active(false);
    let event_rx = event_rx.deactivate();
    let reader_shared = shared.clone();
    let fut = Box::pin(async move {
        let result = read_loop(stream, &reader_shared, &event_tx).await;
        reader_shared.closed.store(true, Ordering::SeqCst);
        reader_shared.pending.lock().unwrap().clear();
        event_tx.close();
        result
    });
    Ok((
        Client {
            shared,
            events: event_rx,
        },
        Connection { fut },
    ))
}

async fn read_loop(
    stream: UnixStream,
    shared: &Shared,
    events: &async_broadcast::Sender<Event>,
) -> Result<(), Error> {
    let mut lines = BufReader::new(stream).lines();
    while let Some(line) = futures_lite::StreamExt::next(&mut lines).await {
        let line = line?;
        if line.trim().is_empty() {
            continue;
        }
        match Incoming::parse(&line).map_err(|e| Error::Protocol(e.to_string()))? {
            Incoming::Response { id, result } => {
                let reply = shared.pending.lock().unwrap().remove(&id);
                if let Some(reply) = reply {
                    let _ = reply.try_send(result);
                }
            }
            Incoming::Notification { method, params } => {
                match Event::from_notification(&method, params) {
                    Some(Ok(ev)) => {
                        let _ = events.try_broadcast(ev);
                    }
                    Some(Err(e)) => return Err(Error::Protocol(format!("{method}: {e}"))),
                    None => {}
                }
            }
        }
    }
    Ok(())
}

impl Client {
    pub async fn call<M: Method>(&self, params: M::Params) -> Result<M::Result, Error> {
        let value = self.call_raw::<M>(params).await?;
        serde_json::from_value(value).map_err(|e| Error::Protocol(format!("{}: {e}", M::NAME)))
    }

    async fn call_raw<M: Method>(&self, params: M::Params) -> Result<Value, Error> {
        let id = self.shared.next_id.fetch_add(1, Ordering::Relaxed);
        let mut line = serde_json::to_vec(&Request::new::<M>(id, params))
            .map_err(|e| Error::Protocol(e.to_string()))?;
        line.push(b'\n');
        let (tx, rx) = async_channel::bounded(1);
        self.shared.pending.lock().unwrap().insert(id, tx);
        if self.is_closed() {
            self.shared.pending.lock().unwrap().remove(&id);
            return Err(Error::Disconnected);
        }
        {
            let mut w = self.shared.writer.lock().await;
            if let Err(e) = w.write_all(&line).await {
                self.shared.pending.lock().unwrap().remove(&id);
                return Err(e.into());
            }
        }
        let timeout = self.timeout();
        let reply = futures_lite::future::or(async { Some(rx.recv().await) }, async {
            async_io::Timer::after(timeout).await;
            None
        })
        .await;
        match reply {
            Some(Ok(Ok(v))) => Ok(v),
            Some(Ok(Err(e))) => Err(Error::Rpc(e)),
            Some(Err(_)) => Err(Error::Disconnected),
            None => {
                self.shared.pending.lock().unwrap().remove(&id);
                Err(Error::Timeout)
            }
        }
    }

    pub fn timeout(&self) -> Duration {
        Duration::from_millis(self.shared.timeout_ms.load(Ordering::Relaxed))
    }

    pub fn set_timeout(&self, timeout: Duration) {
        self.shared
            .timeout_ms
            .store(timeout.as_millis() as u64, Ordering::Relaxed);
    }

    pub fn is_closed(&self) -> bool {
        self.shared.closed.load(Ordering::SeqCst)
    }

    pub fn events(&self) -> async_broadcast::Receiver<Event> {
        self.events.activate_cloned()
    }

    pub async fn subscribe(&self, topics: &[Topic]) -> Result<(), Error> {
        self.call::<methods::Subscribe>(SubscribeParams {
            topics: topics.to_vec(),
        })
        .await
        .map(|_| ())
    }

    pub async fn ping(&self) -> Result<(), Error> {
        self.call::<methods::Ping>(Empty {}).await.map(|_| ())
    }

    pub async fn check_protocol(&self) -> Result<(), Error> {
        let v = self.version().await?;
        if v.protocol == PROTOCOL_VERSION {
            Ok(())
        } else {
            Err(Error::Protocol(format!(
                "daemon {} speaks protocol {}, this client speaks {}",
                v.daemon, v.protocol, PROTOCOL_VERSION
            )))
        }
    }

    pub async fn version(&self) -> Result<VersionInfo, Error> {
        self.call::<methods::Version>(Empty {}).await
    }

    pub async fn queue(&self) -> Result<QueueState, Error> {
        self.call::<methods::QueueGet>(Empty {}).await
    }

    pub async fn add(&self, uris: Vec<String>, at: Option<InsertAt>) -> Result<AddResult, Error> {
        self.call::<methods::QueueAdd>(AddParams { uris, at }).await
    }

    pub async fn remove(&self, ids: Vec<ItemId>) -> Result<QueueVersion, Error> {
        self.call::<methods::QueueRemove>(RemoveParams { ids })
            .await
    }

    pub async fn move_item(&self, id: ItemId, to: u32) -> Result<QueueVersion, Error> {
        self.call::<methods::QueueMove>(MoveParams { id, to }).await
    }

    pub async fn clear(&self) -> Result<QueueVersion, Error> {
        self.call::<methods::QueueClear>(Empty {}).await
    }

    pub async fn set_queue(
        &self,
        uris: Vec<String>,
        play_index: Option<u32>,
        shuffle: Option<bool>,
    ) -> Result<PlayerStatus, Error> {
        self.call::<methods::QueueSet>(SetParams {
            uris,
            play_index,
            shuffle,
        })
        .await
    }

    pub async fn search(&self, term: String, limit: Option<u32>) -> Result<SearchResults, Error> {
        self.call::<methods::CatalogSearch>(SearchParams { term, limit })
            .await
    }

    pub async fn album(&self, id: String) -> Result<AlbumDetail, Error> {
        self.call::<methods::CatalogAlbum>(IdParams { id }).await
    }

    pub async fn artist(&self, id: String) -> Result<ArtistDetail, Error> {
        self.call::<methods::CatalogArtist>(IdParams { id }).await
    }

    pub async fn set_mode(
        &self,
        repeat: Option<RepeatMode>,
        shuffle: Option<bool>,
    ) -> Result<PlayerStatus, Error> {
        self.call::<methods::SetMode>(SetModeParams { repeat, shuffle })
            .await
    }

    pub async fn library_songs(&self, query: LibraryQuery) -> Result<Page<Song>, Error> {
        self.call::<methods::LibrarySongs>(query).await
    }

    pub async fn library_albums(&self, query: LibraryQuery) -> Result<Page<Album>, Error> {
        self.call::<methods::LibraryAlbums>(query).await
    }

    pub async fn library_search(
        &self,
        term: String,
        limit: Option<u32>,
    ) -> Result<SearchResults, Error> {
        self.call::<methods::LibrarySearch>(SearchParams { term, limit })
            .await
    }

    pub async fn library_status(&self) -> Result<LibraryStatus, Error> {
        self.call::<methods::LibraryStatusGet>(Empty {}).await
    }

    pub async fn library_sync(&self) -> Result<LibraryStatus, Error> {
        self.call::<methods::LibrarySync>(Empty {}).await
    }

    pub async fn set_favourite(
        &self,
        uri: String,
        favourite: bool,
    ) -> Result<FavouriteResult, Error> {
        self.call::<methods::LibrarySetFavourite>(FavouriteParams { uri, favourite })
            .await
    }

    pub async fn library_artists(&self, query: LibraryQuery) -> Result<Page<Artist>, Error> {
        self.call::<methods::LibraryArtists>(query).await
    }

    pub async fn set_in_library(
        &self,
        uri: String,
        in_library: bool,
    ) -> Result<InLibraryResult, Error> {
        self.call::<methods::LibrarySetInLibrary>(InLibraryParams { uri, in_library })
            .await
    }

    pub async fn library_playlists(&self, page: PageParams) -> Result<Page<Playlist>, Error> {
        self.call::<methods::LibraryPlaylists>(page).await
    }

    pub async fn library_pins(&self) -> Result<Pins, Error> {
        self.call::<methods::LibraryPins>(Empty {}).await
    }

    pub async fn set_pinned(&self, uri: String, pinned: bool) -> Result<PinResult, Error> {
        self.call::<methods::LibrarySetPinned>(PinParams { uri, pinned })
            .await
    }

    pub async fn library_album(&self, id: String) -> Result<AlbumDetail, Error> {
        self.call::<methods::LibraryAlbum>(IdParams { id }).await
    }

    pub async fn library_artist(&self, id: String) -> Result<ArtistDetail, Error> {
        self.call::<methods::LibraryArtist>(IdParams { id }).await
    }

    pub async fn library_playlist(&self, id: String) -> Result<PlaylistDetail, Error> {
        self.call::<methods::LibraryPlaylist>(IdParams { id }).await
    }

    pub async fn status(&self) -> Result<PlayerStatus, Error> {
        self.call::<methods::Status>(Empty {}).await
    }

    pub async fn play(&self, id: Option<ItemId>) -> Result<PlayerStatus, Error> {
        self.call::<methods::Play>(PlayParams { id }).await
    }

    pub async fn pause(&self) -> Result<PlayerStatus, Error> {
        self.call::<methods::Pause>(Empty {}).await
    }

    pub async fn toggle(&self) -> Result<PlayerStatus, Error> {
        self.call::<methods::Toggle>(Empty {}).await
    }

    pub async fn stop(&self) -> Result<PlayerStatus, Error> {
        self.call::<methods::Stop>(Empty {}).await
    }

    pub async fn next(&self) -> Result<PlayerStatus, Error> {
        self.call::<methods::Next>(Empty {}).await
    }

    pub async fn previous(&self) -> Result<PlayerStatus, Error> {
        self.call::<methods::Previous>(Empty {}).await
    }

    pub async fn seek(&self, params: SeekParams) -> Result<PlayerStatus, Error> {
        self.call::<methods::Seek>(params).await
    }

    pub async fn set_volume(&self, volume: u8) -> Result<PlayerStatus, Error> {
        self.call::<methods::SetVolume>(VolumeParams { volume })
            .await
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn calls_time_out_and_forget_their_reply() {
        let dir = std::env::temp_dir().join(format!("amd-client-timeout-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("socket");
        let listener = std::os::unix::net::UnixListener::bind(&path).unwrap();
        futures_lite::future::block_on(async {
            let (client, connection) = connect(&path).await.unwrap();
            let _peer = listener.accept().unwrap();
            client.set_timeout(Duration::from_millis(50));
            let result = futures_lite::future::or(async { Some(client.ping().await) }, async {
                let _ = connection.await;
                None
            })
            .await;
            assert!(matches!(result, Some(Err(Error::Timeout))));
            assert!(client.shared.pending.lock().unwrap().is_empty());
        });
        let _ = std::fs::remove_dir_all(&dir);
    }
}
