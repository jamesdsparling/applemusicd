use std::cell::Cell;
use std::rc::Rc;
use std::time::{Duration, Instant};

use gtk::glib;
use gtk::prelude::*;

const FRAME_BUDGET: Duration = Duration::from_millis(16);
const TICK: Duration = Duration::from_millis(20);

pub fn install(window: &crate::window::Window) {
    if std::env::var_os("AMGTK_FRAMES").is_some() {
        window.connect_realize(|w| frame_log(w.upcast_ref()));
        stall_log();
    }
    let tree = gtk::gio::SimpleAction::new("debug-tree", None);
    let w = window.downgrade();
    tree.connect_activate(move |_, _| {
        if let Some(w) = w.upgrade() {
            eprint!("{}", tree_report(w.upcast_ref()));
        }
    });
    window.add_action(&tree);
    let pane = gtk::gio::SimpleAction::new("debug-pane", None);
    let w = window.downgrade();
    pane.connect_activate(move |_, _| {
        let Some(w) = w.upgrade() else { return };
        let Some(grid) = find_grid(w.upcast_ref()) else {
            return;
        };
        eprint!("{}", grid.debug_pane());
        glib::timeout_add_local_once(Duration::from_millis(600), move || {
            eprint!("{}", grid.debug_pane());
        });
    });
    window.add_action(&pane);
}

fn frame_log(window: &gtk::Widget) {
    let Some(clock) = window.frame_clock() else {
        return;
    };
    let marks: Rc<[Cell<Option<Instant>>; 3]> = Rc::default();
    let m = marks.clone();
    clock.connect_flush_events(move |_| {
        m[0].set(Some(Instant::now()));
        m[1].set(None);
        m[2].set(None);
    });
    let m = marks.clone();
    clock.connect_layout(move |_| m[1].set(Some(Instant::now())));
    let m = marks.clone();
    clock.connect_paint(move |_| m[2].set(Some(Instant::now())));
    clock.connect_after_paint(move |clock| {
        let now = Instant::now();
        let Some(start) = marks[0].get() else {
            return;
        };
        if now - start < FRAME_BUDGET {
            return;
        }
        let layout = marks[1].get().unwrap_or(start);
        let paint = marks[2].get().unwrap_or(layout.max(start));
        eprintln!(
            "[frame {}] {:.1} ms: update {:.1} layout {:.1} paint {:.1}",
            clock.frame_counter(),
            ms(now - start),
            ms(layout - start),
            ms(paint - layout),
            ms(now - paint),
        );
    });
}

fn stall_log() {
    let last = Cell::new(Instant::now());
    glib::timeout_add_local(TICK, move || {
        let now = Instant::now();
        let late = now - last.replace(now);
        if late >= TICK + FRAME_BUDGET * 2 {
            eprintln!("[stall] main loop blocked {:.1} ms", ms(late - TICK));
        }
        glib::ControlFlow::Continue
    });
}

fn ms(d: Duration) -> f64 {
    d.as_secs_f64() * 1000.0
}

#[derive(Default)]
struct Counts {
    total: u32,
    visible: u32,
    mapped: u32,
    lists: u32,
}

fn count(widget: &gtk::Widget, c: &mut Counts) {
    c.total += 1;
    if widget.is_visible() {
        c.visible += 1;
    }
    if widget.is_mapped() {
        c.mapped += 1;
    }
    if widget.is::<gtk::ListView>() || widget.is::<gtk::GridView>() {
        c.lists += 1;
    }
    let mut child = widget.first_child();
    while let Some(w) = child {
        count(&w, c);
        child = w.next_sibling();
    }
}

fn line(label: &str, widget: &gtk::Widget) -> String {
    let mut c = Counts::default();
    count(widget, &mut c);
    format!(
        "{label:<28} widgets {:>6}  visible {:>6}  mapped {:>6}  lists {:>3}\n",
        c.total, c.visible, c.mapped, c.lists
    )
}

fn stacks(widget: &gtk::Widget, depth: usize, out: &mut String) {
    let mut child = widget.first_child();
    while let Some(w) = child {
        if let Some(stack) = w.downcast_ref::<gtk::Stack>()
            && stack.pages().n_items() > 3
        {
            let mut page = stack.first_child();
            while let Some(p) = page {
                let name = stack.page(&p).name().unwrap_or_default();
                out.push_str(&line(&format!("{}{name}", "  ".repeat(depth)), &p));
                page = p.next_sibling();
            }
        } else {
            stacks(&w, depth, out);
        }
        child = w.next_sibling();
    }
}

pub fn tree_report(root: &gtk::Widget) -> String {
    let mut out = line("[tree] window", root);
    stacks(root, 1, &mut out);
    out
}

fn find_grid(widget: &gtk::Widget) -> Option<crate::library_grid::LibraryGrid> {
    if let Some(g) = widget.downcast_ref::<crate::library_grid::LibraryGrid>()
        && g.is_mapped()
    {
        return Some(g.clone());
    }
    let mut child = widget.first_child();
    while let Some(w) = child {
        if let Some(g) = find_grid(&w) {
            return Some(g);
        }
        child = w.next_sibling();
    }
    None
}
