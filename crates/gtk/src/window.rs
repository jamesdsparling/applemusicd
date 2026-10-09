use adw::prelude::*;
use adw::subclass::prelude::*;
use gtk::{CompositeTemplate, glib};

use crate::album_page::AlbumPage;
use crate::albums_view::AlbumsView;
use crate::application::Application;
use crate::artist_page::artist_page;
use crate::library_split::LibrarySplit;
use crate::player_bar::PlayerBar;
use crate::queue_page::QueuePage;
use crate::search_page::SearchPage;
use crate::settings::settings;

mod imp {
    use super::*;

    #[derive(CompositeTemplate, Default)]
    #[template(file = "ui/window.blp")]
    pub struct Window {
        #[template_child]
        pub toast_overlay: TemplateChild<adw::ToastOverlay>,
        #[template_child]
        pub connection_stack: TemplateChild<gtk::Stack>,
        #[template_child]
        pub navigation_view: TemplateChild<adw::NavigationView>,
        #[template_child]
        pub stack: TemplateChild<adw::ViewStack>,
        #[template_child]
        pub player_bar: TemplateChild<PlayerBar>,
        #[template_child]
        pub search_bar: TemplateChild<gtk::SearchBar>,
        #[template_child]
        pub search_entry: TemplateChild<gtk::SearchEntry>,
        #[template_child]
        pub main_stack: TemplateChild<gtk::Stack>,
        #[template_child]
        pub search_page: TemplateChild<SearchPage>,
        pub settings: std::cell::OnceCell<gtk::gio::Settings>,
    }

    #[glib::object_subclass]
    impl ObjectSubclass for Window {
        const NAME: &'static str = "AmWindow";
        type Type = super::Window;
        type ParentType = adw::ApplicationWindow;

        fn class_init(klass: &mut Self::Class) {
            PlayerBar::ensure_type();
            QueuePage::ensure_type();
            SearchPage::ensure_type();
            AlbumsView::ensure_type();
            LibrarySplit::ensure_type();
            klass.install_action("win.view", Some(glib::VariantTy::STRING), |win, _, view| {
                if let Some(view) = view.and_then(String::from_variant) {
                    let imp = win.imp();
                    imp.search_bar.set_search_mode(false);
                    imp.navigation_view.pop_to_tag("main");
                    imp.stack.set_visible_child_name(&view);
                }
            });
            klass.install_action("win.search", None, |win, _, _| {
                let bar = &win.imp().search_bar;
                bar.set_search_mode(!bar.is_search_mode());
            });
            klass.install_action(
                "win.show-album",
                Some(glib::VariantTy::STRING),
                |win, _, id| {
                    if let Some(id) = id.and_then(String::from_variant) {
                        win.push_unique(AlbumPage::new(&id).upcast());
                    }
                },
            );
            klass.install_action(
                "win.show-artist",
                Some(glib::VariantTy::STRING),
                |win, _, id| {
                    if let Some(id) = id.and_then(String::from_variant) {
                        win.push_unique(artist_page(&id));
                    }
                },
            );
            klass.bind_template();
        }

        fn instance_init(obj: &glib::subclass::InitializingObject<Self>) {
            obj.init_template();
        }
    }

    impl ObjectImpl for Window {
        fn constructed(&self) {
            self.parent_constructed();
            self.obj().setup();
        }
    }

    impl WidgetImpl for Window {}

    impl WindowImpl for Window {
        fn close_request(&self) -> glib::Propagation {
            self.obj().save_state();
            self.parent_close_request()
        }
    }
    impl ApplicationWindowImpl for Window {}
    impl AdwApplicationWindowImpl for Window {}
}

glib::wrapper! {
    pub struct Window(ObjectSubclass<imp::Window>)
        @extends adw::ApplicationWindow, gtk::ApplicationWindow, gtk::Window, gtk::Widget,
        @implements gtk::gio::ActionGroup, gtk::gio::ActionMap, gtk::Accessible, gtk::Buildable,
                    gtk::ConstraintTarget, gtk::Native, gtk::Root, gtk::ShortcutManager;
}

impl Window {
    pub fn new(app: &Application) -> Self {
        glib::Object::builder().property("application", app).build()
    }

    fn restore_state(&self) {
        let s = settings();
        self.set_default_size(s.int("window-width"), s.int("window-height"));
        if s.boolean("window-maximized") {
            self.maximize();
        }
        self.imp()
            .stack
            .set_visible_child_name(&s.string("last-view"));
        let _ = self.imp().settings.set(s);
    }

    fn save_state(&self) {
        let Some(s) = self.imp().settings.get() else {
            return;
        };
        let (w, h) = self.default_size();
        let _ = s.set_int("window-width", w);
        let _ = s.set_int("window-height", h);
        let _ = s.set_boolean("window-maximized", self.is_maximized());
        if let Some(view) = self.imp().stack.visible_child_name() {
            let _ = s.set_string("last-view", &view);
        }
    }

    fn setup(&self) {
        self.restore_state();
        let player = Application::default().player();
        player
            .bind_property(
                "connected",
                &*self.imp().connection_stack,
                "visible-child-name",
            )
            .transform_to(|_, connected: bool| {
                Some(if connected {
                    "connected"
                } else {
                    "disconnected"
                })
            })
            .sync_create()
            .build();
        player
            .bind_property("has-track", &*self.imp().player_bar, "visible")
            .sync_create()
            .build();

        let imp = self.imp();
        imp.search_bar.set_key_capture_widget(Some(self));
        imp.search_bar.connect_entry(&*imp.search_entry);
        let this = self.downgrade();
        imp.search_bar
            .connect_search_mode_enabled_notify(move |bar| {
                let Some(this) = this.upgrade() else { return };
                let imp = this.imp();
                if bar.is_search_mode() {
                    imp.main_stack.set_visible_child_name("search");
                    imp.search_entry.grab_focus();
                } else {
                    imp.main_stack.set_visible_child_name("browse");
                }
            });
        let this = self.downgrade();
        imp.search_entry.connect_search_changed(move |entry| {
            if let Some(this) = this.upgrade() {
                this.imp().search_page.search(&entry.text());
            }
        });
    }

    fn push_unique(&self, page: adw::NavigationPage) {
        let nav = &self.imp().navigation_view;
        if let Some(tag) = page.tag()
            && nav.visible_page().and_then(|p| p.tag()) == Some(tag)
        {
            return;
        }
        nav.push(&page);
    }

    pub fn toast(&self, message: &str) {
        self.imp().toast_overlay.add_toast(adw::Toast::new(message));
    }
}
