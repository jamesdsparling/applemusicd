pub mod rpc;
pub mod schema;

use schemars::JsonSchema;
use serde::{Deserialize, Serialize, de::DeserializeOwned};

pub const PROTOCOL_VERSION: u32 = 0;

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
#[serde(rename_all = "snake_case")]
pub enum Topic {
    Player,
    Queue,
    Mixer,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum PlaybackState {
    Stopped,
    Loading,
    Playing,
    Paused,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct QueueItem {
    pub id: ItemId,
    pub uri: String,
    pub catalog_id: String,
    pub title: String,
    pub artist: String,
    pub album: Option<String>,
    pub duration_ms: Option<u64>,
    pub artwork_url: Option<String>,
    pub explicit: bool,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct QueueState {
    pub version: u64,
    pub items: Vec<QueueItem>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct QueueVersion {
    pub version: u64,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct PlayerStatus {
    pub state: PlaybackState,
    pub current_id: Option<ItemId>,
    pub position_ms: u64,
    pub duration_ms: Option<u64>,
    pub updated_at: u64,
    pub rate: f64,
    #[schemars(range(max = 100))]
    pub volume: u8,
    pub error: Option<String>,
    #[serde(default)]
    pub current: Option<QueueItem>,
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
    pub daemon: String,
    pub protocol: u32,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct SubscribeParams {
    pub topics: Vec<Topic>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct AddParams {
    pub uris: Vec<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub position: Option<u32>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct AddResult {
    pub ids: Vec<ItemId>,
    pub version: u64,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct RemoveParams {
    pub ids: Vec<ItemId>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct MoveParams {
    pub id: ItemId,
    pub to: u32,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct PlayParams {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub id: Option<ItemId>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(untagged, deny_unknown_fields)]
pub enum SeekParams {
    Absolute { position_ms: u64 },
    Relative { offset_ms: i64 },
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct VolumeParams {
    #[schemars(range(max = 100))]
    pub volume: u8,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct MixerState {
    #[schemars(range(max = 100))]
    pub volume: u8,
}

macro_rules! methods {
    ($($ty:ident = $name:literal : $params:ty => $result:ty;)*) => {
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

        pub(crate) fn for_each_method(mut f: impl FnMut(&'static str, &mut dyn FnMut(&mut schemars::SchemaGenerator) -> (schemars::Schema, schemars::Schema))) {
            $(
                f($name, &mut |g| (g.subschema_for::<$params>(), g.subschema_for::<$result>()));
            )*
        }
    };
}

macro_rules! notifications {
    ($($ty:ident = $name:literal : $params:ty;)*) => {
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

        pub(crate) fn for_each_notification(mut f: impl FnMut(&'static str, &mut dyn FnMut(&mut schemars::SchemaGenerator) -> schemars::Schema)) {
            $(
                f($name, &mut |g| g.subschema_for::<$params>());
            )*
        }
    };
}

methods! {
    Ping = "system.ping": Empty => Empty;
    Version = "system.version": Empty => VersionInfo;
    Subscribe = "system.subscribe": SubscribeParams => Empty;
    QueueGet = "queue.get": Empty => QueueState;
    QueueAdd = "queue.add": AddParams => AddResult;
    QueueRemove = "queue.remove": RemoveParams => QueueVersion;
    QueueMove = "queue.move": MoveParams => QueueVersion;
    QueueClear = "queue.clear": Empty => QueueVersion;
    Status = "player.status": Empty => PlayerStatus;
    Play = "player.play": PlayParams => PlayerStatus;
    Pause = "player.pause": Empty => PlayerStatus;
    Toggle = "player.toggle": Empty => PlayerStatus;
    Stop = "player.stop": Empty => PlayerStatus;
    Next = "player.next": Empty => PlayerStatus;
    Previous = "player.previous": Empty => PlayerStatus;
    Seek = "player.seek": SeekParams => PlayerStatus;
    SetVolume = "player.set_volume": VolumeParams => PlayerStatus;
}

notifications! {
    PlayerChanged = "player.changed": PlayerStatus;
    QueueChanged = "queue.changed": QueueVersion;
    MixerChanged = "mixer.changed": MixerState;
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
