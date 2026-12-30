use adw::prelude::*;

use crate::APP_ID;

const SHORTCUTS: &[(&str, &[(&str, &str)])] = &[
    (
        "General",
        &[
            ("Search", "<Ctrl>f"),
            ("Keyboard Shortcuts", "<Ctrl>question"),
            ("Quit", "<Ctrl>q"),
        ],
    ),
    (
        "Playback",
        &[
            ("Play/Pause", "<Ctrl>space"),
            ("Next Song", "<Ctrl>n"),
            ("Previous Song", "<Ctrl>b"),
            ("Toggle Repeat", "<Ctrl>r"),
            ("Toggle Shuffle", "<Ctrl>s"),
            ("Increase Volume", "<Ctrl>plus"),
            ("Decrease Volume", "<Ctrl>minus"),
            ("Toggle Mute", "<Ctrl>m"),
        ],
    ),
];

pub fn shortcuts() -> adw::Dialog {
    let dialog = adw::ShortcutsDialog::new();
    for (title, items) in SHORTCUTS {
        let section = adw::ShortcutsSection::new(Some(title));
        for (name, accel) in *items {
            section.add(adw::ShortcutsItem::new(name, accel));
        }
        dialog.add(section);
    }
    let section = adw::ShortcutsSection::new(Some("Navigation"));
    for (_, title, accel) in crate::window::section_accels() {
        section.add(adw::ShortcutsItem::new(&format!("Go to {title}"), &accel));
    }
    section.add(adw::ShortcutsItem::new("Go Back", "<Alt>Left"));
    dialog.add(section);
    let section = adw::ShortcutsSection::new(Some("Tabs"));
    for (name, accel) in [
        ("New Tab", "<Ctrl>t"),
        ("Close Tab", "<Ctrl>w"),
        ("Next Tab", "<Ctrl>Tab"),
        ("Previous Tab", "<Ctrl><Shift>Tab"),
    ] {
        section.add(adw::ShortcutsItem::new(name, accel));
    }
    dialog.add(section);
    dialog.upcast()
}

pub fn about() -> adw::Dialog {
    let dialog = adw::AboutDialog::builder()
        .application_name("Apple Music")
        .application_icon(APP_ID)
        .developer_name("James Sparling")
        .version(env!("CARGO_PKG_VERSION"))
        .license_type(gtk::License::Gpl30Only)
        .comments(
            "A proof-of-concept Apple Music player for applemusicd. Not affiliated with Apple.",
        )
        .build();
    dialog.add_legal_section(
        "Default theme",
        Some("Kanagawa colours © 2021 Tommaso Laurenzi\nGTK palette from Stylix © 2020-2026 Daniel Thwaites and the Stylix contributors"),
        gtk::License::MitX11,
        None,
    );
    dialog.upcast()
}
