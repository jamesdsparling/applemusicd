use std::cell::OnceCell;
use std::future::Future;

use adw::subclass::prelude::*;
use applemusicd_client::proto::{PlayerStatus, Topic};
use applemusicd_client::{Client, Error, Event, RecvError, Session, default_socket_path};
use gtk::{gio, glib};
use gtk::prelude::*;

use crate::APP_ID;
use crate::model::Player;
use crate::window::Window;

const VOLUME_STEP: i32 = 5;

type ActionSpec = (&'static str, &'static [&'static str], fn(&Application));

mod imp {
    use super::*;

    #[derive(Default)]
    pub struct Application {
        pub session: OnceCell<Session>,
        pub player: Player,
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
            }
            Event::Disconnected => player.set_connected(false),
            Event::Player(s) => player.apply(*s),
            Event::Mixer(m) => player.set_volume(m.volume.into()),
            Event::Queue(_) => {}
        }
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
        let actions: [ActionSpec; 8] = [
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
            ("volume-down", &["<Ctrl>minus"], |a| a.change_volume(-VOLUME_STEP)),
            ("mute", &["<Ctrl>m"], |a| {
                let p = a.player();
                let v = if p.volume() == 0 { p.unmuted_volume() } else { 0 };
                a.player_command(move |c| async move { c.set_volume(v as u8).await })
            }),
            ("quit", &["<Ctrl>q"], |a| a.quit()),
        ];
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
