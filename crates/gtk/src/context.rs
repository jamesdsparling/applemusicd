use std::cell::RefCell;

use adw::prelude::*;
use adw::subclass::prelude::*;
use gtk::{gdk, gio, glib};

pub fn popup(parent: &impl IsA<gtk::Widget>, model: &gio::MenuModel, x: f64, y: f64) {
    let popover = gtk::PopoverMenu::from_model(Some(model));
    popover.set_parent(parent);
    popover.set_has_arrow(false);
    popover.set_halign(gtk::Align::Start);
    popover.set_pointing_to(Some(&gdk::Rectangle::new(x as i32, y as i32, 1, 1)));
    popover.connect_closed(|p| {
        let p = p.clone();
        glib::idle_add_local_once(move || p.unparent());
    });
    popover.popup();
}

pub fn attach(
    widget: &impl IsA<gtk::Widget>,
    menu_at: impl Fn(&gtk::Widget, f64, f64) -> Option<gio::MenuModel> + 'static,
) {
    attach_to(widget, move |w, x, y| {
        menu_at(w, x, y).map(|m| (w.clone(), m, x, y))
    });
}

pub fn attach_to(
    widget: &impl IsA<gtk::Widget>,
    menu_at: impl Fn(&gtk::Widget, f64, f64) -> Option<(gtk::Widget, gio::MenuModel, f64, f64)>
    + 'static,
) {
    let menu_at = std::rc::Rc::new(menu_at);
    let click = gtk::GestureClick::new();
    click.set_button(gdk::BUTTON_SECONDARY);
    let f = menu_at.clone();
    click.connect_pressed(move |gesture, _, x, y| {
        let Some(widget) = gesture.widget() else {
            return;
        };
        if let Some((parent, model, x, y)) = f(&widget, x, y) {
            gesture.set_state(gtk::EventSequenceState::Claimed);
            popup(&parent, &model, x, y);
        }
    });
    widget.add_controller(click);
    let press = gtk::GestureLongPress::new();
    press.set_touch_only(true);
    press.connect_pressed(move |gesture, x, y| {
        let Some(widget) = gesture.widget() else {
            return;
        };
        if let Some((parent, model, x, y)) = menu_at(&widget, x, y) {
            gesture.set_state(gtk::EventSequenceState::Claimed);
            popup(&parent, &model, x, y);
        }
    });
    widget.add_controller(press);
}

mod imp {
    use super::*;

    #[derive(Default)]
    pub struct ContextBin {
        pub menu: RefCell<Option<gio::MenuModel>>,
    }

    #[glib::object_subclass]
    impl ObjectSubclass for ContextBin {
        const NAME: &'static str = "AmContextBin";
        type Type = super::ContextBin;
        type ParentType = adw::Bin;
    }

    impl ObjectImpl for ContextBin {
        fn constructed(&self) {
            self.parent_constructed();
            attach(&*self.obj(), |w, _, _| {
                w.downcast_ref::<super::ContextBin>()?
                    .imp()
                    .menu
                    .borrow()
                    .clone()
            });
        }
    }

    impl WidgetImpl for ContextBin {}
    impl BinImpl for ContextBin {}
}

glib::wrapper! {
    pub struct ContextBin(ObjectSubclass<imp::ContextBin>)
        @extends adw::Bin, gtk::Widget,
        @implements gtk::Accessible, gtk::Buildable, gtk::ConstraintTarget;
}

impl Default for ContextBin {
    fn default() -> Self {
        glib::Object::new()
    }
}

impl ContextBin {
    pub fn set_menu(&self, menu: Option<gio::MenuModel>) {
        self.imp().menu.replace(menu);
    }
}

pub fn star_toggle(button: &gtk::ToggleButton) {
    let sync = |b: &gtk::ToggleButton| {
        if b.is_active() {
            b.set_icon_name("starred-symbolic");
            b.set_tooltip_text(Some("Remove from Favourites"));
            b.add_css_class("mode-on");
        } else {
            b.set_icon_name("non-starred-symbolic");
            b.set_tooltip_text(Some("Favourite"));
            b.remove_css_class("mode-on");
        }
    };
    sync(button);
    button.connect_toggled(sync);
}
