use std::cell::{Cell, RefCell};

use adw::prelude::*;
use adw::subclass::prelude::*;
use applemusicd_client::proto::ArtistDetail;
use applemusicd_client::proto::uri::{Kind, Uri};
use gtk::{CompositeTemplate, glib};

use crate::album_page::year;
use crate::application::{Application, error_message};
use crate::cover::Cover;
use crate::search_page::album_tile;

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
        #[property(get)]
        pub title: RefCell<String>,
        pub generation: Cell<u64>,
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
    impl ObjectImpl for ArtistView {}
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
        let imp = self.imp();
        let generation = imp.generation.get() + 1;
        imp.generation.set(generation);
        imp.stack.set_visible_child_name("loading");
        let Some(uri) = Uri::parse(uri) else {
            self.show_error("Not an artist");
            return;
        };
        let Some(client) = Application::default().session().client() else {
            self.show_error("Not connected to applemusicd");
            return;
        };
        let this = self.downgrade();
        glib::spawn_future_local(async move {
            let result = match uri.kind {
                Kind::LibraryArtist => client.library_artist(uri.id).await,
                _ => client.artist(uri.id).await,
            };
            let Some(this) = this.upgrade() else { return };
            if this.imp().generation.get() != generation {
                return;
            }
            match result {
                Ok(detail) => this.show(detail),
                Err(e) => this.show_error(&error_message(&e)),
            }
        });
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
        imp.cover
            .set_url(detail.artist.artwork_url.clone().unwrap_or_default());
        imp.albums_box.remove_all();
        for album in &detail.albums {
            let tile = album_tile(album, year(album.release_date.as_deref()).unwrap_or(""));
            imp.albums_box.append(&tile);
        }
        imp.stack.set_visible_child_name("artist");
    }
}

pub fn artist_page(uri: &str) -> adw::NavigationPage {
    let view = ArtistView::default();
    let toolbar = adw::ToolbarView::new();
    toolbar.add_top_bar(&adw::HeaderBar::new());
    toolbar.set_content(Some(&view));
    let page = adw::NavigationPage::new(&toolbar, "Artist");
    page.set_tag(Some(uri));
    view.bind_property("title", &page, "title")
        .transform_to(|_, t: String| (!t.is_empty()).then_some(t))
        .build();
    view.load(uri);
    page
}
