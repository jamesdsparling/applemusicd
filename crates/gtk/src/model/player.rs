use std::cell::{Cell, RefCell};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use applemusicd_client::proto::{PlaybackState, PlayerStatus, RepeatMode};
use gtk::glib;
use gtk::prelude::*;
use gtk::subclass::prelude::*;

const TICK: Duration = Duration::from_millis(250);

mod imp {
    use super::*;

    #[derive(glib::Properties, Default)]
    #[properties(wrapper_type = super::Player)]
    pub struct Player {
        #[property(get)]
        pub connected: Cell<bool>,
        #[property(get)]
        pub incompatible: Cell<u32>,
        #[property(get)]
        pub playing: Cell<bool>,
        #[property(get)]
        pub loading: Cell<bool>,
        #[property(get)]
        pub active: Cell<bool>,
        #[property(get)]
        pub has_track: Cell<bool>,
        #[property(get)]
        pub current_id: Cell<u64>,
        #[property(get)]
        pub title: RefCell<String>,
        #[property(get)]
        pub artist: RefCell<String>,
        #[property(get)]
        pub album: RefCell<String>,
        #[property(get)]
        pub artwork_url: RefCell<String>,
        #[property(get)]
        pub position_ms: Cell<u64>,
        #[property(get)]
        pub duration_ms: Cell<u64>,
        #[property(get)]
        pub volume: Cell<u32>,
        #[property(get)]
        pub error: RefCell<String>,
        #[property(get)]
        pub repeat: RefCell<String>,
        #[property(get)]
        pub uri: RefCell<String>,
        #[property(get)]
        pub favourite: Cell<bool>,
        #[property(get)]
        pub in_library: Cell<bool>,
        #[property(get)]
        pub in_library_known: Cell<bool>,
        #[property(get)]
        pub shuffle: Cell<bool>,
        pub status: RefCell<Option<PlayerStatus>>,
        pub tick: RefCell<Option<glib::SourceId>>,
        pub unmuted_volume: Cell<u32>,
    }

    #[glib::object_subclass]
    impl ObjectSubclass for Player {
        const NAME: &'static str = "AmPlayer";
        type Type = super::Player;
    }

    #[glib::derived_properties]
    impl ObjectImpl for Player {}
}

glib::wrapper! {
    pub struct Player(ObjectSubclass<imp::Player>);
}

impl Default for Player {
    fn default() -> Self {
        glib::Object::new()
    }
}

macro_rules! update {
    ($self:ident, $field:ident, $notify:ident, $value:expr) => {{
        let value = $value;
        let imp = $self.imp();
        if imp.$field.replace(value.clone()) != value {
            $self.$notify();
        }
    }};
}

pub fn repeat_name(mode: RepeatMode) -> &'static str {
    match mode {
        RepeatMode::Off => "off",
        RepeatMode::One => "one",
        RepeatMode::All => "all",
    }
}

pub fn next_repeat(mode: &str) -> RepeatMode {
    match mode {
        "off" | "" => RepeatMode::All,
        "all" => RepeatMode::One,
        _ => RepeatMode::Off,
    }
}

pub fn now_ms() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |d| d.as_millis() as u64)
}

impl Player {
    pub fn set_connected(&self, connected: bool) {
        update!(self, connected, notify_connected, connected);
        if !connected {
            self.stop_tick();
            self.imp().status.replace(None);
        }
    }

    pub fn set_incompatible(&self, protocol: u32) {
        update!(self, incompatible, notify_incompatible, protocol);
    }

    pub fn status(&self) -> Option<PlayerStatus> {
        self.imp().status.borrow().clone()
    }

