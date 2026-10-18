use adw::subclass::prelude::*;
use applemusicd_client::proto::{Album, Artist};
use gtk::glib;
use gtk::prelude::*;

use crate::context::{MenuFn, menu_fn};
use crate::cover::Cover;
use crate::model::Item;

const ALBUM_TILE: i32 = 150;
const ARTIST_TILE: i32 = 120;

mod imp {
    use super::*;

    #[derive(Default)]
    pub struct Tile {
        pub cover: Cover,
        pub title: gtk::Label,
        pub subtitle: gtk::Label,
        pub menu: std::cell::RefCell<Option<MenuFn>>,
        pub star: gtk::Image,
        pub title_row: gtk::Box,
        pub title_clamp: adw::Clamp,
    }

    #[glib::object_subclass]
    impl ObjectSubclass for Tile {
        const NAME: &'static str = "AmTile";
        type Type = super::Tile;
        type ParentType = gtk::Button;
    }

    impl ObjectImpl for Tile {
        fn constructed(&self) {
            self.parent_constructed();
            let obj = self.obj();
            obj.add_css_class("flat");
            obj.add_css_class("tile");
            obj.set_halign(gtk::Align::Center);
            obj.set_valign(gtk::Align::Start);
            let content = gtk::Box::new(gtk::Orientation::Vertical, 2);
            self.cover.set_margin_bottom(6);
            content.append(&self.cover);
            self.star.set_icon_name(Some("starred-symbolic"));
            self.star.set_pixel_size(12);
            self.star.set_tooltip_text(Some("Favourite"));
            self.star.add_css_class("favourite-mark");
            self.star.set_valign(gtk::Align::Center);
            self.star.set_visible(false);
            for (label, class) in [(&self.title, "tile-title"), (&self.subtitle, "dim-label")] {
                label.set_ellipsize(gtk::pango::EllipsizeMode::End);
                label.set_lines(1);
                label.add_css_class(class);
            }
            self.title_row.set_spacing(6);
            self.title_row.append(&self.title);
            self.title_row.append(&self.star);
            self.title_clamp.set_child(Some(&self.title_row));
            content.append(&self.title_clamp);
            content.append(&self.subtitle);
            obj.set_child(Some(&content));
            crate::context::attach(&*obj, |w, _, _| w.downcast_ref::<super::Tile>()?.menu());
        }
    }

    impl WidgetImpl for Tile {}
    impl ButtonImpl for Tile {}
}

glib::wrapper! {
    pub struct Tile(ObjectSubclass<imp::Tile>)
        @extends gtk::Button, gtk::Widget,
        @implements gtk::Accessible, gtk::Actionable, gtk::Buildable, gtk::ConstraintTarget;
}

impl Tile {
    pub fn empty(size: i32, circular: bool) -> Self {
        let tile: Self = glib::Object::new();
        let imp = tile.imp();
        imp.cover.set_size(size);
        imp.title_clamp.set_maximum_size(size);
        imp.title_clamp.set_tightening_threshold(size);
        imp.title_clamp.set_width_request(size);
        if circular {
            imp.cover.add_css_class("circular");
            imp.title_row.set_halign(gtk::Align::Center);
        } else {
            imp.title_row.set_halign(gtk::Align::Start);
            imp.title.set_xalign(0.0);
            imp.subtitle.set_xalign(0.0);
        }
        imp.subtitle.set_max_width_chars(1);
        imp.subtitle.set_width_request(size);
        tile
    }

    pub fn new(
        size: i32,
        circular: bool,
        title: &str,
        subtitle: &str,
        artwork: Option<&str>,
    ) -> Self {
        let tile = Self::empty(size, circular);
        tile.set_content(title, subtitle, artwork);
        tile
    }

    pub fn follow_favourite(&self, item: &impl AsRef<gtk::Expression>) {
        item.as_ref().chain_property::<Item>("favourite").bind(
            &self.imp().star,
            "visible",
            None::<&glib::Object>,
        );
    }

    pub fn set_menu(&self, menu: Option<MenuFn>) {
        self.imp().menu.replace(menu);
    }

    pub fn set_album_menu(&self, item: Item) {
        self.set_menu(Some(menu_fn(move || item.album_menu())));
    }

    pub fn menu(&self) -> Option<gtk::gio::MenuModel> {
        let menu = self.imp().menu.borrow().clone()?;
        Some(menu())
    }

    pub fn set_content(&self, title: &str, subtitle: &str, artwork: Option<&str>) {
        let imp = self.imp();
        imp.cover.set_url(artwork.unwrap_or_default());
        imp.title.set_label(title);
        imp.subtitle.set_label(subtitle);
        imp.subtitle.set_visible(!subtitle.is_empty());
        self.set_tooltip_text(Some(title));
    }
}

fn link(tile: &Tile, item: &Item, action: &'static str) {
    tile.follow_favourite(&gtk::ConstantExpression::new(item));
    crate::context::on_click(tile, action, item.uri());
    crate::context::on_middle_click(tile, item.uri());
}

pub fn album_tile(album: &Album, subtitle: &str) -> Tile {
    let tile = Tile::new(
        ALBUM_TILE,
        false,
        &album.title,
        subtitle,
        album.artwork_url.as_deref(),
    );
    let item = Item::from_album(album);
    link(&tile, &item, "nav.show-album");
    tile.set_album_menu(item);
    tile
}

pub fn artist_tile(artist: &Artist) -> Tile {
    let tile = Tile::new(
        ARTIST_TILE,
        true,
        &artist.name,
        "",
        artist.artwork_url.as_deref(),
    );
    let item = Item::from_artist(artist);
    link(&tile, &item, "nav.show-artist");
    tile.set_menu(Some(menu_fn(move || {
        crate::menus::artist_menu(
            &item.uri(),
            item.favourite(),
            true,
            !item.catalog_id().is_empty(),
        )
    })));
    tile
}
