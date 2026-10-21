use std::cell::RefCell;
use std::rc::Rc;

use adw::prelude::*;
use adw::subclass::prelude::*;
use applemusicd_client::proto::PlaylistDetail;
use gtk::{CompositeTemplate, glib};

use crate::application::Application;
use crate::cover::Cover;
use crate::format::info_line;
use crate::menus;
use crate::model::Song;
use crate::request::Request;
use crate::song_list;
use crate::song_row::{Leading, SongRow};

type CardRect = Box<dyn Fn(&gtk::Widget) -> Option<gtk::graphene::Rect>>;

mod backdrop {
    use super::*;

    #[derive(Default)]
    pub struct CardBackdrop {
        pub card: std::cell::OnceCell<adw::Bin>,
        pub rect: RefCell<Option<CardRect>>,
    }

    #[glib::object_subclass]
    impl ObjectSubclass for CardBackdrop {
        const NAME: &'static str = "AmCardBackdrop";
        type Type = super::CardBackdrop;
        type ParentType = gtk::Widget;
    }

    impl ObjectImpl for CardBackdrop {
        fn constructed(&self) {
            self.parent_constructed();
            let obj = self.obj();
            obj.set_overflow(gtk::Overflow::Hidden);
            let card = adw::Bin::new();
            card.add_css_class("card");
            card.set_can_target(false);
            card.set_parent(&*obj);
            let _ = self.card.set(card);
        }

        fn dispose(&self) {
            while let Some(child) = self.obj().first_child() {
                child.unparent();
            }
        }
    }

    impl WidgetImpl for CardBackdrop {
        fn measure(&self, orientation: gtk::Orientation, for_size: i32) -> (i32, i32, i32, i32) {
            match self.content() {
                Some(child) => child.measure(orientation, for_size),
                None => (0, 0, -1, -1),
            }
        }

        fn size_allocate(&self, width: i32, height: i32, baseline: i32) {
            if let Some(child) = self.content() {
                child.allocate(width, height, baseline, None);
            }
            let Some(card) = self.card.get() else { return };
            let rect = self
                .rect
                .borrow()
                .as_ref()
                .and_then(|f| f(self.obj().upcast_ref()));
            let Some(rect) = rect else {
                card.set_child_visible(false);
                return;
            };
            let top = rect.y().clamp(-64.0, height as f32 + 64.0);
            let bottom = (rect.y() + rect.height()).clamp(-64.0, height as f32 + 64.0);
            card.set_child_visible(bottom > top);
            let transform =
                gtk::gsk::Transform::new().translate(&gtk::graphene::Point::new(rect.x(), top));
            card.allocate(
                rect.width().round() as i32,
                (bottom - top).round() as i32,
                -1,
                Some(transform),
            );
        }
    }

    impl CardBackdrop {
        fn content(&self) -> Option<gtk::Widget> {
            self.obj()
                .last_child()
                .filter(|c| Some(c) != self.card.get().map(|c| c.upcast_ref()))
        }
    }
}

glib::wrapper! {
    pub struct CardBackdrop(ObjectSubclass<backdrop::CardBackdrop>)
        @extends gtk::Widget,
        @implements gtk::Accessible, gtk::Buildable, gtk::ConstraintTarget;
}

impl CardBackdrop {
    fn set_rect(&self, rect: CardRect) {
        self.imp().rect.replace(Some(rect));
        self.queue_allocate();
    }
}

mod imp {
    use super::*;

    #[derive(CompositeTemplate, Default)]
    #[template(file = "ui/playlist-view.blp")]
    pub struct PlaylistView {
        #[template_child]
        pub stack: TemplateChild<gtk::Stack>,
        #[template_child]
        pub card_backdrop: TemplateChild<CardBackdrop>,
        #[template_child]
        pub scroller: TemplateChild<gtk::ScrolledWindow>,
        #[template_child]
        pub error_page: TemplateChild<adw::StatusPage>,
        #[template_child]
        pub cover: TemplateChild<Cover>,
        #[template_child]
        pub name_label: TemplateChild<gtk::Label>,
        #[template_child]
        pub description_label: TemplateChild<gtk::Label>,
        #[template_child]
        pub info_label: TemplateChild<gtk::Label>,
        #[template_child]
        pub play_button: TemplateChild<gtk::Button>,
        #[template_child]
        pub shuffle_button: TemplateChild<gtk::Button>,
        #[template_child]
        pub menu_button: TemplateChild<gtk::MenuButton>,
        #[template_child]
        pub list_view: TemplateChild<gtk::ListView>,
        #[template_child]
        pub header: TemplateChild<adw::WrapBox>,
        pub store: std::cell::OnceCell<gtk::gio::ListStore>,
        pub marker: std::cell::OnceCell<glib::Object>,
        pub request: Request,
        pub uris: RefCell<Rc<[String]>>,
        pub last_item: Rc<RefCell<glib::WeakRef<gtk::ListItem>>>,
    }

