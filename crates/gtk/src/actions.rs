use applemusicd_client::proto::{InsertAt, ItemId};
use gtk::prelude::*;
use gtk::{gio, glib};

use crate::application::Application;
use crate::dialogs;
use crate::model::{Queue, next_repeat};

const VOLUME_STEP: i32 = 5;

type ActionSpec = (&'static str, &'static [&'static str], fn(&Application));
type QueueActionSpec = (&'static str, fn(&Application, ItemId));

impl Application {
    pub(crate) fn setup_actions(&self) {
        let player = self.player();
        let actions: [ActionSpec; 10] = [
            ("shuffle", &["<Ctrl>s"], |a| {
                let on = !a.player().shuffle();
                a.player_command(move |c| async move { c.set_mode(None, Some(on)).await })
            }),
            ("repeat", &["<Ctrl>r"], |a| {
                let mode = next_repeat(&a.player().repeat());
                a.player_command(move |c| async move { c.set_mode(Some(mode), None).await })
            }),
            ("play-pause", &["<Ctrl>space"], |a| {
                a.player_command(|c| async move { c.toggle().await })
            }),
            ("next", &["<Ctrl>n"], |a| {
                a.player_command(|c| async move { c.next().await })
            }),
            ("previous", &["<Ctrl>b"], |a| {
                a.player_command(|c| async move { c.previous().await })
            }),
            ("stop", &[], |a| {
                a.player_command(|c| async move { c.stop().await })
            }),
            ("volume-up", &["<Ctrl>plus", "<Ctrl>equal"], |a| {
                a.change_volume(VOLUME_STEP)
            }),
            ("volume-down", &["<Ctrl>minus"], |a| {
                a.change_volume(-VOLUME_STEP)
            }),
            ("mute", &["<Ctrl>m"], |a| {
                let p = a.player();
                let v = if p.volume() == 0 {
                    p.unmuted_volume()
                } else {
                    0
                };
                a.player_command(move |c| async move { c.set_volume(v as u8).await })
            }),
            ("quit", &["<Ctrl>q"], |a| {
                for w in a.windows() {
                    w.close();
                }
            }),
        ];
        self.set_accels_for_action("nav.search", &["<Ctrl>f"]);
        self.set_accels_for_action("tab.new", &["<Ctrl>t"]);
        self.set_accels_for_action("tab.close", &["<Ctrl>w"]);
        self.set_accels_for_action("tab.overview", &["<Ctrl><Shift>o"]);
        for (view, _, accel) in crate::window::section_accels() {
            self.set_accels_for_action(&format!("nav.view::{view}"), &[&accel]);
        }
        for (name, accels, dialog) in [
            (
                "shortcuts",
                &["<Ctrl>question"][..],
                dialogs::shortcuts as fn() -> adw::Dialog,
            ),
            ("about", &[][..], dialogs::about as fn() -> adw::Dialog),
        ] {
            let action = gio::SimpleAction::new(name, None);
            let app = self.downgrade();
            action.connect_activate(move |_, _| {
                if let Some(app) = app.upgrade() {
                    adw::prelude::AdwDialogExt::present(&dialog(), app.active_window().as_ref());
                }
            });
            self.add_action(&action);
            self.set_accels_for_action(&format!("app.{name}"), accels);
        }
        for (name, accels, activate) in actions {
            let action = gio::SimpleAction::new(name, None);
            let app = self.downgrade();
            action.connect_activate(move |_, _| {
                if let Some(app) = app.upgrade() {
                    activate(&app);
                }
            });
            if name != "quit" {
                player
                    .bind_property("connected", &action, "enabled")
                    .sync_create()
                    .build();
            }
            self.add_action(&action);
            self.set_accels_for_action(&format!("app.{name}"), accels);
        }

        let queue_actions: [QueueActionSpec; 2] = [
            ("queue-play", |a, id| {
                a.player_command(move |c| async move { c.play(Some(id)).await })
            }),
            ("queue-remove", |a, id| {
                if let Some(c) = a.session().client() {
                    a.spawn(async move { c.remove(vec![id]).await }, |_, _| {});
                }
            }),
        ];
        for (name, activate) in queue_actions {
            let action = gio::SimpleAction::new(name, Some(glib::VariantTy::UINT64));
            let app = self.downgrade();
            action.connect_activate(move |_, param| {
                if let (Some(app), Some(id)) = (app.upgrade(), param.and_then(u64::from_variant)) {
                    activate(&app, id);
                }
            });
            player
                .bind_property("connected", &action, "enabled")
                .sync_create()
                .build();
            self.add_action(&action);
        }

        let favourite =
            gio::SimpleAction::new("favourite", Some(glib::VariantTy::new("(sb)").unwrap()));
        let app = self.downgrade();
        favourite.connect_activate(move |_, param| {
            if let (Some(app), Some((uri, on))) = (
                app.upgrade(),
                param.and_then(<(String, bool)>::from_variant),
            ) {
                app.set_favourite(uri, on, |_| {});
            }
        });
        player
            .bind_property("connected", &favourite, "enabled")
            .sync_create()
            .build();
        self.add_action(&favourite);

        let pin = gio::SimpleAction::new("pin", Some(glib::VariantTy::new("(sb)").unwrap()));
        let app = self.downgrade();
        pin.connect_activate(move |_, param| {
            if let (Some(app), Some((uri, on))) = (
                app.upgrade(),
                param.and_then(<(String, bool)>::from_variant),
            ) {
                app.set_pinned(uri, on);
            }
        });
        player
            .bind_property("connected", &pin, "enabled")
            .sync_create()
            .build();
        self.add_action(&pin);

        let in_library =
            gio::SimpleAction::new("in-library", Some(glib::VariantTy::new("(sb)").unwrap()));
        let app = self.downgrade();
        in_library.connect_activate(move |_, param| {
            if let (Some(app), Some((uri, on))) = (
                app.upgrade(),
                param.and_then(<(String, bool)>::from_variant),
            ) {
                app.set_in_library(uri, on, |_| {});
            }
        });
        let play = gio::SimpleAction::new("play", Some(glib::VariantTy::STRING_ARRAY));
        let app = self.downgrade();
        play.connect_activate(move |_, param| {
            if let (Some(app), Some(uris)) =
                (app.upgrade(), param.and_then(Vec::<String>::from_variant))
            {
                app.play_uris(uris, 0);
            }
        });
        let playlist_play =
            self.playlist_action("playlist-play", |app, uris| app.play_uris(uris, 0));
        let playlist_shuffle =
            self.playlist_action("playlist-shuffle", |app, uris| app.shuffle_uris(uris));
        for action in [&in_library, &play, &playlist_play, &playlist_shuffle] {
            player
                .bind_property("connected", action, "enabled")
                .sync_create()
                .build();
            self.add_action(action);
        }

        let sync = gio::SimpleAction::new("library-sync", None);
        let app = self.downgrade();
        sync.connect_activate(move |_, _| {
            if let Some(app) = app.upgrade()
                && let Some(c) = app.session().client()
            {
                app.spawn(async move { c.library_sync().await }, |app, _| {
                    app.toast("Syncing your library")
                });
            }
        });
        player
            .bind_property("connected", &sync, "enabled")
            .sync_create()
            .build();
        self.add_action(&sync);

        let clear = gio::SimpleAction::new("queue-clear", None);
        let app = self.downgrade();
        clear.connect_activate(move |_, _| {
            if let Some(app) = app.upgrade()
                && let Some(c) = app.session().client()
            {
                app.spawn(async move { c.clear().await }, |_, _| {});
            }
        });
        let queue = self.queue();
        let sync_clear = {
            let clear = clear.clone();
            let player = player.clone();
            move |q: &Queue| clear.set_enabled(player.connected() && !q.empty())
        };
        sync_clear(&queue);
        queue.connect_empty_notify(sync_clear.clone());
        {
            let queue = queue.clone();
            player.connect_connected_notify(move |_| sync_clear(&queue));
        }
        self.add_action(&clear);

        for (name, at) in [
            ("play-next", InsertAt::NEXT),
            ("add-to-queue", InsertAt::END),
        ] {
            let action = gio::SimpleAction::new(name, Some(glib::VariantTy::STRING_ARRAY));
            let app = self.downgrade();
            action.connect_activate(move |_, param| {
                if let (Some(app), Some(uris)) =
                    (app.upgrade(), param.and_then(Vec::<String>::from_variant))
                {
                    app.add_songs(uris, at);
                }
            });
            let playlist = self.playlist_action(&format!("playlist-{name}"), move |app, uris| {
                app.add_songs(uris, at)
            });
            let sync = {
                let actions = [action.clone(), playlist.clone()];
                let player = player.clone();
                let queue = queue.clone();
                move || {
                    let upcoming = at == InsertAt::NEXT || queue.has_upcoming();
                    for action in &actions {
                        action.set_enabled(player.connected() && upcoming);
                    }
                }
            };
            sync();
            let s = sync.clone();
            queue.connect_has_upcoming_notify(move |_| s());
            player.connect_connected_notify(move |_| sync());
            self.add_action(&action);
            self.add_action(&playlist);
        }

        let queue = self.queue();
        player.connect_current_id_notify(move |p| queue.set_current_id(p.current_id()));

        let app = self.downgrade();
        player.connect_error_notify(move |p| {
            if let Some(app) = app.upgrade()
                && !p.error().is_empty()
            {
                app.toast(&p.error());
            }
        });
    }

    fn change_volume(&self, delta: i32) {
        let v = (self.player().volume() as i32 + delta).clamp(0, 100) as u8;
        self.player_command(move |c| async move { c.set_volume(v).await });
    }

    fn playlist_action(
        &self,
        name: &str,
        run: impl Fn(&Application, Vec<String>) + Clone + 'static,
    ) -> gio::SimpleAction {
        let action = gio::SimpleAction::new(name, Some(glib::VariantTy::STRING));
        let app = self.downgrade();
        action.connect_activate(move |_, param| {
            if let (Some(app), Some(id)) = (app.upgrade(), param.and_then(String::from_variant))
                && let Some(c) = app.session().client()
            {
                let run = run.clone();
                app.spawn(
                    async move { c.library_playlist(id).await },
                    move |app, detail| {
                        let uris: Vec<String> = detail.tracks.into_iter().map(|s| s.uri).collect();
                        if !uris.is_empty() {
                            run(app, uris);
                        }
                    },
                );
            }
        });
        action
    }
}
