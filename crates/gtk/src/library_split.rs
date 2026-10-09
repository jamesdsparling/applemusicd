use std::cell::{Cell, OnceCell, RefCell};

use adw::prelude::*;
use adw::subclass::prelude::*;
use applemusicd_client::proto::{Artist, LibraryQuery, PageParams, Playlist};
use gtk::glib;

use crate::application::{Application, connected};
use crate::artist_page::ArtistView;
use crate::context::ContextBin;
use crate::cover::Cover;
use crate::menus;
use crate::model::Item;
use crate::paged::PagedModel;
use crate::playlist_view::PlaylistView;
use crate::settings::settings;
use crate::status_stack::StatusStack;

#[derive(Clone, Copy, PartialEq, Eq, Default)]
pub enum Kind {
    #[default]
    Artists,
    Playlists,
}

fn artist_item(a: &Artist) -> Item {
    Item::from_artist(a)
}

fn playlist_item(p: &Playlist) -> Item {
    Item::new(
        &p.id,
        &p.uri,
        &p.name,
        p.description.as_deref().unwrap_or_default(),
        p.artwork_url.as_deref(),
    )
}

mod imp {
    use super::*;

    #[derive(glib::Properties, Default)]
    #[properties(wrapper_type = super::LibrarySplit)]
    pub struct LibrarySplit {
        #[property(get, set = Self::set_kind_name, construct_only, name = "kind", type = String)]
        pub kind_name: RefCell<String>,
        #[property(get, set = Self::set_collapsed)]
        pub collapsed: Cell<bool>,
        pub kind: Cell<Kind>,
        pub model: PagedModel,
        pub settings: OnceCell<gtk::gio::Settings>,
        pub status: OnceCell<StatusStack>,
        pub split: OnceCell<adw::OverlaySplitView>,
        pub artist_view: OnceCell<ArtistView>,
        pub playlist_view: OnceCell<PlaylistView>,
    }

    #[glib::object_subclass]
    impl ObjectSubclass for LibrarySplit {
        const NAME: &'static str = "AmLibrarySplit";
        type Type = super::LibrarySplit;
        type ParentType = adw::Bin;
    }

    impl LibrarySplit {
        fn set_collapsed(&self, collapsed: bool) {
            self.collapsed.set(collapsed);
            if let Some(split) = self.split.get() {
                split.set_collapsed(collapsed);
            }
        }

        fn set_kind_name(&self, name: String) {
            self.kind.set(if name == "playlists" {
                Kind::Playlists
            } else {
                Kind::Artists
            });
            self.kind_name.replace(name);
        }
    }

    #[glib::derived_properties]
    impl ObjectImpl for LibrarySplit {
        fn constructed(&self) {
            self.parent_constructed();
            self.obj().setup();
        }
    }

    impl WidgetImpl for LibrarySplit {
        fn map(&self) {
            self.parent_map();
            if self.model.needs_load() {
                self.obj().reload();
            }
        }
    }

    impl BinImpl for LibrarySplit {}
}

glib::wrapper! {
    pub struct LibrarySplit(ObjectSubclass<imp::LibrarySplit>)
        @extends adw::Bin, gtk::Widget,
        @implements gtk::Accessible, gtk::Buildable, gtk::ConstraintTarget;
}

impl LibrarySplit {
    pub fn split(&self) -> adw::OverlaySplitView {
        self.imp().split.get().unwrap().clone()
    }

