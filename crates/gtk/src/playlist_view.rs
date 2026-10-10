use std::cell::RefCell;
use std::rc::Rc;

use adw::prelude::*;
use adw::subclass::prelude::*;
use applemusicd_client::proto::PlaylistDetail;
use gtk::{CompositeTemplate, glib};

use crate::application::Application;
use crate::cover::Cover;
use crate::format::info_line;
use crate::menus;
use crate::model::Song;
use crate::request::Request;
use crate::song_list;
use crate::song_row::{Leading, SongRow};

mod imp {
    use super::*;

    #[derive(CompositeTemplate, Default)]
    #[template(file = "ui/playlist-view.blp")]
    pub struct PlaylistView {
        #[template_child]
        pub stack: TemplateChild<gtk::Stack>,
        #[template_child]
        pub scroller: TemplateChild<gtk::ScrolledWindow>,
        #[template_child]
        pub error_page: TemplateChild<adw::StatusPage>,
        #[template_child]
        pub cover: TemplateChild<Cover>,
        #[template_child]
        pub name_label: TemplateChild<gtk::Label>,
        #[template_child]
        pub description_label: TemplateChild<gtk::Label>,
        #[template_child]
        pub info_label: TemplateChild<gtk::Label>,
        #[template_child]
        pub play_button: TemplateChild<gtk::Button>,
        #[template_child]
        pub shuffle_button: TemplateChild<gtk::Button>,
        #[template_child]
        pub menu_button: TemplateChild<gtk::MenuButton>,
        #[template_child]
        pub list_view: TemplateChild<gtk::ListView>,
        #[template_child]
        pub header: TemplateChild<gtk::Box>,
        pub store: std::cell::OnceCell<gtk::gio::ListStore>,
        pub marker: std::cell::OnceCell<glib::Object>,
        pub request: Request,
        pub uris: RefCell<Rc<[String]>>,
    }

    #[glib::object_subclass]
    impl ObjectSubclass for PlaylistView {
        const NAME: &'static str = "AmPlaylistView";
        type Type = super::PlaylistView;
        type ParentType = adw::Bin;

        fn class_init(klass: &mut Self::Class) {
            Cover::ensure_type();
            klass.bind_template();
        }

        fn instance_init(obj: &glib::subclass::InitializingObject<Self>) {
            obj.init_template();
        }
    }

    impl ObjectImpl for PlaylistView {
        fn constructed(&self) {
            self.parent_constructed();
            self.obj().setup_list();
            let obj = self.obj().downgrade();
            self.play_button.connect_clicked(move |_| {
                if let Some(obj) = obj.upgrade() {
                    let uris = obj.imp().uris.borrow().to_vec();
                    if !uris.is_empty() {
                        Application::default().play_uris(uris, 0);
                    }
                }
            });
            let obj = self.obj().downgrade();
            self.shuffle_button.connect_clicked(move |_| {
                if let Some(obj) = obj.upgrade() {
                    let uris = obj.imp().uris.borrow().to_vec();
                    if !uris.is_empty() {
                        Application::default().shuffle_uris(uris);
                    }
                }
            });
        }
    }

    impl WidgetImpl for PlaylistView {}
    impl BinImpl for PlaylistView {}
}

glib::wrapper! {
    pub struct PlaylistView(ObjectSubclass<imp::PlaylistView>)
        @extends adw::Bin, gtk::Widget,
        @implements gtk::Accessible, gtk::Buildable, gtk::ConstraintTarget;
}

impl Default for PlaylistView {
    fn default() -> Self {
        glib::Object::new()
    }
}

