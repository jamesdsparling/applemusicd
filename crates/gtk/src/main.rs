mod actions;
mod album_page;
mod albums_view;
mod application;
mod artist_page;
mod artwork;
mod coalesce;
mod cover;
mod dialogs;
mod diff;
mod format;
mod library;
mod library_split;
mod menus;
mod model;
mod player_bar;
mod playlist_view;
mod queue_page;
mod request;
mod search_page;
mod settings;
mod song_list;
mod song_row;
mod status_stack;
mod tile;
mod window;

use gtk::glib;
use gtk::prelude::*;

const APP_ID: &str = "dev.applemusicd.Player";

fn main() -> glib::ExitCode {
    application::Application::new().run()
}
