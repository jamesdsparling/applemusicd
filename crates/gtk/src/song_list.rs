use std::rc::Rc;

use gtk::prelude::*;

use crate::application::Application;
use crate::menus;
use crate::model::Song;
use crate::song_row::{Leading, SongRow};

pub struct Options {
    pub leading: Leading,
    pub show_album: bool,
    pub context: Option<(Rc<[String]>, u32)>,
}

pub fn subtitle(song: &Song, show_album: bool) -> String {
    match song.album() {
        album if show_album && !album.is_empty() => format!("{} · {album}", song.artist()),
        _ => song.artist(),
    }
}

pub fn append(list: &gtk::ListBox, songs: &[Song], leading: Leading, show_album: bool) {
    for song in songs {
        let row = SongRow::new(leading);
        let menu_song = song.clone();
        row.bind(
            song,
            &subtitle(song, show_album),
            Some(crate::context::menu_fn(move || {
                menus::song_menu(&menu_song, show_album)
            })),
        );
        let list_row = gtk::ListBoxRow::new();
        list_row.set_child(Some(&row));
        list_row.set_activatable(true);
        list.append(&list_row);
    }
}

pub fn build(songs: &[Song], opts: Options) -> gtk::ListBox {
    let list = gtk::ListBox::new();
    list.add_css_class("boxed-list");
    list.set_selection_mode(gtk::SelectionMode::None);
    append(&list, songs, opts.leading, opts.show_album);
    let (uris, offset) = opts
        .context
        .unwrap_or_else(|| (songs.iter().map(Song::uri).collect(), 0));
    list.connect_row_activated(move |_, row| {
        Application::default().play_uris(uris.to_vec(), offset + row.index().max(0) as u32);
    });
    list
}
