use std::cell::{Cell, OnceCell};

use applemusicd_client::proto::PinnedItem;

use adw::prelude::*;
use adw::subclass::prelude::*;
use gtk::{CompositeTemplate, gio, glib};

use applemusicd_client::proto::uri::{Kind, Uri};

use crate::album_page::AlbumPage;
use crate::application::Application;
use crate::artist_page::artist_page;
use crate::player_bar::PlayerBar;
use crate::playlist_view::playlist_page;
use crate::settings::settings;
use crate::tab::Tab;

pub const SECTIONS: &[(&str, &str, &str, &str)] = &[
    ("", "search", "Search", "system-search-symbolic"),
    (
        "Library",
        "recent",
        "Recently Added",
        "document-open-recent-symbolic",
    ),
    (
        "Library",
        "albums",
        "Albums",
        "media-optical-cd-audio-symbolic",
    ),
    ("Library", "artists", "Artists", "avatar-default-symbolic"),
    ("Library", "songs", "Songs", "audio-x-generic-symbolic"),
    (
        "Library",
        "playlists",
        "Playlists",
        "view-list-bullet-symbolic",
    ),
    (
        "Playing",
        "queue",
        "Queue",
        "media-playlist-consecutive-symbolic",
    ),
];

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
        pub incompatible_page: TemplateChild<adw::StatusPage>,
        #[template_child]
        pub split: TemplateChild<adw::OverlaySplitView>,
        #[template_child]
        pub sidebar: TemplateChild<gtk::ListBox>,
        #[template_child]
        pub tab_view: TemplateChild<adw::TabView>,
        #[template_child]
        pub tab_overview: TemplateChild<adw::TabOverview>,
        #[template_child]
        pub window_title: TemplateChild<adw::WindowTitle>,
        #[template_child]
        pub back_button: TemplateChild<gtk::Button>,
        #[template_child]
        pub header_controls: TemplateChild<gtk::Stack>,
        #[template_child]
        pub header_more: TemplateChild<gtk::MenuButton>,
        #[template_child]
        pub narrow_breakpoint: TemplateChild<adw::Breakpoint>,
        #[template_child]
        pub album_sort_menu: TemplateChild<gio::Menu>,
        #[template_child]
        pub song_sort_menu: TemplateChild<gio::Menu>,
        #[template_child]
        pub albums_play_button: TemplateChild<gtk::Button>,
        #[template_child]
        pub albums_shuffle_button: TemplateChild<gtk::Button>,
        #[template_child]
        pub songs_play_button: TemplateChild<gtk::Button>,
        #[template_child]
        pub songs_shuffle_button: TemplateChild<gtk::Button>,
        #[template_child]
        pub player_bar: TemplateChild<PlayerBar>,
        #[template_child]
        pub sidebar_body: TemplateChild<gtk::Box>,
        #[template_child]
        pub large_art_button: TemplateChild<gtk::Button>,
        #[template_child]
        pub large_art: TemplateChild<gtk::Picture>,
        #[template_child]
        pub large_art_placeholder: TemplateChild<gtk::Image>,
        pub large_art_generation: Cell<u64>,
        pub settings: OnceCell<gio::Settings>,
        pub syncing: Cell<bool>,
    }

    #[glib::object_subclass]
    impl ObjectSubclass for Window {
        const NAME: &'static str = "AmWindow";
        type Type = super::Window;
        type ParentType = adw::ApplicationWindow;

        fn class_init(klass: &mut Self::Class) {
            PlayerBar::ensure_type();
            klass.install_action("nav.view", Some(glib::VariantTy::STRING), |win, _, view| {
                if let Some(view) = view.and_then(String::from_variant) {
                    win.select_section(&view);
                }
            });
            klass.install_action("nav.search", None, |win, _, _| {
                win.select_section("search");
                win.current_tab().focus_search();
            });
            klass.install_action(
                "nav.show-album",
                Some(glib::VariantTy::STRING),
                |win, _, uri| {
                    if let Some(uri) = uri.and_then(String::from_variant)
                        && !win.current_tab().shows(&uri)
                    {
                        win.push_unique(AlbumPage::new(&uri).upcast());
                    }
                },
            );
            klass.install_action(
                "nav.show-artist",
                Some(glib::VariantTy::STRING),
                |win, _, uri| {
                    if let Some(uri) = uri.and_then(String::from_variant)
                        && !win.current_tab().shows(&uri)
                    {
                        win.push_unique(artist_page(&uri));
                    }
                },
            );
            klass.install_action(
                "nav.open-catalog",
                Some(glib::VariantTy::STRING),
                |win, _, uri| {
                    if let Some(uri) = uri.and_then(String::from_variant) {
                        win.open_catalog(&uri);
                    }
                },
            );
            klass.install_action(
                "nav.show-playlist",
                Some(glib::VariantTy::STRING),
                |win, _, uri| {
                    if let Some(uri) = uri.and_then(String::from_variant)
                        && !win.current_tab().shows(&uri)
                    {
                        win.push_unique(playlist_page(&uri));
                    }
                },
            );
            klass.install_action(
                "nav.new-tab",
                Some(glib::VariantTy::STRING),
                |win, _, uri| {
                    if let Some(uri) = uri.and_then(String::from_variant) {
                        win.open_in_new_tab(&uri);
                    }
                },
            );
            klass.install_action(
                "nav.new-section-tab",
                Some(glib::VariantTy::STRING),
                |win, _, name| {
                    if let Some(name) = name.and_then(String::from_variant) {
                        win.open_section_in_new_tab(&name);
                    }
                },
            );
            klass.install_action("tab.new", None, |win, _, _| {
                win.new_tab();
            });
            klass.install_action("tab.overview", None, |win, _, _| {
                win.imp().tab_overview.set_open(true);
            });
            klass.install_action("tab.close", None, |win, _, _| {
                win.close_current_tab();
            });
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

pub fn section_accels() -> impl Iterator<Item = (&'static str, &'static str, String)> {
    SECTIONS
        .iter()
        .filter(|s| s.1 != "search")
        .enumerate()
        .map(|(i, s)| (s.1, s.2, format!("<Alt>{}", i + 1)))
}

fn sidebar_row(name: &str, title: &str, icon: &str) -> gtk::ListBoxRow {
    let row = sidebar_row_with(name, title, &gtk::Image::from_icon_name(icon));
    let section = name.to_string();
    crate::context::attach(&row, move |_, _, _| {
        Some(crate::menus::section_menu(&section).upcast())
    });
    row
}

fn sidebar_row_with(name: &str, title: &str, icon: &impl IsA<gtk::Widget>) -> gtk::ListBoxRow {
    let content = gtk::Box::new(gtk::Orientation::Horizontal, 12);
    content.append(icon);
    let label = gtk::Label::new(Some(title));
    label.set_xalign(0.0);
    content.append(&label);
    let row = gtk::ListBoxRow::new();
    row.set_child(Some(&content));
    row.set_widget_name(name);
    row
}

pub const PIN_PREFIX: &str = "pin:";

fn pin_row(pin: &PinnedItem) -> gtk::ListBoxRow {
    let cover = crate::cover::Cover::default();
    cover.set_size(24);
    if pin.kind == "artist" {
        cover.add_css_class("circular");
    }
    cover.set_url(pin.artwork_url.clone().unwrap_or_default());
    let row = sidebar_row_with(&format!("{PIN_PREFIX}{}", pin.uri), &pin.title, &cover);
    row.set_tooltip_text(Some(&pin.title));
    if let Some(label) = row
        .child()
        .and_then(|c| c.last_child())
        .and_downcast::<gtk::Label>()
    {
        label.set_ellipsize(gtk::pango::EllipsizeMode::End);
    }
    let uri = pin.uri.clone();
    crate::context::attach(&row, move |_, _, _| {
        Some(crate::menus::pin_menu(&uri).upcast())
    });
    row
}

fn group_of(row: &gtk::ListBoxRow) -> &'static str {
    let name = row.widget_name();
    if name.starts_with(PIN_PREFIX) {
        return "Pins";
    }
    SECTIONS
        .iter()
        .find(|s| s.1 == name.as_str())
        .map_or("", |s| s.0)
}

impl Window {
    pub fn new(app: &Application) -> Self {
        glib::Object::builder().property("application", app).build()
    }

    fn setup(&self) {
        let imp = self.imp();
        let s = settings();
        for key in [
            "album-sort",
            "album-favourites",
            "album-pane",
            "song-sort",
            "song-favourites",
            "artist-favourites",
            "large-art",
        ] {
            self.add_action(&s.create_action(key));
        }
        let _ = imp.settings.set(s);

        for (_, name, title, icon) in SECTIONS {
            imp.sidebar.append(&sidebar_row(name, title, icon));
        }
        imp.sidebar.set_header_func(|row, before| {
            let group = group_of(row);
            if group.is_empty() || before.is_some_and(|b| group_of(b) == group) {
                row.set_header(None::<&gtk::Widget>);
                return;
            }
            let label = gtk::Label::new(Some(group));
            label.set_xalign(0.0);
            label.add_css_class("heading");
            label.add_css_class("dim-label");
            label.add_css_class("sidebar-heading");
            row.set_header(Some(&label));
        });
        let this = self.downgrade();
        imp.sidebar.connect_row_selected(move |_, row| {
            if let (Some(this), Some(row)) = (this.upgrade(), row)
                && !this.imp().syncing.get()
                && !row.widget_name().starts_with(PIN_PREFIX)
            {
                this.current_tab().show_section(&row.widget_name());
            }
        });
        let this = self.downgrade();
        imp.sidebar.connect_row_activated(move |_, row| {
            if let Some(this) = this.upgrade() {
                if let Some(uri) = row.widget_name().strip_prefix(PIN_PREFIX) {
                    this.show_pin(uri);
                }
                this.hide_overlay_sidebar();
            }
        });

        for (button, shuffle) in [
            (&*imp.albums_play_button, false),
            (&*imp.albums_shuffle_button, true),
            (&*imp.songs_play_button, false),
            (&*imp.songs_shuffle_button, true),
        ] {
            let this = self.downgrade();
            button.connect_clicked(move |_| {
                if let Some(this) = this.upgrade() {
                    this.current_tab().play_section(shuffle);
                }
            });
        }
        let play_section = gio::SimpleAction::new("play-section", Some(glib::VariantTy::BOOLEAN));
        let this = self.downgrade();
        play_section.connect_activate(move |_, param| {
            if let (Some(this), Some(shuffle)) =
                (this.upgrade(), param.and_then(bool::from_variant))
            {
                this.current_tab().play_section(shuffle);
            }
        });
        self.add_action(&play_section);
        self.connect_current_breakpoint_notify(|this| this.sync_header());
        let this = self.downgrade();
        imp.back_button.connect_clicked(move |_| {
            if let Some(this) = this.upgrade() {
                this.current_tab().pop();
            }
        });

        let tab = self.new_tab_widget();
        self.add_tab(&tab);
        imp.tab_view.connect_selected_page_notify({
            let this = self.downgrade();
            move |_| {
                if let Some(this) = this.upgrade() {
                    this.sync_tabs();
                }
            }
        });
        imp.tab_view.connect_n_pages_notify({
            let this = self.downgrade();
            move |_| {
                if let Some(this) = this.upgrade() {
                    this.sync_tab_actions();
                }
            }
        });
        imp.tab_overview.connect_create_tab({
            let this = self.downgrade();
            move |_| {
                let this = this.upgrade().expect("window outlives its overview");
                let tab = this.new_tab();
                this.imp().tab_view.page(&tab)
            }
        });
        self.sync_tab_actions();

        let player = Application::default().player();
        let this = self.downgrade();
        let sync_connection = move |p: &crate::model::Player| {
            let Some(this) = this.upgrade() else { return };
            let imp = this.imp();
            let page = match (p.connected(), p.incompatible()) {
                (true, _) => "connected",
                (false, 0) => "disconnected",
                (false, v) => {
                    imp.incompatible_page.set_description(Some(&format!(
                        "The running applemusicd speaks protocol {v}, but this app needs protocol {}. Update one of them so they match.",
                        applemusicd_client::proto::PROTOCOL_VERSION
                    )));
                    "incompatible"
                }
            };
            imp.connection_stack.set_visible_child_name(page);
        };
        sync_connection(&player);
        player.connect_connected_notify(sync_connection.clone());
        player.connect_incompatible_notify(sync_connection);
        player
            .bind_property("has-track", &*imp.player_bar, "visible")
            .sync_create()
            .build();
        self.setup_large_art();

        let library = Application::default().library();
        let this = self.downgrade();
        library.connect_pins_notify(move |_| {
            if let Some(this) = this.upgrade() {
                this.refresh_pins();
            }
        });

        self.export_navigation();
        crate::debug::install(self);
        self.restore_state();
    }

    fn export_navigation(&self) {
        for (name, param) in [
            ("view", Some(glib::VariantTy::STRING)),
            ("search", None),
            ("show-album", Some(glib::VariantTy::STRING)),
            ("show-artist", Some(glib::VariantTy::STRING)),
            ("open-catalog", Some(glib::VariantTy::STRING)),
            ("show-playlist", Some(glib::VariantTy::STRING)),
            ("new-tab", Some(glib::VariantTy::STRING)),
            ("new-section-tab", Some(glib::VariantTy::STRING)),
        ] {
            let action = gtk::gio::SimpleAction::new(name, param);
            let this = self.downgrade();
            action.connect_activate(move |_, param| {
                if let Some(this) = this.upgrade() {
                    let _ = WidgetExt::activate_action(&this, &format!("nav.{name}"), param);
                }
            });
            self.add_action(&action);
        }
    }

    fn setup_large_art(&self) {
        let imp = self.imp();
        imp.sidebar_body
            .set_layout_manager(Some(crate::sidebar_layout::SidebarLayout::new()));
        let player = Application::default().player();
        let settings = settings();
        let this = self.downgrade();
        let sync = move || {
            if let Some(this) = this.upgrade() {
                this.sync_large_art();
            }
        };
        settings.connect_changed(Some("large-art"), {
            let sync = sync.clone();
            move |_, _| sync()
        });
        imp.split.connect_collapsed_notify({
            let sync = sync.clone();
            move |_| sync()
        });
        imp.split.connect_show_sidebar_notify({
            let sync = sync.clone();
            move |_| sync()
        });
        player.connect_has_track_notify({
            let sync = sync.clone();
            move |_| sync()
        });
        player.connect_artwork_url_notify({
            let sync = sync.clone();
            move |_| sync()
        });
        imp.large_art_button.connect_clicked({
            let settings = settings.clone();
            move |_| {
                let _ = settings.set_boolean("large-art", false);
            }
        });
        let click = gtk::GestureClick::new();
        click.connect_released(move |_, _, _, _| {
            let _ = settings.set_boolean("large-art", true);
        });
        imp.player_bar.imp().cover.add_controller(click);
        sync();
    }

    fn sync_large_art(&self) {
        let imp = self.imp();
        let player = Application::default().player();
        let sidebar_visible = !imp.split.is_collapsed() || imp.split.shows_sidebar();
        let large = settings().boolean("large-art") && player.has_track();
        imp.large_art_button.set_visible(large);
        imp.player_bar
            .imp()
            .cover
            .set_visible(!(large && sidebar_visible));
        let generation = imp.large_art_generation.get() + 1;
        imp.large_art_generation.set(generation);
        let url = player.artwork_url();
        if !large || url.is_empty() {
            imp.large_art.set_paintable(None::<&gtk::gdk::Paintable>);
            imp.large_art_placeholder.set_visible(true);
            return;
        }
        let pixels = 520 * self.scale_factor().max(1) as u32;
        let wanted = self.downgrade();
        let target = self.downgrade();
        crate::artwork::load(
            &url,
            pixels,
            move || {
                wanted
                    .upgrade()
                    .is_some_and(|w| w.imp().large_art_generation.get() == generation)
            },
            move |texture| {
                if let Some(this) = target.upgrade()
                    && this.imp().large_art_generation.get() == generation
                {
                    this.imp().large_art.set_paintable(Some(texture));
                    this.imp().large_art_placeholder.set_visible(false);
                }
            },
        );
    }

    pub fn current_tab(&self) -> Tab {
        self.imp()
            .tab_view
            .selected_page()
            .and_then(|p| p.child().downcast::<Tab>().ok())
            .expect("a tab is always open")
    }

    fn new_tab_widget(&self) -> Tab {
        Tab::new(&self.imp().split)
    }

    fn add_tab(&self, tab: &Tab) {
        let view = &self.imp().tab_view;
        let page = view.add_page(tab, view.selected_page().as_ref());
        tab.bind_property("title", &page, "title")
            .sync_create()
            .build();
        tab.bind_property("icon-name", &page, "icon")
            .transform_to(|_, name: String| Some(gio::ThemedIcon::new(&name).upcast::<gio::Icon>()))
            .sync_create()
            .build();
        for property in ["title", "controls", "can-pop"] {
            let this = self.downgrade();
            let weak = tab.downgrade();
            tab.connect_notify_local(Some(property), move |_, _| {
                if let (Some(this), Some(tab)) = (this.upgrade(), weak.upgrade())
                    && tab == this.current_tab()
                {
                    this.sync_header();
                }
            });
        }
        view.set_selected_page(&page);
    }

    fn sync_header(&self) {
        let imp = self.imp();
        let tab = self.current_tab();
        imp.window_title.set_title(&tab.title());
        let controls = tab.controls();
        imp.header_controls
            .set_visible_child_name(if controls.is_empty() {
                "none"
            } else {
                &controls
            });
        let narrow = self.current_breakpoint().as_ref() == Some(&*imp.narrow_breakpoint);
        let menu = if narrow {
            self.header_menu(&controls)
        } else {
            None
        };
        imp.header_controls.set_visible(menu.is_none());
        crate::context::lazy_menu(&imp.header_more, menu);
        imp.back_button.set_visible(tab.can_pop());
    }

    fn header_menu(&self, controls: &str) -> Option<crate::context::MenuFn> {
        let imp = self.imp();
        let (prefix, pane, sort) = match controls {
            "albums" => ("album", true, imp.album_sort_menu.clone()),
            "songs" => ("song", false, imp.song_sort_menu.clone()),
            _ => return None,
        };
        Some(crate::context::menu_fn(move || {
            let menu = gio::Menu::new();
            let play = gio::Menu::new();
            play.append(Some("Play"), Some("win.play-section(false)"));
            play.append(Some("Shuffle"), Some("win.play-section(true)"));
            menu.append_section(None, &play);
            let view = gio::Menu::new();
            if pane {
                view.append(Some("Show Albums Beside the List"), Some("win.album-pane"));
            }
            view.append(
                Some("Only Favourites"),
                Some(&format!("win.{prefix}-favourites")),
            );
            menu.append_section(None, &view);
            menu.append_section(Some("Sort"), &sort);
            menu
        }))
    }

    fn open_section_in_new_tab(&self, name: &str) {
        let tab = self.new_tab();
        tab.show_section(name);
        self.sync_header();
        self.sync_sidebar(&tab.section());
        self.hide_overlay_sidebar();
    }

    fn new_tab(&self) -> Tab {
        let tab = self.new_tab_widget();
        self.add_tab(&tab);
        tab.show_section("albums");
        self.sync_tabs();
        tab
    }

    fn open_in_new_tab(&self, uri: &str) {
        let page: adw::NavigationPage = match Uri::parse(uri).map(|u| u.kind) {
            Some(Kind::Album | Kind::LibraryAlbum) => AlbumPage::new(uri).upcast(),
            Some(Kind::Artist | Kind::LibraryArtist) => artist_page(uri),
            Some(Kind::LibraryPlaylist) => playlist_page(uri),
            _ => return,
        };
        let tab = self.new_tab();
        tab.push_unique(page);
        self.hide_overlay_sidebar();
    }

    fn close_current_tab(&self) {
        let view = &self.imp().tab_view;
        if view.n_pages() > 1
            && let Some(page) = view.selected_page()
        {
            view.close_page(&page);
        }
    }

    fn sync_tab_actions(&self) {
        self.action_set_enabled("tab.close", self.imp().tab_view.n_pages() > 1);
    }

    fn sync_tabs(&self) {
        let view = &self.imp().tab_view;
        for i in 0..view.n_pages() {
            let page = view.nth_page(i);
            if let Ok(tab) = page.child().downcast::<Tab>() {
                tab.set_active(page.is_selected());
            }
        }
        if view.selected_page().is_some() {
            self.sync_header();
            self.sync_sidebar(&self.current_tab().section());
        }
    }

    fn sync_sidebar(&self, section: &str) {
        let imp = self.imp();
        imp.syncing.set(true);
        let mut found = false;
        let mut row = imp.sidebar.first_child();
        while let Some(r) = row {
            if let Ok(r) = r.clone().downcast::<gtk::ListBoxRow>()
                && r.widget_name() == section
            {
                imp.sidebar.select_row(Some(&r));
                found = true;
                break;
            }
            row = r.next_sibling();
        }
        if !found {
            imp.sidebar.unselect_all();
        }
        imp.syncing.set(false);
    }

    pub fn select_section(&self, name: &str) {
        let imp = self.imp();
        let mut row = imp.sidebar.first_child();
        while let Some(r) = row {
            if let Ok(r) = r.clone().downcast::<gtk::ListBoxRow>()
                && r.widget_name() == name
            {
                imp.syncing.set(true);
                imp.sidebar.select_row(Some(&r));
                imp.syncing.set(false);
                break;
            }
            row = r.next_sibling();
        }
        if let Some(uri) = name.strip_prefix(PIN_PREFIX) {
            self.show_pin(uri);
        } else {
            self.current_tab().show_section(name);
        }
        self.hide_overlay_sidebar();
    }

    fn refresh_pins(&self) {
        let this = self.downgrade();
        Application::default().spawn(
            async move { crate::application::connected()?.library_pins().await },
            move |_, pins| {
                if let Some(this) = this.upgrade() {
                    this.show_pins(&pins.items);
                }
            },
        );
    }

    fn show_pins(&self, pins: &[PinnedItem]) {
        let imp = self.imp();
        let library = Application::default().library();
        library.set_pinned(pins.iter().map(|p| p.uri.clone()).collect());
        let selected = imp.sidebar.selected_row().map(|r| r.widget_name());
        let mut old = Vec::new();
        let mut at = 0;
        let mut row = imp.sidebar.first_child();
        while let Some(r) = row {
            row = r.next_sibling();
            if let Ok(r) = r.downcast::<gtk::ListBoxRow>() {
                if r.widget_name().starts_with(PIN_PREFIX) {
                    old.push(r);
                } else if r.widget_name() == "queue" {
                    at = r.index();
                }
            }
        }
        let at = at - old.len() as i32;
        for r in &old {
            imp.sidebar.remove(r);
        }
        for (i, pin) in pins.iter().enumerate() {
            let r = pin_row(pin);
            imp.sidebar.insert(&r, at + i as i32);
            if selected.as_deref() == Some(r.widget_name().as_str()) {
                imp.sidebar.select_row(Some(&r));
            }
        }
    }

    fn show_pin(&self, uri: &str) {
        let title = self.pin_title(&format!("{PIN_PREFIX}{uri}"));
        self.current_tab().show_pin(uri, &title);
    }

    fn pin_title(&self, name: &str) -> String {
        let mut row = self.imp().sidebar.first_child();
        while let Some(r) = row {
            if r.widget_name() == name {
                return r.tooltip_text().map(|t| t.to_string()).unwrap_or_default();
            }
            row = r.next_sibling();
        }
        String::new()
    }

    fn restore_state(&self) {
        let s = self.imp().settings.get().unwrap();
        self.set_default_size(s.int("window-width"), s.int("window-height"));
        if s.boolean("window-maximized") {
            self.maximize();
        }
        let last = s.string("last-view");
        let last = if SECTIONS.iter().any(|x| x.1 == last.as_str()) {
            last.to_string()
        } else {
            "albums".into()
        };
        self.select_section(&last);
        self.hide_overlay_sidebar();
    }

    fn save_state(&self) {
        let Some(s) = self.imp().settings.get() else {
            return;
        };
        let (w, h) = self.default_size();
        let _ = s.set_int("window-width", w);
        let _ = s.set_int("window-height", h);
        let _ = s.set_boolean("window-maximized", self.is_maximized());
        let _ = s.set_string("last-view", &self.current_tab().section());
    }

    fn open_catalog(&self, uri: &str) {
        let Some(parsed) = Uri::parse(uri) else {
            return;
        };
        let Some(client) = Application::default().session().client() else {
            return;
        };
        let weak = self.downgrade();
        glib::spawn_future_local(async move {
            let target = match parsed.kind {
                Kind::LibraryAlbum => client.library_album(parsed.id).await.ok().and_then(|d| {
                    d.album
                        .catalog_id
                        .map(|id| ("nav.show-album", format!("am:album:{id}")))
                }),
                Kind::LibraryArtist => client.library_artist(parsed.id).await.ok().and_then(|d| {
                    d.artist
                        .catalog_id
                        .map(|id| ("nav.show-artist", format!("am:artist:{id}")))
                }),
                _ => None,
            };
            if let (Some(win), Some((action, uri))) = (weak.upgrade(), target) {
                let _ = WidgetExt::activate_action(&win, action, Some(&uri.to_variant()));
            }
        });
    }

    fn push_unique(&self, page: adw::NavigationPage) {
        self.current_tab().push_unique(page);
        self.hide_overlay_sidebar();
    }

    fn hide_overlay_sidebar(&self) {
        let split = &self.imp().split;
        if split.is_collapsed() {
            split.set_show_sidebar(false);
        }
    }

    pub fn toast(&self, message: &str) {
        self.imp().toast_overlay.add_toast(adw::Toast::new(message));
    }
}
