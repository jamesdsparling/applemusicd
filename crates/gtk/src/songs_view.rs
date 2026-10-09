use std::cell::OnceCell;

use adw::prelude::*;
use adw::subclass::prelude::*;
use applemusicd_client::proto::LibraryQuery;
use gtk::{gio, glib};

use crate::application::{Application, connected};
use crate::menus;
use crate::model::Song;
use crate::paged::PagedModel;
use crate::settings::{library_sort, settings};
use crate::song_list;
use crate::song_row::{Leading, SongRow};
use crate::status_stack::StatusStack;

const PLAY_WINDOW: u32 = 500;

fn placeholder() -> Song {
    Song::from_proto(
        0,
        &applemusicd_client::proto::Song {
            uri: String::new(),
            catalog_id: None,
            library_id: None,
            title: String::new(),
            artist: String::new(),
            album: None,
            album_uri: None,
            artist_uri: None,
            duration_ms: None,
            artwork_url: None,
            explicit: false,
            track_number: None,
            disc_number: None,
            favourite: None,
            in_library: None,
        },
    )
}

mod imp {
    use super::*;

    #[derive(Default)]
    pub struct SongsView {
        pub model: OnceCell<PagedModel>,
        pub status: OnceCell<StatusStack>,
        pub settings: OnceCell<gio::Settings>,
    }

    #[glib::object_subclass]
    impl ObjectSubclass for SongsView {
        const NAME: &'static str = "AmSongsView";
        type Type = super::SongsView;
        type ParentType = adw::Bin;
    }

    impl ObjectImpl for SongsView {
        fn constructed(&self) {
            self.parent_constructed();
            self.obj().setup();
        }
    }

    impl WidgetImpl for SongsView {
        fn map(&self) {
            self.parent_map();
            if self.model.get().unwrap().needs_load() {
                self.obj().reload();
            }
        }
    }

    impl BinImpl for SongsView {}
}

glib::wrapper! {
    pub struct SongsView(ObjectSubclass<imp::SongsView>)
        @extends adw::Bin, gtk::Widget,
        @implements gtk::Accessible, gtk::Buildable, gtk::ConstraintTarget;
}

impl SongsView {
    fn query(&self) -> LibraryQuery {
        let s = self.imp().settings.get().unwrap();
        LibraryQuery {
            sort: Some(library_sort(&s.string("song-sort"))),
            favourites_only: s.boolean("song-favourites"),
            ..Default::default()
        }
    }

    fn setup(&self) {
        let imp = self.imp();
        let _ = imp.settings.set(settings());
        let model = PagedModel::new(placeholder);
        let factory = gtk::SignalListItemFactory::new();
        factory.connect_setup(|_, item| {
            let item = item.downcast_ref::<gtk::ListItem>().unwrap();
            item.set_child(Some(&SongRow::new(Leading::Cover)));
        });
        factory.connect_bind(|_, item| {
            let item = item.downcast_ref::<gtk::ListItem>().unwrap();
            let song = item.item().and_downcast::<Song>().unwrap();
            let row = item.child().and_downcast::<SongRow>().unwrap();
            if song.uri().is_empty() {
                row.bind(&song, "", None);
            } else {
                let menu_song = song.clone();
                row.bind(
                    &song,
                    &song_list::subtitle(&song, true),
                    Some(crate::context::menu_fn(move || {
                        menus::song_menu(&menu_song, true)
                    })),
                );
            }
        });
        factory.connect_unbind(|_, item| {
            let item = item.downcast_ref::<gtk::ListItem>().unwrap();
            if let Some(row) = item.child().and_downcast::<SongRow>() {
                row.unbind();
            }
        });
        let list = gtk::ListView::new(
            Some(gtk::NoSelection::new(Some(model.clone()))),
            Some(factory),
        );
        list.set_single_click_activate(true);
        list.add_css_class("navigation-sidebar");
        list.add_css_class("song-list");
        let this = self.downgrade();
        list.connect_activate(move |_, position| {
            if let Some(this) = this.upgrade() {
                this.play_from(position);
            }
        });
        let clamp = adw::ClampScrollable::builder()
            .maximum_size(1000)
            .child(&list)
            .build();
        let scroller = gtk::ScrolledWindow::builder()
            .hscrollbar_policy(gtk::PolicyType::Never)
            .child(&clamp)
            .build();
        let status = StatusStack::new(&scroller, "folder-music-symbolic", "No Songs Here");
        self.set_child(Some(&status.stack));
        let _ = imp.status.set(status);
        let this = self.downgrade();
        model.connect_status(move |s| {
            if let Some(this) = this.upgrade() {
                let has = this.imp().model.get().map_or(0, |m| m.n_items()) > 0;
                this.imp().status.get().unwrap().set(s, has);
            }
        });
        let _ = imp.model.set(model);

        for key in ["song-sort", "song-favourites"] {
            let this = self.downgrade();
            imp.settings
                .get()
                .unwrap()
                .connect_changed(Some(key), move |_, _| {
                    if let Some(this) = this.upgrade() {
                        this.reload_when_visible();
                    }
                });
        }
        let this = self.downgrade();
        Application::default()
            .library()
            .connect_songs_notify(move |_| {
                if let Some(this) = this.upgrade() {
                    this.reload_when_visible();
                }
            });
    }

    fn reload_when_visible(&self) {
        self.imp()
            .model
            .get()
            .unwrap()
            .reload_when_visible(self, || self.reload());
    }

    pub fn reload(&self) {
        let query = self.query();
        self.imp()
            .model
            .get()
            .unwrap()
            .set_fetch(move |offset, limit| async move {
                let c = connected()?;
                let page = c
                    .library_songs(LibraryQuery {
                        offset: Some(offset),
                        limit: Some(limit),
                        ..query
                    })
                    .await?;
                Ok((
                    page.items
                        .iter()
                        .map(Song::from_catalog)
                        .collect::<Vec<_>>(),
                    page.total.unwrap_or(0),
                ))
            });
    }

    fn play_from(&self, position: u32) {
        let query = LibraryQuery {
            offset: Some(position),
            limit: Some(PLAY_WINDOW),
            ..self.query()
        };
        let app = Application::default();
        let Some(client) = app.session().client() else {
            return;
        };
        app.spawn(
            async move { client.library_songs(query).await },
            |app, page| {
                let uris: Vec<String> = page.items.into_iter().map(|s| s.uri).collect();
                if !uris.is_empty() {
                    app.play_uris(uris, 0);
                }
            },
        );
    }
}
