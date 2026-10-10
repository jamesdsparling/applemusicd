use std::cell::RefCell;
use std::collections::HashSet;
use std::rc::Rc;

use adw::prelude::*;
use adw::subclass::prelude::*;
use applemusicd_client::proto::uri::{Kind, Uri};
use applemusicd_client::proto::{self, AlbumDetail};
use gtk::{CompositeTemplate, glib};

use crate::application::Application;
use crate::cover::Cover;
use crate::format::{info_line, year};
use crate::menus;
use crate::model::Song;
use crate::request::Request;
use crate::song_list;
use crate::song_row::{Leading, SongRow};

mod imp {
    use super::*;

    #[derive(CompositeTemplate, Default, glib::Properties)]
    #[template(file = "ui/album-view.blp")]
    #[properties(wrapper_type = super::AlbumView)]
    pub struct AlbumView {
        #[property(get, set)]
        pub album_title: RefCell<String>,
        #[template_child]
        pub stack: TemplateChild<gtk::Stack>,
        #[template_child]
        pub error_page: TemplateChild<adw::StatusPage>,
        #[template_child]
        pub cover: TemplateChild<Cover>,
        #[template_child]
        pub title_label: TemplateChild<gtk::Label>,
        #[template_child]
        pub artist_button: TemplateChild<gtk::Button>,
        #[template_child]
        pub info_label: TemplateChild<gtk::Label>,
        #[template_child]
        pub play_button: TemplateChild<gtk::Button>,
        #[template_child]
        pub shuffle_button: TemplateChild<gtk::Button>,
        #[template_child]
        pub menu_button: TemplateChild<gtk::MenuButton>,
        #[template_child]
        pub favourite_button: TemplateChild<gtk::ToggleButton>,
        #[template_child]
        pub library_button: TemplateChild<gtk::ToggleButton>,
        pub syncing: std::cell::Cell<bool>,
        #[template_child]
        pub complete_button: TemplateChild<gtk::Button>,
        #[template_child]
        pub tracks_box: TemplateChild<gtk::Box>,
        pub request: Request,
        pub complete_request: Request,
        pub library_tracks: RefCell<Vec<proto::Song>>,
        pub missing_tracks: RefCell<Vec<proto::Song>>,
        pub release_date: RefCell<Option<String>>,
        pub uris: RefCell<Rc<[String]>>,
    }

    #[glib::object_subclass]
    impl ObjectSubclass for AlbumView {
        const NAME: &'static str = "AmAlbumView";
        type Type = super::AlbumView;
        type ParentType = adw::Bin;

        fn class_init(klass: &mut Self::Class) {
            Cover::ensure_type();
            klass.bind_template();
        }

        fn instance_init(obj: &glib::subclass::InitializingObject<Self>) {
            obj.init_template();
        }
    }

    #[glib::derived_properties]
    impl ObjectImpl for AlbumView {}
    impl WidgetImpl for AlbumView {}
    impl BinImpl for AlbumView {}
}

glib::wrapper! {
    pub struct AlbumView(ObjectSubclass<imp::AlbumView>)
        @extends adw::Bin, gtk::Widget,
        @implements gtk::Accessible, gtk::Buildable, gtk::ConstraintTarget;
}

pub fn discs(songs: &[Song]) -> Vec<(u32, Vec<Song>)> {
    let mut out: Vec<(u32, Vec<Song>)> = Vec::new();
    for song in songs {
        let disc = song.disc_number().max(1);
        match out.last_mut() {
            Some((d, list)) if *d == disc => list.push(song.clone()),
            _ => out.push((disc, vec![song.clone()])),
        }
    }
    out
}

impl AlbumView {
    pub fn new(uri: &str) -> Self {
        let view: Self = glib::Object::new();
        view.load(uri);
        view
    }

    pub fn load(&self, uri: &str) {
        let Some(uri) = Uri::parse(uri) else {
            self.show_error("Not an album");
            return;
        };
        self.imp().request.start(
            self,
            move |c| async move {
                match uri.kind {
                    Kind::LibraryAlbum => c.library_album(uri.id).await,
                    _ => c.album(uri.id).await,
                }
            },
            |this, result| match result {
                Ok(detail) => this.show(detail),
                Err(e) => this.show_error(&e),
            },
        );
    }

    fn show_error(&self, message: &str) {
        let imp = self.imp();
        imp.error_page.set_description(Some(message));
        imp.stack.set_visible_child_name("error");
    }

