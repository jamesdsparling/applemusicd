use std::cell::{Cell, RefCell};
use std::time::Duration;

use adw::subclass::prelude::*;
use applemusicd_client::proto::SeekParams;
use gtk::prelude::*;
use gtk::{CompositeTemplate, glib};

use crate::application::Application;
use crate::coalesce::Coalesce;
use crate::context::{FAVOURITE, LIBRARY, show_state};
use crate::cover::Cover;
use crate::format;
use crate::menus;
use crate::model::{Player, Song};

const SEEK_DEBOUNCE: Duration = Duration::from_millis(200);

mod imp {
    use super::*;

    #[derive(CompositeTemplate, glib::Properties, Default)]
    #[template(file = "ui/player-bar.blp")]
    #[properties(wrapper_type = super::PlayerBar)]
    pub struct PlayerBar {
        #[template_child]
        pub track_box: TemplateChild<gtk::Box>,
        #[template_child]
        pub cover: TemplateChild<Cover>,
        #[template_child]
        pub title_label: TemplateChild<gtk::Label>,
        #[template_child]
        pub artist_label: TemplateChild<gtk::Label>,
        #[template_child]
        pub play_button: TemplateChild<gtk::Button>,
        #[template_child]
        pub position_label: TemplateChild<gtk::Label>,
        #[template_child]
        pub duration_label: TemplateChild<gtk::Label>,
        #[template_child]
        pub progress_scale: TemplateChild<gtk::Scale>,
        #[template_child]
        pub progress: TemplateChild<gtk::Adjustment>,
        #[template_child]
        pub shuffle_button: TemplateChild<gtk::Button>,
        #[template_child]
        pub info_box: TemplateChild<gtk::Box>,
        #[template_child]
        pub favourite_button: TemplateChild<gtk::Button>,
        #[template_child]
        pub library_button: TemplateChild<gtk::Button>,
        #[template_child]
        pub fav_box: TemplateChild<gtk::Box>,
        #[template_child]
        pub compact_box: TemplateChild<gtk::Box>,
        #[template_child]
        pub top_row: TemplateChild<gtk::Box>,
        #[template_child]
        pub bottom_row: TemplateChild<gtk::Box>,
        #[template_child]
        pub end_box: TemplateChild<gtk::Box>,
        #[property(get, set = Self::set_compact)]
        pub compact: Cell<bool>,
        #[template_child]
        pub repeat_button: TemplateChild<gtk::Button>,
        #[template_child]
        pub volume: TemplateChild<gtk::Adjustment>,
        #[template_child]
        pub volume_button: TemplateChild<gtk::ScaleButton>,
        #[template_child]
        pub volume_box: TemplateChild<gtk::Box>,
        #[template_child]
        pub mute_button: TemplateChild<gtk::Button>,
        #[property(get, set = Self::set_inline_volume)]
        pub inline_volume: Cell<bool>,
        pub seek_timer: RefCell<Option<glib::SourceId>>,
        pub seeks_in_flight: Cell<u32>,
        pub syncing_volume: Cell<bool>,
        pub volume_sender: RefCell<Option<Coalesce<u8>>>,
    }

    #[glib::object_subclass]
    impl ObjectSubclass for PlayerBar {
        const NAME: &'static str = "AmPlayerBar";
        type Type = super::PlayerBar;
        type ParentType = adw::Bin;

        fn class_init(klass: &mut Self::Class) {
            Cover::ensure_type();
            klass.bind_template();
        }

        fn instance_init(obj: &glib::subclass::InitializingObject<Self>) {
            obj.init_template();
        }
    }

    impl PlayerBar {
        fn set_compact(&self, compact: bool) {
            self.compact.set(compact);
            self.arrange(compact);
            self.info_box
                .set_width_request(if compact { 0 } else { 100 });
            self.progress_scale
                .set_width_request(if compact { 0 } else { 200 });
            self.track_box.set_spacing(if compact { 6 } else { 12 });
            self.artist_label.set_visible(!compact);
            self.obj().sync_library_button();
        }
    }

    impl PlayerBar {
        fn set_inline_volume(&self, inline: bool) {
            self.inline_volume.set(inline);
            self.volume_box.set_visible(inline && !self.compact.get());
            self.volume_button
                .set_visible(!inline || self.compact.get());
        }

