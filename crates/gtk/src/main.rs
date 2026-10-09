mod application;
mod artwork;
mod coalesce;
mod cover;
mod diff;
mod format;
mod model;
mod player_bar;
mod queue_page;
mod song_row;
mod window;

use gtk::glib;
use gtk::prelude::*;

const APP_ID: &str = "dev.applemusicd.Player";

fn main() -> glib::ExitCode {
    application::Application::new().run()
}
