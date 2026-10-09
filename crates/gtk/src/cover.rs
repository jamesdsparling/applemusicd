use std::cell::{Cell, RefCell};

use adw::prelude::*;
use adw::subclass::prelude::*;
use gtk::{gdk, glib};

mod imp {
    use super::*;

    #[derive(glib::Properties, Default)]
    #[properties(wrapper_type = super::Cover)]
    pub struct Cover {
        #[property(get, set = Self::set_size, default = 48)]
        pub size: Cell<i32>,
        #[property(get, set = Self::set_url)]
        pub url: RefCell<String>,
        pub image: gtk::Image,
        pub generation: Cell<u64>,
        pub pending: Cell<bool>,
    }

    impl Cover {
        fn set_size(&self, size: i32) {
            self.size.set(size);
            self.obj().set_size_request(size, size);
            self.obj().load();
        }

        fn set_url(&self, url: String) {
            if *self.url.borrow() == url {
                return;
            }
            self.url.replace(url);
            self.obj().load();
        }
    }

    #[glib::object_subclass]
    impl ObjectSubclass for Cover {
        const NAME: &'static str = "AmCover";
        type Type = super::Cover;
        type ParentType = adw::Bin;

        fn class_init(klass: &mut Self::Class) {
            klass.set_css_name("cover");
        }
    }

    #[glib::derived_properties]
    impl ObjectImpl for Cover {
        fn constructed(&self) {
            self.parent_constructed();
            let obj = self.obj();
            obj.set_overflow(gtk::Overflow::Hidden);
            obj.set_halign(gtk::Align::Center);
            obj.set_valign(gtk::Align::Center);
            obj.set_child(Some(&self.image));
            if self.size.get() == 0 {
                obj.set_size(48);
            }
        }
    }

    impl WidgetImpl for Cover {
        fn snapshot(&self, snapshot: &gtk::Snapshot) {
            self.parent_snapshot(snapshot);
            if self.pending.replace(false) {
                let obj = self.obj().downgrade();
                glib::idle_add_local_once(move || {
                    if let Some(obj) = obj.upgrade() {
                        obj.start_load();
                    }
                });
            }
        }
    }
    impl BinImpl for Cover {}
}

glib::wrapper! {
    pub struct Cover(ObjectSubclass<imp::Cover>)
        @extends adw::Bin, gtk::Widget,
        @implements gtk::Accessible, gtk::Buildable, gtk::ConstraintTarget;
}

impl Default for Cover {
    fn default() -> Self {
        glib::Object::new()
    }
}

impl Cover {
    fn show_placeholder(&self) {
        let imp = self.imp();
        imp.image.set_icon_name(Some("audio-x-generic-symbolic"));
        imp.image.set_pixel_size(imp.size.get() * 2 / 5);
        self.add_css_class("placeholder");
    }

    fn show_texture(&self, texture: &gdk::Texture) {
        let imp = self.imp();
        imp.image.set_paintable(Some(texture));
        imp.image.set_pixel_size(imp.size.get());
        self.remove_css_class("placeholder");
    }

    fn load(&self) {
        let imp = self.imp();
        let generation = imp.generation.get() + 1;
        imp.generation.set(generation);
        let url = imp.url.borrow().clone();
        if url.is_empty() {
            imp.pending.set(false);
            self.show_placeholder();
            return;
        }
        if let Some(texture) = crate::artwork::cached(&url, self.pixels()) {
            imp.pending.set(false);
            self.show_texture(&texture);
            return;
        }
        self.show_placeholder();
        imp.pending.set(true);
        self.queue_draw();
    }

    fn pixels(&self) -> u32 {
        (self.imp().size.get() * self.scale_factor().max(1)) as u32
    }

    fn start_load(&self) {
        let imp = self.imp();
        let generation = imp.generation.get();
        let url = imp.url.borrow().clone();
        if url.is_empty() {
            return;
        }
        let wanted = self.downgrade();
        let this = self.downgrade();
        crate::artwork::load(
            &url,
            self.pixels(),
            move || {
                wanted
                    .upgrade()
                    .is_some_and(|w| w.imp().generation.get() == generation)
            },
            move |texture| {
                let Some(this) = this.upgrade() else { return };
                if this.imp().generation.get() == generation {
                    this.show_texture(texture);
                }
            },
        );
    }
}
