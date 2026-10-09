use std::cell::OnceCell;
use std::future::Future;

use adw::subclass::prelude::*;
use applemusicd_client::proto::{InsertAt, ItemId, PlayerStatus, Topic};
use applemusicd_client::{Client, Error, Event, RecvError, Session, default_socket_path};
use gtk::prelude::*;
use gtk::{gio, glib};

use crate::APP_ID;
use crate::coalesce::Coalesce;
use crate::dialogs;
use crate::model::{Player, Queue, next_repeat};
use crate::window::Window;

const VOLUME_STEP: i32 = 5;

type ActionSpec = (&'static str, &'static [&'static str], fn(&Application));
type QueueActionSpec = (&'static str, fn(&Application, ItemId));

mod imp {
    use super::*;

    #[derive(Default)]
    pub struct Application {
        pub session: OnceCell<Session>,
        pub player: Player,
        pub queue: Queue,
        pub queue_refresh: OnceCell<Coalesce<()>>,
    }

    #[glib::object_subclass]
    impl ObjectSubclass for Application {
        const NAME: &'static str = "AmApplication";
        type Type = super::Application;
        type ParentType = adw::Application;
    }

    impl ObjectImpl for Application {}

    impl ApplicationImpl for Application {
        fn startup(&self) {
            self.parent_startup();
            let app = self.obj();
            let css = gtk::CssProvider::new();
            css.load_from_string(include_str!("style.css"));
            gtk::style_context_add_provider_for_display(
                &gtk::gdk::Display::default().expect("display"),
                &css,
                gtk::STYLE_PROVIDER_PRIORITY_APPLICATION,
            );
            app.setup_actions();
            app.start_session();
        }

        fn activate(&self) {
            let app = self.obj();
            let window = app
                .active_window()
                .unwrap_or_else(|| Window::new(&app).upcast());
            window.present();
        }
    }

    impl GtkApplicationImpl for Application {}
    impl AdwApplicationImpl for Application {}
}

glib::wrapper! {
    pub struct Application(ObjectSubclass<imp::Application>)
        @extends adw::Application, gtk::Application, gtk::gio::Application,
        @implements gtk::gio::ActionGroup, gtk::gio::ActionMap;
}

impl Application {
    pub fn new() -> Self {
        glib::Object::builder()
            .property("application-id", APP_ID)
            .build()
    }

    pub fn default() -> Self {
        gtk::gio::Application::default()
            .and_downcast()
            .expect("application is running")
    }

    pub fn player(&self) -> Player {
        self.imp().player.clone()
    }

    pub fn queue(&self) -> Queue {
        self.imp().queue.clone()
    }

    pub fn session(&self) -> Session {
        self.imp().session.get().expect("session started").clone()
    }

    fn start_session(&self) {
        let socket = std::env::var_os("APPLEMUSICD_SOCKET")
            .map(Into::into)
            .unwrap_or_else(default_socket_path);
        let (session, driver) = Session::new(socket, &[Topic::Player, Topic::Queue, Topic::Mixer]);
        let mut events = session.events();
        let _ = self.imp().session.set(session);
        glib::spawn_future_local(driver);
        let app = self.downgrade();
        glib::spawn_future_local(async move {
            loop {
                let ev = match events.recv().await {
                    Ok(ev) => ev,
                    Err(RecvError::Overflowed(_)) => continue,
                    Err(RecvError::Closed) => break,
                };
                let Some(app) = app.upgrade() else { break };
                app.handle_event(ev);
            }
        });
    }

    fn handle_event(&self, ev: Event) {
        let player = self.player();
        match ev {
            Event::Connected => {
                player.set_connected(true);
                self.player_command(|c| async move { c.status().await });
                self.queue().reset();
                self.refresh_queue();
            }
            Event::Disconnected => {
                player.set_connected(false);
                self.queue().reset();
            }
            Event::Player(s) => player.apply(*s),
            Event::Mixer(m) => player.set_volume(m.volume.into()),
            Event::Library(_) => {}
            Event::Queue(v) => {
                if self.queue().version() != Some(v.version) {
                    self.refresh_queue();
                }
            }
        }
    }

    fn refresh_queue(&self) {
        self.imp()
            .queue_refresh
            .get_or_init(|| {
                Coalesce::new(|()| async {
                    let app = Application::default();
                    if let Some(c) = app.session().client()
                        && let Ok(q) = c.queue().await
                    {
                        app.queue().apply(q);
                    }
                })
            })
            .push(());
    }

    pub fn add_songs(&self, uris: Vec<String>, at: InsertAt) {
        let Some(client) = self.session().client() else {
            self.toast(&error_message(&Error::Disconnected));
            return;
        };
        let count = uris.len();
        self.spawn(
            async move { client.add(uris, Some(at)).await },
            move |app, _| {
                let what = if count == 1 {
                    "1 song".to_string()
                } else {
                    format!("{count} songs")
                };
                app.toast(&match at {
                    InsertAt::NEXT => format!("Playing {what} next"),
                    _ => format!("Added {what} to the queue"),
                });
            },
        );
    }

    pub fn play_uris(&self, uris: Vec<String>, index: u32) {
        self.player_command(move |c| async move { c.set_queue(uris, Some(index)).await });
    }

    pub fn queue_move_onto(&self, id: ItemId, target: ItemId) {
        let Some(to) = self.queue().index_of(target) else {
            return;
        };
        let Some(client) = self.session().client() else {
            return;
        };
        self.spawn(
            async move { client.move_item(id, to as u32).await },
            |_, _| {},
        );
    }

    pub fn player_command<F: Future<Output = Result<PlayerStatus, Error>> + 'static>(
        &self,
        f: impl FnOnce(Client) -> F,
    ) {
        let Some(client) = self.session().client() else {
            self.toast(&error_message(&Error::Disconnected));
            return;
        };
        self.spawn(f(client), |app, s| app.player().apply(s));
    }

    fn setup_actions(&self) {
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
        self.set_accels_for_action("win.search", &["<Ctrl>f"]);
        for (i, view) in ["albums", "artists", "playlists", "queue"]
            .iter()
            .enumerate()
        {
            self.set_accels_for_action(&format!("win.view::{view}"), &[&format!("<Alt>{}", i + 1)]);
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
            let sync = {
                let action = action.clone();
                let player = player.clone();
                let queue = queue.clone();
                move || {
                    let upcoming = at == InsertAt::NEXT || queue.has_upcoming();
                    action.set_enabled(player.connected() && upcoming);
                }
            };
            sync();
            let s = sync.clone();
            queue.connect_has_upcoming_notify(move |_| s());
            player.connect_connected_notify(move |_| sync());
            self.add_action(&action);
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

    pub fn toast(&self, message: &str) {
        if let Some(window) = self.active_window().and_downcast::<Window>() {
            window.toast(message);
        }
    }

    pub fn spawn<T: 'static>(
        &self,
        fut: impl Future<Output = Result<T, Error>> + 'static,
        done: impl FnOnce(&Self, T) + 'static,
    ) {
        let app = self.downgrade();
        glib::spawn_future_local(async move {
            let result = fut.await;
            let Some(app) = app.upgrade() else { return };
            match result {
                Ok(v) => done(&app, v),
                Err(e) => app.toast(&error_message(&e)),
            }
        });
    }
}

pub fn error_message(e: &Error) -> String {
    match e {
        Error::Rpc(e) => e.message.clone(),
        Error::Disconnected => "Not connected to applemusicd".into(),
        other => other.to_string(),
    }
}
