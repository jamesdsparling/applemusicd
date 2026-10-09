mod album_page;
mod application;
mod artist_page;
mod artwork;
mod coalesce;
mod cover;
mod diff;
mod format;
mod menus;
mod model;
mod player_bar;
mod queue_page;
mod search_page;
mod song_list;
mod song_row;
mod tile;
mod window;

use gtk::glib;
use gtk::prelude::*;

const APP_ID: &str = "dev.applemusicd.Player";

fn main() -> glib::ExitCode {
    application::Application::new().run()
}
