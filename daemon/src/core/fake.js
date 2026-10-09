const { EventEmitter } = require("node:events");
const { uriOf } = require("./uri");
const { notFound } = require("./errors");

const ALBUM_TRACKS = 3;

const fakeSong = (id, album = null) => ({
  uri: uriOf("song", id),
  catalog_id: id,
  library_id: null,
  title: `Song ${id}`,
  artist: "Fake Artist",
  album: album ? `Fake Album ${album}` : "Fake Album",
  album_uri: uriOf("album", album),
  artist_uri: uriOf("artist", "1"),
  duration_ms: 180000,
  artwork_url: null,
  explicit: id.endsWith("3"),
  track_number: album ? Number(id.slice(-2)) : null,
  disc_number: album ? 1 : null,
  favourite: null,
});

const fakeAlbum = (id, library = false) => ({
  uri: library ? uriOf("library-album", `l.${id}`) : uriOf("album", id),
  catalog_id: id,
  library_id: library ? `l.${id}` : null,
  title: `Fake Album ${id}`,
  artist: "Fake Artist",
  artist_uri: library ? uriOf("library-artist", "r.1") : uriOf("artist", "1"),
  artwork_url: null,
  release_date: `20${String(id).padStart(2, "0").slice(-2)}-01-01`,
  track_count: ALBUM_TRACKS,
  explicit: false,
  favourite: library ? Number(id) % 3 === 0 : null,
  date_added: library ? `2026-01-${String(id).padStart(2, "0")}T00:00:00Z` : null,
});

const fakeArtist = (id, library = false) => ({
  uri: library ? uriOf("library-artist", `r.${id}`) : uriOf("artist", id),
  catalog_id: id,
  library_id: library ? `r.${id}` : null,
  name: library ? `Fake Artist ${id}` : "Fake Artist",
  artwork_url: null,
});

const albumTracks = (id) =>
  Array.from({ length: ALBUM_TRACKS }, (_, i) => fakeSong(`${id}${String(i + 1).padStart(2, "0")}`, id));

const libraryTrack = (song) => ({
  ...song,
  library_id: `i.${song.catalog_id}`,
  album_uri: song.album_uri?.replace("am:album:", "am:library-album:l."),
  artist_uri: uriOf("library-artist", "r.1"),
});

const fakeCatalog = {
  async expand(parsed) {
    return parsed.map(({ kind, id }) => {
      if (id === "0") throw notFound(`no catalog ${kind} ${id}`);
      return kind === "album" ? albumTracks(id) : [fakeSong(id)];
    });
  },

  async search({ term, limit = 10 }) {
    if (term === "nothing") return { songs: [], albums: [], artists: [] };
    const n = Math.min(limit, 5);
    const ids = Array.from({ length: n }, (_, i) => String(i + 1));
    return {
      songs: ids.map((id) => ({ ...fakeSong(id), title: `${term} ${id}` })),
      albums: ids.slice(0, 3).map((id) => fakeAlbum(id)),
      artists: [fakeArtist("1")],
    };
  },

  async album({ id }) {
    if (id === "0") throw notFound(`no catalog album ${id}`);
    return { album: fakeAlbum(id), tracks: albumTracks(id) };
  },

  async artist({ id }) {
    if (id === "0") throw notFound(`no catalog artist ${id}`);
    return { artist: fakeArtist(id), albums: ["3", "2", "1"].map((a) => fakeAlbum(a)) };
  },
};

const fakeLibrary = {
  page(all, { offset = 0, limit = 50 }) {
    const items = all.slice(offset, offset + limit);
    return { items, next: offset + limit < all.length ? offset + limit : null, total: all.length };
  },
  async albums(p) {
    return this.page(Array.from({ length: 30 }, (_, i) => fakeAlbum(String(i + 1), true)), p);
  },
  async artists(p) {
    return this.page(Array.from({ length: 12 }, (_, i) => fakeArtist(String(i + 1), true)), p);
  },
  async playlists(p) {
    return this.page(
      Array.from({ length: 4 }, (_, i) => ({
        uri: uriOf("library-playlist", `p.${i + 1}`),
        id: `p.${i + 1}`,
        name: `Fake Playlist ${i + 1}`,
        description: i === 0 ? "The first one" : null,
        artwork_url: null,
      })),
      p,
    );
  },
  async album({ id }) {
    const n = /^l\.(\d+)$/.exec(id)?.[1];
    if (!n || n === "0") throw notFound(`no library album ${id}`);
    return { album: fakeAlbum(n, true), tracks: albumTracks(n).slice(0, 2).map(libraryTrack) };
  },
  async artist({ id }) {
    const n = /^r\.(\d+)$/.exec(id)?.[1];
    if (!n) throw notFound(`no library artist ${id}`);
    return { artist: fakeArtist(n, true), albums: ["2", "1"].map((a) => fakeAlbum(a, true)) };
  },
  async playlist({ id }) {
    const n = /^p\.(\d+)$/.exec(id)?.[1];
    if (!n || Number(n) > 4) throw notFound(`no library playlist ${id}`);
    return {
      playlist: { uri: uriOf("library-playlist", id), id, name: `Fake Playlist ${n}`, description: null, artwork_url: null },
      tracks: Array.from({ length: 5 }, (_, i) => libraryTrack(fakeSong(`${n}${i}`))),
    };
  },
  async expand(parsed) {
    const out = [];
    for (const { kind, id } of parsed) {
      if (kind === "library-album") out.push((await this.album({ id })).tracks);
      else {
        if (!/^i\.\d+$/.test(id)) throw notFound(`not in the library: ${id}`);
        const song = libraryTrack(fakeSong(id.slice(2)));
        out.push([{ ...song, uri: uriOf("library-song", id), catalog_id: null }]);
      }
    }
    return out;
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

const fakeResolver = require("./resolve").combinedResolver({ catalog: fakeCatalog, library: fakeLibrary });

module.exports = { FakeEngine, fakeResolver, fakeLibrary, fakeCatalog };
