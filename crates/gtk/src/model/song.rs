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
        pub album_uri: RefCell<String>,
        #[property(get)]
        pub artist_uri: RefCell<String>,
        #[property(get)]
        pub album_catalog_id: RefCell<String>,
        #[property(get)]
        pub artist_catalog_id: RefCell<String>,
        #[property(get, set)]
        pub current: Cell<bool>,
        #[property(get, set)]
        pub favourite: Cell<bool>,
        #[property(get)]
        pub in_library: Cell<bool>,
        #[property(get)]
        pub in_library_known: Cell<bool>,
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

impl Song {
    pub fn from_proto(id: u64, s: &proto::Song) -> Self {
        let song: Self = glib::Object::new();
        let imp = song.imp();
        imp.id.set(id);
        imp.uri.replace(s.uri.clone());
        imp.title.replace(s.title.clone());
        imp.artist.replace(s.artist.clone());
        imp.album.replace(s.album.clone().unwrap_or_default());
        imp.duration_ms.set(s.duration_ms.unwrap_or(0));
        imp.artwork_url
            .replace(s.artwork_url.clone().unwrap_or_default());
        imp.explicit.set(s.explicit);
        imp.track_number.set(s.track_number.unwrap_or(0));
        imp.disc_number.set(s.disc_number.unwrap_or(0));
        imp.album_uri
            .replace(s.album_uri.clone().unwrap_or_default());
        imp.artist_uri
            .replace(s.artist_uri.clone().unwrap_or_default());
        imp.album_catalog_id
            .replace(s.album_catalog_id.clone().unwrap_or_default());
        imp.artist_catalog_id
            .replace(s.artist_catalog_id.clone().unwrap_or_default());
        imp.favourite.set(s.favourite.unwrap_or(false));
        imp.in_library.set(s.in_library.unwrap_or(false));
        imp.in_library_known.set(s.in_library.is_some());
        super::live::register_song(&song);
        song
    }

    pub fn set_library_state(&self, in_library: Option<bool>) {
        let imp = self.imp();
        let known = in_library.is_some();
        let value = in_library.unwrap_or(false);
        if imp.in_library.replace(value) != value {
            self.notify_in_library();
        }
        if imp.in_library_known.replace(known) != known {
            self.notify_in_library_known();
        }
    }

    pub fn update_state(&self, s: &proto::Song) {
        let favourite = s.favourite.unwrap_or(false);
        if self.favourite() != favourite {
            self.set_favourite(favourite);
        }
        self.set_library_state(s.in_library);
    }

    pub fn from_queue_item(item: &QueueItem) -> Self {
        Self::from_proto(item.id, &item.song)
    }

    pub fn from_catalog(s: &proto::Song) -> Self {
        Self::from_proto(0, s)
    }
}