    fn setup(&self) {
        let imp = self.imp();
        let kind = imp.kind.get();
        let store = imp.model.clone();

        let factory = gtk::SignalListItemFactory::new();
        factory.connect_setup(move |_, item| {
            let item = item.downcast_ref::<gtk::ListItem>().unwrap();
            let row = gtk::Box::new(gtk::Orientation::Horizontal, 12);
            let cover = Cover::default();
            cover.set_size(32);
            if kind == Kind::Artists {
                cover.add_css_class("circular");
            }
            let label = gtk::Label::new(None);
            label.set_xalign(0.0);
            label.set_ellipsize(gtk::pango::EllipsizeMode::End);
            label.set_hexpand(true);
            let star = gtk::Image::from_icon_name("starred-symbolic");
            star.set_pixel_size(12);
            star.add_css_class("favourite-mark");
            star.set_visible(false);
            if kind == Kind::Artists {
                item.property_expression("item")
                    .chain_property::<Item>("favourite")
                    .bind(&star, "visible", None::<&glib::Object>);
            }
            row.append(&cover);
            row.append(&label);
            row.append(&star);
            let host = ContextBin::default();
            host.set_child(Some(&row));
            item.set_child(Some(&host));
        });
        factory.connect_bind(move |_, item| {
            let item = item.downcast_ref::<gtk::ListItem>().unwrap();
            let data = item.item().and_downcast::<Item>().unwrap();
            let host = item.child().and_downcast::<ContextBin>().unwrap();
            let row = host.child().unwrap();
            let cover = row.first_child().and_downcast::<Cover>().unwrap();
            let label = cover.next_sibling().and_downcast::<gtk::Label>().unwrap();
            cover.set_url(data.artwork_url());
            label.set_label(&data.title());
            host.set_menu((kind == Kind::Artists && !data.uri().is_empty()).then(|| {
                let data = data.clone();
                crate::context::menu_fn(move || {
                    menus::artist_menu(&data.uri(), data.favourite(), false)
                })
            }));
        });
        let selection = gtk::SingleSelection::new(Some(store));
        let list = gtk::ListView::new(Some(selection.clone()), Some(factory));
        list.add_css_class("navigation-sidebar");
        let sidebar = gtk::ScrolledWindow::builder()
            .hscrollbar_policy(gtk::PolicyType::Never)
            .child(&list)
            .build();

        let content: gtk::Widget = match kind {
            Kind::Artists => {
                let view = ArtistView::default();
                let _ = imp.artist_view.set(view.clone());
                view.upcast()
            }
            Kind::Playlists => {
                let view = PlaylistView::default();
                let _ = imp.playlist_view.set(view.clone());
                view.upcast()
            }
        };
        let overlay = gtk::Overlay::new();
        overlay.set_child(Some(&content));
        let show_sidebar = gtk::ToggleButton::builder()
            .icon_name("sidebar-show-symbolic")
            .tooltip_text("Show Sidebar")
            .halign(gtk::Align::Start)
            .valign(gtk::Align::Start)
            .margin_start(12)
            .margin_top(12)
            .css_classes(["osd", "circular"])
            .build();
        overlay.add_overlay(&show_sidebar);
        let split = adw::OverlaySplitView::builder()
            .sidebar(&sidebar)
            .content(&overlay)
            .min_sidebar_width(220.0)
            .max_sidebar_width(300.0)
            .collapsed(imp.collapsed.get())
            .build();
        split
            .bind_property("collapsed", &show_sidebar, "visible")
            .sync_create()
            .build();
        split
            .bind_property("show-sidebar", &show_sidebar, "active")
            .bidirectional()
            .sync_create()
            .build();
        let _ = imp.split.set(split.clone());

        let this = self.downgrade();
        selection.connect_selected_item_notify(move |sel| {
            let (Some(this), Some(item)) =
                (this.upgrade(), sel.selected_item().and_downcast::<Item>())
            else {
                return;
            };
            let imp = this.imp();
            if let Some(v) = imp.artist_view.get() {
                v.load(&item.uri());
            }
            if let Some(v) = imp.playlist_view.get() {
                v.load(&item.id());
            }
            if imp.split.get().unwrap().is_collapsed() {
                imp.split.get().unwrap().set_show_sidebar(false);
            }
        });

        let (icon, empty) = match kind {
            Kind::Artists => ("avatar-default-symbolic", "No Artists in Your Library"),
            Kind::Playlists => ("view-list-bullet-symbolic", "No Playlists in Your Library"),
        };
        let status = StatusStack::new(&split, icon, empty);
        self.set_child(Some(&status.stack));
        let _ = imp.status.set(status);

        let this = self.downgrade();
        let model = imp.model.clone();
        model.connect_status(move |s| {
            if let Some(this) = this.upgrade() {
                let has = this.imp().model.n_items() > 0;
                this.imp().status.get().unwrap().set(s, has);
            }
        });
        let this = self.downgrade();
        let reload = move |_: &crate::model::Library| {
            if let Some(this) = this.upgrade() {
                this.reload_when_visible();
            }
        };
        if kind == Kind::Artists {
            let this = self.downgrade();
            let s = settings();
            s.connect_changed(Some("artist-favourites"), move |_, _| {
                if let Some(this) = this.upgrade() {
                    this.reload_when_visible();
                }
            });
            let _ = self.imp().settings.set(s);
        }
        let library = Application::default().library();
        match kind {
            Kind::Artists => library.connect_artists_notify(reload),
            Kind::Playlists => library.connect_playlists_notify(reload),
        };
    }

    fn reload_when_visible(&self) {
        self.imp().model.reload_when_visible(self, || self.reload());
    }

    fn reload(&self) {
        let model = &self.imp().model;
        match self.imp().kind.get() {
            Kind::Artists => model.set_fetch(|offset, limit| async move {
                let c = connected()?;
                let page = c
                    .library_artists(LibraryQuery {
                        offset: Some(offset),
                        limit: Some(limit),
                        favourites_only: settings().boolean("artist-favourites"),
                        ..Default::default()
                    })
                    .await?;
                Ok((
                    page.items.iter().map(artist_item).collect::<Vec<_>>(),
                    page.total.unwrap_or(0),
                ))
            }),
            Kind::Playlists => model.set_fetch(|offset, limit| async move {
                let c = connected()?;
                let page = c
                    .library_playlists(PageParams {
                        offset: Some(offset),
                        limit: Some(limit),
                    })
                    .await?;
                Ok((
                    page.items.iter().map(playlist_item).collect::<Vec<_>>(),
                    page.total.unwrap_or(0),
                ))
            }),
        }
    }
}