    #[glib::object_subclass]
    impl ObjectSubclass for PlaylistView {
        const NAME: &'static str = "AmPlaylistView";
        type Type = super::PlaylistView;
        type ParentType = adw::Bin;

        fn class_init(klass: &mut Self::Class) {
            Cover::ensure_type();
            CardBackdrop::ensure_type();
            klass.bind_template();
        }

        fn instance_init(obj: &glib::subclass::InitializingObject<Self>) {
            obj.init_template();
        }
    }

    impl ObjectImpl for PlaylistView {
        fn constructed(&self) {
            self.parent_constructed();
            self.obj().setup_list();
            let obj = self.obj().downgrade();
            self.play_button.connect_clicked(move |_| {
                if let Some(obj) = obj.upgrade() {
                    let uris = obj.imp().uris.borrow().to_vec();
                    if !uris.is_empty() {
                        Application::default().play_uris(uris, 0);
                    }
                }
            });
            let obj = self.obj().downgrade();
            self.shuffle_button.connect_clicked(move |_| {
                if let Some(obj) = obj.upgrade() {
                    let uris = obj.imp().uris.borrow().to_vec();
                    if !uris.is_empty() {
                        Application::default().shuffle_uris(uris);
                    }
                }
            });
        }
    }

    impl WidgetImpl for PlaylistView {}
    impl BinImpl for PlaylistView {}
}

glib::wrapper! {
    pub struct PlaylistView(ObjectSubclass<imp::PlaylistView>)
        @extends adw::Bin, gtk::Widget,
        @implements gtk::Accessible, gtk::Buildable, gtk::ConstraintTarget;
}

impl Default for PlaylistView {
    fn default() -> Self {
        glib::Object::new()
    }
}

impl PlaylistView {
    fn setup_list(&self) {
        let imp = self.imp();
        let store = gtk::gio::ListStore::new::<glib::Object>();
        let marker: glib::Object = glib::Object::new();
        let factory = gtk::SignalListItemFactory::new();
        let header = imp.header.get();
        let m = marker.clone();
        let last_item = imp.last_item.clone();
        let s = store.clone();
        factory.connect_bind(move |_, item| {
            let item = item.downcast_ref::<gtk::ListItem>().unwrap();
            let Some(obj) = item.item() else { return };
            if item.position() + 1 == s.n_items() {
                last_item.borrow().set(Some(item));
            }
            if obj == m {
                item.set_activatable(false);
                item.set_selectable(false);
                item.set_child(Some(&header));
                return;
            }
            item.set_activatable(true);
            let Ok(song) = obj.downcast::<Song>() else {
                return;
            };
            let row = match item.child().and_downcast::<SongRow>() {
                Some(row) => row,
                None => {
                    let row = SongRow::new(Leading::Cover);
                    item.set_child(Some(&row));
                    row
                }
            };
            let menu_song = song.clone();
            row.bind(
                &song,
                &song_list::subtitle(&song, true),
                Some(crate::context::menu_fn(move || {
                    menus::song_menu(&menu_song, true)
                })),
            );
        });
        let header = imp.header.get();
        factory.connect_unbind(move |_, item| {
            let item = item.downcast_ref::<gtk::ListItem>().unwrap();
            if item.child().as_ref() == Some(header.upcast_ref()) {
                item.set_child(None::<&gtk::Widget>);
            } else if let Some(row) = item.child().and_downcast::<SongRow>() {
                row.unbind();
            }
        });
        imp.list_view.set_factory(Some(&factory));
        imp.list_view
            .set_model(Some(&gtk::NoSelection::new(Some(store.clone()))));
        let this = self.downgrade();
        imp.list_view.connect_activate(move |_, position| {
            let Some(this) = this.upgrade() else { return };
            if position == 0 {
                return;
            }
            let uris = this.imp().uris.borrow().to_vec();
            Application::default().play_uris(uris, position - 1);
        });
        self.setup_card(&store);
        let _ = imp.store.set(store);
        let _ = imp.marker.set(marker);
    }

