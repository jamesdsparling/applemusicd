use adw::prelude::*;
use adw::subclass::prelude::*;
use applemusicd_client::proto::SearchResults;
use gtk::{CompositeTemplate, glib};

use crate::application::Application;
use crate::model::Song;
use crate::request::Request;
use crate::settings::settings;
use crate::song_list;
use crate::song_row::Leading;
use crate::tile::{album_tile, artist_tile};

const LIMIT: u32 = 25;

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
        #[template_child]
        pub search_entry: TemplateChild<gtk::SearchEntry>,
        #[template_child]
        pub scope: TemplateChild<adw::ToggleGroup>,
        pub request: Request,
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

    impl ObjectImpl for SearchPage {
        fn constructed(&self) {
            self.parent_constructed();
            self.obj().setup();
        }
    }
    impl WidgetImpl for SearchPage {}
    impl BinImpl for SearchPage {}
}

glib::wrapper! {
    pub struct SearchPage(ObjectSubclass<imp::SearchPage>)
        @extends adw::Bin, gtk::Widget,
        @implements gtk::Accessible, gtk::Buildable, gtk::ConstraintTarget;
}

fn clear(container: &gtk::Box) {
    while let Some(child) = container.first_child() {
        container.remove(&child);
    }
}

impl SearchPage {
    pub fn entry(&self) -> gtk::SearchEntry {
        self.imp().search_entry.clone()
    }

    fn setup(&self) {
        let imp = self.imp();
        let s = settings();
        imp.scope.set_active_name(Some(&s.string("search-scope")));
        let this = self.downgrade();
        imp.scope.connect_active_name_notify(move |scope| {
            let Some(this) = this.upgrade() else { return };
            if let Some(name) = scope.active_name() {
                let _ = settings().set_string("search-scope", &name);
            }
            this.search();
        });
        let this = self.downgrade();
        imp.search_entry.connect_search_changed(move |_| {
            if let Some(this) = this.upgrade() {
                this.search();
            }
        });
    }

    fn search(&self) {
        let imp = self.imp();
        let term = imp.search_entry.text().trim().to_string();
        if term.is_empty() {
            imp.request.cancel();
            imp.stack.set_visible_child_name("initial");
            return;
        }
        imp.stack.set_visible_child_name("loading");
        let library = imp.scope.active_name().as_deref() == Some("library");
        imp.request.start(
            self,
            move |c| async move {
                if library {
                    c.library_search(term, Some(LIMIT)).await
                } else {
                    c.search(term, Some(LIMIT)).await
                }
            },
            |this, result| match result {
                Ok(r) => this.show(r),
                Err(e) => {
                    this.imp().stack.set_visible_child_name("initial");
                    Application::default().toast(&e);
                }
            },
        );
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
