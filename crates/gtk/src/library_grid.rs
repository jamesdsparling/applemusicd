use std::cell::OnceCell;

use adw::prelude::*;
use adw::subclass::prelude::*;
use applemusicd_client::proto::{Album, LibraryQuery};
use gtk::glib;

use crate::album_view::AlbumView;
use crate::application::{Application, connected};
use crate::model::Item;
use crate::paged::{PagedModel, page_items};
use crate::settings::{library_sort, settings};
use crate::status_stack::StatusStack;
use crate::tile::Tile;

const TILE: i32 = 160;
const TILE_CELL: i32 = TILE + 24;
const GRID_PADDING: i32 = 24;
const MIN_COLUMNS: i32 = 4;
const PANE_FRACTION: f64 = 0.5;
const PANE_MIN: f64 = 420.0;
const PANE_MAX: f64 = 680.0;

const GRID_MIN: i32 = MIN_COLUMNS * TILE_CELL + GRID_PADDING;
const NARROW_BELOW: i32 = GRID_MIN + PANE_MAX as i32;
const PLAY_WINDOW: u32 = 500;
const SHUFFLE_LIMIT: u32 = 5000;

pub fn album_item(a: &Album) -> Item {
    Item::from_album(a)
}

mod imp {
    use super::*;

    #[derive(glib::Properties, Default)]
    #[properties(wrapper_type = super::LibraryGrid)]
    pub struct LibraryGrid {
        #[property(get, set, construct_only)]
        pub recent: std::cell::Cell<bool>,
        #[property(get, set = Self::set_narrow)]
        pub narrow: std::cell::Cell<bool>,
        pub model: OnceCell<PagedModel>,
        pub split: OnceCell<adw::OverlaySplitView>,
        pub pane: OnceCell<adw::Bin>,
        pub uri: std::cell::RefCell<Option<String>>,
    }

    #[glib::object_subclass]
    impl ObjectSubclass for LibraryGrid {
        const NAME: &'static str = "AmLibraryGrid";
        type Type = super::LibraryGrid;
        type ParentType = adw::BreakpointBin;
    }

    impl LibraryGrid {
        fn set_narrow(&self, narrow: bool) {
            self.narrow.set(narrow);
            if narrow && let Some(split) = self.split.get() {
                split.set_show_sidebar(false);
            }
        }
    }

    #[glib::derived_properties]
    impl ObjectImpl for LibraryGrid {
        fn constructed(&self) {
            self.parent_constructed();
            self.obj().setup();
        }
    }

    impl WidgetImpl for LibraryGrid {
        fn map(&self) {
            self.parent_map();
            let obj = self.obj();
            self.model.get().unwrap().load_if_needed(|| obj.reload());
        }
    }

    impl BreakpointBinImpl for LibraryGrid {}
}

glib::wrapper! {
    pub struct LibraryGrid(ObjectSubclass<imp::LibraryGrid>)
        @extends adw::BreakpointBin, gtk::Widget,
        @implements gtk::Accessible, gtk::Buildable, gtk::ConstraintTarget;
}

