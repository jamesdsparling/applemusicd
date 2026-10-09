use std::cell::RefCell;
use std::collections::{HashMap, VecDeque};
use std::path::PathBuf;

use gtk::{gdk, gio, glib};
use soup::prelude::*;

const MEMORY_ENTRIES: usize = 400;
const BUCKETS: [u32; 5] = [64, 128, 256, 512, 1024];
const MAX_ACTIVE: usize = 6;

type Callback = Box<dyn FnOnce(&gdk::Texture)>;

struct Cache {
    session: soup::Session,
    textures: HashMap<String, gdk::Texture>,
    order: VecDeque<String>,
    pending: HashMap<String, Vec<Callback>>,
    waiting: VecDeque<String>,
    active: usize,
}

impl Cache {
    fn get(&mut self, url: &str) -> Option<gdk::Texture> {
        let texture = self.textures.get(url)?.clone();
        if let Some(i) = self.order.iter().position(|u| u == url) {
            let u = self.order.remove(i).unwrap();
            self.order.push_back(u);
        }
        Some(texture)
    }

    fn insert(&mut self, url: String, texture: gdk::Texture) {
        if self.textures.insert(url.clone(), texture).is_none() {
            self.order.push_back(url);
        }
        while self.order.len() > MEMORY_ENTRIES {
            if let Some(old) = self.order.pop_front() {
                self.textures.remove(&old);
            }
        }
    }
}

thread_local! {
    static CACHE: RefCell<Cache> = RefCell::new(Cache {
        session: soup::Session::builder()
            .user_agent(concat!("applemusic-gtk/", env!("CARGO_PKG_VERSION")))
            .build(),
        textures: HashMap::new(),
        order: VecDeque::new(),
        pending: HashMap::new(),
        waiting: VecDeque::new(),
        active: 0,
    });
}

pub fn bucket(pixels: u32) -> u32 {
    BUCKETS
        .into_iter()
        .find(|b| *b >= pixels)
        .unwrap_or(BUCKETS[BUCKETS.len() - 1])
}

pub fn resolve(template: &str, pixels: u32) -> String {
    let px = bucket(pixels).to_string();
    template
        .replace("{w}", &px)
        .replace("{h}", &px)
        .replace("{f}", "jpg")
        .replace("{c}", "")
}

fn cache_dir() -> PathBuf {
    glib::user_cache_dir().join("applemusicd").join("art")
}

fn cache_path(url: &str) -> PathBuf {
    let hash = glib::compute_checksum_for_string(glib::ChecksumType::Sha256, url)
        .map(|s| s.to_string())
        .unwrap_or_default();
    cache_dir().join(hash)
}

pub fn load(template: &str, pixels: u32, done: impl FnOnce(&gdk::Texture) + 'static) {
    let url = resolve(template, pixels);
    if let Some(texture) = CACHE.with_borrow_mut(|c| c.get(&url)) {
        done(&texture);
        return;
    }
    let first = CACHE.with_borrow_mut(|c| {
        let waiting = c.pending.entry(url.clone()).or_default();
        waiting.push(Box::new(done));
        waiting.len() == 1
    });
    if first {
        CACHE.with_borrow_mut(|c| c.waiting.push_front(url));
        pump();
    }
}

fn pump() {
    loop {
        let next = CACHE.with_borrow_mut(|c| {
            if c.active >= MAX_ACTIVE {
                return None;
            }
            let url = c.waiting.pop_front()?;
            c.active += 1;
            Some(url)
        });
        let Some(url) = next else { break };
        glib::spawn_future_local(async move {
            fetch(url).await;
            CACHE.with_borrow_mut(|c| c.active -= 1);
            pump();
        });
    }
}

async fn fetch(url: String) {
    let texture = fetch_texture(&url).await;
    let waiting = CACHE.with_borrow_mut(|c| {
        if let Some(t) = &texture {
            c.insert(url.clone(), t.clone());
        }
        c.pending.remove(&url).unwrap_or_default()
    });
    if let Some(t) = texture {
        for cb in waiting {
            cb(&t);
        }
    }
}

async fn fetch_texture(url: &str) -> Option<gdk::Texture> {
    let path = cache_path(url);
    let cached = {
        let path = path.clone();
        gio::spawn_blocking(move || {
            let bytes = std::fs::read(&path).ok()?;
            gdk::Texture::from_bytes(&glib::Bytes::from_owned(bytes)).ok()
        })
        .await
        .ok()
        .flatten()
    };
    if cached.is_some() {
        return cached;
    }
    let message = soup::Message::new("GET", url).ok()?;
    let session = CACHE.with_borrow(|c| c.session.clone());
    let bytes = session
        .send_and_read_future(&message, glib::Priority::LOW)
        .await
        .ok()?;
    if message.status() != soup::Status::Ok {
        return None;
    }
    gio::spawn_blocking(move || {
        let texture = gdk::Texture::from_bytes(&bytes).ok()?;
        if let Some(dir) = path.parent() {
            let _ = std::fs::create_dir_all(dir);
            let tmp = path.with_extension("part");
            if std::fs::write(&tmp, &bytes).is_ok() {
                let _ = std::fs::rename(&tmp, &path);
            }
        }
        Some(texture)
    })
    .await
    .ok()
    .flatten()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn fills_apple_templates_with_bucketed_sizes() {
        assert_eq!(
            resolve("https://x/a/{w}x{h}bb.{f}", 90),
            "https://x/a/128x128bb.jpg"
        );
        assert_eq!(bucket(1), 64);
        assert_eq!(bucket(4000), 1024);
    }
}
