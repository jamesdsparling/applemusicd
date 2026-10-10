use std::cell::{Cell, OnceCell, RefCell};

use adw::prelude::*;
use adw::subclass::prelude::*;
use applemusicd_client::proto::uri::{Kind, Uri};
use gtk::{CompositeTemplate, glib};

use crate::album_view::AlbumView;
use crate::artist_page::artist_view;
use crate::library_grid::LibraryGrid;
use crate::library_split::LibrarySplit;
use crate::playlist_view::playlist_view;
use crate::queue_page::QueuePage;
use crate::search_page::SearchPage;
use crate::songs_view::SongsView;
use crate::window::{PIN_PREFIX, SECTIONS};

const ALBUM_ICON: &str = "media-optical-cd-audio-symbolic";
const ARTIST_ICON: &str = "avatar-default-symbolic";
const PLAYLIST_ICON: &str = "view-list-bullet-symbolic";

fn uri_icon(uri: &str) -> &'static str {
    match Uri::parse(uri).map(|u| u.kind) {
        Some(Kind::Album | Kind::LibraryAlbum) => ALBUM_ICON,
        Some(Kind::Artist | Kind::LibraryArtist) => ARTIST_ICON,
        Some(Kind::LibraryPlaylist) => PLAYLIST_ICON,
        _ => "audio-x-generic-symbolic",
    }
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

mod imp {
    use super::*;

    #[derive(CompositeTemplate, glib::Properties, Default)]
    #[template(file = "ui/tab.blp")]
    #[properties(wrapper_type = super::Tab)]
    pub struct Tab {
        #[template_child]
        pub navigation_view: TemplateChild<adw::NavigationView>,
        #[template_child]
        pub content_page: TemplateChild<adw::NavigationPage>,
        #[template_child]
        pub sidebar_toggle: TemplateChild<gtk::ToggleButton>,
        #[template_child]
        pub header_controls: TemplateChild<gtk::Stack>,
        #[template_child]
        pub sections: TemplateChild<gtk::Stack>,
        #[template_child]
        pub albums_play_button: TemplateChild<gtk::Button>,
        #[template_child]
        pub albums_shuffle_button: TemplateChild<gtk::Button>,
        #[template_child]
        pub songs_play_button: TemplateChild<gtk::Button>,
        #[template_child]
        pub songs_shuffle_button: TemplateChild<gtk::Button>,
        pub split: OnceCell<adw::OverlaySplitView>,
        pub section: RefCell<String>,
        pub active: Cell<bool>,
        pub search_page: RefCell<Option<SearchPage>>,
        pub watched: RefCell<Option<(glib::WeakRef<adw::NavigationPage>, glib::SignalHandlerId)>>,
        #[property(get)]
        pub title: RefCell<String>,
        #[property(get)]
        pub icon_name: RefCell<String>,
    }

    #[glib::object_subclass]
    impl ObjectSubclass for Tab {
        const NAME: &'static str = "AmTab";
        type Type = super::Tab;
        type ParentType = adw::Bin;

        fn class_init(klass: &mut Self::Class) {
            klass.bind_template();
        }

        fn instance_init(obj: &glib::subclass::InitializingObject<Self>) {
            obj.init_template();
        }
    }

    #[glib::derived_properties]
    impl ObjectImpl for Tab {
        fn constructed(&self) {
            self.parent_constructed();
            self.obj().setup();
        }
    }

    impl WidgetImpl for Tab {}
    impl BinImpl for Tab {}
}

glib::wrapper! {
    pub struct Tab(ObjectSubclass<imp::Tab>)
        @extends adw::Bin, gtk::Widget,
        @implements gtk::Accessible, gtk::Buildable, gtk::ConstraintTarget;
}

impl Tab {
    pub fn new(split: &adw::OverlaySplitView) -> Self {
        let tab: Self = glib::Object::new();
        let imp = tab.imp();
        let _ = imp.split.set(split.clone());
        split
            .bind_property("collapsed", &*imp.sidebar_toggle, "visible")
            .sync_create()
            .build();
        split
            .bind_property("show-sidebar", &*imp.sidebar_toggle, "active")
            .bidirectional()
            .sync_create()
            .build();
        tab
    }

    fn setup(&self) {
        let imp = self.imp();
        imp.sections
            .connect_transition_running_notify(hide_inactive_pages);
        let this = self.downgrade();
        imp.navigation_view.connect_visible_page_notify(move |_| {
            if let Some(this) = this.upgrade() {
                this.refresh();
            }
        });
        for (button, grid) in [
            (&*imp.albums_play_button, true),
            (&*imp.albums_shuffle_button, true),
            (&*imp.songs_play_button, false),
            (&*imp.songs_shuffle_button, false),
        ] {
            let shuffle = button.icon_name().is_some_and(|n| n.contains("shuffle"));
            let this = self.downgrade();
            button.connect_clicked(move |_| {
                let Some(this) = this.upgrade() else { return };
                if grid {
                    if let Some(w) = this.section_widget("albums") {
                        let g = w.downcast::<LibraryGrid>().unwrap();
                        if shuffle {
                            g.shuffle_all()
                        } else {
                            g.play_all()
                        }
                    }
                } else if let Some(w) = this.section_widget("songs") {
                    let s = w.downcast::<SongsView>().unwrap();
                    if shuffle {
                        s.shuffle_all()
                    } else {
                        s.play_all()
                    }
                }
            });
        }
    }

    fn section_widget(&self, name: &str) -> Option<gtk::Widget> {
        self.imp().sections.child_by_name(name)
    }