        fn arrange(&self, compact: bool) {
            let buttons: [&gtk::Widget; 5] = [
                self.favourite_button.upcast_ref(),
                self.library_button.upcast_ref(),
                self.volume_button.upcast_ref(),
                self.shuffle_button.upcast_ref(),
                self.repeat_button.upcast_ref(),
            ];
            let parent_is =
                |w: &gtk::Widget, p: &gtk::Box| w.parent().as_ref() == Some(p.upcast_ref());
            let target = |i: usize| -> &gtk::Box {
                match (compact, i) {
                    (true, 0..=2) => &self.top_row,
                    (true, _) => &self.bottom_row,
                    (false, 0..=1) => &self.fav_box,
                    (false, _) => &self.end_box,
                }
            };
            for (i, w) in buttons.iter().enumerate() {
                let to = target(i);
                if !parent_is(w, to) {
                    if let Some(p) = w.parent().and_downcast::<gtk::Box>() {
                        p.remove(*w);
                    }
                    to.append(*w);
                }
                let size = if compact { 24 } else { -1 };
                w.set_size_request(size, size);
            }
            if !compact {
                let end = &self.end_box;
                end.reorder_child_after(&self.shuffle_button.get(), None::<&gtk::Widget>);
                end.reorder_child_after(
                    &self.repeat_button.get(),
                    Some(&self.shuffle_button.get()),
                );
            }
            self.fav_box.set_visible(!compact);
            self.end_box.set_visible(!compact);
            self.compact_box.set_visible(compact);
            self.volume_box
                .set_visible(self.inline_volume.get() && !compact);
            self.volume_button
                .set_visible(!self.inline_volume.get() || compact);
        }
    }

    #[glib::derived_properties]
    impl ObjectImpl for PlayerBar {
        fn constructed(&self) {
            self.parent_constructed();
            self.obj().setup();
        }
    }

    impl WidgetImpl for PlayerBar {}
    impl BinImpl for PlayerBar {}
}

glib::wrapper! {
    pub struct PlayerBar(ObjectSubclass<imp::PlayerBar>)
        @extends adw::Bin, gtk::Widget,
        @implements gtk::Accessible, gtk::Buildable, gtk::ConstraintTarget;
}

impl PlayerBar {
    fn setup(&self) {
        let imp = self.imp();
        let player = Application::default().player();

        player
            .bind_property("title", &*imp.title_label, "label")
            .sync_create()
            .build();
        player
            .bind_property("artist", &*imp.artist_label, "label")
            .sync_create()
            .build();
        player
            .bind_property("artwork-url", &*imp.cover, "url")
            .sync_create()
            .build();

        crate::context::attach(&*imp.track_box, |_, _, _| {
            let player = Application::default().player();
            let item = player.status()?.current?;
            let song = Song::from_queue_item(&item);
            song.set_favourite(player.favourite());
            song.set_library_state(player.in_library_known().then(|| player.in_library()));
            Some(menus::song_menu(&song, true).upcast())
        });

        let this = self.downgrade();
        let sync_play = move |p: &Player| {
            let Some(this) = this.upgrade() else { return };
            let button = &this.imp().play_button;
            if p.playing() || p.loading() {
                button.set_icon_name("media-playback-pause-symbolic");
                button.set_tooltip_text(Some("Pause"));
            } else {
                button.set_icon_name("media-playback-start-symbolic");
                button.set_tooltip_text(Some("Play"));
            }
        };
        sync_play(&player);
        player.connect_playing_notify(sync_play.clone());
        player.connect_loading_notify(sync_play);

        let this = self.downgrade();
        let sync_toggles = move |p: &Player| {
            let Some(this) = this.upgrade() else { return };
            let imp = this.imp();
            show_state(&*imp.favourite_button, &FAVOURITE, p.favourite());
            show_state(&*imp.library_button, &LIBRARY, p.in_library());
            this.sync_library_button();
        };
        sync_toggles(&player);
        player.connect_favourite_notify(sync_toggles.clone());
        player.connect_in_library_notify(sync_toggles.clone());
        player.connect_in_library_known_notify(sync_toggles);
        imp.favourite_button.connect_clicked(|_| {
            let app = Application::default();
            let p = app.player();
            if !p.uri().is_empty() {
                app.set_favourite(p.uri(), !p.favourite(), |_| {});
            }
        });
        imp.library_button.connect_clicked(|_| {
            let app = Application::default();
            let p = app.player();
            if !p.uri().is_empty() {
                app.set_in_library(p.uri(), !p.in_library(), |_| {});
            }
        });

        let this = self.downgrade();
        let sync_modes = move |p: &Player| {
            let Some(this) = this.upgrade() else { return };
            let imp = this.imp();
            let set = |b: &gtk::Button, on: bool| {
                if on {
                    b.add_css_class("mode-on");
                } else {
                    b.remove_css_class("mode-on");
                }
            };
            set(&imp.shuffle_button, p.shuffle());
            let repeat = p.repeat();
            set(&imp.repeat_button, repeat == "one" || repeat == "all");
            let (icon, tip) = match repeat.as_str() {
                "one" => ("media-playlist-repeat-song-symbolic", "Repeat Song"),
                "all" => ("media-playlist-repeat-symbolic", "Repeat All"),
                _ => ("media-playlist-repeat-symbolic", "Repeat Off"),
            };
            imp.repeat_button.set_icon_name(icon);
            imp.repeat_button.set_tooltip_text(Some(tip));
            imp.shuffle_button.set_tooltip_text(Some(if p.shuffle() {
                "Shuffle On"
            } else {
                "Shuffle Off"
            }));
        };
        sync_modes(&player);
        player.connect_shuffle_notify(sync_modes.clone());
        player.connect_repeat_notify(sync_modes);

        let this = self.downgrade();
        let sync_duration = move |p: &Player| {
            let Some(this) = this.upgrade() else { return };
            let imp = this.imp();
            imp.progress.set_upper(p.duration_ms().max(1) as f64);
            imp.duration_label.set_label(&format::time(p.duration_ms()));
            imp.progress_scale
                .set_sensitive(p.active() && p.duration_ms() > 0);
        };
        sync_duration(&player);
        player.connect_duration_ms_notify(sync_duration.clone());
        player.connect_active_notify(sync_duration);

        let this = self.downgrade();
        let sync_position = move |p: &Player| {
            let Some(this) = this.upgrade() else { return };
            if !this.is_seeking() {
                this.show_position(p.position_ms());
            }
        };
        sync_position(&player);
        player.connect_position_ms_notify(sync_position);

        let this = self.downgrade();
        imp.progress_scale.connect_change_value(move |_, _, value| {
            if let Some(this) = this.upgrade() {
                this.user_seek(value);
            }
            glib::Propagation::Proceed
        });

        imp.volume_sender
            .replace(Some(Coalesce::new(|v: u8| async move {
                let app = Application::default();
                if let Some(c) = app.session().client() {
                    match c.set_volume(v).await {
                        Ok(s) => app.player().apply(s),
                        Err(e) => app.toast(&crate::application::error_message(&e)),
                    }
                }
            })));

        let this = self.downgrade();
        let sync_volume = move |p: &Player| {
            let Some(this) = this.upgrade() else { return };
            let imp = this.imp();
            if imp
                .volume_sender
                .borrow()
                .as_ref()
                .is_some_and(Coalesce::is_busy)
            {
                return;
            }
            imp.syncing_volume.set(true);
            imp.volume.set_value(p.volume() as f64);
            imp.syncing_volume.set(false);
        };
        sync_volume(&player);
        player.connect_volume_notify(sync_volume);

        imp.mute_button.connect_clicked(|b| {
            let _ = b.activate_action("app.mute", None);
        });

        let this = self.downgrade();
        imp.volume.connect_value_changed(move |adj| {
            let Some(this) = this.upgrade() else { return };
            let imp = this.imp();
            let v = adj.value();
            let icon = match v {
                v if v <= 0.0 => "audio-volume-muted-symbolic",
                v if v < 34.0 => "audio-volume-low-symbolic",
                v if v < 67.0 => "audio-volume-medium-symbolic",
                _ => "audio-volume-high-symbolic",
            };
            imp.mute_button.set_icon_name(icon);
            imp.mute_button
                .set_tooltip_text(Some(if v <= 0.0 { "Unmute" } else { "Mute" }));
            if imp.syncing_volume.get() {
                return;
            }
            if let Some(sender) = imp.volume_sender.borrow().as_ref() {
                sender.push(adj.value().round().clamp(0.0, 100.0) as u8);
            }
        });
    }

