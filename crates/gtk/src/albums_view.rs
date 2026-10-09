use std::cell::OnceCell;

use adw::prelude::*;
use adw::subclass::prelude::*;
use applemusicd_client::proto::Album;
use gtk::glib;

use crate::application::Application;
use crate::library::{Loader, Status};
use crate::model::Item;
use crate::status_stack::StatusStack;
use crate::tile::Tile;

const TILE: i32 = 160;

mod imp {
    use super::*;

    #[derive(Default)]
    pub struct AlbumsView {
        pub loader: Loader,
        pub status: OnceCell<StatusStack>,
    }

    #[glib::object_subclass]
    impl ObjectSubclass for AlbumsView {
        const NAME: &'static str = "AmAlbumsView";
        type Type = super::AlbumsView;
        type ParentType = adw::Bin;
    }

    impl ObjectImpl for AlbumsView {
        fn constructed(&self) {
            self.parent_constructed();
            self.obj().setup();
        }
    }

    impl WidgetImpl for AlbumsView {
        fn map(&self) {
            self.parent_map();
            self.obj().load(false);
        }
    }

    impl BinImpl for AlbumsView {}
}

glib::wrapper! {
    pub struct AlbumsView(ObjectSubclass<imp::AlbumsView>)
        @extends adw::Bin, gtk::Widget,
        @implements gtk::Accessible, gtk::Buildable, gtk::ConstraintTarget;
}

pub fn album_item(a: &Album) -> Item {
    Item::new(
        &a.uri,
        &a.uri,
        &a.title,
        &a.artist,
        a.artwork_url.as_deref(),
    )
}

impl AlbumsView {
    fn setup(&self) {
        let store = self.imp().loader.store.clone();
        let factory = gtk::SignalListItemFactory::new();
        factory.connect_setup(|_, item| {
            let item = item.downcast_ref::<gtk::ListItem>().unwrap();
            let tile = Tile::empty(TILE, false);
            tile.set_can_target(false);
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
        });
        let grid = gtk::GridView::new(
            Some(gtk::NoSelection::new(Some(store.clone()))),
            Some(factory),
        );
        grid.set_single_click_activate(true);
        grid.set_max_columns(12);
        grid.add_css_class("album-grid");
        grid.connect_activate(move |grid, position| {
            if let Some(album) = store.item(position).and_downcast::<Item>() {
                let _ = grid.activate_action("win.show-album", Some(&album.uri().to_variant()));
            }
        });
        let scroller = gtk::ScrolledWindow::builder()
            .hscrollbar_policy(gtk::PolicyType::Never)
            .child(&grid)
            .build();
        let status = StatusStack::new(
            &scroller,
            "media-optical-cd-audio-symbolic",
            "No Albums in Your Library",
        );
        self.set_child(Some(&status.stack));
        let _ = self.imp().status.set(status);

        let this = self.downgrade();
        Application::default()
            .player()
            .connect_connected_notify(move |p| {
                let Some(this) = this.upgrade() else { return };
                this.imp().loader.invalidate();
                if p.connected() && this.is_mapped() {
                    this.load(true);
                }
            });
    }

    fn load(&self, force: bool) {
        let this = self.downgrade();
        let status = move |s: Status| {
            if let Some(this) = this.upgrade() {
                this.imp().status.get().unwrap().set(s);
            }
        };
        let fetch = |c: applemusicd_client::Client, p: applemusicd_client::proto::PageParams| async move {
            c.library_albums(applemusicd_client::proto::LibraryQuery {
                offset: p.offset,
                limit: p.limit,
                ..Default::default()
            })
            .await
        };
        let loader = &self.imp().loader;
        if force {
            loader.reload(fetch, album_item, status);
        } else {
            loader.ensure_started(fetch, album_item, status);
        }
    }
}
