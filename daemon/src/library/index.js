const { EventEmitter } = require("node:events");
const { LibraryDb } = require("./db");
const { LibrarySync } = require("./sync");
const { parseUri } = require("../core/uri");
const { RpcError, codes } = require("../core/errors");

const FAVOURITE_KINDS = new Set(["song", "library-song", "album", "library-album"]);

class MirrorLibrary extends EventEmitter {
  constructor({ db = new LibraryDb(), live, write, log = () => {}, now = Date.now, delay }) {
    super();
    this.db = db;
    this.live = live;
    this.write = write;
    this.log = log;
    this.sync = new LibrarySync({ db, get: (path, query) => live.get(path, query), log, now, delay });
    this.sync.on("changed", (e) => this.emit("changed", { ...e, status: this.sync.status() }));
    this.sync.on("status", (status) => this.emit("changed", { kinds: [], status }));
  }

  start() {
    this.sync.start();
  }

  stop() {
    this.sync.stop();
  }

  status() {
    return this.sync.status();
  }

  async refresh() {
    this.sync.full();
    return this.sync.status();
  }

  songs(p) {
    return this.db.songs(p);
  }

  albums(p) {
    return this.db.albums(p);
  }

  artists(p) {
    return this.db.artists(p);
  }

  playlists(p) {
    return this.db.playlists(p);
  }

  async search({ term, limit = 25 }) {
    return this.db.search(term, limit);
  }

  async album({ id }) {
    return this.db.album(id) ?? this.live.album({ id });
  }

  async artist({ id }) {
    return this.db.artist(id) ?? this.live.artist({ id });
  }

  playlist(p) {
    return this.live.playlist(p);
  }

  annotateAlbum(detail) {
    const local = detail.album.catalog_id ? this.db.albumByCatalog(detail.album.catalog_id) : null;
    const songs = this.db.songsByCatalog(detail.tracks.map((t) => t.catalog_id).filter(Boolean));
    return {
      album: { ...detail.album, favourite: local?.favourite ?? detail.album.favourite, library_id: local?.library_id ?? null },
      tracks: detail.tracks.map((t) => {
        const s = songs.get(t.catalog_id);
        return s ? { ...t, library_id: s.library_id, favourite: s.favourite } : t;
      }),
    };
  }

  catalogSongs(ids) {
    return this.db.songsByCatalog(ids);
  }

  async expand(parsed) {
    const missing = parsed.filter((p) => (p.kind === "library-song" ? !this.db.song(p.id) : !this.db.album(p.id)));
    const live = missing.length ? await this.live.expand(missing) : [];
    let li = 0;
    return parsed.map((p) => {
      const local = p.kind === "library-song" ? this.db.song(p.id) : this.db.album(p.id)?.tracks;
      if (local) return p.kind === "library-song" ? [local] : local;
      return live[li++];
    });
  }

  catalogTarget(uri) {
    const { kind, id } = parseUri(uri, FAVOURITE_KINDS);
    if (kind === "song" || kind === "album") return { type: `${kind}s`, id, table: null, libraryId: null };
    const local = kind === "library-song" ? this.db.song(id) : this.db.album(id)?.album;
    const table = kind === "library-song" ? "songs" : "albums";
    if (local?.catalog_id) return { type: table, id: local.catalog_id, table, libraryId: id };
    return { type: `library-${table}`, id, table, libraryId: id };
  }

  async setFavourite({ uri, favourite }) {
    const target = this.catalogTarget(uri);
    try {
      await this.write(favourite ? "POST" : "DELETE", "/v1/me/favorites", { [`ids[${target.type}]`]: target.id });
    } catch (e) {
      if (e.status === 401 || e.status === 403) throw new RpcError(codes.not_authorized, "sign in to Apple Music to change favourites");
      throw new RpcError(codes.upstream, `could not update favourite: ${e.message}`);
    }
    const table = target.table ?? this.findLocal(target);
    if (table) {
      const ids = target.libraryId ? [target.libraryId] : this.db.idsForCatalog(table, target.id);
      this.db.setFavourites(table, ids, favourite);
      this.sync.pin(ids, favourite);
      this.emit("changed", { kinds: [table], status: this.sync.status() });
    }
    return { uri, favourite };
  }

  findLocal(target) {
    const table = target.type === "songs" ? "songs" : target.type === "albums" ? "albums" : null;
    return table && this.db.idsForCatalog(table, target.id).length ? table : null;
  }
}

module.exports = { MirrorLibrary };
