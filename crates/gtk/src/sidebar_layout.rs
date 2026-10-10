use gtk::prelude::*;
use gtk::subclass::prelude::*;
use gtk::{glib, graphene};

mod imp {
    use super::*;

    #[derive(Default)]
    pub struct SidebarLayout;

    #[glib::object_subclass]
    impl ObjectSubclass for SidebarLayout {
        const NAME: &'static str = "AmSidebarLayout";
        type Type = super::SidebarLayout;
        type ParentType = gtk::LayoutManager;
    }

    impl ObjectImpl for SidebarLayout {}

    fn children(widget: &gtk::Widget) -> Option<(gtk::Widget, Option<gtk::Widget>)> {
        let list = widget.first_child()?;
        let art = widget
            .last_child()
            .filter(|art| *art != list && art.is_visible());
        Some((list, art))
    }

    impl LayoutManagerImpl for SidebarLayout {
        fn measure(
            &self,
            widget: &gtk::Widget,
            orientation: gtk::Orientation,
            for_size: i32,
        ) -> (i32, i32, i32, i32) {
            let Some((list, art)) = children(widget) else {
                return (0, 0, -1, -1);
            };
            let (list_min, list_nat, _, _) = list.measure(orientation, for_size);
            let Some(art) = art else {
                return (list_min, list_nat, -1, -1);
            };
            if orientation == gtk::Orientation::Horizontal {
                let (art_min, art_nat, _, _) = art.measure(orientation, for_size);
                return (list_min.max(art_min), list_nat.max(art_nat), -1, -1);
            }
            let (_, art_nat, _, _) = art.measure(orientation, for_size);
            (list_min, list_nat + art_nat, -1, -1)
        }

        fn allocate(&self, widget: &gtk::Widget, width: i32, height: i32, _baseline: i32) {
            let Some((list, art)) = children(widget) else {
                return;
            };
            let art_height = match &art {
                Some(art) => {
                    let (_, art_nat, _, _) = art.measure(gtk::Orientation::Vertical, width);
                    let (_, list_nat, _, _) = list.measure(gtk::Orientation::Vertical, width);
                    (height - list_nat).clamp(0, art_nat)
                }
                None => 0,
            };
            list.allocate(width, height - art_height, -1, None);
            if let Some(art) = art {
                let origin = graphene::Point::new(0.0, (height - art_height) as f32);
                let transform = gtk::gsk::Transform::new().translate(&origin);
                art.allocate(width, art_height, -1, Some(transform));
            }
        }
    }
}

glib::wrapper! {
    pub struct SidebarLayout(ObjectSubclass<imp::SidebarLayout>) @extends gtk::LayoutManager;
}

impl SidebarLayout {
    pub fn new() -> Self {
        glib::Object::new()
    }
}
