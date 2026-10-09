use std::rc::Rc;

use adw::prelude::*;
use adw::subclass::prelude::*;
use applemusicd_client::proto::AlbumDetail;
use applemusicd_client::proto::uri::{Kind, Uri};
use gtk::{CompositeTemplate, glib};

use crate::application::{Application, error_message};
use crate::cover::Cover;
use crate::menus;
use crate::model::Song;
use crate::song_list;
use crate::song_row::Leading;

mod imp {
    use super::*;

    #[derive(CompositeTemplate, Default)]
    #[template(file = "ui/album-page.blp")]
    pub struct AlbumPage {
        #[template_child]
        pub stack: TemplateChild<gtk::Stack>,
        #[template_child]
        pub error_page: TemplateChild<adw::StatusPage>,
        #[template_child]
        pub cover: TemplateChild<Cover>,
        #[template_child]
        pub title_label: TemplateChild<gtk::Label>,
        #[template_child]
        pub artist_button: TemplateChild<gtk::Button>,
        #[template_child]
        pub info_label: TemplateChild<gtk::Label>,
        #[template_child]
        pub play_button: TemplateChild<gtk::Button>,
        #[template_child]
        pub menu_button: TemplateChild<gtk::MenuButton>,
        #[template_child]
        pub tracks_box: TemplateChild<gtk::Box>,
        #[template_child]
        pub copyright_label: TemplateChild<gtk::Label>,
    }

    #[glib::object_subclass]
    impl ObjectSubclass for AlbumPage {
        const NAME: &'static str = "AmAlbumPage";
        type Type = super::AlbumPage;
        type ParentType = adw::NavigationPage;

        fn class_init(klass: &mut Self::Class) {
            Cover::ensure_type();
            klass.bind_template();
        }

        fn instance_init(obj: &glib::subclass::InitializingObject<Self>) {
            obj.init_template();
        }
    }

    impl ObjectImpl for AlbumPage {}
    impl WidgetImpl for AlbumPage {}
    impl NavigationPageImpl for AlbumPage {}
}

glib::wrapper! {
    pub struct AlbumPage(ObjectSubclass<imp::AlbumPage>)
        @extends adw::NavigationPage, gtk::Widget,
        @implements gtk::Accessible, gtk::Buildable, gtk::ConstraintTarget;
}

pub fn year(date: Option<&str>) -> Option<&str> {
    date.and_then(|d| d.get(..4))
}

pub fn info_line(year: Option<&str>, songs: usize, total_ms: u64) -> String {
    let mut parts = Vec::new();
    if let Some(y) = year {
        parts.push(y.to_string());
    }
    parts.push(if songs == 1 {
        "1 song".to_string()
    } else {
        format!("{songs} songs")
    });
    let minutes = (total_ms + 30_000) / 60_000;
    if minutes > 0 {
        parts.push(match (minutes / 60, minutes % 60) {
            (0, m) => format!("{m} min"),
            (h, 0) => format!("{h} h"),
            (h, m) => format!("{h} h {m} min"),
        });
    }
    parts.join(" · ")
}

pub fn discs(songs: &[Song]) -> Vec<(u32, Vec<Song>)> {
    let mut out: Vec<(u32, Vec<Song>)> = Vec::new();
    for song in songs {
        let disc = song.disc_number().max(1);
        match out.last_mut() {
            Some((d, list)) if *d == disc => list.push(song.clone()),
            _ => out.push((disc, vec![song.clone()])),
        }
    }
    out
}

impl AlbumPage {
    pub fn new(uri: &str) -> Self {
        let page: Self = glib::Object::new();
        page.set_tag(Some(uri));
        page.load(uri);
        page
    }

    fn load(&self, uri: &str) {
        let Some(uri) = Uri::parse(uri) else {
            self.show_error("Not an album");
            return;
        };
        let Some(client) = Application::default().session().client() else {
            self.show_error("Not connected to applemusicd");
            return;
        };
        let this = self.downgrade();
        glib::spawn_future_local(async move {
            let result = match uri.kind {
                Kind::LibraryAlbum => client.library_album(uri.id).await,
                _ => client.album(uri.id).await,
            };
            let Some(this) = this.upgrade() else { return };
            match result {
                Ok(detail) => this.show(detail),
                Err(e) => this.show_error(&error_message(&e)),
            }
        });
    }

    fn show_error(&self, message: &str) {
        let imp = self.imp();
        imp.error_page.set_description(Some(message));
        imp.stack.set_visible_child_name("error");
    }

    fn show(&self, detail: AlbumDetail) {
        let imp = self.imp();
        let album = &detail.album;
        self.set_title(&album.title);
        imp.title_label.set_label(&album.title);
        imp.cover
            .set_url(album.artwork_url.clone().unwrap_or_default());
        imp.artist_button.set_label(&album.artist);
        match &album.artist_uri {
            Some(artist) => {
                imp.artist_button.set_action_name(Some("win.show-artist"));
                imp.artist_button
                    .set_action_target_value(Some(&artist.to_variant()));
            }
            None => imp.artist_button.set_sensitive(false),
        }

        let songs: Vec<Song> = detail.tracks.iter().map(Song::from_catalog).collect();
        let total: u64 = songs.iter().map(Song::duration_ms).sum();
        imp.info_label.set_label(&info_line(
            year(album.release_date.as_deref()),
            songs.len(),
            total,
        ));
        let uris: Rc<[String]> = songs.iter().map(Song::uri).collect();
        imp.menu_button
            .set_menu_model(Some(&menus::enqueue_section(std::slice::from_ref(
                &album.uri,
            ))));
        imp.play_button.set_sensitive(!songs.is_empty());
        let all = uris.clone();
        imp.play_button.connect_clicked(move |_| {
            Application::default().play_uris(all.to_vec(), 0);
        });

        let discs = discs(&songs);
        let multi = discs.len() > 1;
        let mut offset = 0;
        for (disc, tracks) in discs {
            if multi {
                let label = gtk::Label::new(Some(&format!("Disc {disc}")));
                label.set_xalign(0.0);
                label.add_css_class("heading");
                label.set_margin_top(6);
                imp.tracks_box.append(&label);
            }
            let count = tracks.len() as u32;
            imp.tracks_box.append(&song_list::build(
                &tracks,
                song_list::Options {
                    leading: Leading::Number,
                    show_album: false,
                    context: Some((uris.clone(), offset)),
                },
            ));
            offset += count;
        }
        imp.stack.set_visible_child_name("album");
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn info_lines() {
        assert_eq!(
            info_line(Some("2013"), 13, 4_465_000),
            "2013 · 13 songs · 1 h 14 min"
        );
        assert_eq!(info_line(None, 1, 200_000), "1 song · 3 min");
        assert_eq!(info_line(None, 2, 3_600_000), "2 songs · 1 h");
        assert_eq!(year(Some("2013-05-17")), Some("2013"));
    }
}