    fn setup_card(&self, store: &gtk::gio::ListStore) {
        let imp = self.imp();
        let backdrop = imp.card_backdrop.get();
        let list_view = imp.list_view.get();
        let header = imp.header.get();
        let last_item = imp.last_item.clone();
        let s = store.clone();
        backdrop.set_rect(Box::new(move |target| {
            if s.n_items() < 2 {
                return None;
            }
            let bounds = list_view.compute_bounds(target)?;
            let height = target.height() as f32;
            let in_list = |row: Option<gtk::Widget>| {
                row.filter(|r| r.parent().as_ref() == Some(list_view.upcast_ref()))
                    .filter(|r| r.is_child_visible())
                    .and_then(|r| r.compute_bounds(target))
            };
            let top = in_list(header.parent())
                .map(|b| b.y() + b.height())
                .unwrap_or(-64.0);
            let last = last_item
                .borrow()
                .upgrade()
                .filter(|item| item.position() + 1 == s.n_items())
                .and_then(|item| item.child())
                .and_then(|child| child.parent());
            let bottom = in_list(last)
                .map(|b| b.y() + b.height())
                .unwrap_or(height + 64.0);
            Some(gtk::graphene::Rect::new(
                bounds.x(),
                top,
                bounds.width(),
                bottom - top,
            ))
        }));
        let adjustment = imp.scroller.vadjustment();
        let b = backdrop.downgrade();
        adjustment.connect_value_changed(move |_| {
            if let Some(b) = b.upgrade() {
                b.queue_allocate();
            }
        });
        let b = backdrop.downgrade();
        adjustment.connect_changed(move |_| {
            if let Some(b) = b.upgrade() {
                b.queue_allocate();
            }
        });
        let b = backdrop.downgrade();
        store.connect_items_changed(move |_, _, _, _| {
            if let Some(b) = b.upgrade() {
                b.queue_allocate();
            }
        });
    }

    pub fn load(&self, id: &str) {
        self.imp().stack.set_visible_child_name("loading");
        let id = id.to_string();
        self.imp().request.start(
            self,
            move |c| async move { c.library_playlist(id).await },
            |this, result| match result {
                Ok(detail) => this.show(detail),
                Err(e) => this.show_error(&e),
            },
        );
    }

    fn show_error(&self, message: &str) {
        let imp = self.imp();
        imp.error_page.set_description(Some(message));
        imp.stack.set_visible_child_name("error");
    }

    fn show(&self, detail: PlaylistDetail) {
        let imp = self.imp();
        let p = &detail.playlist;
        imp.name_label.set_label(&p.name);
        let description = p.description.clone().unwrap_or_default();
        imp.description_label.set_label(&description);
        imp.description_label.set_visible(!description.is_empty());
        let artwork = p
            .artwork_url
            .clone()
            .or_else(|| detail.tracks.first().and_then(|t| t.artwork_url.clone()));
        imp.cover.set_url(artwork.unwrap_or_default());
        let songs: Vec<Song> = detail.tracks.iter().map(Song::from_catalog).collect();
        let total = songs.iter().map(Song::duration_ms).sum();
        imp.info_label
            .set_label(&info_line(None, songs.len(), total));
        let uris: Rc<[String]> = songs.iter().map(Song::uri).collect();
        let menu_uris = uris.clone();
        crate::context::lazy_menu(
            &imp.menu_button,
            Some(crate::context::menu_fn(move || {
                menus::enqueue_section(&menu_uris)
            })),
        );
        imp.play_button.set_sensitive(!songs.is_empty());
        imp.shuffle_button.set_sensitive(!songs.is_empty());
        imp.uris.replace(uris.clone());
        let store = imp.store.get().unwrap();
        let mut items: Vec<glib::Object> = vec![imp.marker.get().unwrap().clone()];
        items.extend(songs.iter().map(|s| s.clone().upcast()));
        store.splice(0, store.n_items(), &items);
        imp.scroller.vadjustment().set_value(0.0);
        imp.stack.set_visible_child_name("playlist");
    }
}

pub fn playlist_page(uri: &str) -> adw::NavigationPage {
    let view = PlaylistView::default();
    let page = adw::NavigationPage::new(&view, "Playlist");
    page.set_tag(Some(uri));
    view.load(uri.strip_prefix("am:library-playlist:").unwrap_or(uri));
    page
}

pub fn playlist_view(uri: &str) -> PlaylistView {
    let view = PlaylistView::default();
    view.load(uri.strip_prefix("am:library-playlist:").unwrap_or(uri));
    view
}
