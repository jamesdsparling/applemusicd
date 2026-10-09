const { EventEmitter } = require("node:events");
const { parseUri, songUri, albumUri } = require("./uri");
const { notFound } = require("./errors");

const ALBUM_TRACKS = 3;

const fakeSong = (id, album = null) => ({
  uri: songUri(id),
  catalog_id: id,
  title: `Song ${id}`,
  artist: "Fake Artist",
  album: album ? `Fake Album ${album}` : "Fake Album",
  album_id: album,
  duration_ms: 180000,
  artwork_url: null,
  explicit: id.endsWith("3"),
  track_number: album ? Number(id.slice(-2)) : null,
  disc_number: album ? 1 : null,
});

const fakeAlbum = (id) => ({
  uri: albumUri(id),
  id,
  title: `Fake Album ${id}`,
  artist: "Fake Artist",
  artist_id: "1",
  artwork_url: null,
  release_date: `20${String(id).padStart(2, "0").slice(-2)}-01-01`,
  track_count: ALBUM_TRACKS,
  explicit: false,
});

const albumTracks = (id) =>
  Array.from({ length: ALBUM_TRACKS }, (_, i) => fakeSong(`${id}${String(i + 1).padStart(2, "0")}`, id));

const toEntry = (s) => ({
  uri: s.uri,
  catalog_id: s.catalog_id,
  title: s.title,
  artist: s.artist,
  album: s.album,
  duration_ms: s.duration_ms,
  artwork_url: s.artwork_url,
  explicit: s.explicit,
});

const fakeResolver = {
  async resolve(uris) {
    return uris.flatMap((uri) => {
      const { kind, id } = parseUri(uri);
      if (id === "0") throw notFound(`no catalog ${kind} ${id}`);
      return kind === "album" ? albumTracks(id).map(toEntry) : [{ ...toEntry(fakeSong(id)), uri }];
    });
  },

  async search({ term, limit = 10 }) {
    if (term === "nothing") return { songs: [], albums: [], artists: [] };
    const n = Math.min(limit, 5);
    const ids = Array.from({ length: n }, (_, i) => String(i + 1));
    return {
      songs: ids.map((id) => ({ ...fakeSong(id), title: `${term} ${id}` })),
      albums: ids.slice(0, 3).map(fakeAlbum),
      artists: [{ id: "1", name: "Fake Artist", artwork_url: null }],
    };
  },

  async album({ id }) {
    if (id === "0") throw notFound(`no catalog album ${id}`);
    return { album: fakeAlbum(id), tracks: albumTracks(id) };
  },

  async artist({ id }) {
    if (id === "0") throw notFound(`no catalog artist ${id}`);
    return { artist: { id, name: "Fake Artist", artwork_url: null }, albums: ["3", "2", "1"].map(fakeAlbum) };
  },
};

const fakeLibrary = {
  page(all, { offset = 0, limit = 50 }) {
    const items = all.slice(offset, offset + limit);
    return { items, next: offset + limit < all.length ? offset + limit : null, total: all.length };
  },
  async albums(p) {
    return this.page(Array.from({ length: 30 }, (_, i) => fakeAlbum(String(i + 1))), p);
  },
  async artists(p) {
    return this.page(
      Array.from({ length: 12 }, (_, i) => ({ id: String(i + 1), name: `Fake Artist ${i + 1}`, artwork_url: null })),
      p,
    );
  },
  async playlists(p) {
    return this.page(
      Array.from({ length: 4 }, (_, i) => ({
        id: `p.${i + 1}`,
        name: `Fake Playlist ${i + 1}`,
        description: i === 0 ? "The first one" : null,
        artwork_url: null,
      })),
      p,
    );
  },
  async playlist({ id }) {
    const n = /^p\.(\d+)$/.exec(id)?.[1];
    if (!n || Number(n) > 4) throw notFound(`no library playlist ${id}`);
    return {
      playlist: { id, name: `Fake Playlist ${n}`, description: null, artwork_url: null },
      tracks: Array.from({ length: 5 }, (_, i) => fakeSong(`${n}${i}`)),
    };
  },
};

class FakeEngine extends EventEmitter {
  constructor({ realtime = false, tickMs = 250, failCatalogIds = [] } = {}) {
    super();
    this.realtime = realtime;
    this.tickMs = tickMs;
    this.failCatalogIds = new Set(failCatalogIds);
    this.calls = [];
    this.loads = [];
    this.item = null;
    this.position = 0;
    this.playing = false;
    this.volume = 1;
    this.timer = null;
  }

  record(...call) {
    this.calls.push(call);
  }

  async load(item, { startMs = 0 } = {}) {
    this.record("load", item.id);
    this.loads.push([item.id, startMs]);
    this.item = item;
    this.position = startMs;
    this.playing = false;
    this.wantPlay = true;
    const id = item.id;
    setImmediate(() => {
      if (this.item?.id !== id || !this.wantPlay) return;
      if (this.failCatalogIds.has(item.catalog_id)) {
        this.emit("error", { item_id: id, message: `fake failure for ${item.catalog_id}` });
        return;
      }
      this.playing = true;
      this.emit("state", { item_id: id, state: "playing", position_ms: startMs, duration_ms: item.duration_ms });
    });
    this.startClock();
  }

  async play() {
    this.record("play");
    this.playing = true;
    this.wantPlay = true;
  }

  async pause() {
    this.record("pause");
    this.playing = false;
    this.wantPlay = false;
  }

  async stop() {
    this.record("stop");
    this.playing = false;
    this.item = null;
    this.stopClock();
  }

  async seek(ms) {
    this.record("seek", ms);
    this.position = ms;
  }

  async setVolume(v) {
    this.record("volume", v);
    this.volume = v;
  }

  finish() {
    if (this.item) this.emit("ended", { item_id: this.item.id });
  }

  startClock() {
    if (!this.realtime || this.timer) return;
    this.timer = setInterval(() => {
      if (!this.playing || !this.item) return;
      this.position += this.tickMs;
      const duration = this.item.duration_ms;
      if (duration != null && this.position >= duration) {
        this.playing = false;
        this.emit("ended", { item_id: this.item.id });
        return;
      }
      this.emit("time", { item_id: this.item.id, position_ms: this.position });
    }, this.tickMs);
    this.timer.unref?.();
  }

  stopClock() {
    clearInterval(this.timer);
    this.timer = null;
  }
}

module.exports = { FakeEngine, fakeResolver, fakeLibrary };
