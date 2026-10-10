use std::cell::{Cell, RefCell};
use std::collections::HashSet;

use applemusicd_client::proto::{LibraryChanged, LibraryStatus, SyncState};
use gtk::glib;
use gtk::prelude::*;
use gtk::subclass::prelude::*;

mod imp {
    use super::*;

    #[derive(glib::Properties, Default)]
    #[properties(wrapper_type = super::Library)]
    pub struct Library {
        #[property(get)]
        pub state: RefCell<String>,
        #[property(get)]
        pub synced: Cell<bool>,
        #[property(get)]
        pub songs: Cell<u64>,
        #[property(get)]
        pub albums: Cell<u64>,
        #[property(get)]
        pub artists: Cell<u64>,
        #[property(get)]
        pub playlists: Cell<u64>,
        #[property(get)]
        pub pins: Cell<u64>,
        pub pinned: RefCell<HashSet<String>>,
    }

    #[glib::object_subclass]
    impl ObjectSubclass for Library {
        const NAME: &'static str = "AmLibrary";
        type Type = super::Library;
    }

    #[glib::derived_properties]
    impl ObjectImpl for Library {}
}

glib::wrapper! {
    pub struct Library(ObjectSubclass<imp::Library>);
}

impl Default for Library {
    fn default() -> Self {
        glib::Object::new()
    }
}

pub fn state_name(s: SyncState) -> &'static str {
    match s {
        SyncState::Idle => "idle",
        SyncState::Syncing => "syncing",
        SyncState::SignedOut => "signed-out",
        SyncState::Error => "error",
    }
}

impl Library {
    pub fn set_status(&self, s: &LibraryStatus) {
        let imp = self.imp();
        let state = state_name(s.state).to_string();
        if *imp.state.borrow() != state {
            imp.state.replace(state);
            self.notify_state();
        }
        let synced = s.synced_at.is_some();
        if imp.synced.replace(synced) != synced {
            self.notify_synced();
        }
    }

    pub fn apply(&self, c: &LibraryChanged) {
        self.set_status(&c.status);
        for kind in &c.kinds {
            self.bump(kind);
        }
    }

    pub fn bump(&self, kind: &str) {
        let imp = self.imp();
        let cell = match kind {
            "songs" => &imp.songs,
            "albums" => &imp.albums,
            "artists" => &imp.artists,
            "playlists" => &imp.playlists,
            "pins" => &imp.pins,
            _ => return,
        };
        cell.set(cell.get() + 1);
        self.notify(kind);
    }

    pub fn set_pinned(&self, uris: HashSet<String>) {
        self.imp().pinned.replace(uris);
    }

    pub fn is_pinned(&self, uri: &str) -> bool {
        self.imp().pinned.borrow().contains(uri)
    }

    pub fn bump_all(&self) {
        for kind in ["songs", "albums", "artists", "playlists", "pins"] {
            self.bump(kind);
        }
    }
}

#[cfg(test)]
mod tests {
    use applemusicd_client::proto::LibraryCounts;

    use super::*;

    #[test]
    fn bumps_changed_collections_and_tracks_state() {
        let l = Library::default();
        let status = LibraryStatus {
            state: SyncState::Syncing,
            synced_at: None,
            error: None,
            counts: LibraryCounts::default(),
        };
        l.apply(&LibraryChanged {
            kinds: vec!["albums".into(), "songs".into()],
            status: status.clone(),
        });
        assert_eq!((l.albums(), l.songs(), l.artists()), (1, 1, 0));
        assert_eq!(l.state(), "syncing");
        assert!(!l.synced());
        l.set_status(&LibraryStatus {
            state: SyncState::Idle,
            synced_at: Some("2026-10-09T00:00:00Z".into()),
            ..status
        });
        assert!(l.synced());
        l.bump_all();
        assert_eq!(l.playlists(), 1);
    }
}
