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
use crate::song_row::Leading;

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
        pub menu_button: TemplateChild<gtk::MenuButton>,
        #[template_child]
        pub tracks_bin: TemplateChild<adw::Bin>,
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
            let obj = self.obj().downgrade();
            self.play_button.connect_clicked(move |_| {
                if let Some(obj) = obj.upgrade() {
                    let uris = obj.imp().uris.borrow().to_vec();
                    if !uris.is_empty() {
                        Application::default().play_uris(uris, 0);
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
        imp.menu_button
            .set_menu_model(Some(&menus::enqueue_section(&uris)));
        imp.play_button.set_sensitive(!songs.is_empty());
        imp.uris.replace(uris.clone());
        imp.tracks_bin.set_child(Some(&song_list::build(
            &songs,
            song_list::Options {
                leading: Leading::Cover,
                show_album: true,
                context: Some((uris, 0)),
            },
        )));
        imp.scroller.vadjustment().set_value(0.0);
        imp.stack.set_visible_child_name("playlist");
    }
}
