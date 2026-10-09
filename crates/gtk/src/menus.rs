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

pub fn catalog_song(song: &Song, show_album: bool) -> gio::Menu {
    let menu = gio::Menu::new();
    menu.append_section(None, &enqueue_section(&[song.uri()]));
    if show_album && !song.album_id().is_empty() {
        let nav = gio::Menu::new();
        nav.append_item(&item(
            "Go to Album",
            "win.show-album",
            &song.album_id().to_variant(),
        ));
        menu.append_section(None, &nav);
    }
    menu
}