    fn sync_library_button(&self) {
        let imp = self.imp();
        let known = Application::default().player().in_library_known();
        imp.library_button.set_visible(known);
    }

    fn is_seeking(&self) -> bool {
        let imp = self.imp();
        imp.seek_timer.borrow().is_some() || imp.seeks_in_flight.get() > 0
    }

    fn show_position(&self, ms: u64) {
        let imp = self.imp();
        imp.progress.set_value(ms as f64);
        imp.position_label.set_label(&format::time(ms));
    }

    fn user_seek(&self, value: f64) {
        let imp = self.imp();
        let ms = value.clamp(0.0, imp.progress.upper()) as u64;
        imp.position_label.set_label(&format::time(ms));
        if let Some(id) = imp.seek_timer.take() {
            id.remove();
        }
        let this = self.downgrade();
        let id = glib::timeout_add_local_once(SEEK_DEBOUNCE, move || {
            let Some(this) = this.upgrade() else { return };
            this.imp().seek_timer.take();
            this.send_seek(ms);
        });
        imp.seek_timer.replace(Some(id));
    }

    fn send_seek(&self, ms: u64) {
        let imp = self.imp();
        imp.seeks_in_flight.set(imp.seeks_in_flight.get() + 1);
        let this = self.downgrade();
        glib::spawn_future_local(async move {
            let app = Application::default();
            let result = app
                .session()
                .call::<applemusicd_client::proto::methods::Seek>(SeekParams::Absolute {
                    position_ms: ms,
                })
                .await;
            let Some(this) = this.upgrade() else { return };
            let imp = this.imp();
            imp.seeks_in_flight.set(imp.seeks_in_flight.get() - 1);
            match result {
                Ok(s) => app.player().apply(s),
                Err(e) => app.toast(&crate::application::error_message(&e)),
            }
            if !this.is_seeking() {
                this.show_position(app.player().position_ms());
            }
        });
    }
}