    fn show(&self, detail: AlbumDetail) {
        let imp = self.imp();
        let album = &detail.album;
        self.set_album_title(album.title.clone());
        imp.title_label.set_label(&album.title);
        imp.cover
            .set_url(album.artwork_url.clone().unwrap_or_default());
        imp.artist_button.set_label(&album.artist);
        imp.syncing.set(true);
        imp.favourite_button
            .set_active(album.favourite.unwrap_or(false));
        imp.syncing.set(false);
        crate::context::star_toggle(&imp.favourite_button);
        let uri = album.uri.clone();
        let this = self.downgrade();
        imp.favourite_button.connect_toggled(move |b| {
            let Some(this) = this.upgrade() else { return };
            if this.imp().syncing.get() {
                return;
            }
            let weak = this.downgrade();
            Application::default().set_favourite(uri.clone(), b.is_active(), move |on| {
                if let Some(this) = weak.upgrade() {
                    let imp = this.imp();
                    imp.syncing.set(true);
                    imp.favourite_button.set_active(on);
                    imp.syncing.set(false);
                }
            });
        });
        if let Some(in_library) = album.in_library {
            imp.library_button.set_visible(true);
            imp.syncing.set(true);
            imp.library_button.set_active(in_library);
            imp.syncing.set(false);
            crate::context::look_toggle(&imp.library_button, &crate::context::LIBRARY);
            let uri = album.uri.clone();
            let this = self.downgrade();
            imp.library_button.connect_toggled(move |b| {
                let Some(this) = this.upgrade() else { return };
                if this.imp().syncing.get() {
                    return;
                }
                let weak = this.downgrade();
                Application::default().set_in_library(uri.clone(), b.is_active(), move |on| {
                    if let Some(this) = weak.upgrade() {
                        let imp = this.imp();
                        imp.syncing.set(true);
                        imp.library_button.set_active(on);
                        imp.syncing.set(false);
                    }
                });
            });
        }
        match &album.artist_uri {
            Some(artist) => {
                crate::context::on_click(
                    &*imp.artist_button,
                    "nav.show-artist",
                    (artist).to_string(),
                );
            }
            None => imp.artist_button.set_sensitive(false),
        }

        let album_uri = album.uri.clone();
        crate::context::lazy_menu(
            &imp.menu_button,
            Some(crate::context::menu_fn(move || {
                menus::enqueue_section(std::slice::from_ref(&album_uri))
            })),
        );
        let this = self.downgrade();
        imp.play_button.connect_clicked(move |_| {
            if let Some(this) = this.upgrade() {
                Application::default().play_uris(this.imp().uris.borrow().to_vec(), 0);
            }
        });
        let this = self.downgrade();
        imp.shuffle_button.connect_clicked(move |_| {
            if let Some(this) = this.upgrade() {
                Application::default().shuffle_uris(this.imp().uris.borrow().to_vec());
            }
        });

        imp.release_date.replace(album.release_date.clone());
        imp.library_tracks.replace(detail.tracks.clone());
        self.fill_tracks(&detail.tracks);
        let is_library = Uri::parse(&album.uri).is_some_and(|u| u.kind == Kind::LibraryAlbum);
        if let (Some(catalog_id), true) = (album.catalog_id.clone(), is_library) {
            let known: HashSet<String> = detail
                .tracks
                .iter()
                .filter_map(|t| t.catalog_id.clone())
                .collect();
            imp.complete_request.start(
                self,
                move |c| async move { c.album(catalog_id).await },
                move |this, result| {
                    let Ok(catalog) = result else { return };
                    let missing: Vec<proto::Song> = catalog
                        .tracks
                        .into_iter()
                        .filter(|t| t.catalog_id.as_ref().is_some_and(|id| !known.contains(id)))
                        .collect();
                    if missing.is_empty() {
                        return;
                    }
                    this.imp().missing_tracks.replace(missing);
                    this.imp().complete_button.set_visible(true);
                },
            );
            let this = self.downgrade();
            imp.complete_button.connect_clicked(move |button| {
                let Some(this) = this.upgrade() else { return };
                button.set_visible(false);
                let imp = this.imp();
                let missing = imp.missing_tracks.take();
                let mut all = imp.library_tracks.borrow().clone();
                all.extend(missing.iter().cloned());
                all.sort_by_key(|t| {
                    (
                        t.disc_number.unwrap_or(1).max(1),
                        t.track_number.unwrap_or(0),
                    )
                });
                let added: HashSet<String> = missing.into_iter().map(|t| t.uri).collect();
                this.fill_tracks_marking(&all, &added);
            });
        }
        imp.stack.set_visible_child_name("album");
    }

    fn fill_tracks(&self, tracks: &[proto::Song]) {
        self.fill_tracks_marking(tracks, &HashSet::new());
    }

    fn fill_tracks_marking(&self, tracks: &[proto::Song], added: &HashSet<String>) {
        let imp = self.imp();
        while let Some(child) = imp.tracks_box.first_child() {
            imp.tracks_box.remove(&child);
        }
        let songs: Vec<Song> = tracks.iter().map(Song::from_catalog).collect();
        let total: u64 = songs.iter().map(Song::duration_ms).sum();
        imp.info_label.set_label(&info_line(
            year(imp.release_date.borrow().as_deref()),
            songs.len(),
            total,
        ));
        let uris: Rc<[String]> = songs.iter().map(Song::uri).collect();
        imp.uris.replace(uris.clone());
        imp.play_button.set_sensitive(!songs.is_empty());
        imp.shuffle_button.set_sensitive(!songs.is_empty());
        let discs = discs(&songs);
        let multi = discs.len() > 1;
        let mut offset = 0;
        for (disc, tracks) in discs {
            if multi {
                let label = gtk::Label::new(Some(&format!("Disc {disc}")));
                label.set_xalign(0.0);
                label.add_css_class("heading");
                label.set_margin_top(6);
                imp.tracks_box.append(&label);
            }
            let count = tracks.len() as u32;
            let list = song_list::build(
                &tracks,
                song_list::Options {
                    leading: Leading::Number,
                    show_album: false,
                    context: Some((uris.clone(), offset)),
                },
            );
            let mut index = 0;
            while let Some(row) = list.row_at_index(index) {
                index += 1;
                let Some(song_row) = row.child().and_downcast::<SongRow>() else {
                    continue;
                };
                if song_row.song().is_some_and(|s| added.contains(&s.uri())) {
                    song_row.set_addable();
                }
            }
            imp.tracks_box.append(&list);
            offset += count;
        }
    }
}