impl LibraryGrid {
    fn setup(&self) {
        let imp = self.imp();
        let model = PagedModel::new(|| Item::new("", "", "", "", None));
        let factory = gtk::SignalListItemFactory::new();
        factory.connect_setup(|_, item| {
            let item = item.downcast_ref::<gtk::ListItem>().unwrap();
            let tile = Tile::empty(TILE, false);
            tile.set_can_target(false);
            tile.follow_favourite(
                &item
                    .property_expression("item")
                    .chain_property::<Item>("favourite"),
            );
            item.set_child(Some(&tile));
        });
        factory.connect_bind(|_, item| {
            let item = item.downcast_ref::<gtk::ListItem>().unwrap();
            let album = item.item().and_downcast::<Item>().unwrap();
            let tile = item.child().and_downcast::<Tile>().unwrap();
            tile.set_content(
                &album.title(),
                &album.subtitle(),
                Some(&album.artwork_url()),
            );
            let menu_album = album.clone();
            tile.set_menu(Some(crate::context::menu_fn(move || {
                menu_album.album_menu()
            })));
        });
        let grid = gtk::GridView::new(
            Some(gtk::NoSelection::new(Some(model.clone()))),
            Some(factory),
        );
        grid.set_single_click_activate(true);
        grid.set_max_columns(12);
        grid.add_css_class("album-grid");
        let weak = model.downgrade();
        let this = self.downgrade();
        grid.connect_activate(move |grid, position| {
            if let Some(album) = weak
                .upgrade()
                .and_then(|m| m.item_at(position))
                .and_downcast::<Item>()
            {
                match this.upgrade() {
                    Some(this) if !this.narrow() && settings().boolean("album-pane") => {
                        this.open_album(&album.uri())
                    }
                    _ => {
                        let _ =
                            grid.activate_action("nav.show-album", Some(&album.uri().to_variant()));
                    }
                }
            }
        });
        crate::context::attach_to(&grid, |grid, x, y| {
            let mut w = grid.pick(x, y, gtk::PickFlags::DEFAULT)?;
            while w.parent().as_ref() != Some(grid) {
                w = w.parent()?;
            }
            let tile = w.first_child().and_downcast::<Tile>()?;
            let p = grid.compute_point(&tile, &gtk::graphene::Point::new(x as f32, y as f32))?;
            Some((
                tile.clone().upcast(),
                tile.menu()?,
                p.x() as f64,
                p.y() as f64,
            ))
        });
        let scroller = gtk::ScrolledWindow::builder()
            .hscrollbar_policy(gtk::PolicyType::Never)
            .child(&grid)
            .build();
        let status = StatusStack::new(
            &scroller,
            "media-optical-cd-audio-symbolic",
            "No Albums Here",
        );
        let pane = adw::Bin::new();
        let full = gtk::Button::builder()
            .icon_name("view-fullscreen-symbolic")
            .tooltip_text("Open Album as Page")
            .css_classes(["osd", "circular"])
            .build();
        let close = gtk::Button::builder()
            .icon_name("window-close-symbolic")
            .tooltip_text("Close Album")
            .css_classes(["osd", "circular"])
            .build();
        let buttons = gtk::Box::builder()
            .spacing(6)
            .halign(gtk::Align::End)
            .valign(gtk::Align::Start)
            .margin_end(12)
            .margin_top(12)
            .build();
        buttons.append(&full);
        buttons.append(&close);
        let overlay = gtk::Overlay::new();
        overlay.set_child(Some(&pane));
        overlay.add_overlay(&buttons);
        let split = adw::OverlaySplitView::builder()
            .content(&status.stack)
            .sidebar(&overlay)
            .sidebar_position(gtk::PackType::End)
            .sidebar_width_fraction(PANE_FRACTION)
            .min_sidebar_width(PANE_MIN)
            .max_sidebar_width(PANE_MAX)
            .show_sidebar(false)
            .build();
        close.connect_clicked({
            let split = split.clone();
            move |_| split.set_show_sidebar(false)
        });
        full.connect_clicked({
            let split = split.clone();
            let this = self.downgrade();
            move |button| {
                let Some(this) = this.upgrade() else { return };
                if let Some(uri) = this.imp().uri.take() {
                    split.set_show_sidebar(false);
                    let _ = button.activate_action("nav.show-album", Some(&uri.to_variant()));
                }
            }
        });
        self.set_child(Some(&split));
        self.set_width_request(1);
        self.set_height_request(1);
        let breakpoint = adw::Breakpoint::new(adw::BreakpointCondition::new_length(
            adw::BreakpointConditionLengthType::MaxWidth,
            (NARROW_BELOW - 1) as f64,
            adw::LengthUnit::Px,
        ));
        breakpoint.add_setter(self, "narrow", Some(&true.to_value()));
        self.add_breakpoint(breakpoint);
        settings().connect_changed(
            Some("album-pane"),
            glib::clone!(
                #[weak]
                split,
                move |s, key| {
                    if !s.boolean(key) {
                        split.set_show_sidebar(false);
                    }
                }
            ),
        );
        let _ = imp.split.set(split);
        let _ = imp.pane.set(pane);
        status.follow(&model);
        let keys: &[&str] = if self.recent() {
            &[]
        } else {
            &["album-sort", "album-favourites"]
        };
        model.watch(self, keys, "albums", Self::reload);
        let _ = imp.model.set(model);
    }

