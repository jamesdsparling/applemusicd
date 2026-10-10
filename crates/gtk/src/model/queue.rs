use std::cell::Cell;
use std::collections::HashMap;

use applemusicd_client::proto::QueueState;
use gtk::prelude::*;
use gtk::subclass::prelude::*;
use gtk::{gio, glib};

use super::Song;
use crate::diff::splice;

mod imp {
    use super::*;

    #[derive(glib::Properties)]
    #[properties(wrapper_type = super::Queue)]
    pub struct Queue {
        #[property(get)]
        pub empty: Cell<bool>,
        #[property(get)]
        pub has_upcoming: Cell<bool>,
        pub store: gio::ListStore,
        pub version: Cell<Option<u64>>,
        pub current_id: Cell<u64>,
    }

    impl Default for Queue {
        fn default() -> Self {
            Self {
                empty: Cell::new(true),
                has_upcoming: Cell::new(false),
                store: gio::ListStore::new::<Song>(),
                version: Cell::new(None),
                current_id: Cell::new(0),
            }
        }
    }

    #[glib::object_subclass]
    impl ObjectSubclass for Queue {
        const NAME: &'static str = "AmQueue";
        type Type = super::Queue;
    }

    #[glib::derived_properties]
    impl ObjectImpl for Queue {}
}

glib::wrapper! {
    pub struct Queue(ObjectSubclass<imp::Queue>);
}

impl Default for Queue {
    fn default() -> Self {
        glib::Object::new()
    }
}

impl Queue {
    pub fn store(&self) -> gio::ListStore {
        self.imp().store.clone()
    }

    pub fn version(&self) -> Option<u64> {
        self.imp().version.get()
    }

    fn songs(&self) -> impl Iterator<Item = Song> + '_ {
        self.imp().store.iter::<Song>().map_while(Result::ok)
    }

    pub fn apply(&self, state: QueueState) {
        let imp = self.imp();
        if imp.version.get().is_some_and(|v| v >= state.version) {
            return;
        }
        imp.version.set(Some(state.version));
        let old: Vec<u64> = self.songs().map(|s| s.id()).collect();
        let new: Vec<u64> = state.items.iter().map(|i| i.id).collect();
        if let Some(sp) = splice(&old, &new) {
            let existing: HashMap<u64, Song> = self.songs().map(|s| (s.id(), s)).collect();
            let added: Vec<Song> = state.items[sp.added]
                .iter()
                .map(|item| {
                    existing
                        .get(&item.id)
                        .cloned()
                        .unwrap_or_else(|| Song::from_queue_item(item))
                })
                .collect();
            imp.store
                .splice(sp.position as u32, sp.removed as u32, &added);
        }
        let songs: HashMap<u64, Song> = self.songs().map(|s| (s.id(), s)).collect();
        for item in &state.items {
            if let Some(song) = songs.get(&item.id) {
                song.update_state(&item.song);
            }
        }
        self.refresh_current();
    }

    pub fn index_of(&self, id: u64) -> Option<usize> {
        self.songs().position(|s| s.id() == id)
    }

    pub fn reset(&self) {
        let imp = self.imp();
        imp.version.set(None);
        imp.store.remove_all();
        self.refresh_current();
    }

    pub fn set_current_id(&self, id: u64) {
        self.imp().current_id.set(id);
        self.refresh_current();
    }

    fn refresh_current(&self) {
        let imp = self.imp();
        let current = imp.current_id.get();
        let mut index = None;
        for (i, song) in self.songs().enumerate() {
            let is_current = current != 0 && song.id() == current;
            if is_current {
                index = Some(i);
            }
            if song.current() != is_current {
                song.set_current(is_current);
            }
        }
        let len = imp.store.n_items() as usize;
        let upcoming = match index {
            Some(i) => i + 1 < len,
            None => len > 0,
        };
        if imp.has_upcoming.replace(upcoming) != upcoming {
            self.notify_has_upcoming();
        }
        let empty = len == 0;
        if imp.empty.replace(empty) != empty {
            self.notify_empty();
        }
    }
}

#[cfg(test)]
mod tests {
    use applemusicd_client::proto::{QueueItem, QueueState, Song as ProtoSong};

    use super::*;

    fn item(id: u64) -> QueueItem {
        QueueItem {
            id,
            song: ProtoSong {
                uri: format!("am:song:{id}"),
                catalog_id: Some(id.to_string()),
                library_id: None,
                title: format!("Song {id}"),
                artist: "A".into(),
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
            },
        }
    }

    fn state(version: u64, ids: &[u64]) -> QueueState {
        QueueState {
            version,
            items: ids.iter().copied().map(item).collect(),
        }
    }

    fn ids(q: &Queue) -> Vec<u64> {
        q.songs().map(|s| s.id()).collect()
    }

    #[test]
    fn applies_newer_versions_and_keeps_song_objects() {
        let q = Queue::default();
        assert!(q.empty());
        q.apply(state(1, &[1, 2, 3]));
        let second = q.store().item(1).unwrap();
        q.apply(state(2, &[1, 4, 2, 3]));
        assert_eq!(ids(&q), [1, 4, 2, 3]);
        assert_eq!(q.store().item(2).unwrap(), second);
        q.apply(state(1, &[9]));
        assert_eq!(ids(&q), [1, 4, 2, 3]);
        q.reset();
        assert!(q.empty());
        q.apply(state(1, &[7]));
        assert_eq!(ids(&q), [7]);
    }

    #[test]
    fn kept_songs_pick_up_new_favourite_and_library_state() {
        let q = Queue::default();
        q.apply(state(1, &[1, 2]));
        let first = q.store().item(0).and_downcast::<Song>().unwrap();
        assert!(!first.favourite());
        let mut next = state(2, &[1, 2]);
        next.items[0].song.favourite = Some(true);
        next.items[0].song.in_library = Some(true);
        q.apply(next);
        assert_eq!(
            q.store().item(0).unwrap(),
            first.clone().upcast::<glib::Object>()
        );
        assert!(first.favourite());
        assert!(first.in_library() && first.in_library_known());
    }

    #[test]
    fn tracks_current_and_upcoming() {
        let q = Queue::default();
        q.apply(state(1, &[1, 2]));
        assert!(q.has_upcoming());
        q.set_current_id(1);
        assert!(q.has_upcoming());
        assert!(q.store().item(0).and_downcast::<Song>().unwrap().current());
        q.set_current_id(2);
        assert!(!q.has_upcoming());
        assert!(!q.store().item(0).and_downcast::<Song>().unwrap().current());
        q.apply(state(2, &[1, 2, 3]));
        assert!(q.has_upcoming());
    }
}
