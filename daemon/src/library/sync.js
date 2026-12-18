const { EventEmitter } = require("node:events");
const { createHash } = require("node:crypto");
const { codes } = require("../core/errors");
const { sleep, listAll } = require("../core/util");
const { songRecord, albumRecord, artistRecord, playlistRecord, unsignedArtwork } = require("../apple/library-map");

const PAGE = 100;
const CONCURRENCY = 4;
const RETRIES = 3;
const QUICK_INTERVAL_MS = 15 * 60_000;
const FULL_INTERVAL_MS = 6 * 60 * 60_000;
const TOP = 25;
const KINDS = ["songs", "albums", "artists", "playlists"];
const PIN_MS = 5 * 60_000;
const RESIGN_MS = 12 * 60 * 60_000;
const COOLDOWN_MS = 30 * 60_000;
const MAX_COOLDOWN_MS = FULL_INTERVAL_MS;

const SOURCES = {
  songs: {
    path: "/v1/me/library/songs",
    query: { sort: "-dateAdded", include: "albums,artists", extend: "inFavorites" },
    map: songRecord,
    replace: (db, rows) => db.replaceSongs(rows),
    table: "songs",
    top: true,
  },
  albums: {
    path: "/v1/me/library/albums",
    query: { sort: "-dateAdded", include: "catalog,artists", extend: "inFavorites,dateAdded" },
    map: albumRecord,
    replace: (db, rows) => db.replaceAlbums(rows),
    table: "albums",
    top: true,
  },
  artists: {
    path: "/v1/me/library/artists",
    query: { include: "catalog", extend: "inFavorites" },
    map: artistRecord,
    replace: (db, rows) => db.replaceArtists(rows),
    table: "artists",
  },
  playlists: {
    path: "/v1/me/library/playlists",
    query: {},
    map: playlistRecord,
    replace: (db, rows) => db.replacePlaylists(rows),
    table: "playlists",
  },
};

function topIds(src, items) {
  return items.filter((item, i) => src.map(item, i)).map((item) => item.id);
}

class LibrarySync extends EventEmitter {
  constructor({ db, get, log = () => {}, now = Date.now, delay = sleep, concurrency = CONCURRENCY }) {
    super();
    this.db = db;
    this.get = get;
    this.log = log;
    this.now = now;
    this.delay = delay;
    this.concurrency = concurrency;
    this.state = "idle";
    this.error = null;
    this.running = null;
    this.pinned = new Map();
    this.removed = new Map();
    this.limited = null;
    this.cooldownUntil = 0;
    this.strikes = 0;
  }

  async call(path, query) {
    if (this.limited) throw this.limited;
    try {
      return await this.get(path, query);
    } catch (e) {
      if (e.status === 429) this.limited ??= e;
      throw e;
    }
  }

  pin(ids, favourite) {
    for (const id of ids) this.pinned.set(id, { favourite, until: this.now() + PIN_MS });
  }

  pinRemoved(ids, catalogId) {
    for (const id of ids) this.removed.set(id, { catalogId, until: this.now() + PIN_MS });
  }

  unpinRemoved(catalogId) {
    for (const [id, p] of this.removed) if (p.catalogId === catalogId) this.removed.delete(id);
  }

  isRemoved(id) {
    const p = id && this.removed.get(id);
    if (!p) return false;
    if (p.until < this.now()) {
      this.removed.delete(id);
      return false;
    }
    return true;
  }

  pinnedValue(id) {
    const p = this.pinned.get(id);
    if (!p) return undefined;
    if (p.until < this.now()) {
      this.pinned.delete(id);
      return undefined;
    }
    return p.favourite;
  }

  status() {
    const at = this.db.getMeta("synced_at");
    return {
      state: this.state,
      synced_at: at ? new Date(Number(at)).toISOString() : null,
      error: this.error,
      counts: Object.fromEntries(KINDS.map((k) => [k, this.db.count(SOURCES[k].table)])),
    };
  }

  setState(state, error = null) {
    if (this.state === state && this.error === error) return;
    this.state = state;
    this.error = error;
    this.emit("status", this.status());
  }

  async page(path, query, offset, expectRows) {
    for (let attempt = 0; ; attempt++) {
      const body = await this.call(path, { ...query, offset, limit: PAGE });
      if ((body?.data ?? []).length > 0 || !expectRows || attempt >= RETRIES) return body;
      await this.delay(500 * (attempt + 1));
    }
  }

  async fetchAll(kind) {
    const { path, query, table } = SOURCES[kind];
    const { items, total } = await listAll(
      (offset, counted) => this.page(path, query, offset, offset === 0 ? this.db.count(table) > 0 : counted),
      { size: PAGE, concurrency: this.concurrency },
    );
    if (total != null && total - items.length >= PAGE) throw new Error(`${kind}: got ${items.length} of ${total}`);
    if (total != null && total > 0 && items.length === 0) throw new Error(`${kind}: empty listing`);
    return { items, total: total ?? items.length };
  }

