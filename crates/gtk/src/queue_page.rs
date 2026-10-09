use adw::subclass::prelude::*;
use gtk::prelude::*;
use gtk::{CompositeTemplate, gdk, gio, glib};

use crate::application::Application;
use crate::menus;
use crate::model::Song;
use crate::song_row::{Leading, SongRow};

mod imp {
    use super::*;

    #[derive(CompositeTemplate, Default)]
    #[template(file = "ui/queue-page.blp")]
    pub struct QueuePage {
        #[template_child]
        pub stack: TemplateChild<gtk::Stack>,
        #[template_child]
        pub list_view: TemplateChild<gtk::ListView>,
    }

    #[glib::object_subclass]
    impl ObjectSubclass for QueuePage {
        const NAME: &'static str = "AmQueuePage";
        type Type = super::QueuePage;
        type ParentType = adw::Bin;

        fn class_init(klass: &mut Self::Class) {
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

fn subtitle(song: &Song) -> String {
    match (song.artist(), song.album()) {
        (artist, album) if album.is_empty() => artist,
        (artist, album) => format!("{artist} · {album}"),
    }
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
        factory.connect_bind(|_, item| {
            let item = item.downcast_ref::<gtk::ListItem>().unwrap();
            let song = item.item().and_downcast::<Song>().unwrap();
            let row = item.child().and_downcast::<SongRow>().unwrap();
            row.bind(&song, &subtitle(&song), Some(row_menu(&song).upcast_ref()));
        });
        factory.connect_unbind(|_, item| {
            let item = item.downcast_ref::<gtk::ListItem>().unwrap();
            if let Some(row) = item.child().and_downcast::<SongRow>() {
                row.unbind();
            }
        });
        imp.list_view.set_factory(Some(&factory));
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
    source.connect_drag_begin(move |source, _| {
        if let Some(row) = weak.upgrade() {
            let paintable = gtk::WidgetPaintable::new(Some(&row));
            source.set_icon(Some(&paintable), 0, 0);
        }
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
