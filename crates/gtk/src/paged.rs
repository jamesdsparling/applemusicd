use std::cell::{Cell, RefCell};
use std::collections::{HashMap, HashSet};
use std::future::Future;
use std::pin::Pin;
use std::rc::Rc;

use applemusicd_client::Error;
use applemusicd_client::proto::{Page, error_codes};
use gtk::prelude::*;
use gtk::subclass::prelude::*;
use gtk::{gio, glib};

pub const PAGE: u32 = 200;

#[derive(Clone, PartialEq, Eq, Debug)]
pub enum Status {
    Loading,
    Ready,
    Empty,
    SignedOut,
    Failed(String),
}

type PageFuture = Pin<Box<dyn Future<Output = Result<(Vec<glib::Object>, u32), Error>>>>;
pub type Fetch = Rc<dyn Fn(u32, u32) -> PageFuture>;
type Placeholder = Rc<dyn Fn() -> glib::Object>;
type StatusFn = Rc<dyn Fn(Status)>;

mod imp {
    use super::*;

    pub struct PagedModel {
        pub items: RefCell<Vec<Option<glib::Object>>>,
        pub placeholders: RefCell<HashMap<u32, glib::Object>>,
        pub fresh: RefCell<HashSet<u32>>,
        pub requested: RefCell<HashSet<u32>>,
        pub generation: Rc<Cell<u64>>,
        pub stale: Cell<bool>,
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
                fresh: RefCell::default(),
                requested: RefCell::default(),
                generation: Rc::default(),
                stale: Cell::new(false),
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
            let existing = self.items.borrow().get(position as usize)?.clone();
            self.obj().ensure_page(position / PAGE);
            if existing.is_some() {
                return existing;
            }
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

pub fn page_items<T, U>(page: Page<T>, f: impl Fn(&T) -> U) -> (Vec<U>, u32) {
    (page.items.iter().map(f).collect(), page.total.unwrap_or(0))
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
        F: Fn(u32, u32) -> Fut + 'static,
        Fut: Future<Output = Result<(Vec<T>, u32), Error>> + 'static,
    {
        let fetch = Rc::new(fetch);
        self.imp().fetch.replace(Some(Rc::new(move |offset, limit| {
            let fut = fetch(offset, limit);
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

    pub fn needs_load(&self) -> bool {
        !self.is_loaded() || self.imp().stale.get()
    }

    pub fn load_if_needed(&self, reload: impl FnOnce()) {
        if self.needs_load() {
            reload();
        }
    }

    pub fn watch<W: IsA<gtk::Widget>>(
        &self,
        widget: &W,
        keys: &[&str],
        library_count: &str,
        reload: impl Fn(&W) + 'static,
    ) {
        let model = self.downgrade();
        let widget = widget.downgrade();
        let on_change = Rc::new(move || {
            if let (Some(model), Some(widget)) = (model.upgrade(), widget.upgrade()) {
                model.reload_when_visible(&widget, || reload(&widget));
            }
        });
        let settings = crate::settings::settings();
        for key in keys {
            let on_change = on_change.clone();
            settings.connect_changed(Some(key), move |_, _| on_change());
        }
        crate::application::Application::default()
            .library()
            .connect_notify_local(Some(library_count), move |_, _| on_change());
    }

    pub fn reload_when_visible(&self, widget: &impl IsA<gtk::Widget>, reload: impl FnOnce()) {
        if widget.is_mapped() {
            reload();
        } else {
            self.mark_stale();
        }
    }

    pub fn mark_stale(&self) {
        self.imp().stale.set(true);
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
        imp.stale.set(false);
        {
            let mut fresh = imp.fresh.borrow_mut();
            imp.requested.borrow_mut().extend(fresh.drain());
        }
        if imp.items.borrow().is_empty() {
            self.status(Status::Loading);
        }
        self.ensure_page(0);
    }

    fn ensure_page(&self, page: u32) {
        if self.imp().fresh.borrow_mut().insert(page) {
            self.load_page(page);
        }
    }

    fn load_page(&self, page: u32) {
        let imp = self.imp();
        let Some(fetch) = imp.fetch.borrow().clone() else {
            return;
        };
        let generation = imp.generation.get();
        let current = imp.generation.clone();
        let fut = fetch(page * PAGE, PAGE);
        let this = self.downgrade();
        glib::spawn_future_local(async move {
            let result = fut.await;
            let Some(this) = this.upgrade() else { return };
            if current.get() != generation {
                return;
            }
            match result {
                Ok((items, total)) => this.fill(page, items, total),
                Err(Error::Rpc(e)) if e.code == error_codes::NOT_AUTHORIZED => {
                    this.status(Status::SignedOut)
                }
                Err(e) => {
                    this.imp().fresh.borrow_mut().remove(&page);
                    this.status(Status::Failed(crate::application::error_message(&e)));
                }
            }
        });
    }

    fn fill(&self, page: u32, items: Vec<glib::Object>, total: u32) {
        let imp = self.imp();
        let old = imp.items.borrow().len() as u32;
        if old != total {
            imp.items.borrow_mut().resize(total as usize, None);
            imp.placeholders.borrow_mut().retain(|p, _| *p < total);
            let mut fresh = imp.fresh.borrow_mut();
            fresh.clear();
            fresh.insert(page);
            drop(fresh);
            if total > old {
                self.items_changed(old, 0, total - old);
            } else {
                self.items_changed(total, old - total, 0);
            }
            let loaded: Vec<u32> = {
                let items = imp.items.borrow();
                (0..total.div_ceil(PAGE))
                    .filter(|&p| {
                        p != page
                            && items[(p * PAGE) as usize..((p + 1) * PAGE).min(total) as usize]
                                .iter()
                                .any(Option::is_some)
                    })
                    .collect()
            };
            for p in loaded {
                self.ensure_page(p);
            }
        }
        let pending: Vec<u32> = imp.requested.borrow_mut().drain().collect();
        for p in pending {
            if p != page && p < total.div_ceil(PAGE) {
                self.ensure_page(p);
            }
        }
        let start = page * PAGE;
        let count = (items.len() as u32).min(total.saturating_sub(start));
        {
            let mut v = imp.items.borrow_mut();
            for (i, item) in items.into_iter().take(count as usize).enumerate() {
                v[start as usize + i] = Some(item);
            }
        }
        imp.placeholders
            .borrow_mut()
            .retain(|p, _| *p < start || *p >= start + count);
        if count > 0 {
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

#[cfg(test)]
mod tests {
    use std::cell::{Cell, RefCell};
    use std::rc::Rc;

    use super::*;
    use crate::model::Item;

    fn run_until_idle() {
        let ctx = glib::MainContext::thread_default().unwrap();
        for _ in 0..100 {
            while ctx.iteration(false) {}
        }
    }

    fn with_context(f: impl FnOnce()) {
        let ctx = glib::MainContext::new();
        ctx.with_thread_default(f).unwrap();
    }

    type Ready = std::future::Ready<Result<(Vec<Item>, u32), Error>>;

    fn library(n: u32, tag: &'static str) -> impl Fn(u32, u32) -> Ready {
        move |offset, limit| {
            let items = (offset..(offset + limit).min(n))
                .map(|i| Item::new(&i.to_string(), "", &format!("{tag}{i}"), "", None))
                .collect();
            std::future::ready(Ok((items, n)))
        }
    }

    fn titles(model: &PagedModel, range: std::ops::Range<u32>) -> Vec<String> {
        range
            .map(|i| model.item(i).and_downcast::<Item>().unwrap().title())
            .collect()
    }

    #[test]
    fn pages_load_on_demand() {
        with_context(|| {
            let model = PagedModel::default();
            let statuses = Rc::new(RefCell::new(Vec::new()));
            let s = statuses.clone();
            model.connect_status(move |st| s.borrow_mut().push(st));
            model.set_fetch(library(450, "a"));
            run_until_idle();
            assert_eq!(model.n_items(), 450);
            assert!(model.item_at(PAGE + 1).is_none());
            assert_eq!(
                model.item(PAGE + 1).and_downcast::<Item>().unwrap().title(),
                ""
            );
            run_until_idle();
            assert_eq!(titles(&model, PAGE + 1..PAGE + 3), ["a201", "a202"]);
            assert_eq!(statuses.borrow().first(), Some(&Status::Loading));
            assert_eq!(statuses.borrow().last(), Some(&Status::Ready));
        });
    }

    #[test]
    fn reload_keeps_rows_until_fresh_pages_arrive() {
        with_context(|| {
            let model = PagedModel::default();
            model.set_fetch(library(450, "a"));
            run_until_idle();
            let _ = model.item(PAGE + 5);
            run_until_idle();
            let changes = Rc::new(RefCell::new(Vec::new()));
            let c = changes.clone();
            model.connect_items_changed(move |_, pos, removed, added| {
                c.borrow_mut().push((pos, removed, added))
            });
            model.set_fetch(library(450, "b"));
            assert_eq!(titles(&model, 3..4), ["a3"]);
            run_until_idle();
            assert_eq!(titles(&model, 3..4), ["b3"]);
            assert_eq!(titles(&model, PAGE + 5..PAGE + 6), ["b205"]);
            assert!(
                changes
                    .borrow()
                    .iter()
                    .all(|(_, removed, added)| removed == added)
            );
        });
    }

    #[test]
    fn reload_refetches_pages_that_were_in_flight() {
        with_context(|| {
            let model = PagedModel::default();
            let gate = Rc::new(Cell::new(false));
            let released = Rc::new(Cell::new(false));
            let holds = Rc::new(Cell::new(0));
            let base = library(450, "a");
            let (g, r, h) = (gate.clone(), released.clone(), holds.clone());
            model.set_fetch(move |offset, limit| {
                let hold = g.get() && offset > 0;
                if hold {
                    h.set(h.get() + 1);
                }
                let r = r.clone();
                let fut = base(offset, limit);
                async move {
                    if hold {
                        std::future::poll_fn(|cx| {
                            if r.get() {
                                std::task::Poll::Ready(())
                            } else {
                                cx.waker().wake_by_ref();
                                std::task::Poll::Pending
                            }
                        })
                        .await;
                    }
                    fut.await
                }
            });
            run_until_idle();
            gate.set(true);
            let _ = model.item(PAGE + 5);
            assert_eq!(holds.get(), 1);
            model.reload();
            gate.set(false);
            released.set(true);
            run_until_idle();
            assert!(model.item_at(PAGE + 5).is_some());
        });
    }

    #[test]
    fn size_changes_and_errors_are_reported() {
        with_context(|| {
            let model = PagedModel::default();
            let statuses = Rc::new(RefCell::new(Vec::new()));
            let s = statuses.clone();
            model.connect_status(move |st| s.borrow_mut().push(st));
            model.set_fetch(library(10, "a"));
            run_until_idle();
            model.set_fetch(library(0, "a"));
            run_until_idle();
            assert_eq!(model.n_items(), 0);
            assert_eq!(statuses.borrow().last(), Some(&Status::Empty));
            model.set_fetch(|_, _| {
                std::future::ready(Err::<(Vec<Item>, u32), _>(Error::Disconnected))
            });
            run_until_idle();
            assert!(matches!(statuses.borrow().last(), Some(Status::Failed(_))));
        });
    }

    #[test]
    fn size_changes_only_touch_the_tail_and_refresh_loaded_pages() {
        with_context(|| {
            let model = PagedModel::default();
            model.set_fetch(library(450, "a"));
            run_until_idle();
            let _ = model.item(PAGE + 5);
            run_until_idle();
            let changes = Rc::new(RefCell::new(Vec::new()));
            let c = changes.clone();
            model.connect_items_changed(move |_, pos, removed, added| {
                c.borrow_mut().push((pos, removed, added))
            });
            model.set_fetch(library(451, "b"));
            run_until_idle();
            assert_eq!(model.n_items(), 451);
            assert_eq!(
                model
                    .item_at(PAGE + 5)
                    .and_downcast::<Item>()
                    .unwrap()
                    .title(),
                "b205"
            );
            assert!(model.item_at(2 * PAGE + 10).is_none());
            let changes = changes.borrow();
            assert!(changes.contains(&(450, 0, 1)));
            assert!(
                changes
                    .iter()
                    .all(|&(pos, removed, added)| removed == added || pos >= 450)
            );
            drop(changes);
            model.set_fetch(library(300, "c"));
            run_until_idle();
            assert_eq!(model.n_items(), 300);
            assert_eq!(titles(&model, PAGE + 5..PAGE + 6), ["c205"]);
        });
    }

    #[test]
    fn stale_models_need_a_load_until_reloaded() {
        with_context(|| {
            let model = PagedModel::default();
            assert!(model.needs_load());
            model.set_fetch(library(10, "a"));
            run_until_idle();
            assert!(!model.needs_load());
            model.mark_stale();
            assert!(model.needs_load());
            model.reload();
            assert!(!model.needs_load());
        });
    }
}
