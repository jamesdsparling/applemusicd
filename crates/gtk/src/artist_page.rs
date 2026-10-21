use std::cell::RefCell;
use std::rc::Rc;

use adw::prelude::*;
use adw::subclass::prelude::*;
use applemusicd_client::proto::ArtistDetail;
use applemusicd_client::proto::uri::{Kind, Uri};
use gtk::{CompositeTemplate, glib};

use crate::application::Application;
use crate::cover::Cover;
use crate::format::year;
use crate::model::Song;
use crate::request::Request;
use crate::song_list;
use crate::song_row::Leading;
use crate::tile::album_tile;

const TOP_SONGS_SHOWN: usize = 5;
const FIRST_PAGE_ROWS: usize = 12;
const FILL_CHUNK: usize = 5;

mod imp {
    use super::*;

    #[derive(CompositeTemplate, glib::Properties, Default)]
    #[template(file = "ui/artist-view.blp")]
    #[properties(wrapper_type = super::ArtistView)]
    pub struct ArtistView {
        #[template_child]
        pub stack: TemplateChild<gtk::Stack>,
        #[template_child]
        pub error_page: TemplateChild<adw::StatusPage>,
        #[template_child]
        pub cover: TemplateChild<Cover>,
        #[template_child]
        pub name_label: TemplateChild<gtk::Label>,
        #[template_child]
        pub albums_box: TemplateChild<gtk::FlowBox>,
        #[template_child]
        pub songs_heading: TemplateChild<gtk::Label>,
        #[template_child]
        pub songs_box: TemplateChild<gtk::Box>,
        #[template_child]
        pub catalog_button: TemplateChild<gtk::Button>,
        #[template_child]
        pub top_songs_header: TemplateChild<gtk::Box>,
        #[template_child]
        pub top_songs_box: TemplateChild<gtk::Box>,
        #[template_child]
        pub show_all_button: TemplateChild<gtk::Button>,
        #[template_child]
        pub essential_heading: TemplateChild<gtk::Label>,
        #[template_child]
        pub essential_box: TemplateChild<gtk::FlowBox>,
        pub top_songs: RefCell<Vec<Song>>,
        #[template_child]
        pub favourite_button: TemplateChild<gtk::ToggleButton>,
        pub uri: RefCell<String>,
        pub catalog_uri: RefCell<String>,
        pub syncing: std::cell::Cell<bool>,
        #[property(get)]
        pub title: RefCell<String>,
        pub request: Request,
    }

    #[glib::object_subclass]
    impl ObjectSubclass for ArtistView {
        const NAME: &'static str = "AmArtistView";
        type Type = super::ArtistView;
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
    impl ObjectImpl for ArtistView {
        fn constructed(&self) {
            self.parent_constructed();
            crate::context::star_toggle(&self.favourite_button);
            let obj = self.obj().downgrade();
            self.catalog_button.connect_clicked(move |b| {
                let Some(this) = obj.upgrade() else { return };
                let target = this.imp().catalog_uri.borrow().to_variant();
                let _ = WidgetExt::activate_action(b, "nav.show-artist", Some(&target));
            });
            let obj = self.obj().downgrade();
            self.show_all_button.connect_clicked(move |_| {
                let Some(this) = obj.upgrade() else { return };
                this.show_all_top_songs();
            });
            let obj = self.obj().downgrade();
            self.favourite_button.connect_toggled(move |b| {
                let Some(this) = obj.upgrade() else { return };
                let imp = this.imp();
                if imp.syncing.get() || imp.uri.borrow().is_empty() {
                    return;
                }
                let weak = this.downgrade();
                Application::default().set_favourite(
                    imp.uri.borrow().clone(),
                    b.is_active(),
                    move |on| {
                        if let Some(this) = weak.upgrade() {
                            this.set_favourite_state(on);
                        }
                    },
                );
            });
        }
    }
    impl WidgetImpl for ArtistView {}
    impl BinImpl for ArtistView {}
}

glib::wrapper! {
    pub struct ArtistView(ObjectSubclass<imp::ArtistView>)
        @extends adw::Bin, gtk::Widget,
        @implements gtk::Accessible, gtk::Buildable, gtk::ConstraintTarget;
}

impl Default for ArtistView {
    fn default() -> Self {
        glib::Object::new()
    }
}

impl ArtistView {
    pub fn load(&self, uri: &str) {
        self.imp().stack.set_visible_child_name("loading");
        let Some(uri) = Uri::parse(uri) else {
            self.show_error("Not an artist");
            return;
        };
        self.imp().request.start(
            self,
            move |c| async move {
                match uri.kind {
                    Kind::LibraryArtist => c.library_artist(uri.id).await,
                    _ => c.artist(uri.id).await,
                }
            },
            |this, result| match result {
                Ok(detail) => this.show(detail),
                Err(e) => this.show_error(&e),
            },
        );
    }

    fn show_top_songs(&self) {
        let imp = self.imp();
        while let Some(child) = imp.top_songs_box.first_child() {
            imp.top_songs_box.remove(&child);
        }
        let all = imp.top_songs.borrow();
        imp.top_songs_header.set_visible(!all.is_empty());
        imp.top_songs_box.set_visible(!all.is_empty());
        imp.show_all_button.set_visible(all.len() > TOP_SONGS_SHOWN);
        if all.is_empty() {
            return;
        }
        let shown = all.len().min(TOP_SONGS_SHOWN);
        imp.top_songs_box.append(&top_songs_list(&all, shown));
    }

