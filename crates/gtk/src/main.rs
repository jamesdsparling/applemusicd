mod application;
mod model;
mod window;

use gtk::glib;
use gtk::prelude::*;

const APP_ID: &str = "dev.applemusicd.Player";

fn main() -> glib::ExitCode {
    application::Application::new().run()
}