  async syncKind(kind) {
    const src = SOURCES[kind];
    const { items, total } = await this.fetchAll(kind);
    this.db.setMeta(`total:${kind}`, total);
    if (src.top) this.db.setMeta(`top:${kind}`, JSON.stringify(topIds(src, items.slice(0, TOP))));
    const seen = new Set();
    const rows = items
      .map((item, i) => src.map(item, i))
      .filter((row) => row && !seen.has(row.library_id) && seen.add(row.library_id))
      .filter((row) => !this.isRemoved(row.library_id) && !this.isRemoved(row.library_album_id));
    for (const row of rows) {
      const pinned = this.pinnedValue(row.library_id);
      if (pinned !== undefined) row.favourite = pinned;
    }
    const unsigned = rows.map((row) => ({ ...row, artwork_url: unsignedArtwork(row.artwork_url) }));
    const signed = unsigned.some((row, i) => row.artwork_url !== rows[i].artwork_url);
    const resign = signed && this.now() - Number(this.db.getMeta(`written:${kind}`)) >= RESIGN_MS;
    const digest = createHash("sha1").update(JSON.stringify(unsigned)).digest("hex");
    if (digest === this.db.getMeta(`digest:${kind}`) && !resign) return false;
    src.replace(this.db, rows);
    this.db.setMeta(`digest:${kind}`, digest);
    this.db.setMeta(`written:${kind}`, this.now());
    return true;
  }

  schedule(kinds, quick, probe = []) {
    if (!this.running) return this.launch(new Set(kinds), quick, new Set(probe));
    const q = (this.queued ??= { kinds: new Set(), quick: false, probe: new Set(), waiters: [] });
    for (const kind of kinds) q.kinds.add(kind);
    for (const kind of probe) q.probe.add(kind);
    q.quick ||= quick;
    return new Promise((resolve) => q.waiters.push(resolve));
  }

  launch(kinds, quick, probe) {
    this.running = (async () => {
      this.setState("syncing");
      this.limited = null;
      try {
        const changed = await this.pass(kinds, quick, probe);
        this.strikes = 0;
        this.setState("idle");
        if (changed.length) this.emit("changed", { kinds: changed });
        return changed;
      } catch (e) {
        if (this.limited) return this.coolDown(kinds);
        const signedOut = e.code === codes.not_authorized;
        this.log(`library ${kinds.size ? "sync" : "check"} failed:`, e.message);
        this.setState(signedOut ? "signed_out" : "error", signedOut ? null : e.message);
        return [];
      } finally {
        this.running = null;
        const q = this.queued;
        this.queued = null;
        if (q && !q.kinds.size && this.now() < this.cooldownUntil) q.waiters.forEach((w) => w([]));
        else if (q) this.launch(q.kinds, q.quick, q.probe).then((changed) => q.waiters.forEach((w) => w(changed)));
      }
    })();
    return this.running;
  }

  coolDown(kinds) {
    const wait = Math.min(MAX_COOLDOWN_MS, Math.max(this.limited.retryAfter ?? 0, COOLDOWN_MS * 2 ** this.strikes++));
    this.cooldownUntil = this.now() + wait;
    const until = new Date(this.cooldownUntil).toISOString();
    this.log(`library ${kinds.size ? "sync" : "check"} rate limited, pausing syncs until ${until}`);
    this.setState("error", `rate limited by Apple Music until ${until}`);
    return [];
  }

  async pass(kinds, quick, probe) {
    const changed = [];
    for (const kind of KINDS) {
      if (kinds.has(kind)) {
        if (await this.syncKind(kind)) changed.push(kind);
      } else if ((quick || probe.has(kind)) && (await this.stale(kind)) && (await this.syncKind(kind))) changed.push(kind);
    }
    if (quick)
      for (const kind of ["albums", "songs", "artists"])
        if (!changed.includes(kind) && (await this.favourites(kind))) changed.push(kind);
    this.db.setMeta("synced_at", this.now());
    if (KINDS.every((kind) => kinds.has(kind))) this.db.setMeta("full_at", this.now());
    if (kinds.size) {
      this.log("library synced", JSON.stringify(this.status().counts), changed.length ? `changed ${changed}` : "unchanged");
    }
    return changed;
  }

  full(kinds = KINDS) {
    return this.schedule(kinds, false);
  }

  affected(kinds, probe) {
    return this.schedule(kinds, false, probe);
  }

  async stale(kind) {
    const src = SOURCES[kind];
    const body = await this.call(src.path, { ...src.query, offset: 0, limit: src.top ? TOP : 1 });
    const total = body?.meta?.total ?? null;
    if (total != null && String(total) !== this.db.getMeta(`total:${kind}`)) return true;
    if (!src.top) return false;
    return JSON.stringify(topIds(src, body?.data ?? [])) !== this.db.getMeta(`top:${kind}`);
  }

  async favourites(kind) {
    const src = SOURCES[kind];
    const { items } = await listAll((offset) => this.call(src.path, { "filter[inFavorites]": "true", offset, limit: PAGE }), {
      size: PAGE,
      concurrency: this.concurrency,
    });
    const ids = new Set(items.map((item) => item.id));
    const local = this.db.favouriteIds(src.table);
    const settled = (id) => this.pinnedValue(id) === undefined;
    const added = [...ids].filter((id) => !local.has(id) && settled(id) && this.db.row(src.table, id));
    const removed = [...local].filter((id) => !ids.has(id) && settled(id));
    if (!added.length && !removed.length) return false;
    this.db.setFavourites(src.table, added, true);
    this.db.setFavourites(src.table, removed, false);
    return true;
  }

  quick() {
    return this.schedule([], true);
  }

  tick() {
    if (this.now() < this.cooldownUntil) {
      this.log("library check skipped, rate limited until", new Date(this.cooldownUntil).toISOString());
      return Promise.resolve([]);
    }
    const full = Number(this.db.getMeta("full_at") ?? 0);
    return this.now() - full > FULL_INTERVAL_MS ? this.full() : this.quick();
  }

  start() {
    this.tick();
    this.timer = setInterval(() => this.tick(), QUICK_INTERVAL_MS);
    this.timer.unref?.();
  }

  stop() {
    clearInterval(this.timer);
  }
}

module.exports = { LibrarySync };
