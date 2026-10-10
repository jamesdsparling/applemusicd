const { EventEmitter } = require("node:events");
const { uriOf } = require("./uri");
const shapes = require("./shapes");
const { fakeAppleLibrary } = require("./fake-apple");
const { notFound } = require("./errors");

const ALBUM_TRACKS = 3;

const fakeSong = (id, album = null) =>
  shapes.song({
    uri: uriOf("song", id),
    catalog_id: id,
    title: `Song ${id}`,
    artist: "Fake Artist",
    album: album ? `Fake Album ${album}` : "Fake Album",
    album_uri: uriOf("album", album),
    artist_uri: uriOf("artist", "1"),
    duration_ms: 180000,
    explicit: id.endsWith("3"),
    track_number: album ? Number(id.slice(-2)) : null,
    disc_number: album ? 1 : null,
  });

const fakeAlbum = (id) =>
  shapes.album({
    uri: uriOf("album", id),
    catalog_id: id,
    title: `Fake Album ${id}`,
    artist: "Fake Artist",
    artist_uri: uriOf("artist", "1"),
    release_date: `20${String(id).padStart(2, "0").slice(-2)}-01-01`,
    track_count: ALBUM_TRACKS,
  });

const fakeArtist = (id) => shapes.artist({ uri: uriOf("artist", id), catalog_id: id, name: "Fake Artist" });

const albumTracks = (id) =>
  Array.from({ length: ALBUM_TRACKS }, (_, i) => fakeSong(`${id}${String(i + 1).padStart(2, "0")}`, id));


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
    return {
      artist: fakeArtist(id),
      albums: ["3", "2", "1"].map((a) => fakeAlbum(a)),
      top_songs: Array.from({ length: 12 }, (_, i) => fakeSong(String(i + 1))),
      essential_albums: ["2", "1"].map((a) => fakeAlbum(a)),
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
    this.next = null;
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

  async setNext(item) {
    this.next = item;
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
    if (!this.item) return;
    const { id } = this.item;
    if (!this.next) {
      this.playing = false;
      this.emit("ended", { item_id: id });
      return;
    }
    this.item = this.next;
    this.next = null;
    this.position = 0;
    this.emit("advanced", { item_id: id, next_id: this.item.id });
  }

  startClock() {
    if (!this.realtime || this.timer) return;
    this.timer = setInterval(() => {
      if (!this.playing || !this.item) return;
      this.position += this.tickMs;
      const duration = this.item.duration_ms;
      if (duration != null && this.position >= duration) {
        this.finish();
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

function fakeServices({ db, now, delay = async () => {} } = {}) {
  const { MirrorLibrary } = require("../library");
  const { LibraryDb } = require("../library/db");
  const { AmpLibrary } = require("../apple/library");
  const { combinedResolver } = require("./resolve");
  const apple = fakeAppleLibrary();
  const live = new AmpLibrary({ client: { api: apple.get } });
  const library = new MirrorLibrary({ db: db ?? new LibraryDb(), live, write: apple.write, now, delay });
  const resolver = combinedResolver({ catalog: fakeCatalog, library });
  return { apple, library, resolver };
}

const fakeResolver = require("./resolve").combinedResolver({ catalog: fakeCatalog, library: null });

module.exports = { FakeEngine, fakeResolver, fakeServices };
