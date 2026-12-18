const { EventEmitter } = require("node:events");
const { LibraryDb } = require("./db");
const { LibrarySync } = require("./sync");
const { parseUri } = require("../core/uri");
const { RpcError, codes } = require("../core/errors");
const { sleep } = require("../core/util");

const FAVOURITE_KINDS = new Set(["song", "library-song", "album", "library-album", "artist", "library-artist"]);
const PIN_KINDS = new Set(["library-album", "library-artist", "library-playlist"]);
const PIN_LIMIT = 6;
const PINS_FRESH_MS = 60_000;
const LIBRARY_KINDS = new Set(["song", "library-song", "album", "library-album"]);
const PENDING_MS = 5 * 60_000;
const RESYNC_DELAY_MS = 5_000;
const ADD_RETRY_MS = [2_000, 3_000, 5_000, 10_000, 15_000, 30_000, 60_000, 60_000, 60_000];
const PLAYLIST_FRESH_MS = 60_000;
const LOOKUP_TRIES = 4;
const LOOKUP_WAIT_MS = 1_500;
const RELATED_KINDS = ["songs", "albums", "artists"];
const related = (type) => RELATED_KINDS.filter((k) => k !== type);

class MirrorLibrary extends EventEmitter {
  constructor({ db = new LibraryDb(), live, write, log = () => {}, now = Date.now, delay, resyncDelay = RESYNC_DELAY_MS }) {
    super();
    this.db = db;
    this.live = live;
    this.write = write;
    this.log = log;
    this.now = now;
    this.resyncDelay = resyncDelay;
    this.wait = delay ?? sleep;
    this.pending = new Map();
    this.sync = new LibrarySync({ db, get: (path, query) => live.get(path, query), log, now, delay });
    this.sync.on("changed", (e) => this.emit("changed", { ...e, status: this.sync.status() }));
    this.sync.on("status", (status) => this.emit("changed", { kinds: [], status }));
  }

  start() {
    this.sync.start();
  }

