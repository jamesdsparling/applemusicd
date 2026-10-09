use std::cell::Cell;

use adw::subclass::prelude::*;
use applemusicd_client::proto::{Album, Artist};
use gtk::glib;
use gtk::prelude::*;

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
        pub size: Cell<i32>,
        pub menu: std::cell::RefCell<Option<gtk::gio::MenuModel>>,
        pub star: gtk::Image,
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
            content.append(&self.cover);
            self.star.set_icon_name(Some("starred-symbolic"));
            self.star.set_pixel_size(16);
            self.star.set_tooltip_text(Some("Favourite"));
            self.star.add_css_class("favourite-mark");
            self.star.add_css_class("tile-star");
            self.star.set_halign(gtk::Align::End);
            self.star.set_valign(gtk::Align::End);
            self.star.set_visible(false);
            let overlay = gtk::Overlay::new();
            content.remove(&self.cover);
            overlay.set_child(Some(&self.cover));
            overlay.add_overlay(&self.star);
            overlay.set_margin_bottom(6);
            content.prepend(&overlay);
            for (label, class) in [(&self.title, "tile-title"), (&self.subtitle, "dim-label")] {
                label.set_ellipsize(gtk::pango::EllipsizeMode::End);
                label.set_lines(1);
                label.add_css_class(class);
                content.append(label);
            }
            obj.set_child(Some(&content));
            crate::context::attach(&*obj, |w, _, _| {
                w.downcast_ref::<super::Tile>()?.imp().menu.borrow().clone()
            });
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
        imp.size.set(size);
        imp.cover.set_size(size);
        if circular {
            imp.cover.add_css_class("circular");
            imp.title.set_justify(gtk::Justification::Center);
        } else {
            imp.title.set_xalign(0.0);
            imp.subtitle.set_xalign(0.0);
        }
        for label in [&imp.title, &imp.subtitle] {
            label.set_max_width_chars(1);
            label.set_width_request(size);
        }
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

    pub fn set_favourite(&self, favourite: bool) {
        self.imp().star.set_visible(favourite);
    }

    pub fn set_menu(&self, menu: Option<gtk::gio::MenuModel>) {
        self.imp().menu.replace(menu);
    }

    pub fn menu(&self) -> Option<gtk::gio::MenuModel> {
        self.imp().menu.borrow().clone()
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

pub fn album_tile(album: &Album, subtitle: &str) -> Tile {
    let tile = Tile::new(
        ALBUM_TILE,
        false,
        &album.title,
        subtitle,
        album.artwork_url.as_deref(),
    );
    tile.set_favourite(album.favourite.unwrap_or(false));
    tile.set_menu(Some(Item::from_album(album).album_menu().upcast()));
    crate::context::on_click(&tile, "nav.show-album", (album.uri).to_string());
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
    tile.set_favourite(artist.favourite.unwrap_or(false));
    tile.set_menu(Some(
        crate::menus::artist_menu(&artist.uri, artist.favourite.unwrap_or(false), true).upcast(),
    ));
    crate::context::on_click(&tile, "nav.show-artist", (artist.uri).to_string());
    tile
}