    pub fn section(&self) -> String {
        self.imp().section.borrow().clone()
    }

    pub fn shows(&self, tag: &str) -> bool {
        self.imp()
            .navigation_view
            .visible_page()
            .and_then(|p| p.tag())
            .is_some_and(|t| t == tag)
    }

    fn make_section(&self, name: &str) -> Option<gtk::Widget> {
        let split = self.imp().split.get()?;
        let narrow = |w: &gtk::Widget| {
            split
                .bind_property("collapsed", w, "collapsed")
                .sync_create()
                .build();
        };
        Some(match name {
            "search" => {
                let page = glib::Object::new::<SearchPage>();
                let entry = page.entry();
                let this = self.downgrade();
                entry.connect_search_started(move |_| {
                    if let Some(this) = this.upgrade() {
                        let _ = WidgetExt::activate_action(&this, "nav.search", None);
                    }
                });
                self.imp().search_page.replace(Some(page.clone()));
                self.update_capture();
                page.upcast()
            }
            "recent" => glib::Object::builder::<LibraryGrid>()
                .property("recent", true)
                .build()
                .upcast(),
            "albums" => glib::Object::builder::<LibraryGrid>()
                .property("recent", false)
                .build()
                .upcast(),
            "artists" | "playlists" => {
                let w: gtk::Widget = glib::Object::builder::<LibrarySplit>()
                    .property("kind", name)
                    .build()
                    .upcast();
                narrow(&w);
                w
            }
            "songs" => glib::Object::new::<SongsView>().upcast(),
            "queue" => glib::Object::new::<QueuePage>().upcast(),
            _ => return None,
        })
    }

    fn update_capture(&self) {
        let imp = self.imp();
        if let Some(page) = imp.search_page.borrow().as_ref() {
            let root = imp
                .active
                .get()
                .then(|| self.root().map(|r| r.upcast::<gtk::Widget>()))
                .flatten();
            page.entry().set_key_capture_widget(root.as_ref());
        }
    }

    pub fn set_active(&self, active: bool) {
        self.imp().active.set(active);
        self.update_capture();
    }

    pub fn focus_search(&self) {
        if let Some(page) = self.imp().search_page.borrow().as_ref() {
            page.entry().grab_focus();
        }
    }

    fn show_in_sections(&self, name: &str, build: impl FnOnce() -> Option<gtk::Widget>) -> bool {
        let imp = self.imp();
        let nav = &*imp.navigation_view;
        if imp.sections.child_by_name(name).is_none() {
            let Some(widget) = build() else { return false };
            imp.sections.add_named(&widget, Some(name));
        }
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
        imp.section.replace(name.to_string());
        true
    }

    pub fn show_section(&self, name: &str) {
        let Some((_, name, title, _)) = SECTIONS.iter().find(|s| s.1 == name) else {
            return;
        };
        if !self.show_in_sections(name, || self.make_section(name)) {
            return;
        }
        let imp = self.imp();
        imp.content_page.set_title(title);
        imp.header_controls.set_visible_child_name(match *name {
            "albums" | "recent" | "songs" | "artists" => name,
            _ => "none",
        });
        self.refresh();
        if *name == "search" {
            self.focus_search();
        }
    }

    pub fn show_pin(&self, uri: &str, title: &str) {
        let imp = self.imp();
        let name = format!("{PIN_PREFIX}{uri}");
        if imp.sections.visible_child_name().as_deref() != Some(name.as_str()) {
            if let Some(old) = imp.sections.child_by_name(&name) {
                imp.sections.remove(&old);
            }
            let built = self.show_in_sections(&name, || {
                Some(match uri.split(':').nth(1) {
                    Some("library-album") => AlbumView::new(uri).upcast(),
                    Some("library-artist") => artist_view(uri).upcast(),
                    Some("library-playlist") => playlist_view(uri).upcast(),
                    _ => return None,
                })
            });
            if !built {
                return;
            }
        }
        imp.content_page.set_title(title);
        imp.header_controls.set_visible_child_name("none");
        self.refresh();
    }

    pub fn push_unique(&self, page: adw::NavigationPage) {
        if let Some(tag) = page.tag()
            && self.shows(&tag)
        {
            return;
        }
        self.imp().navigation_view.push(&page);
    }

    fn refresh(&self) {
        let imp = self.imp();
        let Some(page) = imp.navigation_view.visible_page() else {
            return;
        };
        let stale = imp
            .watched
            .borrow()
            .as_ref()
            .is_none_or(|(w, _)| w.upgrade().as_ref() != Some(&page));
        if stale {
            if let Some((old, id)) = imp.watched.take()
                && let Some(old) = old.upgrade()
            {
                old.disconnect(id);
            }
            let this = self.downgrade();
            let id = page.connect_title_notify(move |_| {
                if let Some(this) = this.upgrade() {
                    this.refresh();
                }
            });
            imp.watched.replace(Some((page.downgrade(), id)));
        }
        let icon = match page.tag() {
            Some(tag) if tag != "root" => uri_icon(&tag),
            _ => {
                let section = imp.section.borrow();
                match section.strip_prefix(PIN_PREFIX) {
                    Some(uri) => uri_icon(uri),
                    None => SECTIONS
                        .iter()
                        .find(|s| s.1 == section.as_str())
                        .map_or(ALBUM_ICON, |s| s.3),
                }
            }
        };
        if imp.icon_name.replace(icon.to_string()) != icon {
            self.notify_icon_name();
        }
        let title = page.title().to_string();
        if *imp.title.borrow() != title {
            imp.title.replace(title);
            self.notify_title();
        }
    }
}
