use std::cell::{Cell, RefCell};
use std::collections::{HashMap, HashSet};
use std::future::Future;
use std::pin::Pin;
use std::rc::Rc;

use applemusicd_client::proto::error_codes;
use applemusicd_client::{Client, Error};
use gtk::prelude::*;
use gtk::subclass::prelude::*;
use gtk::{gio, glib};

use crate::application::{Application, error_message};

pub const PAGE: u32 = 200;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Status {
    Loading,
    Ready,
    Empty,
    SignedOut,
    Failed,
}

type PageFuture = Pin<Box<dyn Future<Output = Result<(Vec<glib::Object>, u32), Error>>>>;
pub type Fetch = Rc<dyn Fn(Client, u32, u32) -> PageFuture>;
type Placeholder = Rc<dyn Fn() -> glib::Object>;
type StatusFn = Rc<dyn Fn(Status)>;

mod imp {
    use super::*;

    pub struct PagedModel {
        pub items: RefCell<Vec<Option<glib::Object>>>,
        pub placeholders: RefCell<HashMap<u32, glib::Object>>,
        pub requested: RefCell<HashSet<u32>>,
        pub generation: Rc<Cell<u64>>,
        pub item_type: Cell<glib::Type>,
        pub fetch: RefCell<Option<Fetch>>,
        pub placeholder: RefCell<Option<Placeholder>>,
        pub on_status: RefCell<Option<StatusFn>>,
    }

    impl Default for PagedModel {
        fn default() -> Self {
            Self {
                items: RefCell::default(),
                placeholders: RefCell::default(),
                requested: RefCell::default(),
                generation: Rc::default(),
                item_type: Cell::new(glib::Object::static_type()),
                fetch: RefCell::default(),
                placeholder: RefCell::default(),
                on_status: RefCell::default(),
            }
        }
    }

    #[glib::object_subclass]
    impl ObjectSubclass for PagedModel {
        const NAME: &'static str = "AmPagedModel";
        type Type = super::PagedModel;
        type Interfaces = (gio::ListModel,);
    }

    impl ObjectImpl for PagedModel {}

    impl ListModelImpl for PagedModel {
        fn item_type(&self) -> glib::Type {
            self.item_type.get()
        }

        fn n_items(&self) -> u32 {
            self.items.borrow().len() as u32
        }

        fn item(&self, position: u32) -> Option<glib::Object> {
            if let Some(item) = self.items.borrow().get(position as usize)? {
                return Some(item.clone());
            }
            self.obj().request_page(position / PAGE);
            let make = self.placeholder.borrow().clone()?;
            Some(
                self.placeholders
                    .borrow_mut()
                    .entry(position)
                    .or_insert_with(|| make())
                    .clone(),
            )
        }
    }
}

glib::wrapper! {
    pub struct PagedModel(ObjectSubclass<imp::PagedModel>)
        @implements gio::ListModel;
}

impl PagedModel {
    pub fn new<T: IsA<glib::Object>>(placeholder: impl Fn() -> T + 'static) -> Self {
        let model: Self = glib::Object::new();
        let imp = model.imp();
        imp.item_type.set(T::static_type());
        imp.placeholder
            .replace(Some(Rc::new(move || placeholder().upcast())));
        model
    }

    pub fn connect_status(&self, f: impl Fn(Status) + 'static) {
        self.imp().on_status.replace(Some(Rc::new(f)));
    }

    fn status(&self, s: Status) {
        let f = self.imp().on_status.borrow().clone();
        if let Some(f) = f {
            f(s);
        }
    }

    pub fn set_fetch<T, F, Fut>(&self, fetch: F)
    where
        T: IsA<glib::Object>,
        F: Fn(Client, u32, u32) -> Fut + 'static,
        Fut: Future<Output = Result<(Vec<T>, u32), Error>> + 'static,
    {
        let fetch = Rc::new(fetch);
        self.imp()
            .fetch
            .replace(Some(Rc::new(move |c, offset, limit| {
                let fut = fetch(c, offset, limit);
                Box::pin(async move {
                    let (items, total) = fut.await?;
                    Ok((items.into_iter().map(Cast::upcast).collect(), total))
                })
            })));
        self.reload();
    }

    pub fn is_loaded(&self) -> bool {
        self.imp().generation.get() > 0
    }

    pub fn item_at(&self, position: u32) -> Option<glib::Object> {
        self.imp()
            .items
            .borrow()
            .get(position as usize)
            .cloned()
            .flatten()
    }

    pub fn reload(&self) {
        let imp = self.imp();
        imp.generation.set(imp.generation.get() + 1);
        imp.requested.borrow_mut().clear();
        if imp.items.borrow().is_empty() {
            self.status(Status::Loading);
        }
        self.load_page(0, true);
    }

    fn request_page(&self, page: u32) {
        if self.imp().requested.borrow_mut().insert(page) {
            self.load_page(page, false);
        }
    }

    fn load_page(&self, page: u32, reset: bool) {
        let imp = self.imp();
        imp.requested.borrow_mut().insert(page);
        let Some(fetch) = imp.fetch.borrow().clone() else {
            return;
        };
        let Some(client) = Application::default().session().client() else {
            self.status(Status::Failed);
            return;
        };
        let generation = imp.generation.get();
        let current = imp.generation.clone();
        let this = self.downgrade();
        glib::spawn_future_local(async move {
            let result = fetch(client, page * PAGE, PAGE).await;
            let Some(this) = this.upgrade() else { return };
            if current.get() != generation {
                return;
            }
            match result {
                Ok((items, total)) => this.fill(page, items, total, reset),
                Err(Error::Rpc(e)) if e.code == error_codes::NOT_AUTHORIZED => {
                    this.status(Status::SignedOut)
                }
                Err(e) => {
                    Application::default().toast(&error_message(&e));
                    if this.n_items() == 0 {
                        this.status(Status::Failed);
                    }
                }
            }
        });
    }

    fn fill(&self, page: u32, items: Vec<glib::Object>, total: u32, reset: bool) {
        let imp = self.imp();
        let old = imp.items.borrow().len() as u32;
        if reset || old != total {
            let mut v: Vec<Option<glib::Object>> = vec![None; total as usize];
            for (i, item) in items.into_iter().enumerate() {
                if let Some(slot) = v.get_mut((page * PAGE) as usize + i) {
                    *slot = Some(item);
                }
            }
            imp.items.replace(v);
            imp.placeholders.borrow_mut().clear();
            imp.requested.borrow_mut().retain(|p| *p == page);
            self.items_changed(0, old, total);
        } else {
            let start = page * PAGE;
            let count = items.len() as u32;
            {
                let mut v = imp.items.borrow_mut();
                for (i, item) in items.into_iter().enumerate() {
                    if let Some(slot) = v.get_mut(start as usize + i) {
                        *slot = Some(item);
                    }
                }
            }
            imp.placeholders
                .borrow_mut()
                .retain(|p, _| *p < start || *p >= start + count);
            self.items_changed(start, count, count);
        }
        self.status(if total == 0 {
            Status::Empty
        } else {
            Status::Ready
        });
    }
}

impl Default for PagedModel {
    fn default() -> Self {
        Self::new(|| crate::model::Item::new("", "", "", "", None))
    }
}
