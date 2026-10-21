pub mod rpc;
pub mod schema;
pub mod uri;

use schemars::JsonSchema;
use serde::{Deserialize, Serialize, de::DeserializeOwned};

pub const PROTOCOL_VERSION: u32 = 1;

pub type ItemId = u64;

pub trait Method {
    const NAME: &'static str;
    type Params: Serialize + DeserializeOwned + JsonSchema;
    type Result: Serialize + DeserializeOwned + JsonSchema;
}

pub trait Notification {
    const NAME: &'static str;
    type Params: Serialize + DeserializeOwned + JsonSchema;
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct Empty {}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, JsonSchema)]
#[schemars(
    description = "Notification topic: player (player.changed), queue (queue.changed), mixer (mixer.changed), library (library.changed)."
)]
#[serde(rename_all = "snake_case")]
pub enum Topic {
    Player,
    Queue,
    Mixer,
    Library,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum PlaybackState {
    Stopped,
    Loading,
    Playing,
    Paused,
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[schemars(
    description = "off: stop after the last item; one: repeat the current item when it ends; all: wrap from the last item to the first."
)]
#[serde(rename_all = "snake_case")]
pub enum RepeatMode {
    #[default]
    Off,
    One,
    All,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct Song {
    #[schemars(
        description = "URI to play or queue: am:song:<catalog id>, or am:library-song:<library id> for library songs with no catalog match."
    )]
    pub uri: String,
    pub catalog_id: Option<String>,
    #[schemars(description = "Library song id (i.…) when the song is in the user's library.")]
    pub library_id: Option<String>,
    pub title: String,
    pub artist: String,
    pub album: Option<String>,
    #[schemars(
        description = "URI of the song's album page (am:album:… or am:library-album:…), when known."
    )]
    pub album_uri: Option<String>,
    #[schemars(
        description = "URI of the song's artist page (am:artist:… or am:library-artist:…), when known."
    )]
    pub artist_uri: Option<String>,
    #[serde(default)]
    #[schemars(
        description = "Catalog id of the song's album when album_uri is a library album that has a catalog match."
    )]
    pub album_catalog_id: Option<String>,
    #[serde(default)]
    #[schemars(
        description = "Catalog id of the song's artist when artist_uri is a library artist that has a catalog match."
    )]
    pub artist_catalog_id: Option<String>,
    #[schemars(
        description = "Track length from the catalog in milliseconds; may differ slightly from the length the player reports."
    )]
    pub duration_ms: Option<u64>,
    #[schemars(
        description = "Artwork URL; a template where {w} and {h} are the wanted pixel size, or a plain URL for uploaded songs."
    )]
    pub artwork_url: Option<String>,
    #[schemars(description = "True when the catalog marks the track explicit.")]
    pub explicit: bool,
    pub track_number: Option<u32>,
    pub disc_number: Option<u32>,
    #[serde(default)]
    #[schemars(description = "Whether the user favourited the song, when known.")]
    pub favourite: Option<bool>,
    #[serde(default)]
    #[schemars(description = "Whether the song is in the user's library, when known.")]
    pub in_library: Option<bool>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct QueueItem {
    #[schemars(
        description = "Queue item id; stable for the item's lifetime and never reused, even after the item is removed."
    )]
    pub id: ItemId,
    #[serde(flatten)]
    pub song: Song,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct QueueState {
    #[schemars(description = "Queue version; increases by one on every queue change.")]
    pub version: u64,
    pub items: Vec<QueueItem>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct QueueVersion {
    #[schemars(
        description = "Queue version after the change; fetch queue.get to see the new contents."
    )]
    pub version: u64,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct PlayerStatus {
    #[schemars(description = "Player state; loading covers buffering and track loads.")]
    pub state: PlaybackState,
    #[schemars(
        description = "Queue item id at the cursor; set while stopped too, so play resumes from it."
    )]
    pub current_id: Option<ItemId>,
    #[schemars(description = "Playback position in milliseconds at updated_at.")]
    pub position_ms: u64,
    #[schemars(description = "Length of the current track in milliseconds, when known.")]
    pub duration_ms: Option<u64>,
    #[schemars(description = "Unix time in milliseconds when position_ms was sampled.")]
    pub updated_at: u64,
    #[schemars(
        description = "Position advance per wall-clock millisecond: 1 while playing, 0 otherwise. Current position = position_ms + (now - updated_at) * rate, capped at duration_ms."
    )]
    pub rate: f64,
    #[schemars(range(max = 100))]
    #[schemars(description = "Volume, 0 to 100.")]
    pub volume: u8,
    #[schemars(description = "Last playback error; cleared when the user starts a track.")]
    pub error: Option<String>,
    #[serde(default)]
    #[schemars(description = "The queue item at the cursor, or null.")]
    pub current: Option<QueueItem>,
    #[serde(default)]
    pub repeat: RepeatMode,
    #[serde(default)]
    #[schemars(
        description = "True while the items after the current one are in shuffled order; turning it off restores the original order."
    )]
    pub shuffle: bool,
}

