use std::cell::OnceCell;
use std::future::Future;

use adw::subclass::prelude::*;
use applemusicd_client::proto::Topic;
use applemusicd_client::{Error, Event, RecvError, Session, default_socket_path};
use gtk::glib;
use gtk::prelude::*;

use crate::APP_ID;
use crate::model::Player;
use crate::window::Window;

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
            self.obj().start_session();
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
            Event::Connected => player.set_connected(true),
            Event::Disconnected => player.set_connected(false),
            _ => {}
        }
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