  stop() {
    this.sync.stop();
    clearTimeout(this.resyncTimer);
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

  async playlist({ id }) {
    const cached = this.db.cachedPlaylist(id);
    if (!cached) return this.fetchPlaylist(id);
    if (this.now() - cached.fetchedAt >= PLAYLIST_FRESH_MS) {
      this.refreshing ??= new Map();
      if (!this.refreshing.has(id)) {
        const job = this.fetchPlaylist(id, cached.detail)
          .catch((e) => this.log("playlist refresh failed:", e.message))
          .finally(() => this.refreshing.delete(id));
        this.refreshing.set(id, job);
      }
    }
    return cached.detail;
  }

  async fetchPlaylist(id, previous = null) {
    let detail;
    try {
      detail = await this.live.playlist({ id });
    } catch (e) {
      if (e.code === codes.not_found) this.db.uncachePlaylist(id);
      throw e;
    }
    this.db.cachePlaylist(id, detail, this.now());
    if (previous && JSON.stringify(previous) !== JSON.stringify(detail)) this.changed(["playlists"]);
    return detail;
  }

  async pins() {
    const cached = this.pinned;
    if (!cached) return this.fetchPins();
    if (this.now() - cached.fetchedAt >= PINS_FRESH_MS && !this.refreshingPins)
      this.refreshingPins = this.fetchPins()
        .catch((e) => this.log("pins refresh failed:", e.message))
        .finally(() => (this.refreshingPins = null));
    return { items: cached.items, limit: PIN_LIMIT };
  }

  async fetchPins() {
    const items = await this.live.pins();
    const previous = this.pinned?.items;
    this.pinned = { items, fetchedAt: this.now() };
    if (previous && JSON.stringify(previous) !== JSON.stringify(items)) this.changed(["pins"]);
    return { items, limit: PIN_LIMIT };
  }

  async setPinned({ uri, pinned }) {
    const { id } = parseUri(uri, PIN_KINDS);
    const path = `/v1/me/library/pins/${encodeURIComponent(id)}`;
    try {
      await this.write(pinned ? "POST" : "DELETE", path, {});
    } catch (e) {
      if (e.status === 401 || e.status === 403) throw new RpcError(codes.not_authorized, "sign in to Apple Music to change pins");
      if (/limit/i.test(`${e.message} ${e.body ?? ""}`))
        throw new RpcError(codes.upstream, `Apple Music allows ${PIN_LIMIT} pinned items; unpin one first`);
      throw new RpcError(codes.upstream, `could not ${pinned ? "pin" : "unpin"}: ${e.message}`);
    }
    this.pinned = null;
    await this.fetchPins().catch((e) => this.log("pins refresh failed:", e.message));
    this.changed(["pins"]);
    return { uri, pinned };
  }

  pendingInLibrary(catalogId) {
    const p = catalogId && this.pending.get(catalogId);
    if (!p) return undefined;
    if (p.until < this.now()) {
      this.pending.delete(catalogId);
      return undefined;
    }
    return p.inLibrary;
  }

  annotateSong(song) {
    if (!song) return song;
    const local = song.library_id ? this.db.row("songs", song.library_id) : null;
    const match = local ?? (song.catalog_id ? this.db.byCatalog("songs", song.catalog_id) : null);
    const pending = this.pendingInLibrary(song.catalog_id);
    return {
      ...song,
      library_id: match?.library_id ?? (pending === false ? null : song.library_id),
      favourite: match?.favourite ?? song.favourite,
      in_library: pending ?? (this.db.getMeta("synced_at") ? match != null : (song.in_library ?? null)),
    };
  }

  annotateAlbumInfo(album) {
    const local = album.library_id
      ? this.db.row("albums", album.library_id)
      : album.catalog_id
        ? this.db.byCatalog("albums", album.catalog_id)
        : null;
    const pending = this.pendingInLibrary(album.catalog_id);
    return {
      ...album,
      library_id: local?.library_id ?? album.library_id ?? null,
      favourite: local?.favourite ?? album.favourite,
      in_library: pending ?? local != null,
    };
  }

  annotateArtistInfo(artist) {
    const local = artist.library_id
      ? this.db.row("artists", artist.library_id)
      : artist.catalog_id
        ? this.db.byCatalog("artists", artist.catalog_id)
        : null;
    return { ...artist, favourite: local?.favourite ?? artist.favourite };
  }

  annotateAlbum(detail) {
    return { album: this.annotateAlbumInfo(detail.album), tracks: detail.tracks.map((t) => this.annotateSong(t)) };
  }

  annotateArtist(detail) {
    return {
      artist: this.annotateArtistInfo(detail.artist),
      albums: detail.albums.map((a) => this.annotateAlbumInfo(a)),
      top_songs: detail.top_songs?.map((s) => this.annotateSong(s)),
      essential_albums: detail.essential_albums?.map((a) => this.annotateAlbumInfo(a)),
    };
  }

  annotateResults(r) {
    return {
      songs: r.songs.map((s) => this.annotateSong(s)),
      albums: r.albums.map((a) => this.annotateAlbumInfo(a)),
      artists: r.artists.map((a) => this.annotateArtistInfo(a)),
    };
  }

  catalogSongs(ids) {
    return this.db.songsByCatalog(ids);
  }

  async expand(parsed) {
    const playlists = await Promise.all(
      parsed.map((p) => (p.kind === "library-playlist" ? this.playlist({ id: p.id }).then((d) => d.tracks) : null)),
    );
    const local = parsed.map((p, i) => {
      if (playlists[i]) return playlists[i];
      if (p.kind !== "library-song") return this.db.album(p.id)?.tracks ?? null;
      const song = this.db.row("songs", p.id);
      return song ? [song] : null;
    });
    const missing = parsed.filter((_, i) => !local[i]);
    const live = missing.length ? await this.live.expand(missing) : [];
    let li = 0;
    return local.map((tracks) => tracks ?? live[li++]);
  }

  target(uri, kinds) {
    const { kind, id, library } = parseUri(uri, kinds);
    const type = `${kind.replace("library-", "")}s`;
    if (library) {
      const local = this.db.row(type, id);
      return { type, catalogId: local?.catalog_id ?? null, libraryIds: [id] };
    }
    return { type, catalogId: id, libraryIds: this.db.idsForCatalog(type, id) };
  }

  async send(method, path, query, action) {
    try {
      await this.write(method, path, query);
    } catch (e) {
      if (e.status === 401 || e.status === 403) throw new RpcError(codes.not_authorized, `sign in to Apple Music to ${action}`);
      throw new RpcError(codes.upstream, `could not ${action}: ${e.message}`);
    }
  }

  changed(kinds) {
    this.emit("changed", { kinds, status: this.sync.status() });
  }

  resyncSoon(type) {
    clearTimeout(this.resyncTimer);
    this.resyncTimer = setTimeout(() => this.sync.affected([type], related(type)), this.resyncDelay);
    this.resyncTimer.unref?.();
  }

  async appeared(type, catalogId) {
    const query = { sort: "-dateAdded", limit: 25, ...(type === "albums" ? { include: "catalog" } : {}) };
    const catalogOf = (i) => (type === "songs" ? i.attributes?.playParams?.catalogId : i.relationships?.catalog?.data?.[0]?.id);
    const body = await this.live.get(`/v1/me/library/${type}`, query);
    return (body?.data ?? []).some((i) => catalogOf(i) === catalogId);
  }

  async resyncAdded(type, catalogId) {
    for (const wait of ADD_RETRY_MS) {
      await this.wait(wait);
      if (this.pendingInLibrary(catalogId) !== true) return;
      try {
        if (await this.appeared(type, catalogId)) {
          await this.sync.affected([type], related(type));
          if (this.db.byCatalog(type, catalogId)) return;
        }
      } catch (e) {
        this.log("waiting for the added item failed:", e.message);
      }
    }
    this.log(`${catalogId} did not reach the library after adding; the next library check will look again`);
    this.sync.quick();
  }

  async setFavourite({ uri, favourite }) {
    const t = this.target(uri, FAVOURITE_KINDS);
    const [type, id] = t.catalogId ? [t.type, t.catalogId] : [`library-${t.type}`, t.libraryIds[0]];
    await this.send(favourite ? "POST" : "DELETE", "/v1/me/favorites", { [`ids[${type}]`]: id }, "change favourites");
    if (t.libraryIds.length) {
      this.db.setFavourites(t.type, t.libraryIds, favourite);
      this.sync.pin(t.libraryIds, favourite);
      this.changed([t.type]);
    }
    return { uri, favourite };
  }

  async recentLibraryIds(type, catalogId) {
    const query = { sort: "-dateAdded", limit: 25, ...(type === "albums" ? { include: "catalog" } : {}) };
    const catalogOf = (i) => (type === "songs" ? i.attributes?.playParams?.catalogId : i.relationships?.catalog?.data?.[0]?.id);
    for (let attempt = 0; attempt < LOOKUP_TRIES; attempt++) {
      const body = await this.live.get(`/v1/me/library/${type}`, query);
      const ids = (body?.data ?? []).filter((i) => catalogOf(i) === catalogId).map((i) => i.id);
      if (ids.length) return ids;
      if (this.pendingInLibrary(catalogId) !== true) return [];
      await this.wait(LOOKUP_WAIT_MS);
    }
    throw new RpcError(codes.upstream, "Apple Music has not finished adding it yet; try again in a moment");
  }

  async setInLibrary({ uri, in_library }) {
    const t = this.target(uri, LIBRARY_KINDS);
    if (!in_library && !t.libraryIds.length && t.catalogId) t.libraryIds = await this.recentLibraryIds(t.type, t.catalogId);
    if (in_library) {
      if (!t.catalogId) return { uri, in_library: t.libraryIds.length > 0 };
      await this.send("POST", "/v1/me/library", { [`ids[${t.type}]`]: t.catalogId }, "add to the library");
      this.sync.unpinRemoved(t.catalogId);
    } else {
      for (const id of t.libraryIds)
        await this.send("DELETE", `/v1/me/library/${t.type}/${encodeURIComponent(id)}`, {}, "remove from the library");
      this.db.remove(t.type, t.libraryIds);
      this.sync.pinRemoved(t.libraryIds, t.catalogId);
    }
    if (t.catalogId) this.pending.set(t.catalogId, { inLibrary: in_library, until: this.now() + PENDING_MS });
    this.changed(t.type === "albums" ? ["albums", "songs"] : ["songs"]);
    if (in_library && t.catalogId) this.resyncAdded(t.type, t.catalogId).catch((e) => this.log("resync failed:", e.message));
    else this.resyncSoon(t.type);
    return { uri, in_library };
  }
}

module.exports = { MirrorLibrary };