    fn query(&self) -> LibraryQuery {
        let s = settings();
        LibraryQuery {
            sort: Some(library_sort(&s.string("album-sort"))),
            favourites_only: s.boolean("album-favourites"),
            ..Default::default()
        }
    }

    pub fn play_all(&self) {
        self.queue_albums(PLAY_WINDOW, false);
    }

    pub fn shuffle_all(&self) {
        self.queue_albums(SHUFFLE_LIMIT, true);
    }

    fn queue_albums(&self, song_limit: u32, shuffle: bool) {
        let query = self.query();
        let app = Application::default();
        let Some(client) = app.session().client() else {
            return;
        };
        app.spawn(
            async move {
                let mut uris = Vec::new();
                let mut songs = 0;
                let mut offset = 0;
                loop {
                    let page = client
                        .library_albums(LibraryQuery {
                            offset: Some(offset),
                            limit: Some(PLAY_WINDOW),
                            ..query
                        })
                        .await?;
                    for album in page.items {
                        songs += album.track_count.unwrap_or(1);
                        uris.push(album.uri);
                        if songs >= song_limit {
                            return Ok(uris);
                        }
                    }
                    match page.next {
                        Some(next) => offset = next,
                        None => return Ok(uris),
                    }
                }
            },
            move |app, uris| {
                if uris.is_empty() {
                    return;
                }
                if shuffle {
                    app.shuffle_uris(uris);
                } else {
                    app.play_uris(uris, 0);
                }
            },
        );
    }

    pub fn debug_pane(&self) -> String {
        let imp = self.imp();
        if imp.split.get().is_some_and(|s| !s.shows_sidebar())
            && !self.narrow()
            && let Some(uri) = imp
                .model
                .get()
                .and_then(|m| m.item_at(0))
                .and_downcast::<Item>()
                .map(|i| i.uri())
        {
            self.open_album(&uri);
        }
        let mut grid = None;
        let mut stack = vec![self.clone().upcast::<gtk::Widget>()];
        while let Some(w) = stack.pop() {
            if w.is::<gtk::GridView>() {
                grid = Some(w);
                break;
            }
            let mut c = w.first_child();
            while let Some(x) = c {
                c = x.next_sibling();
                stack.push(x);
            }
        }
        let Some(grid) = grid else {
            return String::new();
        };
        let mut ys = Vec::new();
        let mut c = grid.first_child();
        while let Some(x) = c {
            if x.is_mapped() {
                ys.push(x.compute_bounds(&grid).map(|b| b.y() as i32).unwrap_or(0));
            }
            c = x.next_sibling();
        }
        let first = ys.iter().min().copied().unwrap_or(0);
        format!(
            "[pane] window {} self {} grid {} narrow {} pane {} columns {}\n",
            self.root().map(|r| r.width()).unwrap_or(0),
            self.width(),
            grid.width(),
            self.narrow(),
            imp.split.get().is_some_and(|s| s.shows_sidebar()),
            ys.iter().filter(|y| **y == first).count()
        )
    }

    fn open_album(&self, uri: &str) {
        let imp = self.imp();
        imp.uri.replace(Some(uri.to_string()));
        imp.pane
            .get()
            .unwrap()
            .set_child(Some(&AlbumView::new(uri)));
        imp.split.get().unwrap().set_show_sidebar(true);
    }

    pub fn reload(&self) {
        let imp = self.imp();
        let query = if self.recent() {
            LibraryQuery {
                sort: Some(applemusicd_client::proto::LibrarySort::AddedNewest),
                ..Default::default()
            }
        } else {
            let s = settings();
            LibraryQuery {
                sort: Some(library_sort(&s.string("album-sort"))),
                favourites_only: s.boolean("album-favourites"),
                ..Default::default()
            }
        };
        imp.model
            .get()
            .unwrap()
            .set_fetch(move |offset, limit| async move {
                let c = connected()?;
                let page = c
                    .library_albums(LibraryQuery {
                        offset: Some(offset),
                        limit: Some(limit),
                        ..query
                    })
                    .await?;
                Ok(page_items(page, album_item))
            });
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn pane_needs_room_for_four_columns() {
        let pane = (NARROW_BELOW as f64 * PANE_FRACTION).clamp(PANE_MIN, PANE_MAX);
        assert_eq!(NARROW_BELOW - pane as i32, GRID_MIN);
    }
}
