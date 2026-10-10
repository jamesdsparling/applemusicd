use std::cell::RefCell;
use std::collections::HashMap;

use gtk::glib;
use gtk::prelude::*;

use super::{Item, Song};

const MIN_PRUNE: usize = 4096;

struct Registry<T: ObjectType> {
    objects: HashMap<String, Vec<glib::WeakRef<T>>>,
    inserts: usize,
    prune_at: usize,
}

impl<T: ObjectType> Default for Registry<T> {
    fn default() -> Self {
        Self {
            objects: HashMap::new(),
            inserts: 0,
            prune_at: MIN_PRUNE,
        }
    }
}

impl<T: ObjectType> Registry<T> {
    fn register(&mut self, uri: &str, object: &T) {
        if uri.is_empty() {
            return;
        }
        self.inserts += 1;
        if self.inserts >= self.prune_at {
            self.prune();
        }
        self.objects
            .entry(uri.to_string())
            .or_default()
            .push(object.downgrade());
    }

    fn prune(&mut self) {
        self.objects.retain(|_, refs| {
            refs.retain(|r| r.upgrade().is_some());
            !refs.is_empty()
        });
        let live: usize = self.objects.values().map(Vec::len).sum();
        self.inserts = 0;
        self.prune_at = MIN_PRUNE.max(live * 2);
    }

    fn live(&mut self, uri: &str) -> Vec<T> {
        let Some(refs) = self.objects.get_mut(uri) else {
            return Vec::new();
        };
        refs.retain(|r| r.upgrade().is_some());
        let live: Vec<T> = refs.iter().filter_map(|r| r.upgrade()).collect();
        if live.is_empty() {
            self.objects.remove(uri);
        }
        live
    }
}

#[derive(Default)]
struct Live {
    songs: Registry<Song>,
    items: Registry<Item>,
}

thread_local! {
    static LIVE: RefCell<Live> = RefCell::default();
}

pub(super) fn register_song(song: &Song) {
    let uri = song.uri();
    LIVE.with_borrow_mut(|l| l.songs.register(&uri, song));
}

pub(super) fn register_item(item: &Item) {
    let uri = item.uri();
    LIVE.with_borrow_mut(|l| l.items.register(&uri, item));
}

fn live(uri: &str) -> (Vec<Song>, Vec<Item>) {
    LIVE.with_borrow_mut(|l| (l.songs.live(uri), l.items.live(uri)))
}

pub fn set_favourite(uri: &str, favourite: bool) {
    let (songs, items) = live(uri);
    for song in songs {
        if song.favourite() != favourite {
            song.set_favourite(favourite);
        }
    }
    for item in items {
        if item.favourite() != favourite {
            item.set_favourite(favourite);
        }
    }
}

pub fn set_in_library(uri: &str, in_library: bool) {
    let (songs, items) = live(uri);
    for song in songs {
        song.set_library_state(Some(in_library));
    }
    for item in items {
        if !item.in_library_known() {
            item.set_in_library_known(true);
        }
        if item.in_library() != in_library {
            item.set_in_library(in_library);
        }
    }
}

#[cfg(test)]
mod tests {
    use applemusicd_client::proto;

    use super::*;

    fn song(uri: &str) -> Song {
        Song::from_catalog(&proto::Song {
            uri: uri.into(),
            catalog_id: None,
            library_id: None,
            title: String::new(),
            artist: String::new(),
            album: None,
            album_uri: None,
            artist_uri: None,
            album_catalog_id: None,
            artist_catalog_id: None,
            duration_ms: None,
            artwork_url: None,
            explicit: false,
            track_number: None,
            disc_number: None,
            favourite: None,
            in_library: None,
        })
    }

    #[test]
    fn toggles_reach_every_live_object_with_the_uri() {
        let a = song("am:song:1");
        let b = song("am:song:1");
        let other = song("am:song:2");
        let item = Item::new("am:song:1", "am:song:1", "", "", None);
        set_favourite("am:song:1", true);
        assert!(a.favourite() && b.favourite() && item.favourite());
        assert!(!other.favourite());
        set_in_library("am:song:1", true);
        assert!(a.in_library() && a.in_library_known());
        assert!(item.in_library() && item.in_library_known());
        drop(b);
        LIVE.with_borrow_mut(|l| assert_eq!(l.songs.live("am:song:1").len(), 1));
    }
}