    pub fn apply(&self, s: PlayerStatus) {
        if self
            .imp()
            .status
            .borrow()
            .as_ref()
            .is_some_and(|old| old.updated_at > s.updated_at)
        {
            return;
        }
        let item = s.current.as_ref().map(|i| &i.song);
        update!(
            self,
            playing,
            notify_playing,
            s.state == PlaybackState::Playing
        );
        update!(
            self,
            loading,
            notify_loading,
            s.state == PlaybackState::Loading
        );
        update!(
            self,
            active,
            notify_active,
            s.state != PlaybackState::Stopped
        );
        update!(self, has_track, notify_has_track, item.is_some());
        update!(
            self,
            current_id,
            notify_current_id,
            s.current_id.unwrap_or(0)
        );
        update!(
            self,
            title,
            notify_title,
            item.map(|i| i.title.clone()).unwrap_or_default()
        );
        update!(
            self,
            uri,
            notify_uri,
            item.map(|i| i.uri.clone()).unwrap_or_default()
        );
        update!(
            self,
            favourite,
            notify_favourite,
            item.and_then(|i| i.favourite).unwrap_or(false)
        );
        update!(
            self,
            in_library,
            notify_in_library,
            item.and_then(|i| i.in_library).unwrap_or(false)
        );
        update!(
            self,
            in_library_known,
            notify_in_library_known,
            item.is_some_and(|i| i.in_library.is_some())
        );
        update!(
            self,
            artist,
            notify_artist,
            item.map(|i| i.artist.clone()).unwrap_or_default()
        );
        update!(
            self,
            album,
            notify_album,
            item.and_then(|i| i.album.clone()).unwrap_or_default()
        );
        update!(
            self,
            artwork_url,
            notify_artwork_url,
            item.and_then(|i| i.artwork_url.clone()).unwrap_or_default()
        );
        update!(
            self,
            duration_ms,
            notify_duration_ms,
            s.duration_ms.unwrap_or(0)
        );
        update!(
            self,
            error,
            notify_error,
            s.error.clone().unwrap_or_default()
        );
        update!(
            self,
            repeat,
            notify_repeat,
            repeat_name(s.repeat).to_string()
        );
        update!(self, shuffle, notify_shuffle, s.shuffle);
        self.set_volume(s.volume.into());
        let ticking = s.rate > 0.0;
        self.imp().status.replace(Some(s));
        self.refresh_position();
        if ticking {
            self.start_tick();
        } else {
            self.stop_tick();
        }
    }

    pub fn set_volume(&self, volume: u32) {
        if volume > 0 {
            self.imp().unmuted_volume.set(volume);
        }
        update!(self, volume, notify_volume, volume);
    }

    pub fn unmuted_volume(&self) -> u32 {
        match self.imp().unmuted_volume.get() {
            0 => 100,
            v => v,
        }
    }

    fn refresh_position(&self) {
        let pos = self
            .imp()
            .status
            .borrow()
            .as_ref()
            .map_or(0, |s| s.position_at(now_ms()));
        update!(self, position_ms, notify_position_ms, pos);
    }

    fn start_tick(&self) {
        if self.imp().tick.borrow().is_some() {
            return;
        }
        let this = self.downgrade();
        let id = glib::timeout_add_local(TICK, move || {
            let Some(this) = this.upgrade() else {
                return glib::ControlFlow::Break;
            };
            this.refresh_position();
            glib::ControlFlow::Continue
        });
        self.imp().tick.replace(Some(id));
    }

    fn stop_tick(&self) {
        if let Some(id) = self.imp().tick.take() {
            id.remove();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn status(updated_at: u64, state: PlaybackState, volume: u8) -> PlayerStatus {
        PlayerStatus {
            state,
            current_id: Some(1),
            position_ms: 1000,
            duration_ms: Some(5000),
            updated_at,
            rate: 0.0,
            volume,
            error: None,
            current: None,
            repeat: RepeatMode::All,
            shuffle: true,
        }
    }

    #[test]
    fn applies_status_and_ignores_stale_updates() {
        let p = Player::default();
        p.apply(status(10, PlaybackState::Paused, 40));
        assert!(p.active());
        assert!(!p.playing());
        assert_eq!(p.volume(), 40);
        assert_eq!(p.position_ms(), 1000);
        assert_eq!(p.repeat(), "all");
        assert!(p.shuffle());
        p.apply(status(5, PlaybackState::Stopped, 10));
        assert!(p.active());
        assert_eq!(p.volume(), 40);
        p.set_volume(0);
        assert_eq!(p.unmuted_volume(), 40);
        p.set_connected(false);
        assert!(p.status().is_none());
    }

    #[test]
    fn repeat_cycles_off_all_one() {
        assert_eq!(next_repeat("off"), RepeatMode::All);
        assert_eq!(next_repeat(repeat_name(RepeatMode::All)), RepeatMode::One);
        assert_eq!(next_repeat("one"), RepeatMode::Off);
    }
}
