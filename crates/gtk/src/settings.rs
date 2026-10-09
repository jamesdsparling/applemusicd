use gtk::gio;

use crate::APP_ID;

thread_local! {
    static SETTINGS: gio::Settings = load();
}

pub fn settings() -> gio::Settings {
    SETTINGS.with(Clone::clone)
}

fn load() -> gio::Settings {
    let installed = gio::SettingsSchemaSource::default().and_then(|s| s.lookup(APP_ID, true));
    let schema = installed.unwrap_or_else(|| {
        let dir = concat!(env!("OUT_DIR"), "/schemas");
        gio::SettingsSchemaSource::from_directory(
            dir,
            gio::SettingsSchemaSource::default().as_ref(),
            false,
        )
        .ok()
        .and_then(|s| s.lookup(APP_ID, false))
        .expect("settings schema is compiled at build time")
    });
    gio::Settings::new_full(&schema, None::<&gio::SettingsBackend>, None)
}

pub fn library_sort(name: &str) -> applemusicd_client::proto::LibrarySort {
    use applemusicd_client::proto::LibrarySort;
    match name {
        "artist" => LibrarySort::Artist,
        "added_newest" => LibrarySort::AddedNewest,
        "added_oldest" => LibrarySort::AddedOldest,
        _ => LibrarySort::Title,
    }
}
