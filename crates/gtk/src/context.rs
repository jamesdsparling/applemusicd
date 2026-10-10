use std::cell::RefCell;
use std::rc::Rc;

use adw::prelude::*;
use adw::subclass::prelude::*;
use gtk::{gdk, gio, glib};

pub type MenuFn = Rc<dyn Fn() -> gio::MenuModel>;

pub fn menu_fn<M: IsA<gio::MenuModel>>(build: impl Fn() -> M + 'static) -> MenuFn {
    Rc::new(move || build().upcast())
}

pub fn popup(parent: &impl IsA<gtk::Widget>, model: &gio::MenuModel, x: f64, y: f64) {
    let parent = parent.as_ref();
    let (anchor, x, y) = match parent.root() {
        Some(root) => {
            let root: gtk::Widget = root.upcast();
            match parent.compute_point(&root, &gtk::graphene::Point::new(x as f32, y as f32)) {
                Some(p) => (root, p.x() as f64, p.y() as f64),
                None => (parent.clone(), x, y),
            }
        }
        None => (parent.clone(), x, y),
    };
    let popover = gtk::PopoverMenu::from_model(Some(model));
    popover.set_parent(&anchor);
    popover.set_has_arrow(false);
    popover.set_halign(gtk::Align::Start);
    popover.set_pointing_to(Some(&gdk::Rectangle::new(x as i32, y as i32, 1, 1)));
    popover.connect_closed(|p| {
        let p = p.clone();
        glib::idle_add_local_once(move || p.unparent());
    });
    glib::idle_add_local_once(move || popover.popup());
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
        pub menu: RefCell<Option<MenuFn>>,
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
                let menu = w
                    .downcast_ref::<super::ContextBin>()?
                    .imp()
                    .menu
                    .borrow()
                    .clone()?;
                Some(menu())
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
    pub fn set_menu(&self, menu: Option<MenuFn>) {
        self.imp().menu.replace(menu);
    }
}

pub struct ToggleLook {
    on: (&'static str, &'static str),
    off: (&'static str, &'static str),
    highlight: bool,
}

pub const FAVOURITE: ToggleLook = ToggleLook {
    on: ("starred-symbolic", "Remove from Favourites"),
    off: ("non-starred-symbolic", "Favourite"),
    highlight: true,
};

pub const LIBRARY: ToggleLook = ToggleLook {
    on: ("object-select-symbolic", "Remove from Library"),
    off: ("list-add-symbolic", "Add to Library"),
    highlight: false,
};

pub fn show_state(button: &impl IsA<gtk::Button>, look: &ToggleLook, on: bool) {
    let button = button.as_ref();
    let (icon, tip) = if on { look.on } else { look.off };
    button.set_icon_name(icon);
    button.set_tooltip_text(Some(tip));
    if look.highlight && on {
        button.add_css_class("mode-on");
    } else {
        button.remove_css_class("mode-on");
    }
}

pub fn look_toggle(button: &gtk::ToggleButton, look: &'static ToggleLook) {
    show_state(button, look, button.is_active());
    button.connect_toggled(move |b| show_state(b, look, b.is_active()));
}

pub fn star_toggle(button: &gtk::ToggleButton) {
    look_toggle(button, &FAVOURITE);
}

pub fn on_click(button: &impl IsA<gtk::Button>, action: &'static str, target: String) {
    button.as_ref().connect_clicked(move |b| {
        let _ = WidgetExt::activate_action(b, action, Some(&target.to_variant()));
    });
}

pub fn on_middle_click(widget: &impl IsA<gtk::Widget>, target: String) {
    let click = gtk::GestureClick::new();
    click.set_button(gdk::BUTTON_MIDDLE);
    click.connect_released(move |gesture, _, _, _| {
        if let Some(widget) = gesture.widget() {
            let _ = WidgetExt::activate_action(&widget, "nav.new-tab", Some(&target.to_variant()));
        }
    });
    widget.add_controller(click);
}

pub fn lazy_menu(button: &gtk::MenuButton, menu: Option<MenuFn>) {
    button.set_popover(None::<&gtk::Popover>);
    match menu {
        Some(menu) => {
            button.set_create_popup_func(move |b| {
                let model = menu();
                match b.popover().and_downcast::<gtk::PopoverMenu>() {
                    Some(popover) => popover.set_menu_model(Some(&model)),
                    None => b.set_popover(Some(&gtk::PopoverMenu::from_model(Some(&model)))),
                }
            });
            button.set_visible(true);
        }
        None => button.set_visible(false),
    }
}
