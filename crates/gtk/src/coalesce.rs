use std::cell::{Cell, RefCell};
use std::future::Future;
use std::pin::Pin;
use std::rc::Rc;

use gtk::glib;

type Send<T> = Box<dyn Fn(T) -> Pin<Box<dyn Future<Output = ()>>>>;

struct Inner<T> {
    busy: Cell<bool>,
    next: RefCell<Option<T>>,
    send: Send<T>,
}

pub struct Coalesce<T> {
    inner: Rc<Inner<T>>,
}

impl<T> Clone for Coalesce<T> {
    fn clone(&self) -> Self {
        Self {
            inner: self.inner.clone(),
        }
    }
}

impl<T: 'static> Coalesce<T> {
    pub fn new<F: Future<Output = ()> + 'static>(send: impl Fn(T) -> F + 'static) -> Self {
        Self {
            inner: Rc::new(Inner {
                busy: Cell::new(false),
                next: RefCell::new(None),
                send: Box::new(move |v| Box::pin(send(v))),
            }),
        }
    }

    pub fn push(&self, value: T) {
        if self.inner.busy.get() {
            self.inner.next.replace(Some(value));
            return;
        }
        self.inner.busy.set(true);
        let inner = self.inner.clone();
        glib::spawn_future_local(async move {
            let mut value = value;
            loop {
                (inner.send)(value).await;
                match inner.next.take() {
                    Some(v) => value = v,
                    None => break,
                }
            }
            inner.busy.set(false);
        });
    }

    pub fn is_busy(&self) -> bool {
        self.inner.busy.get()
    }
}
