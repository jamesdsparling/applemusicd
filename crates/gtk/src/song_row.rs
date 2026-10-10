use std::cell::RefCell;

use adw::subclass::prelude::*;
use gtk::prelude::*;
use gtk::{CompositeTemplate, glib};

use crate::application::Application;
use crate::context::MenuFn;
use crate::cover::Cover;
use crate::format;
use crate::model::Song;

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Leading {
    Cover,
    Number,
}

mod imp {
    use super::*;

    #[derive(CompositeTemplate, Default)]
    #[template(file = "ui/song-row.blp")]
    pub struct SongRow {
        #[template_child]
        pub leading: TemplateChild<gtk::Stack>,
        #[template_child]
        pub number_label: TemplateChild<gtk::Label>,
        #[template_child]
        pub cover: TemplateChild<Cover>,
        #[template_child]
        pub playing_icon: TemplateChild<gtk::Image>,
        #[template_child]
        pub title_label: TemplateChild<gtk::Label>,
        #[template_child]
        pub explicit_label: TemplateChild<gtk::Label>,
        #[template_child]
        pub favourite_icon: TemplateChild<gtk::Image>,
        #[template_child]
        pub subtitle_label: TemplateChild<gtk::Label>,
        #[template_child]
        pub duration_label: TemplateChild<gtk::Label>,
        #[template_child]
        pub menu_button: TemplateChild<gtk::MenuButton>,
        pub song: RefCell<Option<Song>>,
        pub menu: RefCell<Option<MenuFn>>,
        pub bindings: RefCell<Vec<glib::Binding>>,
    }

    #[glib::object_subclass]
    impl ObjectSubclass for SongRow {
        const NAME: &'static str = "AmSongRow";
        type Type = super::SongRow;
        type ParentType = gtk::Box;

        fn class_init(klass: &mut Self::Class) {
            Cover::ensure_type();
            klass.bind_template();
        }

        fn instance_init(obj: &glib::subclass::InitializingObject<Self>) {
            obj.init_template();
        }
    }

    impl ObjectImpl for SongRow {
        fn constructed(&self) {
            self.parent_constructed();
            crate::context::attach(&*self.obj(), |w, _, _| {
                let menu = w
                    .downcast_ref::<super::SongRow>()?
                    .imp()
                    .menu
                    .borrow()
                    .clone()?;
                Some(menu())
            });
        }
    }
    impl WidgetImpl for SongRow {}
    impl BoxImpl for SongRow {}
}

glib::wrapper! {
    pub struct SongRow(ObjectSubclass<imp::SongRow>)
        @extends gtk::Box, gtk::Widget,
        @implements gtk::Accessible, gtk::Buildable, gtk::ConstraintTarget, gtk::Orientable;
}

impl Default for SongRow {
    fn default() -> Self {
        glib::Object::new()
    }
}

impl SongRow {
    pub fn new(leading: Leading) -> Self {
        let row = Self::default();
        row.imp().leading.set_visible_child_name(match leading {
            Leading::Cover => "cover",
            Leading::Number => "number",
        });
        row
    }

    pub fn song(&self) -> Option<Song> {
        self.imp().song.borrow().clone()
    }

    pub fn bind(&self, song: &Song, subtitle: &str, menu: Option<MenuFn>) {
        self.unbind();
        let imp = self.imp();
        imp.title_label.set_label(&song.title());
        imp.subtitle_label.set_label(subtitle);
        imp.subtitle_label.set_visible(!subtitle.is_empty());
        imp.explicit_label.set_visible(song.explicit());
        imp.duration_label.set_label(&match song.duration_ms() {
            0 => String::new(),
            ms => format::time(ms),
        });
        imp.number_label.set_label(&match song.track_number() {
            0 => String::new(),
            n => n.to_string(),
        });
        imp.cover.set_url(song.artwork_url());
        imp.menu.replace(menu.clone());
        crate::context::lazy_menu(&imp.menu_button, menu);
        let binding = song
            .bind_property("current", &*imp.playing_icon, "visible")
            .sync_create()
            .build();
        let bold = song
            .bind_property("current", &*imp.title_label, "css-classes")
            .transform_to(|_, current: bool| {
                Some(if current {
                    vec!["heading".to_string()]
                } else {
                    Vec::new()
                })
            })
            .sync_create()
            .build();
        let favourite = song
            .bind_property("favourite", &*imp.favourite_icon, "opacity")
            .transform_to(|_, on: bool| Some(if on { 1.0f64 } else { 0.0 }))
            .sync_create()
            .build();
        let tooltip = song
            .bind_property("favourite", &*imp.favourite_icon, "has-tooltip")
            .sync_create()
            .build();
        imp.bindings
            .replace(vec![binding, bold, favourite, tooltip]);
        imp.song.replace(Some(song.clone()));
    }

    pub fn set_addable(&self) {
        let button = gtk::Button::from_icon_name("list-add-symbolic");
        button.set_tooltip_text(Some("Add to Library"));
        button.set_valign(gtk::Align::Center);
        button.add_css_class("flat");
        button.add_css_class("circular");
        let weak = self.downgrade();
        button.connect_clicked(move |button| {
            let Some(song) = weak.upgrade().and_then(|row| row.song()) else {
                return;
            };
            let button = button.downgrade();
            Application::default().set_in_library(song.uri(), true, move |on| {
                if let Some(button) = button.upgrade() {
                    button.set_visible(!on);
                }
            });
        });
        self.insert_child_after(&button, Some(&*self.imp().favourite_icon));
    }

    pub fn unbind(&self) {
        for b in self.imp().bindings.take() {
            b.unbind();
        }
        self.imp().song.replace(None);
        self.imp().menu.replace(None);
    }
}
