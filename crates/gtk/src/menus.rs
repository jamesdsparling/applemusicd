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

pub fn favourite_item(uri: &str, favourite: bool) -> gio::MenuItem {
    let label = if favourite {
        "Remove from Favourites"
    } else {
        "Favourite"
    };
    item(label, "app.favourite", &(uri, !favourite).to_variant())
}

pub fn library_item(uri: &str, in_library: bool) -> gio::MenuItem {
    let label = if in_library {
        "Remove from Library"
    } else {
        "Add to Library"
    };
    item(label, "app.in-library", &(uri, !in_library).to_variant())
}

fn catalog_item(label: &str, uri: &str, has_catalog: bool) -> Option<gio::MenuItem> {
    (has_catalog && (uri.starts_with("am:library-album:") || uri.starts_with("am:library-artist:")))
        .then(|| item(label, "nav.open-catalog", &uri.to_variant()))
}

pub fn pin_item(uri: &str) -> Option<gio::MenuItem> {
    if !uri.starts_with("am:library-") {
        return None;
    }
    let pinned = gtk::gio::Application::default()
        .and_downcast::<crate::application::Application>()
        .is_some_and(|app| app.library().is_pinned(uri));
    let label = if pinned { "Unpin" } else { "Pin to Sidebar" };
    Some(item(label, "app.pin", &(uri, !pinned).to_variant()))
}

pub fn section_menu(name: &str) -> gio::Menu {
    let menu = gio::Menu::new();
    menu.append_item(&item(
        "Open in New Tab",
        "nav.new-section-tab",
        &name.to_variant(),
    ));
    menu
}

pub fn pin_menu(uri: &str) -> gio::Menu {
    let menu = gio::Menu::new();
    menu.append_item(&new_tab_item("Open in New Tab", uri));
    if let Some(pin) = pin_item(uri) {
        menu.append_item(&pin);
    }
    menu
}

pub fn playlist_menu(uri: &str, id: &str) -> gio::Menu {
    let target = id.to_variant();
    let menu = gio::Menu::new();
    let play = gio::Menu::new();
    play.append_item(&item("Play", "app.playlist-play", &target));
    play.append_item(&item("Shuffle", "app.playlist-shuffle", &target));
    menu.append_section(None, &play);
    let enqueue = gio::Menu::new();
    enqueue.append_item(&item("Play Next", "app.playlist-play-next", &target));
    let add = item("Add to Queue", "app.playlist-add-to-queue", &target);
    add.set_attribute_value("hidden-when", Some(&"action-disabled".to_variant()));
    enqueue.append_item(&add);
    menu.append_section(None, &enqueue);
    if let Some(pin) = pin_item(uri) {
        let state = gio::Menu::new();
        state.append_item(&pin);
        menu.append_section(None, &state);
    }
    let nav = gio::Menu::new();
    nav.append_item(&new_tab_item("Open in New Tab", uri));
    menu.append_section(None, &nav);
    menu
}

fn new_tab_item(label: &str, uri: &str) -> gio::MenuItem {
    item(label, "nav.new-tab", &uri.to_variant())
}

fn navigation(album_uri: &str, artist_uri: &str, tabs: bool) -> Option<gio::Menu> {
    let nav = gio::Menu::new();
    if !album_uri.is_empty() {
        nav.append_item(&item(
            "Go to Album",
            "nav.show-album",
            &album_uri.to_variant(),
        ));
        if tabs {
            nav.append_item(&new_tab_item("Open Album in New Tab", album_uri));
        }
    }
    if !artist_uri.is_empty() {
        nav.append_item(&item(
            "Go to Artist",
            "nav.show-artist",
            &artist_uri.to_variant(),
        ));
    }
    (nav.n_items() > 0).then_some(nav)
}

pub fn navigation_section(song: &Song, show_album: bool) -> Option<gio::Menu> {
    let album = if show_album {
        song.album_uri()
    } else {
        String::new()
    };
    let artist = song.artist_uri();
    let nav = navigation(&album, &artist, true).unwrap_or_default();
    let album_catalog = !song.album_catalog_id().is_empty();
    let artist_catalog = !song.artist_catalog_id().is_empty();
    for (label, uri, has_catalog) in [
        ("Show Album in Apple Music", &album, album_catalog),
        ("Show Artist in Apple Music", &artist, artist_catalog),
    ] {
        if let Some(entry) = catalog_item(label, uri, has_catalog) {
            nav.append_item(&entry);
        }
    }
    (nav.n_items() > 0).then_some(nav)
}

pub fn song_menu(song: &Song, show_album: bool) -> gio::Menu {
    let menu = gio::Menu::new();
    menu.append_section(None, &enqueue_section(&[song.uri()]));
    let state = gio::Menu::new();
    state.append_item(&favourite_item(&song.uri(), song.favourite()));
    if song.in_library_known() {
        state.append_item(&library_item(&song.uri(), song.in_library()));
    }
    menu.append_section(None, &state);
    if let Some(nav) = navigation_section(song, show_album) {
        menu.append_section(None, &nav);
    }
    menu
}

