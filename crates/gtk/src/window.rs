use std::cell::{Cell, OnceCell};

use applemusicd_client::proto::PinnedItem;

use adw::prelude::*;
use adw::subclass::prelude::*;
use gtk::{CompositeTemplate, gio, glib};

use applemusicd_client::proto::uri::{Kind, Uri};

use crate::album_page::AlbumPage;
use crate::application::Application;
use crate::artist_page::{artist_page, artist_view};
use crate::library_grid::LibraryGrid;
use crate::library_split::LibrarySplit;
use crate::player_bar::PlayerBar;
use crate::playlist_view::{playlist_page, playlist_view};
use crate::queue_page::QueuePage;
use crate::search_page::SearchPage;
use crate::settings::settings;
use crate::songs_view::SongsView;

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
        pub content_page: TemplateChild<adw::NavigationPage>,
        #[template_child]
        pub navigation_view: TemplateChild<adw::NavigationView>,
        #[template_child]
        pub header_controls: TemplateChild<gtk::Stack>,
        #[template_child]
        pub sections: TemplateChild<gtk::Stack>,
        #[template_child]
        pub albums_grid: TemplateChild<LibraryGrid>,
        #[template_child]
        pub albums_play_button: TemplateChild<gtk::Button>,
        #[template_child]
        pub albums_shuffle_button: TemplateChild<gtk::Button>,
        #[template_child]
        pub songs_view: TemplateChild<SongsView>,
        #[template_child]
        pub songs_play_button: TemplateChild<gtk::Button>,
        #[template_child]
        pub songs_shuffle_button: TemplateChild<gtk::Button>,
        #[template_child]
        pub search_page: TemplateChild<SearchPage>,
        #[template_child]
        pub player_bar: TemplateChild<PlayerBar>,
        #[template_child]
        pub sidebar_body: TemplateChild<gtk::Box>,
        #[template_child]
        pub large_art_button: TemplateChild<gtk::Button>,
        #[template_child]
        pub large_art: TemplateChild<gtk::Picture>,
        pub large_art_generation: Cell<u64>,
        pub settings: OnceCell<gio::Settings>,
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
            LibraryGrid::ensure_type();
            LibrarySplit::ensure_type();
            SongsView::ensure_type();
            klass.install_action("nav.view", Some(glib::VariantTy::STRING), |win, _, view| {
                if let Some(view) = view.and_then(String::from_variant) {
                    win.select_section(&view);
                }
            });
            klass.install_action("nav.search", None, |win, _, _| {
                win.select_section("search");
                win.imp().search_page.entry().grab_focus();
            });
            klass.install_action(
                "nav.show-album",
                Some(glib::VariantTy::STRING),
                |win, _, uri| {
                    if let Some(uri) = uri.and_then(String::from_variant) {
                        win.push_unique(AlbumPage::new(&uri).upcast());
                    }
                },
            );
            klass.install_action(
                "nav.show-artist",
                Some(glib::VariantTy::STRING),
                |win, _, uri| {
                    if let Some(uri) = uri.and_then(String::from_variant) {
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
                    if let Some(uri) = uri.and_then(String::from_variant) {
                        win.push_unique(playlist_page(&uri));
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

pub fn section_accels() -> impl Iterator<Item = (&'static str, &'static str, String)> {
    SECTIONS
        .iter()
        .filter(|s| s.1 != "search")
        .enumerate()
        .map(|(i, s)| (s.1, s.2, format!("<Alt>{}", i + 1)))
}

fn sidebar_row(name: &str, title: &str, icon: &str) -> gtk::ListBoxRow {
    sidebar_row_with(name, title, &gtk::Image::from_icon_name(icon))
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

const PIN_PREFIX: &str = "pin:";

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

fn hide_inactive_pages(stack: &gtk::Stack) {
    if stack.is_transition_running() {
        return;
    }
    let visible = stack.visible_child();
    let mut child = stack.first_child();
    while let Some(c) = child {
        child = c.next_sibling();
        if Some(&c) == visible.as_ref() {
            c.set_visible(true);
        } else if stack
            .page(&c)
            .name()
            .is_some_and(|n| n.starts_with(PIN_PREFIX))
        {
            stack.remove(&c);
        } else {
            c.set_visible(false);
        }
    }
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
        imp.sections
            .connect_transition_running_notify(hide_inactive_pages);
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
                && !row.widget_name().starts_with(PIN_PREFIX)
            {
                this.show_section(&row.widget_name());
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

        let albums = imp.albums_grid.get();
        imp.albums_play_button.connect_clicked({
            let albums = albums.clone();
            move |_| albums.play_all()
        });
        imp.albums_shuffle_button
            .connect_clicked(move |_| albums.shuffle_all());

        let songs = imp.songs_view.get();
        imp.songs_play_button.connect_clicked({
            let songs = songs.clone();
            move |_| songs.play_all()
        });
        imp.songs_shuffle_button
            .connect_clicked(move |_| songs.shuffle_all());

        let entry = imp.search_page.entry();
        entry.set_key_capture_widget(Some(self));
        let this = self.downgrade();
        entry.connect_search_started(move |_| {
            if let Some(this) = this.upgrade() {
                this.select_section("search");
            }
        });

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
                }
            },
        );
    }

    pub fn select_section(&self, name: &str) {
        let imp = self.imp();
        let mut row = imp.sidebar.first_child();
        while let Some(r) = row {
            if let Ok(r) = r.clone().downcast::<gtk::ListBoxRow>()
                && r.widget_name() == name
            {
                imp.sidebar.select_row(Some(&r));
                break;
            }
            row = r.next_sibling();
        }
        if let Some(uri) = name.strip_prefix(PIN_PREFIX) {
            self.show_pin(uri);
        } else {
            self.show_section(name);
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
        let imp = self.imp();
        let name = format!("{PIN_PREFIX}{uri}");
        let title = self.pin_title(&name);
        if imp.sections.visible_child_name().as_deref() != Some(name.as_str()) {
            let view: gtk::Widget = match uri.split(':').nth(1) {
                Some("library-album") => crate::album_view::AlbumView::new(uri).upcast(),
                Some("library-artist") => artist_view(uri).upcast(),
                Some("library-playlist") => playlist_view(uri).upcast(),
                _ => return,
            };
            if let Some(old) = imp.sections.child_by_name(&name) {
                imp.sections.remove(&old);
            }
            imp.sections.add_named(&view, Some(&name));
            self.show_in_sections(&name);
        }
        imp.content_page.set_title(&title);
        imp.header_controls.set_visible_child_name("none");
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

    fn show_in_sections(&self, name: &str) {
        let imp = self.imp();
        let nav = &imp.navigation_view;
        let at_root = nav.navigation_stack().n_items() == 1
            && nav.visible_page().is_some_and(|p| p == *imp.content_page);
        if let Some(page) = imp.sections.child_by_name(name) {
            page.set_visible(true);
        }
        let transition = imp.sections.transition_type();
        if !at_root {
            imp.sections
                .set_transition_type(gtk::StackTransitionType::None);
        }
        imp.sections.set_visible_child_name(name);
        imp.sections.set_transition_type(transition);
        hide_inactive_pages(&imp.sections);
        if !at_root {
            nav.replace(&[imp.content_page.get()]);
        }
    }

    fn show_section(&self, name: &str) {
        let imp = self.imp();
        let Some((_, name, title, _)) = SECTIONS.iter().find(|s| s.1 == name) else {
            return;
        };
        self.show_in_sections(name);
        imp.content_page.set_title(title);
        imp.header_controls.set_visible_child_name(match *name {
            "albums" | "recent" | "songs" | "artists" => name,
            _ => "none",
        });
        if *name == "search" {
            imp.search_page.entry().grab_focus();
        }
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
        if let Some(view) = self.imp().sections.visible_child_name() {
            let _ = s.set_string("last-view", &view);
        }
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
        let imp = self.imp();
        let nav = &imp.navigation_view;
        if let Some(tag) = page.tag()
            && nav.visible_page().and_then(|p| p.tag()) == Some(tag)
        {
            return;
        }
        nav.push(&page);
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
