use std::cell::Cell;

use adw::prelude::*;
use adw::subclass::prelude::*;
use applemusicd_client::proto::{Album, Artist, SearchResults};
use gtk::{CompositeTemplate, glib};

use crate::application::{Application, error_message};
use crate::model::Song;
use crate::song_list;
use crate::song_row::Leading;
use crate::tile::Tile;

const LIMIT: u32 = 25;
const ALBUM_TILE: i32 = 150;
const ARTIST_TILE: i32 = 120;

mod imp {
    use super::*;

    #[derive(CompositeTemplate, Default)]
    #[template(file = "ui/search-page.blp")]
    pub struct SearchPage {
        #[template_child]
        pub stack: TemplateChild<gtk::Stack>,
        #[template_child]
        pub scroller: TemplateChild<gtk::ScrolledWindow>,
        #[template_child]
        pub artists_section: TemplateChild<gtk::Box>,
        #[template_child]
        pub artists_box: TemplateChild<gtk::Box>,
        #[template_child]
        pub albums_section: TemplateChild<gtk::Box>,
        #[template_child]
        pub albums_box: TemplateChild<gtk::Box>,
        #[template_child]
        pub songs_section: TemplateChild<gtk::Box>,
        #[template_child]
        pub songs_bin: TemplateChild<adw::Bin>,
        pub generation: Cell<u64>,
    }

    #[glib::object_subclass]
    impl ObjectSubclass for SearchPage {
        const NAME: &'static str = "AmSearchPage";
        type Type = super::SearchPage;
        type ParentType = adw::Bin;

        fn class_init(klass: &mut Self::Class) {
            klass.bind_template();
        }

        fn instance_init(obj: &glib::subclass::InitializingObject<Self>) {
            obj.init_template();
        }
    }

    impl ObjectImpl for SearchPage {}
    impl WidgetImpl for SearchPage {}
    impl BinImpl for SearchPage {}
}

glib::wrapper! {
    pub struct SearchPage(ObjectSubclass<imp::SearchPage>)
        @extends adw::Bin, gtk::Widget,
        @implements gtk::Accessible, gtk::Buildable, gtk::ConstraintTarget;
}

pub fn album_tile(album: &Album, subtitle: &str) -> Tile {
    let tile = Tile::new(
        ALBUM_TILE,
        false,
        &album.title,
        subtitle,
        album.artwork_url.as_deref(),
    );
    tile.set_action_name(Some("win.show-album"));
    tile.set_action_target_value(Some(&album.uri.to_variant()));
    tile
}

fn artist_tile(artist: &Artist) -> Tile {
    let tile = Tile::new(
        ARTIST_TILE,
        true,
        &artist.name,
        "",
        artist.artwork_url.as_deref(),
    );
    tile.set_action_name(Some("win.show-artist"));
    tile.set_action_target_value(Some(&artist.uri.to_variant()));
    tile
}

fn clear(container: &gtk::Box) {
    while let Some(child) = container.first_child() {
        container.remove(&child);
    }
}

impl SearchPage {
    pub fn search(&self, term: &str) {
        let imp = self.imp();
        let generation = imp.generation.get() + 1;
        imp.generation.set(generation);
        let term = term.trim().to_string();
        if term.is_empty() {
            imp.stack.set_visible_child_name("initial");
            return;
        }
        imp.stack.set_visible_child_name("loading");
        let app = Application::default();
        let Some(client) = app.session().client() else {
            imp.stack.set_visible_child_name("initial");
            return;
        };
        let this = self.downgrade();
        glib::spawn_future_local(async move {
            let result = client.search(term, Some(LIMIT)).await;
            let Some(this) = this.upgrade() else { return };
            if this.imp().generation.get() != generation {
                return;
            }
            match result {
                Ok(r) => this.show(r),
                Err(e) => {
                    this.imp().stack.set_visible_child_name("initial");
                    Application::default().toast(&error_message(&e));
                }
            }
        });
    }

    fn show(&self, r: SearchResults) {
        let imp = self.imp();
        if r.songs.is_empty() && r.albums.is_empty() && r.artists.is_empty() {
            imp.stack.set_visible_child_name("empty");
            return;
        }
        clear(&imp.artists_box);
        for artist in &r.artists {
            imp.artists_box.append(&artist_tile(artist));
        }
        imp.artists_section.set_visible(!r.artists.is_empty());

        clear(&imp.albums_box);
        for album in &r.albums {
            imp.albums_box.append(&album_tile(album, &album.artist));
        }
        imp.albums_section.set_visible(!r.albums.is_empty());

        let songs: Vec<Song> = r.songs.iter().map(Song::from_catalog).collect();
        imp.songs_bin.set_child(Some(&song_list::build(
            &songs,
            song_list::Options {
                leading: Leading::Cover,
                show_album: true,
                context: None,
            },
        )));
        imp.songs_section.set_visible(!songs.is_empty());
        imp.scroller.vadjustment().set_value(0.0);
        imp.stack.set_visible_child_name("results");
    }
}
