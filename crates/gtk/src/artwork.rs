use gtk::gdk;

pub fn load(_url: &str, _pixels: u32, _done: impl FnOnce(&gdk::Texture) + 'static) {}
