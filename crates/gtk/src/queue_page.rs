use adw::subclass::prelude::*;
use gtk::prelude::*;
use gtk::{CompositeTemplate, gdk, gio, glib};

use crate::application::Application;
use crate::menus;
use crate::model::Song;
use crate::playlist_view::CardBackdrop;
use crate::song_list;
use crate::song_row::{Leading, SongRow};

mod imp {
    use super::*;

    #[derive(CompositeTemplate, Default)]
    #[template(file = "ui/queue-page.blp")]
    pub struct QueuePage {
        #[template_child]
        pub stack: TemplateChild<gtk::Stack>,
        #[template_child]
        pub card_backdrop: TemplateChild<CardBackdrop>,
        #[template_child]
        pub scroller: TemplateChild<gtk::ScrolledWindow>,
        #[template_child]
        pub list_view: TemplateChild<gtk::ListView>,
    }

    #[glib::object_subclass]
    impl ObjectSubclass for QueuePage {
        const NAME: &'static str = "AmQueuePage";
        type Type = super::QueuePage;
        type ParentType = adw::Bin;

        fn class_init(klass: &mut Self::Class) {
            CardBackdrop::ensure_type();
            klass.bind_template();
        }

        fn instance_init(obj: &glib::subclass::InitializingObject<Self>) {
            obj.init_template();
        }
    }

    impl ObjectImpl for QueuePage {
        fn constructed(&self) {
            self.parent_constructed();
            self.obj().setup();
        }
    }

    impl WidgetImpl for QueuePage {}
    impl BinImpl for QueuePage {}
}

glib::wrapper! {
    pub struct QueuePage(ObjectSubclass<imp::QueuePage>)
        @extends adw::Bin, gtk::Widget,
        @implements gtk::Accessible, gtk::Buildable, gtk::ConstraintTarget;
}

fn row_menu(song: &Song) -> gio::Menu {
    let menu = gio::Menu::new();
    let target = song.id().to_variant();
    let item = gio::MenuItem::new(Some("Play"), None);
    item.set_action_and_target_value(Some("app.queue-play"), Some(&target));
    menu.append_item(&item);
    let item = gio::MenuItem::new(Some("Remove From Queue"), None);
    item.set_action_and_target_value(Some("app.queue-remove"), Some(&target));
    menu.append_item(&item);
    let menu_with_nav = gio::Menu::new();
    menu_with_nav.append_section(None, &menu);
    if let Some(nav) = menus::navigation_section(song, true) {
        menu_with_nav.append_section(None, &nav);
    }
    menu_with_nav
}

impl QueuePage {
    fn setup(&self) {
        let imp = self.imp();
        let queue = Application::default().queue();
        let store = queue.store();

        queue
            .bind_property("empty", &*imp.stack, "visible-child-name")
            .transform_to(|_, empty: bool| Some(if empty { "empty" } else { "list" }))
            .sync_create()
            .build();

        let factory = gtk::SignalListItemFactory::new();
        factory.connect_setup(|_, item| {
            let item = item.downcast_ref::<gtk::ListItem>().unwrap();
            let row = SongRow::new(Leading::Cover);
            add_drag_and_drop(&row);
            item.set_child(Some(&row));
        });
        let backdrop = imp.card_backdrop.get();
        factory.connect_bind(move |_, item| {
            let item = item.downcast_ref::<gtk::ListItem>().unwrap();
            backdrop.bound(item);
            let song = item.item().and_downcast::<Song>().unwrap();
            let row = item.child().and_downcast::<SongRow>().unwrap();
            let menu_song = song.clone();
            row.bind(
                &song,
                &song_list::subtitle(&song, true),
                Some(crate::context::menu_fn(move || row_menu(&menu_song))),
            );
        });
        factory.connect_unbind(|_, item| {
            let item = item.downcast_ref::<gtk::ListItem>().unwrap();
            if let Some(row) = item.child().and_downcast::<SongRow>() {
                row.unbind();
            }
        });
        imp.list_view.set_factory(Some(&factory));
        imp.card_backdrop
            .track(&imp.list_view, &imp.scroller, &store, 0);
        imp.list_view
            .set_model(Some(&gtk::NoSelection::new(Some(store.clone()))));
        imp.list_view.connect_activate(move |_, position| {
            if let Some(song) = store.item(position).and_downcast::<Song>() {
                Application::default().activate_action("queue-play", Some(&song.id().to_variant()));
            }
        });
    }
}

fn add_drag_and_drop(row: &SongRow) {
    let source = gtk::DragSource::new();
    source.set_actions(gdk::DragAction::MOVE);
    let weak = row.downgrade();
    source.connect_prepare(move |_, _, _| {
        let song = weak.upgrade()?.song()?;
        Some(gdk::ContentProvider::for_value(&song.id().to_value()))
    });
    let weak = row.downgrade();
    source.connect_drag_begin(move |_, drag| {
        let Some(row) = weak.upgrade() else { return };
        let Some(song) = row.song() else { return };
        let icon = SongRow::new(Leading::Cover);
        icon.bind(&song, &song_list::subtitle(&song, true), None);
        icon.add_css_class("card");
        icon.set_size_request(row.width(), row.height());
        gtk::DragIcon::for_drag(drag).set_child(Some(&icon));
    });
    row.add_controller(source);

    let target = gtk::DropTarget::new(u64::static_type(), gdk::DragAction::MOVE);
    let weak = row.downgrade();
    target.connect_drop(move |_, value, _, _| {
        let (Some(row), Ok(id)) = (weak.upgrade(), value.get::<u64>()) else {
            return false;
        };
        let Some(target) = row.song() else {
            return false;
        };
        if target.id() == id {
            return false;
        }
        Application::default().queue_move_onto(id, target.id());
        true
    });
    row.add_controller(target);
}
