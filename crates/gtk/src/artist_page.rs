use adw::prelude::*;
use adw::subclass::prelude::*;
use applemusicd_client::proto::ArtistDetail;
use gtk::{CompositeTemplate, glib};

use crate::album_page::year;
use crate::application::{Application, error_message};
use crate::cover::Cover;
use crate::search_page::album_tile;

mod imp {
    use super::*;

    #[derive(CompositeTemplate, Default)]
    #[template(file = "ui/artist-page.blp")]
    pub struct ArtistPage {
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
    }

    #[glib::object_subclass]
    impl ObjectSubclass for ArtistPage {
        const NAME: &'static str = "AmArtistPage";
        type Type = super::ArtistPage;
        type ParentType = adw::NavigationPage;

        fn class_init(klass: &mut Self::Class) {
            Cover::ensure_type();
            klass.bind_template();
        }

        fn instance_init(obj: &glib::subclass::InitializingObject<Self>) {
            obj.init_template();
        }
    }

    impl ObjectImpl for ArtistPage {}
    impl WidgetImpl for ArtistPage {}
    impl NavigationPageImpl for ArtistPage {}
}

glib::wrapper! {
    pub struct ArtistPage(ObjectSubclass<imp::ArtistPage>)
        @extends adw::NavigationPage, gtk::Widget,
        @implements gtk::Accessible, gtk::Buildable, gtk::ConstraintTarget;
}

impl ArtistPage {
    pub fn new(id: &str) -> Self {
        let page: Self = glib::Object::new();
        page.set_tag(Some(&format!("artist:{id}")));
        page.load(id.to_string());
        page
    }

    fn load(&self, id: String) {
        let Some(client) = Application::default().session().client() else {
            self.show_error("Not connected to applemusicd");
            return;
        };
        let this = self.downgrade();
        glib::spawn_future_local(async move {
            let result = client.artist(id).await;
            let Some(this) = this.upgrade() else { return };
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
        self.set_title(&detail.artist.name);
        imp.name_label.set_label(&detail.artist.name);
        imp.cover
            .set_url(detail.artist.artwork_url.clone().unwrap_or_default());
        for album in &detail.albums {
            let tile = album_tile(album, year(album.release_date.as_deref()).unwrap_or(""));
            imp.albums_box.append(&tile);
        }
        imp.stack.set_visible_child_name("artist");
    }
}