impl PlayerStatus {
    pub fn position_at(&self, now_ms: u64) -> u64 {
        let elapsed = now_ms.saturating_sub(self.updated_at) as f64 * self.rate;
        let pos = self.position_ms + elapsed as u64;
        self.duration_ms.map_or(pos, |d| pos.min(d))
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct VersionInfo {
    #[schemars(description = "Daemon version string.")]
    pub daemon: String,
    #[schemars(description = "Protocol version; changes when the API changes incompatibly.")]
    pub protocol: u32,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct SubscribeParams {
    #[schemars(
        description = "Topics to receive notifications for; replaces any earlier subscription on this connection."
    )]
    pub topics: Vec<Topic>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum InsertPoint {
    Next,
    End,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[schemars(
    description = "Where to insert: next (right after the current item, or at the front when there is none), end, or a 0-based queue position."
)]
#[serde(untagged)]
pub enum InsertAt {
    Point(InsertPoint),
    Index(u32),
}

impl InsertAt {
    pub const NEXT: InsertAt = InsertAt::Point(InsertPoint::Next);
    pub const END: InsertAt = InsertAt::Point(InsertPoint::End);
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct AddParams {
    #[schemars(
        description = "Song, album or library playlist URIs (am:song:<id>, am:album:<id>, am:library-playlist:<id>); albums and playlists expand to their tracks."
    )]
    pub uris: Vec<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[schemars(description = "Insert point; appends when omitted.")]
    pub at: Option<InsertAt>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct AddResult {
    #[schemars(description = "Queue item ids of the added songs, in order.")]
    pub ids: Vec<ItemId>,
    pub version: u64,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct RemoveParams {
    #[schemars(
        description = "Queue item ids to remove; fails without changes if any id is unknown."
    )]
    pub ids: Vec<ItemId>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct MoveParams {
    #[schemars(description = "Queue item id to move.")]
    pub id: ItemId,
    #[schemars(
        description = "Target position, 0-based, in the queue after the item is taken out."
    )]
    pub to: u32,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct PlayParams {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[schemars(
        description = "Queue item id to start; resumes or starts at the cursor when omitted."
    )]
    pub id: Option<ItemId>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[schemars(
    description = "Seek to position_ms, or by offset_ms relative to the current position; clamped to the track."
)]
#[serde(untagged, deny_unknown_fields)]
pub enum SeekParams {
    Absolute { position_ms: u64 },
    Relative { offset_ms: i64 },
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct VolumeParams {
    #[schemars(range(max = 100))]
    #[schemars(description = "Volume, 0 to 100.")]
    pub volume: u8,
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct SetModeParams {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub repeat: Option<RepeatMode>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[schemars(
        description = "Shuffle the items after the current one, or restore their original order."
    )]
    pub shuffle: Option<bool>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct MixerState {
    #[schemars(range(max = 100))]
    #[schemars(description = "Volume, 0 to 100.")]
    pub volume: u8,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct SetParams {
    #[schemars(
        description = "Song, album or library playlist URIs (am:song:<id>, am:album:<id>, am:library-playlist:<id>); albums and playlists expand to their tracks."
    )]
    pub uris: Vec<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[schemars(description = "Index into the expanded songs to start playing; 0 when omitted.")]
    pub play_index: Option<u32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[schemars(
        description = "Set shuffle before replacing the queue. When true and play_index is omitted, playback starts at a random song."
    )]
    pub shuffle: Option<bool>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct SearchParams {
    #[schemars(description = "Search text.", length(min = 1))]
    pub term: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[schemars(
        description = "Results per kind, 1 to 25; 10 when omitted.",
        range(min = 1, max = 25)
    )]
    pub limit: Option<u32>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct IdParams {
    #[schemars(description = "Apple Music catalog id.")]
    pub id: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct Album {
    #[schemars(
        description = "Album URI: am:album:<catalog id> or am:library-album:<library id>; queueing it adds its tracks."
    )]
    pub uri: String,
    pub catalog_id: Option<String>,
    pub library_id: Option<String>,
    pub title: String,
    pub artist: String,
    #[schemars(description = "URI of the album's artist page, when known.")]
    pub artist_uri: Option<String>,
    #[schemars(
        description = "Artwork URL template; replace {w} and {h} with the wanted pixel size."
    )]
    pub artwork_url: Option<String>,
    #[schemars(
        description = "Release date as YYYY-MM-DD, or just YYYY when that is all the catalog knows."
    )]
    pub release_date: Option<String>,
    pub track_count: Option<u32>,
    pub explicit: bool,
    #[serde(default)]
    #[schemars(description = "Whether the user explicitly favourited the album, when known.")]
    pub favourite: Option<bool>,
    #[serde(default)]
    #[schemars(
        description = "When the album was added to the library (RFC 3339), for library albums."
    )]
    pub date_added: Option<String>,
    #[serde(default)]
    #[schemars(description = "Whether the album is in the user's library, when known.")]
    pub in_library: Option<bool>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct Artist {
    #[schemars(
        description = "Artist URI: am:artist:<catalog id> or am:library-artist:<library id>."
    )]
    pub uri: String,
    pub catalog_id: Option<String>,
    pub library_id: Option<String>,
    pub name: String,
    #[schemars(
        description = "Artwork URL template; replace {w} and {h} with the wanted pixel size."
    )]
    pub artwork_url: Option<String>,
    #[serde(default)]
    #[schemars(description = "Whether the user favourited the artist, when known.")]
    pub favourite: Option<bool>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct SearchResults {
    pub songs: Vec<Song>,
    pub albums: Vec<Album>,
    pub artists: Vec<Artist>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct AlbumDetail {
    pub album: Album,
    #[schemars(description = "Playable tracks in disc and track order.")]
    pub tracks: Vec<Song>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct ArtistDetail {
    pub artist: Artist,
    #[schemars(description = "The artist's albums, newest first.")]
    pub albums: Vec<Album>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    #[schemars(
        description = "The artist's songs in the library, by album then track; only set by library.artist."
    )]
    pub songs: Vec<Song>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    #[schemars(
        description = "The artist's most popular songs, most popular first; only set by catalog.artist."
    )]
    pub top_songs: Vec<Song>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    #[schemars(
        description = "Apple Music's essential albums for the artist; only set by catalog.artist."
    )]
    pub essential_albums: Vec<Album>,
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct PageParams {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[schemars(description = "Offset of the first item; 0 when omitted.")]
    pub offset: Option<u32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[schemars(
        description = "Page size, 1 to 500; 50 when omitted.",
        range(min = 1, max = 500)
    )]
    pub limit: Option<u32>,
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum LibrarySort {
    #[default]
    Title,
    Artist,
    AddedNewest,
    AddedOldest,
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct LibraryQuery {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[schemars(description = "Offset of the first item; 0 when omitted.")]
    pub offset: Option<u32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[schemars(
        description = "Page size, 1 to 500; 50 when omitted.",
        range(min = 1, max = 500)
    )]
    pub limit: Option<u32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[schemars(description = "Sort order; title when omitted.")]
    pub sort: Option<LibrarySort>,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    #[schemars(description = "Only items the user explicitly favourited.")]
    pub favourites_only: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum SyncState {
    Idle,
    Syncing,
    SignedOut,
    Error,
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct LibraryCounts {
    pub songs: u32,
    pub albums: u32,
    pub artists: u32,
    pub playlists: u32,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct LibraryStatus {
    pub state: SyncState,
    #[schemars(
        description = "When the local library copy was last brought up to date (RFC 3339), or null before the first sync."
    )]
    pub synced_at: Option<String>,
    #[schemars(description = "Why the last sync failed, when state is error.")]
    pub error: Option<String>,
    pub counts: LibraryCounts,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct LibraryChanged {
    #[schemars(
        description = "Which collections changed: songs, albums, artists, playlists, pins. Empty for a status-only change."
    )]
    pub kinds: Vec<String>,
    pub status: LibraryStatus,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct InLibraryParams {
    #[schemars(
        description = "Song or album URI (am:song:, am:library-song:, am:album:, am:library-album:)."
    )]
    pub uri: String,
    pub in_library: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct InLibraryResult {
    pub uri: String,
    pub in_library: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct FavouriteParams {
    #[schemars(
        description = "Song, album or artist URI (am:song:, am:library-song:, am:album:, am:library-album:, am:artist:, am:library-artist:)."
    )]
    pub uri: String,
    pub favourite: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct FavouriteResult {
    pub uri: String,
    pub favourite: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[schemars(rename = "{T}Page")]
pub struct Page<T> {
    #[schemars(
        description = "Items in this page; library items with no catalog match are left out, so a page can be shorter than the limit."
    )]
    pub items: Vec<T>,
    #[schemars(description = "Offset to request the next page with, or null after the last page.")]
    pub next: Option<u32>,
    #[schemars(description = "Total number of library items, when known.")]
    pub total: Option<u32>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct Playlist {
    #[schemars(description = "Playlist URI: am:library-playlist:<library id>.")]
    pub uri: String,
    #[schemars(description = "Library playlist id.")]
    pub id: String,
    pub name: String,
    pub description: Option<String>,
    #[schemars(
        description = "Artwork URL template; replace {w} and {h} with the wanted pixel size."
    )]
    pub artwork_url: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct PlaylistDetail {
    pub playlist: Playlist,
    #[schemars(
        description = "Playable tracks in playlist order; tracks with no catalog match are left out."
    )]
    pub tracks: Vec<Song>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct PinnedItem {
    #[schemars(
        description = "URI of the pinned item: am:library-album:, am:library-artist: or am:library-playlist:."
    )]
    pub uri: String,
    #[schemars(description = "What was pinned: album, artist or playlist.")]
    pub kind: String,
    pub title: String,
    #[schemars(description = "Artist name for an album; empty otherwise.")]
    pub subtitle: String,
    #[schemars(
        description = "Artwork URL template; replace {w} and {h} with the wanted pixel size."
    )]
    pub artwork_url: Option<String>,
    #[schemars(
        description = "What Apple Music does when the pin is opened: drillIn, play or shuffle."
    )]
    pub action: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct Pins {
    #[schemars(description = "Pinned items in Apple Music order.")]
    pub items: Vec<PinnedItem>,
    #[schemars(description = "How many items Apple Music lets the user pin.")]
    pub limit: u32,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct PinParams {
    #[schemars(description = "Library album, artist or playlist URI.")]
    pub uri: String,
    pub pinned: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct PinResult {
    pub uri: String,
    pub pinned: bool,
}

macro_rules! methods {
    ($($ty:ident = $name:literal : $params:ty => $result:ty, $desc:literal;)*) => {
        pub mod methods {
            use super::*;
            $(
                pub enum $ty {}
                impl Method for $ty {
                    const NAME: &'static str = $name;
                    type Params = $params;
                    type Result = $result;
                }
            )*
        }

        pub(crate) fn for_each_method(mut f: impl FnMut(&'static str, &'static str, &mut dyn FnMut(&mut schemars::SchemaGenerator) -> (schemars::Schema, schemars::Schema))) {
            $(
                f($name, $desc, &mut |g| (g.subschema_for::<$params>(), g.subschema_for::<$result>()));
            )*
        }
    };
}

macro_rules! notifications {
    ($($ty:ident = $name:literal : $params:ty, $desc:literal;)*) => {
        pub mod notifications {
            use super::*;
            $(
                pub enum $ty {}
                impl Notification for $ty {
                    const NAME: &'static str = $name;
                    type Params = $params;
                }
            )*
        }

        pub(crate) fn for_each_notification(mut f: impl FnMut(&'static str, &'static str, &mut dyn FnMut(&mut schemars::SchemaGenerator) -> schemars::Schema)) {
            $(
                f($name, $desc, &mut |g| g.subschema_for::<$params>());
            )*
        }
    };
}

methods! {
    Ping = "system.ping": Empty => Empty, "Check the daemon is reachable.";
    Version = "system.version": Empty => VersionInfo, "Daemon and protocol versions.";
    Subscribe = "system.subscribe": SubscribeParams => Empty, "Choose which notification topics this connection receives; none by default.";
    QueueGet = "queue.get": Empty => QueueState, "The whole queue and its version.";
    QueueAdd = "queue.add": AddParams => AddResult, "Look up songs in the catalog and add them to the queue.";
    QueueRemove = "queue.remove": RemoveParams => QueueVersion, "Remove queue items; removing the playing item plays the next one.";
    QueueMove = "queue.move": MoveParams => QueueVersion, "Move a queue item to a new position.";
    QueueClear = "queue.clear": Empty => QueueVersion, "Remove every queue item and stop playback.";
    QueueSet = "queue.set": SetParams => PlayerStatus, "Replace the queue with the given songs and start playing at play_index.";
    CatalogSearch = "catalog.search": SearchParams => SearchResults, "Search the Apple Music catalog for songs, albums and artists.";
    CatalogAlbum = "catalog.album": IdParams => AlbumDetail, "An album and its tracks.";
    CatalogArtist = "catalog.artist": IdParams => ArtistDetail, "An artist and their albums.";
    LibrarySongs = "library.songs": LibraryQuery => Page<Song>, "Songs in the local copy of the user's library.";
    LibraryAlbums = "library.albums": LibraryQuery => Page<Album>, "Albums in the local copy of the user's library.";
    LibraryArtists = "library.artists": LibraryQuery => Page<Artist>, "Artists in the local copy of the user's library, by name; sort is ignored.";
    LibraryPlaylists = "library.playlists": PageParams => Page<Playlist>, "Playlists in the local copy of the user's library, in Apple Music order.";
    LibrarySearch = "library.search": SearchParams => SearchResults, "Search the local copy of the user's library.";
    LibraryStatusGet = "library.status": Empty => LibraryStatus, "State of the local library copy.";
    LibrarySync = "library.sync": Empty => LibraryStatus, "Start a full library sync now; returns immediately.";
    LibrarySetFavourite = "library.set_favourite": FavouriteParams => FavouriteResult, "Favourite or unfavourite a song, album or artist.";
    LibrarySetInLibrary = "library.set_in_library": InLibraryParams => InLibraryResult, "Add a song or album to the library, or remove it.";
    LibraryAlbum = "library.album": IdParams => AlbumDetail, "A library album and the tracks of it that are in the library.";
    LibraryArtist = "library.artist": IdParams => ArtistDetail, "A library artist and their albums in the library.";
    LibraryPlaylist = "library.playlist": IdParams => PlaylistDetail, "A library playlist and its tracks.";
    LibraryPins = "library.pins": Empty => Pins, "The items pinned in Apple Music.";
    LibrarySetPinned = "library.set_pinned": PinParams => PinResult, "Pin or unpin a library album, artist or playlist; Apple Music allows 6 pins and fails with an upstream error beyond that.";
    Status = "player.status": Empty => PlayerStatus, "Current player status.";
    Play = "player.play": PlayParams => PlayerStatus, "Start an item, resume when paused, or start at the cursor when stopped.";
    Pause = "player.pause": Empty => PlayerStatus, "Pause playback.";
    Toggle = "player.toggle": Empty => PlayerStatus, "Pause when playing, otherwise play.";
    Stop = "player.stop": Empty => PlayerStatus, "Stop playback and keep the cursor.";
    Next = "player.next": Empty => PlayerStatus, "Go to the next item; stops at the end of the queue.";
    Previous = "player.previous": Empty => PlayerStatus, "Restart the track when more than 3 s in, otherwise go to the previous item.";
    Seek = "player.seek": SeekParams => PlayerStatus, "Seek within the current track.";
    SetVolume = "player.set_volume": VolumeParams => PlayerStatus, "Set the volume.";
    SetMode = "player.set_mode": SetModeParams => PlayerStatus, "Change the repeat mode and/or shuffle; omitted fields are left unchanged.";
}

notifications! {
    PlayerChanged = "player.changed": PlayerStatus, "Player state, cursor, track, volume, error, repeat or shuffle changed, or the position jumped.";
    QueueChanged = "queue.changed": QueueVersion, "The queue changed.";
    MixerChanged = "mixer.changed": MixerState, "The volume changed.";
    LibraryChangedNote = "library.changed": LibraryChanged, "The local library copy changed or its sync state changed.";
}

pub mod error_codes {
    pub const PARSE_ERROR: i32 = -32700;
    pub const INVALID_REQUEST: i32 = -32600;
    pub const METHOD_NOT_FOUND: i32 = -32601;
    pub const INVALID_PARAMS: i32 = -32602;
    pub const INTERNAL_ERROR: i32 = -32603;
    pub const NOT_FOUND: i32 = -32001;
    pub const NOT_AUTHORIZED: i32 = -32002;
    pub const UPSTREAM: i32 = -32003;
    pub const PLAYBACK: i32 = -32004;
}
