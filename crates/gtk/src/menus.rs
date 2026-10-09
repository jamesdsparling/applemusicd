use gtk::prelude::*;
use gtk::{gio, glib};

use crate::model::Song;

fn item(label: &str, action: &str, target: &glib::Variant) -> gio::MenuItem {
    let item = gio::MenuItem::new(Some(label), None);
    item.set_action_and_target_value(Some(action), Some(target));
    item
}

pub fn enqueue_section(uris: &[String]) -> gio::Menu {
    let target = uris.to_variant();
    let menu = gio::Menu::new();
    menu.append_item(&item("Play Next", "app.play-next", &target));
    let add = item("Add to Queue", "app.add-to-queue", &target);
    add.set_attribute_value("hidden-when", Some(&"action-disabled".to_variant()));
    menu.append_item(&add);
    menu
}

pub fn navigation_section(song: &Song, show_album: bool) -> Option<gio::Menu> {
    let nav = gio::Menu::new();
    if show_album && !song.album_uri().is_empty() {
        nav.append_item(&item(
            "Go to Album",
            "win.show-album",
            &song.album_uri().to_variant(),
        ));
    }
    if !song.artist_uri().is_empty() {
        nav.append_item(&item(
            "Go to Artist",
            "win.show-artist",
            &song.artist_uri().to_variant(),
        ));
    }
    (nav.n_items() > 0).then_some(nav)
}

pub fn favourite_item(uri: &str, favourite: bool) -> gio::MenuItem {
    let label = if favourite {
        "Remove from Favourites"
    } else {
        "Favourite"
    };
    item(label, "app.favourite", &(uri, !favourite).to_variant())
}

pub fn catalog_song(song: &Song, show_album: bool) -> gio::Menu {
    let menu = gio::Menu::new();
    menu.append_section(None, &enqueue_section(&[song.uri()]));
    let fav = gio::Menu::new();
    fav.append_item(&favourite_item(&song.uri(), song.favourite()));
    menu.append_section(None, &fav);
    if let Some(nav) = navigation_section(song, show_album) {
        menu.append_section(None, &nav);
    }
    menu
}
