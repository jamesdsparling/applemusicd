use std::cell::RefCell;
use std::collections::{HashMap, VecDeque};
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant, SystemTime};

use gtk::{gdk, gio, glib};
use soup::prelude::*;

const MEMORY_ENTRIES: usize = 400;
const BUCKETS: [u32; 5] = [64, 128, 256, 512, 1024];
const MAX_ACTIVE: usize = 6;
const FAILURE_TTL: Duration = Duration::from_secs(60);
const DISK_MAX_AGE: Duration = Duration::from_secs(30 * 24 * 3600);
const DISK_MAX_BYTES: u64 = 64 * 1024 * 1024;
const PART_MAX_AGE: Duration = Duration::from_secs(3600);

struct Waiter {
    wanted: Box<dyn Fn() -> bool>,
    done: Box<dyn FnOnce(&gdk::Texture)>,
}

#[derive(Default)]
struct Lru {
    textures: HashMap<String, (gdk::Texture, u64)>,
    order: VecDeque<(String, u64)>,
    stamp: u64,
}

impl Lru {
    fn touch(&mut self, url: &str) -> u64 {
        self.stamp += 1;
        self.order.push_back((url.to_string(), self.stamp));
        if self.order.len() > MEMORY_ENTRIES * 4 {
            let textures = &self.textures;
            self.order
                .retain(|(u, stamp)| textures.get(u).is_some_and(|(_, s)| s == stamp));
        }
        self.stamp
    }

    fn get(&mut self, url: &str) -> Option<gdk::Texture> {
        if !self.textures.contains_key(url) {
            return None;
        }
        let stamp = self.touch(url);
        let entry = self.textures.get_mut(url)?;
        entry.1 = stamp;
        Some(entry.0.clone())
    }

    fn insert(&mut self, url: String, texture: gdk::Texture) {
        let stamp = self.touch(&url);
        self.textures.insert(url, (texture, stamp));
        while self.textures.len() > MEMORY_ENTRIES {
            let Some((old, stamp)) = self.order.pop_front() else {
                break;
            };
            if self.textures.get(&old).is_some_and(|(_, s)| *s == stamp) {
                self.textures.remove(&old);
            }
        }
    }
}

struct Cache {
    session: soup::Session,
    lru: Lru,
    failed: HashMap<String, Instant>,
    pending: HashMap<String, Vec<Waiter>>,
    waiting: VecDeque<String>,
    active: usize,
}

impl Cache {
    fn recently_failed(&mut self, url: &str) -> bool {
        match self.failed.get(url) {
            Some(at) if at.elapsed() < FAILURE_TTL => true,
            Some(_) => {
                self.failed.remove(url);
                false
            }
            None => false,
        }
    }

    fn fail(&mut self, url: String) {
        if self.failed.len() >= MEMORY_ENTRIES {
            self.failed.retain(|_, at| at.elapsed() < FAILURE_TTL);
        }
        self.failed.insert(url, Instant::now());
    }

    fn next_wanted(&mut self) -> Option<String> {
        while let Some(url) = self.waiting.pop_front() {
            let waiters = self.pending.entry(url.clone()).or_default();
            waiters.retain(|w| (w.wanted)());
            if !waiters.is_empty() {
                return Some(url);
            }
            self.pending.remove(&url);
        }
        None
    }
}

