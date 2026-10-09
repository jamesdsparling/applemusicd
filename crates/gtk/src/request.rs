use std::cell::Cell;
use std::future::Future;
use std::rc::Rc;

use applemusicd_client::{Client, Error};
use gtk::glib;
use gtk::prelude::*;

use crate::application::{Application, error_message};

#[derive(Default)]
pub struct Request {
    generation: Rc<Cell<u64>>,
}

impl Request {
    pub fn start<W, T, Fut>(
        &self,
        widget: &W,
        fetch: impl FnOnce(Client) -> Fut,
        done: impl FnOnce(&W, Result<T, String>) + 'static,
    ) where
        W: IsA<glib::Object>,
        T: 'static,
        Fut: Future<Output = Result<T, Error>> + 'static,
    {
        let generation = self.generation.get() + 1;
        self.generation.set(generation);
        let Some(client) = Application::default().session().client() else {
            done(widget, Err(error_message(&Error::Disconnected)));
            return;
        };
        let fut = fetch(client);
        let current = self.generation.clone();
        let weak = widget.downgrade();
        glib::spawn_future_local(async move {
            let result = fut.await;
            if current.get() != generation {
                return;
            }
            if let Some(widget) = weak.upgrade() {
                done(&widget, result.map_err(|e| error_message(&e)));
            }
        });
    }

    pub fn cancel(&self) {
        self.generation.set(self.generation.get() + 1);
    }
}
