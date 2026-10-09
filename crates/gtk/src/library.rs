use std::cell::Cell;
use std::future::Future;
use std::rc::Rc;

use applemusicd_client::proto::{Page, PageParams, error_codes};
use applemusicd_client::{Client, Error};
use gtk::prelude::*;
use gtk::{gio, glib};

use crate::application::{Application, error_message};
use crate::model::Item;

const PAGE: u32 = 100;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Status {
    Loading,
    Ready,
    Empty,
    SignedOut,
    Failed,
}

pub struct Loader {
    pub store: gio::ListStore,
    generation: Rc<Cell<u64>>,
    started: Cell<bool>,
}

impl Default for Loader {
    fn default() -> Self {
        Self {
            store: gio::ListStore::new::<Item>(),
            generation: Rc::new(Cell::new(0)),
            started: Cell::new(false),
        }
    }
}

impl Loader {
    pub fn ensure_started<T, F, Fut>(
        &self,
        fetch: F,
        map: fn(&T) -> Item,
        status: impl Fn(Status) + 'static,
    ) where
        T: 'static,
        F: Fn(Client, PageParams) -> Fut + 'static,
        Fut: Future<Output = Result<Page<T>, Error>> + 'static,
    {
        if self.started.replace(true) {
            return;
        }
        self.reload(fetch, map, status);
    }

    pub fn invalidate(&self) {
        self.started.set(false);
        self.generation.set(self.generation.get() + 1);
    }

    pub fn reload<T, F, Fut>(
        &self,
        fetch: F,
        map: fn(&T) -> Item,
        status: impl Fn(Status) + 'static,
    ) where
        T: 'static,
        F: Fn(Client, PageParams) -> Fut + 'static,
        Fut: Future<Output = Result<Page<T>, Error>> + 'static,
    {
        let generation = self.generation.get() + 1;
        self.generation.set(generation);
        self.started.set(true);
        self.store.remove_all();
        status(Status::Loading);
        let store = self.store.clone();
        let current = self.generation.clone();
        glib::spawn_future_local(async move {
            let mut offset = Some(0);
            while let Some(o) = offset {
                let Some(client) = Application::default().session().client() else {
                    status(Status::Failed);
                    return;
                };
                let params = PageParams {
                    offset: Some(o),
                    limit: Some(PAGE),
                };
                let result = fetch(client, params).await;
                if current.get() != generation {
                    return;
                }
                match result {
                    Ok(page) => {
                        let items: Vec<Item> = page.items.iter().map(map).collect();
                        store.extend_from_slice(&items);
                        if store.n_items() > 0 {
                            status(Status::Ready);
                        }
                        offset = page.next;
                    }
                    Err(Error::Rpc(e)) if e.code == error_codes::NOT_AUTHORIZED => {
                        status(Status::SignedOut);
                        return;
                    }
                    Err(e) => {
                        Application::default().toast(&error_message(&e));
                        if store.n_items() == 0 {
                            status(Status::Failed);
                        }
                        return;
                    }
                }
            }
            if store.n_items() == 0 {
                status(Status::Empty);
            }
        });
    }
}
