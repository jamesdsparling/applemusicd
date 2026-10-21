use adw::prelude::*;
use gtk::{gdk, gio};

use crate::settings::settings;

pub fn setup(actions: &impl IsA<gio::ActionMap>) {
    let palette = gtk::CssProvider::new();
    palette.load_from_string(include_str!("theme-default.css"));
    let s = settings();
    actions.add_action(&s.create_action("theme"));
    apply(&palette, &s.string("theme"));
    s.connect_changed(Some("theme"), move |s, key| apply(&palette, &s.string(key)));
}

fn apply(palette: &gtk::CssProvider, theme: &str) {
    let (scheme, bundled) = match theme {
        "gtk" => (adw::ColorScheme::Default, false),
        "gtk-dark" => (adw::ColorScheme::ForceDark, false),
        "gtk-light" => (adw::ColorScheme::ForceLight, false),
        _ => (adw::ColorScheme::ForceDark, true),
    };
    adw::StyleManager::default().set_color_scheme(scheme);
    let display = gdk::Display::default().expect("display");
    gtk::style_context_remove_provider_for_display(&display, palette);
    if bundled {
        gtk::style_context_add_provider_for_display(
            &display,
            palette,
            gtk::STYLE_PROVIDER_PRIORITY_APPLICATION,
        );
    }
}
