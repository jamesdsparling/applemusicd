mod actions;
mod album_page;
mod album_view;
mod application;
mod artist_page;
mod artwork;
mod coalesce;
mod context;
mod cover;
mod debug;
mod dialogs;
mod diff;
mod format;
mod library_grid;
mod library_split;
mod menus;
mod model;
mod paged;
mod player_bar;
mod playlist_view;
mod queue_page;
mod request;
mod search_page;
mod settings;
mod sidebar_layout;
mod song_list;
mod song_row;
mod songs_view;
mod status_stack;
mod tab;
mod theme;
mod tile;
mod window;

use gtk::glib;
use gtk::prelude::*;

const APP_ID: &str = "dev.applemusicd.Player";

fn main() -> glib::ExitCode {
    application::Application::new().run()
}
