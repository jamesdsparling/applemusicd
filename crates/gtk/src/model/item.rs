use std::cell::RefCell;

use gtk::glib;
use gtk::prelude::*;
use gtk::subclass::prelude::*;

mod imp {
    use super::*;

    #[derive(glib::Properties, Default)]
    #[properties(wrapper_type = super::Item)]
    pub struct Item {
        #[property(get, construct_only)]
        pub id: RefCell<String>,
        #[property(get, construct_only)]
        pub uri: RefCell<String>,
        #[property(get, construct_only)]
        pub title: RefCell<String>,
        #[property(get, construct_only)]
        pub subtitle: RefCell<String>,
        #[property(get, construct_only)]
        pub artwork_url: RefCell<String>,
    }

    #[glib::object_subclass]
    impl ObjectSubclass for Item {
        const NAME: &'static str = "AmItem";
        type Type = super::Item;
    }

    #[glib::derived_properties]
    impl ObjectImpl for Item {}
}

glib::wrapper! {
    pub struct Item(ObjectSubclass<imp::Item>);
}

impl Item {
    pub fn new(
        id: &str,
        uri: &str,
        title: &str,
        subtitle: &str,
        artwork_url: Option<&str>,
    ) -> Self {
        glib::Object::builder()
            .property("id", id)
            .property("uri", uri)
            .property("title", title)
            .property("subtitle", subtitle)
            .property("artwork-url", artwork_url.unwrap_or_default())
            .build()
    }
}
