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
        #[property(get, set)]
        pub artist_uri: RefCell<String>,
        #[property(get, set)]
        pub catalog_id: RefCell<String>,
        #[property(get, set)]
        pub favourite: std::cell::Cell<bool>,
        #[property(get, set)]
        pub in_library: std::cell::Cell<bool>,
        #[property(get, set)]
        pub in_library_known: std::cell::Cell<bool>,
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
        let item: Self = glib::Object::builder()
            .property("id", id)
            .property("uri", uri)
            .property("title", title)
            .property("subtitle", subtitle)
            .property("artwork-url", artwork_url.unwrap_or_default())
            .build();
        super::live::register_item(&item);
        item
    }
}

impl Item {
    pub fn from_album(a: &applemusicd_client::proto::Album) -> Self {
        let item = Self::new(
            &a.uri,
            &a.uri,
            &a.title,
            &a.artist,
            a.artwork_url.as_deref(),
        );
        item.set_artist_uri(a.artist_uri.clone().unwrap_or_default());
        item.set_catalog_id(a.catalog_id.clone().unwrap_or_default());
        item.set_favourite(a.favourite.unwrap_or(false));
        item.set_in_library(a.in_library.unwrap_or(false));
        item.set_in_library_known(a.in_library.is_some());
        item
    }

    pub fn from_artist(a: &applemusicd_client::proto::Artist) -> Self {
        let item = Self::new(&a.uri, &a.uri, &a.name, "", a.artwork_url.as_deref());
        item.set_favourite(a.favourite.unwrap_or(false));
        item.set_catalog_id(a.catalog_id.clone().unwrap_or_default());
        item
    }

    pub fn album_menu(&self) -> gtk::gio::Menu {
        crate::menus::album_menu(crate::menus::AlbumMenu {
            uri: &self.uri(),
            has_catalog: !self.catalog_id().is_empty(),
            artist_uri: &self.artist_uri(),
            favourite: self.favourite(),
            in_library: self.in_library_known().then(|| self.in_library()),
        })
    }
}