pub struct AlbumMenu<'a> {
    pub uri: &'a str,
    pub has_catalog: bool,
    pub artist_uri: &'a str,
    pub favourite: bool,
    pub in_library: Option<bool>,
}

pub fn album_menu(a: AlbumMenu) -> gio::Menu {
    let menu = gio::Menu::new();
    let play = gio::Menu::new();
    play.append_item(&item(
        "Play",
        "app.play",
        &vec![a.uri.to_string()].to_variant(),
    ));
    menu.append_section(None, &play);
    menu.append_section(None, &enqueue_section(&[a.uri.to_string()]));
    let state = gio::Menu::new();
    state.append_item(&favourite_item(a.uri, a.favourite));
    if let Some(in_library) = a.in_library {
        state.append_item(&library_item(a.uri, in_library));
    }
    if let Some(pin) = pin_item(a.uri) {
        state.append_item(&pin);
    }
    menu.append_section(None, &state);
    let nav = navigation("", a.artist_uri, false).unwrap_or_default();
    nav.insert_item(0, &new_tab_item("Open in New Tab", a.uri));
    if let Some(entry) = catalog_item("Show in Apple Music", a.uri, a.has_catalog) {
        nav.append_item(&entry);
    }
    if nav.n_items() > 0 {
        menu.append_section(None, &nav);
    }
    menu
}

pub fn artist_menu(uri: &str, favourite: bool, go_to: bool, has_catalog: bool) -> gio::Menu {
    let menu = gio::Menu::new();
    let state = gio::Menu::new();
    state.append_item(&favourite_item(uri, favourite));
    if let Some(pin) = pin_item(uri) {
        state.append_item(&pin);
    }
    menu.append_section(None, &state);
    let nav = navigation("", uri, false)
        .filter(|_| go_to)
        .unwrap_or_default();
    nav.insert_item(0, &new_tab_item("Open in New Tab", uri));
    if let Some(entry) = catalog_item("Show in Apple Music", uri, has_catalog) {
        nav.append_item(&entry);
    }
    if nav.n_items() > 0 {
        menu.append_section(None, &nav);
    }
    menu
}

#[cfg(test)]
mod tests {
    use super::*;

    fn labels(menu: &gio::MenuModel) -> Vec<Vec<String>> {
        (0..menu.n_items())
            .map(|i| {
                let section = menu.item_link(i, "section").unwrap();
                (0..section.n_items())
                    .map(|j| {
                        section
                            .item_attribute_value(j, "label", None)
                            .and_then(|v| v.get::<String>())
                            .unwrap_or_default()
                    })
                    .collect()
            })
            .collect()
    }

    #[test]
    fn album_menus_offer_play_state_and_navigation() {
        let menu = album_menu(AlbumMenu {
            uri: "am:library-album:l.1",
            has_catalog: true,
            artist_uri: "am:library-artist:r.1",
            favourite: true,
            in_library: Some(true),
        });
        assert_eq!(
            labels(menu.upcast_ref()),
            [
                vec!["Play"],
                vec!["Play Next", "Add to Queue"],
                vec![
                    "Remove from Favourites",
                    "Remove from Library",
                    "Pin to Sidebar"
                ],
                vec!["Open in New Tab", "Go to Artist", "Show in Apple Music"],
            ]
        );
    }

    #[test]
    fn playlist_menus_offer_play_queue_pin_and_navigation() {
        let menu = playlist_menu("am:library-playlist:p.1", "p.1");
        assert_eq!(
            labels(menu.upcast_ref()),
            [
                vec!["Play", "Shuffle"],
                vec!["Play Next", "Add to Queue"],
                vec!["Pin to Sidebar"],
                vec!["Open in New Tab"],
            ]
        );
        let section = menu.item_link(0, "section").unwrap();
        assert_eq!(
            section
                .item_attribute_value(1, "target", None)
                .and_then(|v| v.get::<String>()),
            Some("p.1".to_string())
        );
    }

    #[test]
    fn artist_menus_offer_catalog_only_for_library_artists() {
        let library = artist_menu("am:library-artist:r.1", false, false, true);
        assert_eq!(
            labels(library.upcast_ref()),
            [
                vec!["Favourite", "Pin to Sidebar"],
                vec!["Open in New Tab", "Show in Apple Music"]
            ]
        );
        let catalog = artist_menu("am:artist:1", false, false, true);
        assert_eq!(
            labels(catalog.upcast_ref()),
            [vec!["Favourite"], vec!["Open in New Tab"]]
        );
        let unmatched = artist_menu("am:library-artist:r.1", false, false, false);
        assert_eq!(
            labels(unmatched.upcast_ref()),
            [vec!["Favourite", "Pin to Sidebar"], vec!["Open in New Tab"]]
        );
    }
}
