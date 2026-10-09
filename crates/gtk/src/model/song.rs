use std::cell::{Cell, RefCell};

use applemusicd_client::proto::{self, QueueItem};
use gtk::glib;
use gtk::prelude::*;
use gtk::subclass::prelude::*;

mod imp {
    use super::*;

    #[derive(glib::Properties, Default)]
    #[properties(wrapper_type = super::Song)]
    pub struct Song {
        #[property(get)]
        pub id: Cell<u64>,
        #[property(get)]
        pub uri: RefCell<String>,
        #[property(get)]
        pub title: RefCell<String>,
        #[property(get)]
        pub artist: RefCell<String>,
        #[property(get)]
        pub album: RefCell<String>,
        #[property(get)]
        pub duration_ms: Cell<u64>,
        #[property(get)]
        pub artwork_url: RefCell<String>,
        #[property(get)]
        pub explicit: Cell<bool>,
        #[property(get)]
        pub track_number: Cell<u32>,
        #[property(get)]
        pub disc_number: Cell<u32>,
        #[property(get)]
        pub album_id: RefCell<String>,
        #[property(get, set)]
        pub current: Cell<bool>,
    }

    #[glib::object_subclass]
    impl ObjectSubclass for Song {
        const NAME: &'static str = "AmSong";
        type Type = super::Song;
    }

    #[glib::derived_properties]
    impl ObjectImpl for Song {}
}

glib::wrapper! {
    pub struct Song(ObjectSubclass<imp::Song>);
}

pub struct SongData {
    pub id: u64,
    pub uri: String,
    pub title: String,
    pub artist: String,
    pub album: Option<String>,
    pub duration_ms: Option<u64>,
    pub artwork_url: Option<String>,
    pub explicit: bool,
    pub track_number: Option<u32>,
    pub disc_number: Option<u32>,
    pub album_id: Option<String>,
}

impl Song {
    pub fn new(d: SongData) -> Self {
        let song: Self = glib::Object::new();
        let imp = song.imp();
        imp.id.set(d.id);
        imp.uri.replace(d.uri);
        imp.title.replace(d.title);
        imp.artist.replace(d.artist);
        imp.album.replace(d.album.unwrap_or_default());
        imp.duration_ms.set(d.duration_ms.unwrap_or(0));
        imp.artwork_url.replace(d.artwork_url.unwrap_or_default());
        imp.explicit.set(d.explicit);
        imp.track_number.set(d.track_number.unwrap_or(0));
        imp.disc_number.set(d.disc_number.unwrap_or(0));
        imp.album_id.replace(d.album_id.unwrap_or_default());
        song
    }

    pub fn from_queue_item(item: &QueueItem) -> Self {
        Self::new(SongData {
            id: item.id,
            uri: item.uri.clone(),
            title: item.title.clone(),
            artist: item.artist.clone(),
            album: item.album.clone(),
            duration_ms: item.duration_ms,
            artwork_url: item.artwork_url.clone(),
            explicit: item.explicit,
            track_number: None,
            disc_number: None,
            album_id: None,
        })
    }

    pub fn from_catalog(s: &proto::Song) -> Self {
        Self::new(SongData {
            id: 0,
            uri: s.uri.clone(),
            title: s.title.clone(),
            artist: s.artist.clone(),
            album: s.album.clone(),
            duration_ms: s.duration_ms,
            artwork_url: s.artwork_url.clone(),
            explicit: s.explicit,
            track_number: s.track_number,
            disc_number: s.disc_number,
            album_id: s.album_id.clone(),
        })
    }
}