    fn show_all_top_songs(&self) {
        let Some(nav) = self
            .ancestor(adw::NavigationView::static_type())
            .and_downcast::<adw::NavigationView>()
        else {
            return;
        };
        let songs = self.imp().top_songs.borrow();
        let first = songs.len().min(FIRST_PAGE_ROWS);
        let list = top_songs_list(&songs, first);
        let scroll = gtk::ScrolledWindow::builder()
            .hscrollbar_policy(gtk::PolicyType::Never)
            .build();
        let clamp = adw::Clamp::builder()
            .maximum_size(900)
            .margin_top(12)
            .margin_bottom(12)
            .margin_start(12)
            .margin_end(12)
            .child(&list)
            .build();
        scroll.set_child(Some(&clamp));
        let toolbar = adw::ToolbarView::new();
        toolbar.add_top_bar(&adw::HeaderBar::new());
        toolbar.set_content(Some(&scroll));
        let title = format!("Top Songs: {}", self.imp().title.borrow());
        nav.push(&adw::NavigationPage::new(&toolbar, &title));
        fill_in_chunks(&list, Rc::new(songs.to_vec()), first);
    }

    fn set_favourite_state(&self, on: bool) {
        let imp = self.imp();
        imp.syncing.set(true);
        imp.favourite_button.set_active(on);
        imp.syncing.set(false);
    }

    fn show_error(&self, message: &str) {
        let imp = self.imp();
        imp.error_page.set_description(Some(message));
        imp.stack.set_visible_child_name("error");
    }

    fn show(&self, detail: ArtistDetail) {
        let imp = self.imp();
        imp.title.replace(detail.artist.name.clone());
        self.notify_title();
        imp.name_label.set_label(&detail.artist.name);
        imp.uri.replace(detail.artist.uri.clone());
        imp.favourite_button
            .set_visible(detail.artist.catalog_id.is_some() || detail.artist.favourite.is_some());
        self.set_favourite_state(detail.artist.favourite.unwrap_or(false));
        imp.cover
            .set_url(detail.artist.artwork_url.clone().unwrap_or_default());
        let catalog = detail
            .artist
            .catalog_id
            .as_ref()
            .filter(|_| detail.artist.uri.starts_with("am:library-artist:"));
        imp.catalog_button.set_visible(catalog.is_some());
        if let Some(id) = catalog {
            imp.catalog_uri.replace(format!("am:artist:{id}"));
        }
        imp.essential_box.remove_all();
        for album in &detail.essential_albums {
            let tile = album_tile(album, year(album.release_date.as_deref()).unwrap_or(""));
            imp.essential_box.append(&tile);
        }
        imp.essential_heading
            .set_visible(!detail.essential_albums.is_empty());
        imp.essential_box
            .set_visible(!detail.essential_albums.is_empty());
        imp.top_songs
            .replace(detail.top_songs.iter().map(Song::from_catalog).collect());
        self.show_top_songs();
        if let Some(id) = catalog.filter(|_| detail.top_songs.is_empty()) {
            let id = id.clone();
            imp.request.start(
                self,
                move |c| async move { c.artist(id).await },
                |this, result| {
                    if let Ok(detail) = result {
                        this.imp()
                            .top_songs
                            .replace(detail.top_songs.iter().map(Song::from_catalog).collect());
                        this.show_top_songs();
                    }
                },
            );
        }
        imp.albums_box.remove_all();
        for album in &detail.albums {
            let tile = album_tile(album, year(album.release_date.as_deref()).unwrap_or(""));
            imp.albums_box.append(&tile);
        }
        while let Some(child) = imp.songs_box.first_child() {
            imp.songs_box.remove(&child);
        }
        let has_songs = !detail.songs.is_empty();
        imp.songs_heading.set_visible(has_songs);
        imp.songs_box.set_visible(has_songs);
        if has_songs {
            let songs: Vec<Song> = detail.songs.iter().map(Song::from_catalog).collect();
            let uris: Rc<[String]> = songs.iter().map(Song::uri).collect();
            imp.songs_box.append(&song_list::build(
                &songs,
                song_list::Options {
                    leading: Leading::Cover,
                    show_album: true,
                    context: Some((uris, 0)),
                },
            ));
        }
        imp.stack.set_visible_child_name("artist");
    }
}

fn top_songs_list(all: &[Song], shown: usize) -> gtk::ListBox {
    let uris: Rc<[String]> = all.iter().map(Song::uri).collect();
    song_list::build(
        &all[..shown],
        song_list::Options {
            leading: Leading::Cover,
            show_album: true,
            context: Some((uris, 0)),
        },
    )
}

fn fill_in_chunks(list: &gtk::ListBox, songs: Rc<Vec<Song>>, from: usize) {
    if from >= songs.len() {
        return;
    }
    let end = (from + FILL_CHUNK).min(songs.len());
    let weak = list.downgrade();
    glib::idle_add_local_once(move || {
        let Some(list) = weak.upgrade() else { return };
        song_list::append(&list, &songs[from..end], Leading::Cover, true);
        fill_in_chunks(&list, songs, end);
    });
}

pub fn artist_page(uri: &str) -> adw::NavigationPage {
    let view = ArtistView::default();
    let page = adw::NavigationPage::new(&view, "Artist");
    page.set_tag(Some(uri));
    view.bind_property("title", &page, "title")
        .transform_to(|_, t: String| (!t.is_empty()).then_some(t))
        .build();
    view.load(uri);
    page
}

pub fn artist_view(uri: &str) -> ArtistView {
    let view = ArtistView::default();
    view.load(uri);
    view
}
