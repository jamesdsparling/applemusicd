use std::cell::{OnceCell, RefCell};

use adw::prelude::*;
use adw::subclass::prelude::*;
use applemusicd_client::proto::{Album, LibraryQuery};
use gtk::{gio, glib};

use crate::application::{Application, connected};
use crate::model::Item;
use crate::paged::PagedModel;
use crate::settings::{library_sort, settings};
use crate::status_stack::StatusStack;
use crate::tile::Tile;

const TILE: i32 = 160;

pub fn album_item(a: &Album) -> Item {
    Item::from_album(a)
}

mod imp {
    use super::*;

    #[derive(glib::Properties, Default)]
    #[properties(wrapper_type = super::LibraryGrid)]
    pub struct LibraryGrid {
        #[property(get, set, construct_only)]
        pub recent: std::cell::Cell<bool>,
        pub model: OnceCell<PagedModel>,
        pub status: OnceCell<StatusStack>,
        pub settings: OnceCell<gio::Settings>,
        pub grid: RefCell<Option<gtk::GridView>>,
    }

    #[glib::object_subclass]
    impl ObjectSubclass for LibraryGrid {
        const NAME: &'static str = "AmLibraryGrid";
        type Type = super::LibraryGrid;
        type ParentType = adw::Bin;
    }

    #[glib::derived_properties]
    impl ObjectImpl for LibraryGrid {
        fn constructed(&self) {
            self.parent_constructed();
            self.obj().setup();
        }
    }

    impl WidgetImpl for LibraryGrid {
        fn map(&self) {
            self.parent_map();
            let model = self.model.get().unwrap();
            if model.needs_load() {
                self.obj().reload();
            }
        }
    }

    impl BinImpl for LibraryGrid {}
}

glib::wrapper! {
    pub struct LibraryGrid(ObjectSubclass<imp::LibraryGrid>)
        @extends adw::Bin, gtk::Widget,
        @implements gtk::Accessible, gtk::Buildable, gtk::ConstraintTarget;
}

impl LibraryGrid {
    fn setup(&self) {
        let imp = self.imp();
        let model = PagedModel::new(|| Item::new("", "", "", "", None));
        let factory = gtk::SignalListItemFactory::new();
        factory.connect_setup(|_, item| {
            let item = item.downcast_ref::<gtk::ListItem>().unwrap();
            let tile = Tile::empty(TILE, false);
            tile.set_can_target(false);
            tile.follow_favourite(
                &item
                    .property_expression("item")
                    .chain_property::<Item>("favourite"),
            );
            item.set_child(Some(&tile));
        });
        factory.connect_bind(|_, item| {
            let item = item.downcast_ref::<gtk::ListItem>().unwrap();
            let album = item.item().and_downcast::<Item>().unwrap();
            let tile = item.child().and_downcast::<Tile>().unwrap();
            tile.set_content(
                &album.title(),
                &album.subtitle(),
                Some(&album.artwork_url()),
            );
            let menu_album = album.clone();
            tile.set_menu(Some(crate::context::menu_fn(move || {
                menu_album.album_menu()
            })));
        });
        let grid = gtk::GridView::new(
            Some(gtk::NoSelection::new(Some(model.clone()))),
            Some(factory),
        );
        grid.set_single_click_activate(true);
        grid.set_max_columns(12);
        grid.add_css_class("album-grid");
        let weak = model.downgrade();
        grid.connect_activate(move |grid, position| {
            if let Some(album) = weak
                .upgrade()
                .and_then(|m| m.item_at(position))
                .and_downcast::<Item>()
            {
                let _ = grid.activate_action("nav.show-album", Some(&album.uri().to_variant()));
            }
        });
        crate::context::attach_to(&grid, |grid, x, y| {
            let mut w = grid.pick(x, y, gtk::PickFlags::DEFAULT)?;
            while w.parent().as_ref() != Some(grid) {
                w = w.parent()?;
            }
            let tile = w.first_child().and_downcast::<Tile>()?;
            let p = grid.compute_point(&tile, &gtk::graphene::Point::new(x as f32, y as f32))?;
            Some((
                tile.clone().upcast(),
                tile.menu()?,
                p.x() as f64,
                p.y() as f64,
            ))
        });
        let scroller = gtk::ScrolledWindow::builder()
            .hscrollbar_policy(gtk::PolicyType::Never)
            .child(&grid)
            .build();
        let status = StatusStack::new(
            &scroller,
            "media-optical-cd-audio-symbolic",
            "No Albums Here",
        );
        self.set_child(Some(&status.stack));
        let _ = imp.status.set(status);
        let this = self.downgrade();
        model.connect_status(move |s| {
            if let Some(this) = this.upgrade() {
                let has = this.imp().model.get().map_or(0, |m| m.n_items()) > 0;
                this.imp().status.get().unwrap().set(s, has);
            }
        });
        let _ = imp.model.set(model);
        imp.grid.replace(Some(grid));

        let s = settings();
        for key in ["album-sort", "album-favourites"] {
            let this = self.downgrade();
            s.connect_changed(Some(key), move |_, _| {
                if let Some(this) = this.upgrade()
                    && !this.recent()
                {
                    this.reload_when_visible();
                }
            });
        }
        let _ = imp.settings.set(s);

        let this = self.downgrade();
        Application::default()
            .library()
            .connect_albums_notify(move |_| {
                if let Some(this) = this.upgrade() {
                    this.reload_when_visible();
                }
            });
    }

    fn reload_when_visible(&self) {
        self.imp()
            .model
            .get()
            .unwrap()
            .reload_when_visible(self, || self.reload());
    }

    pub fn reload(&self) {
        let imp = self.imp();
        let query = if self.recent() {
            LibraryQuery {
                sort: Some(applemusicd_client::proto::LibrarySort::AddedNewest),
                ..Default::default()
            }
        } else {
            let s = imp.settings.get().unwrap();
            LibraryQuery {
                sort: Some(library_sort(&s.string("album-sort"))),
                favourites_only: s.boolean("album-favourites"),
                ..Default::default()
            }
        };
        imp.model
            .get()
            .unwrap()
            .set_fetch(move |offset, limit| async move {
                let c = connected()?;
                let page = c
                    .library_albums(LibraryQuery {
                        offset: Some(offset),
                        limit: Some(limit),
                        ..query
                    })
                    .await?;
                Ok((
                    page.items.iter().map(album_item).collect::<Vec<_>>(),
                    page.total.unwrap_or(0),
                ))
            });
    }
}