impl PlaylistView {
    fn setup_list(&self) {
        let imp = self.imp();
        let store = gtk::gio::ListStore::new::<glib::Object>();
        let marker: glib::Object = glib::Object::new();
        let factory = gtk::SignalListItemFactory::new();
        let header = imp.header.get();
        let m = marker.clone();
        factory.connect_bind(move |_, item| {
            let item = item.downcast_ref::<gtk::ListItem>().unwrap();
            let Some(obj) = item.item() else { return };
            if obj == m {
                item.set_activatable(false);
                item.set_selectable(false);
                item.set_child(Some(&header));
                return;
            }
            item.set_activatable(true);
            let Ok(song) = obj.downcast::<Song>() else {
                return;
            };
            let row = match item.child().and_downcast::<SongRow>() {
                Some(row) => row,
                None => {
                    let row = SongRow::new(Leading::Cover);
                    item.set_child(Some(&row));
                    row
                }
            };
            let menu_song = song.clone();
            row.bind(
                &song,
                &song_list::subtitle(&song, true),
                Some(crate::context::menu_fn(move || {
                    menus::song_menu(&menu_song, true)
                })),
            );
        });
        let header = imp.header.get();
        factory.connect_unbind(move |_, item| {
            let item = item.downcast_ref::<gtk::ListItem>().unwrap();
            if item.child().as_ref() == Some(header.upcast_ref()) {
                item.set_child(None::<&gtk::Widget>);
            } else if let Some(row) = item.child().and_downcast::<SongRow>() {
                row.unbind();
            }
        });
        imp.list_view.set_factory(Some(&factory));
        imp.list_view
            .set_model(Some(&gtk::NoSelection::new(Some(store.clone()))));
        let this = self.downgrade();
        imp.list_view.connect_activate(move |_, position| {
            let Some(this) = this.upgrade() else { return };
            if position == 0 {
                return;
            }
            let uris = this.imp().uris.borrow().to_vec();
            Application::default().play_uris(uris, position - 1);
        });
        let _ = imp.store.set(store);
        let _ = imp.marker.set(marker);
    }

    pub fn load(&self, id: &str) {
        self.imp().stack.set_visible_child_name("loading");
        let id = id.to_string();
        self.imp().request.start(
            self,
            move |c| async move { c.library_playlist(id).await },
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

    fn show(&self, detail: PlaylistDetail) {
        let imp = self.imp();
        let p = &detail.playlist;
        imp.name_label.set_label(&p.name);
        let description = p.description.clone().unwrap_or_default();
        imp.description_label.set_label(&description);
        imp.description_label.set_visible(!description.is_empty());
        let artwork = p
            .artwork_url
            .clone()
            .or_else(|| detail.tracks.first().and_then(|t| t.artwork_url.clone()));
        imp.cover.set_url(artwork.unwrap_or_default());
        let songs: Vec<Song> = detail.tracks.iter().map(Song::from_catalog).collect();
        let total = songs.iter().map(Song::duration_ms).sum();
        imp.info_label
            .set_label(&info_line(None, songs.len(), total));
        let uris: Rc<[String]> = songs.iter().map(Song::uri).collect();
        let menu_uris = uris.clone();
        crate::context::lazy_menu(
            &imp.menu_button,
            Some(crate::context::menu_fn(move || {
                menus::enqueue_section(&menu_uris)
            })),
        );
        imp.play_button.set_sensitive(!songs.is_empty());
        imp.shuffle_button.set_sensitive(!songs.is_empty());
        imp.uris.replace(uris.clone());
        let store = imp.store.get().unwrap();
        let mut items: Vec<glib::Object> = vec![imp.marker.get().unwrap().clone()];
        items.extend(songs.iter().map(|s| s.clone().upcast()));
        store.splice(0, store.n_items(), &items);
        imp.scroller.vadjustment().set_value(0.0);
        imp.stack.set_visible_child_name("playlist");
    }
}

pub fn playlist_page(uri: &str) -> adw::NavigationPage {
    let view = PlaylistView::default();
    let toolbar = adw::ToolbarView::new();
    toolbar.add_top_bar(&adw::HeaderBar::new());
    toolbar.set_content(Some(&view));
    let page = adw::NavigationPage::new(&toolbar, "Playlist");
    page.set_tag(Some(uri));
    view.load(uri.strip_prefix("am:library-playlist:").unwrap_or(uri));
    page
}

pub fn playlist_view(uri: &str) -> PlaylistView {
    let view = PlaylistView::default();
    view.load(uri.strip_prefix("am:library-playlist:").unwrap_or(uri));
    view
}
