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
    (
        "Navigation",
        &[
            ("Go to Albums", "<Alt>1"),
            ("Go to Artists", "<Alt>2"),
            ("Go to Playlists", "<Alt>3"),
            ("Go to Songs", "<Alt>4"),
            ("Go to Queue", "<Alt>5"),
            ("Go Back", "<Alt>Left"),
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
    dialog.upcast()
}

pub fn about() -> adw::Dialog {
    adw::AboutDialog::builder()
        .application_name("Music")
        .application_icon(APP_ID)
        .developer_name("James Sparling")
        .version(env!("CARGO_PKG_VERSION"))
        .license_type(gtk::License::Gpl30)
        .comments(
            "A proof-of-concept Apple Music player for applemusicd. Not affiliated with Apple.",
        )
        .build()
        .upcast()
}
