use std::cell::OnceCell;
use std::future::Future;

use adw::prelude::*;
use adw::subclass::prelude::*;
use applemusicd_client::proto::{InsertAt, ItemId, PlayerStatus, Topic};
use applemusicd_client::{Client, Error, Event, RecvError, Session, default_socket_path};
use gtk::glib;

use crate::APP_ID;
use crate::coalesce::Coalesce;
use crate::model::{Library, Player, Queue};
use crate::window::Window;

mod imp {
    use super::*;

    #[derive(Default)]
    pub struct Application {
        pub session: OnceCell<Session>,
        pub player: Player,
        pub queue: Queue,
        pub library: Library,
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
            crate::theme::setup(&*app);
            app.setup_actions();
            app.start_session();
            glib::idle_add_once(crate::artwork::prune_disk_cache);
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
            .property("flags", gtk::gio::ApplicationFlags::CAN_OVERRIDE_APP_ID)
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

    pub fn library(&self) -> Library {
        self.imp().library.clone()
    }

    pub fn session(&self) -> Session {
        self.imp().session.get().expect("session started").clone()
    }

    fn start_session(&self) {
        let socket = std::env::var_os("APPLEMUSICD_SOCKET")
            .map(Into::into)
            .unwrap_or_else(default_socket_path);
        let (session, driver) = Session::new(
            socket,
            &[Topic::Player, Topic::Queue, Topic::Mixer, Topic::Library],
        );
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
            Event::Incompatible(v) => player.set_incompatible(v),
            Event::Connected => {
                player.set_incompatible(0);
                player.set_connected(true);
                self.player_command(|c| async move { c.status().await });
                self.queue().reset();
                self.refresh_queue();
                self.spawn(
                    {
                        let c = self.session().client();
                        async move {
                            match c {
                                Some(c) => c.library_status().await,
                                None => Err(Error::Disconnected),
                            }
                        }
                    },
                    |app, s| {
                        app.library().set_status(&s);
                        app.library().bump_all();
                    },
                );
            }
            Event::Disconnected => {
                player.set_connected(false);
                self.queue().reset();
            }
            Event::Player(s) => player.apply(*s),
            Event::Mixer(m) => player.set_volume(m.volume.into()),
            Event::Library(c) => self.library().apply(&c),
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
        self.spawn(
            async move { client.add(uris, Some(at)).await },
            move |app, added| {
                let count = added.ids.len();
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

    pub fn set_favourite(&self, uri: String, favourite: bool, done: impl FnOnce(bool) + 'static) {
        let Some(client) = self.session().client() else {
            self.toast(&error_message(&Error::Disconnected));
            return;
        };
        let target = uri.clone();
        self.spawn(
            async move { client.set_favourite(uri, favourite).await },
            move |app, r| {
                crate::model::set_favourite(&target, r.favourite);
                app.toast(if r.favourite {
                    "Added to Favourites"
                } else {
                    "Removed from Favourites"
                });
                done(r.favourite);
            },
        );
    }

    pub fn set_pinned(&self, uri: String, pinned: bool) {
        let Some(client) = self.session().client() else {
            self.toast(&error_message(&Error::Disconnected));
            return;
        };
        self.spawn(
            async move { client.set_pinned(uri, pinned).await },
            move |app, r| {
                app.toast(if r.pinned {
                    "Pinned to the sidebar"
                } else {
                    "Unpinned"
                });
            },
        );
    }

    pub fn set_in_library(&self, uri: String, in_library: bool, done: impl FnOnce(bool) + 'static) {
        if in_library {
            self.apply_in_library(uri, true, done);
            return;
        }
        let dialog = adw::AlertDialog::new(
            Some("Remove from Library?"),
            Some("It will be removed from your Apple Music library."),
        );
        dialog.add_responses(&[("cancel", "_Cancel"), ("remove", "_Remove")]);
        dialog.set_response_appearance("remove", adw::ResponseAppearance::Destructive);
        dialog.set_default_response(Some("cancel"));
        dialog.set_close_response("cancel");
        let app = self.downgrade();
        let done = std::cell::Cell::new(Some(done));
        dialog.connect_response(None, move |_, response| {
            let (Some(app), Some(done)) = (app.upgrade(), done.take()) else {
                return;
            };
            if response == "remove" {
                app.apply_in_library(uri.clone(), false, done);
            } else {
                done(true);
            }
        });
        dialog.present(self.active_window().as_ref());
    }

    fn apply_in_library(&self, uri: String, in_library: bool, done: impl FnOnce(bool) + 'static) {
        let Some(client) = self.session().client() else {
            self.toast(&error_message(&Error::Disconnected));
            return;
        };
        let target = uri.clone();
        self.spawn(
            async move { client.set_in_library(uri, in_library).await },
            move |app, r| {
                crate::model::set_in_library(&target, r.in_library);
                app.toast(if r.in_library {
                    "Added to Library"
                } else {
                    "Removed from Library"
                });
                done(r.in_library);
            },
        );
    }

    pub fn play_uris(&self, uris: Vec<String>, index: u32) {
        self.player_command(move |c| async move { c.set_queue(uris, Some(index), None).await });
    }

    pub fn shuffle_uris(&self, uris: Vec<String>) {
        self.player_command(move |c| async move { c.set_queue(uris, None, Some(true)).await });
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

pub fn connected() -> Result<Client, Error> {
    Application::default()
        .session()
        .client()
        .ok_or(Error::Disconnected)
}

pub fn error_message(e: &Error) -> String {
    match e {
        Error::Rpc(e) => e.message.clone(),
        Error::Disconnected => "Not connected to applemusicd".into(),
        other => other.to_string(),
    }
}
