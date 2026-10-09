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