thread_local! {
    static CACHE: RefCell<Cache> = RefCell::new(Cache {
        session: soup::Session::builder()
            .user_agent(concat!("applemusic-gtk/", env!("CARGO_PKG_VERSION")))
            .build(),
        lru: Lru::default(),
        failed: HashMap::new(),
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

fn cache_key(url: &str) -> &str {
    let Some(rest) = url.strip_prefix("https://") else {
        return url;
    };
    let host = rest.split(['/', '?']).next().unwrap_or_default();
    if !host.ends_with(".blobstore.apple.com") {
        return url;
    }
    url.split_once('?').map_or(url, |(base, _)| base)
}

fn cache_path(url: &str) -> PathBuf {
    let hash = glib::compute_checksum_for_string(glib::ChecksumType::Sha256, cache_key(url))
        .map(|s| s.to_string())
        .unwrap_or_default();
    cache_dir().join(hash)
}

pub fn cached(template: &str, pixels: u32) -> Option<gdk::Texture> {
    let url = resolve(template, pixels);
    CACHE.with_borrow_mut(|c| c.lru.get(cache_key(&url)))
}

pub fn load(
    template: &str,
    pixels: u32,
    wanted: impl Fn() -> bool + 'static,
    done: impl FnOnce(&gdk::Texture) + 'static,
) {
    let url = resolve(template, pixels);
    if let Some(texture) = CACHE.with_borrow_mut(|c| c.lru.get(cache_key(&url))) {
        done(&texture);
        return;
    }
    let first = CACHE.with_borrow_mut(|c| {
        if c.recently_failed(&url) {
            return false;
        }
        let waiting = c.pending.entry(url.clone()).or_default();
        waiting.push(Waiter {
            wanted: Box::new(wanted),
            done: Box::new(done),
        });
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
            let url = c.next_wanted()?;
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
        match &texture {
            Some(t) => c.lru.insert(cache_key(&url).to_string(), t.clone()),
            None => c.fail(url.clone()),
        }
        c.pending.remove(&url).unwrap_or_default()
    });
    if let Some(t) = texture {
        for w in waiting {
            (w.done)(&t);
        }
    }
}

pub fn prune_disk_cache() {
    gio::spawn_blocking(|| {
        prune(
            &cache_dir(),
            SystemTime::now(),
            DISK_MAX_AGE,
            DISK_MAX_BYTES,
        );
    });
}

fn prune(dir: &Path, now: SystemTime, max_age: Duration, max_bytes: u64) {
    let Ok(entries) = std::fs::read_dir(dir) else {
        return;
    };
    let mut kept = Vec::new();
    for entry in entries.flatten() {
        let path = entry.path();
        let Ok(meta) = entry.metadata() else {
            continue;
        };
        if !meta.is_file() {
            continue;
        }
        let modified = meta.modified().unwrap_or(SystemTime::UNIX_EPOCH);
        let used = meta.accessed().map_or(modified, |a| a.max(modified));
        let age = now.duration_since(used).unwrap_or_default();
        let limit = if path.extension().is_some_and(|e| e == "part") {
            PART_MAX_AGE
        } else {
            max_age
        };
        if age > limit {
            let _ = std::fs::remove_file(&path);
        } else {
            kept.push((used, meta.len(), path));
        }
    }
    let mut total: u64 = kept.iter().map(|k| k.1).sum();
    kept.sort();
    for (_, len, path) in kept {
        if total <= max_bytes {
            break;
        }
        if std::fs::remove_file(&path).is_ok() {
            total -= len;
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

    #[test]
    fn keys_presigned_blobstore_urls_without_the_signature() {
        let a = "https://store-033.blobstore.apple.com/sq-mq-us-033/x/image?X-Amz-Date=20261022T000000Z&X-Amz-Expires=86400&X-Amz-Signature=aa";
        let b = "https://store-033.blobstore.apple.com/sq-mq-us-033/x/image?X-Amz-Date=20261022T120000Z&X-Amz-Expires=86400&X-Amz-Signature=bb";
        assert_eq!(
            cache_key(a),
            "https://store-033.blobstore.apple.com/sq-mq-us-033/x/image"
        );
        assert_eq!(cache_path(a), cache_path(b));
        let other = "https://store-033.blobstore.apple.com/sq-mq-us-033/y/image?X-Amz-Signature=aa";
        assert_ne!(cache_path(a), cache_path(other));
        let catalog = "https://is1-ssl.mzstatic.com/image/thumb/a/128x128bb.jpg?v=1";
        assert_eq!(cache_key(catalog), catalog);
        let lookalike = "https://example.com/x.blobstore.apple.com/image?sig=1";
        assert_eq!(cache_key(lookalike), lookalike);
    }

    #[test]
    fn prune_removes_old_stale_part_and_oversize_files() {
        let dir = std::env::temp_dir().join(format!("amgtk-prune-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        for name in ["a", "b", "c", "d.part"] {
            std::fs::write(dir.join(name), [0u8; 10]).unwrap();
        }
        let now = SystemTime::now();
        prune(&dir, now, Duration::from_secs(100), 20);
        let left = std::fs::read_dir(&dir).unwrap().count();
        assert_eq!(left, 2);
        prune(
            &dir,
            now + Duration::from_secs(4000),
            Duration::from_secs(100),
            20,
        );
        assert_eq!(std::fs::read_dir(&dir).unwrap().count(), 0);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn lru_keeps_recently_used_textures() {
        let texture: gdk::Texture = gdk::MemoryTexture::new(
            1,
            1,
            gdk::MemoryFormat::R8g8b8a8,
            &glib::Bytes::from_static(&[0, 0, 0, 0]),
            4,
        )
        .upcast();
        let mut lru = Lru::default();
        for i in 0..MEMORY_ENTRIES {
            lru.insert(i.to_string(), texture.clone());
        }
        for _ in 0..MEMORY_ENTRIES * 5 {
            assert!(lru.get("0").is_some());
        }
        assert!(lru.order.len() <= MEMORY_ENTRIES * 4);
        lru.insert("new".into(), texture.clone());
        assert!(lru.get("0").is_some());
        assert!(lru.get("1").is_none());
        assert_eq!(lru.textures.len(), MEMORY_ENTRIES);
    }
}
