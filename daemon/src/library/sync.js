const { EventEmitter } = require("node:events");
const { createHash } = require("node:crypto");
const { codes } = require("../core/errors");

const PAGE = 100;
const CONCURRENCY = 4;
const RETRIES = 3;
const QUICK_INTERVAL_MS = 15 * 60_000;
const FULL_INTERVAL_MS = 6 * 60 * 60_000;
const TOP = 25;
const KINDS = ["songs", "albums", "artists", "playlists"];
const PIN_MS = 5 * 60_000;

const rel = (item, name) => item.relationships?.[name]?.data?.[0] ?? null;
const bool = (v) => (typeof v === "boolean" ? v : null);

function songRecord(item, rank) {
  const a = item.attributes ?? {};
  const catalogId = a.playParams?.catalogId ?? null;
  if (!a.playParams) return null;
  return {
    library_id: item.id,
    catalog_id: catalogId,
    title: a.name ?? item.id,
    artist: a.artistName ?? "",
    album: a.albumName ?? null,
    library_album_id: rel(item, "albums")?.id ?? null,
    library_artist_id: rel(item, "artists")?.id ?? null,
    duration_ms: a.durationInMillis ?? null,
    artwork_url: a.artwork?.url ?? null,
    explicit: a.contentRating === "explicit",
    track_number: a.trackNumber ?? null,
    disc_number: a.discNumber ?? null,
    favourite: bool(a.inFavorites),
    added_rank: rank,
  };
}

function albumRecord(item) {
  const a = item.attributes ?? {};
  const catalog = rel(item, "catalog");
  return {
    library_id: item.id,
    catalog_id: catalog?.id ?? null,
    title: a.name ?? item.id,
    artist: a.artistName ?? "",
    library_artist_id: rel(item, "artists")?.id ?? null,
    artwork_url: a.artwork?.url ?? null,
    release_date: a.releaseDate ?? null,
    track_count: a.trackCount ?? null,
    explicit: a.contentRating === "explicit",
    favourite: bool(a.inFavorites),
    date_added: a.dateAdded ?? null,
  };
}

function artistRecord(item) {
  const a = item.attributes ?? {};
  const catalog = rel(item, "catalog");
  return {
    library_id: item.id,
    catalog_id: catalog?.id ?? null,
    name: a.name ?? catalog?.attributes?.name ?? item.id,
    artwork_url: catalog?.attributes?.artwork?.url ?? null,
    favourite: bool(a.inFavorites),
  };
}

function playlistRecord(item) {
  const a = item.attributes ?? {};
  return {
    library_id: item.id,
    name: a.name ?? item.id,
    description: a.description?.standard ?? a.description?.short ?? null,
    artwork_url: a.artwork?.url ?? null,
  };
}

const SOURCES = {
  songs: {
    path: "/v1/me/library/songs",
    query: { sort: "-dateAdded", include: "albums,artists", extend: "inFavorites" },
    map: songRecord,
    replace: (db, rows) => db.replaceSongs(rows),
    table: "songs",
    order: "added_rank",
  },
  albums: {
    path: "/v1/me/library/albums",
    query: { sort: "-dateAdded", include: "catalog,artists", extend: "inFavorites,dateAdded" },
    map: albumRecord,
    replace: (db, rows) => db.replaceAlbums(rows),
    table: "albums",
    order: "date_added desc",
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

class IncompleteError extends Error {}

const sleep = (ms) => new Promise((r) => setTimeout(r, ms));

async function pool(tasks, n) {
  const results = new Array(tasks.length);
  let next = 0;
  await Promise.all(
    Array.from({ length: Math.min(n, tasks.length) }, async () => {
      while (next < tasks.length) {
        const i = next++;
        results[i] = await tasks[i]();
      }
    }),
  );
  return results;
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
    this.progress = null;
    this.running = null;
    this.pinned = new Map();
    this.removed = new Map();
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
      try {
        const body = await this.get(path, { ...query, offset, limit: PAGE });
        const rows = body?.data ?? [];
        if (rows.length === 0 && expectRows && attempt < RETRIES) {
          await this.delay(500 * (attempt + 1));
          continue;
        }
        return body;
      } catch (e) {
        if (e.code === codes.not_authorized || attempt >= RETRIES) throw e;
        await this.delay(1000 * (attempt + 1));
      }
    }
  }

  async fetchAll(kind) {
    const { path, query, table } = SOURCES[kind];
    const first = await this.page(path, query, 0, this.db.count(table) > 0);
    const total = first?.meta?.total ?? null;
    const pages = [first];
    if (total == null) {
      let body = first;
      for (let offset = PAGE; body?.next; offset += PAGE) {
        body = await this.page(path, query, offset, false);
        pages.push(body);
      }
    } else {
      const offsets = [];
      for (let o = PAGE; o < total; o += PAGE) offsets.push(o);
      const rest = await pool(
        offsets.map((o) => () => this.page(path, query, o, true)),
        this.concurrency,
      );
      pages.push(...rest);
    }
    const items = pages.flatMap((p) => p?.data ?? []);
    if (total != null && total - items.length >= PAGE) throw new IncompleteError(`${kind}: got ${items.length} of ${total}`);
    if (total != null && total > 0 && items.length === 0) throw new IncompleteError(`${kind}: empty listing`);
    return items;
  }

  async syncKind(kind) {
    const src = SOURCES[kind];
    this.progress = kind;
    const items = await this.fetchAll(kind);
    const seen = new Set();
    const rows = items
      .map((item, i) => src.map(item, i))
      .filter((row) => row && !seen.has(row.library_id) && seen.add(row.library_id))
      .filter((row) => !this.isRemoved(row.library_id) && !this.isRemoved(row.library_album_id));
    for (const row of rows) {
      const pinned = this.pinnedValue(row.library_id);
      if (pinned !== undefined) row.favourite = pinned;
    }
    const digest = createHash("sha1").update(JSON.stringify(rows)).digest("hex");
    if (digest === this.db.getMeta(`digest:${kind}`)) return false;
    src.replace(this.db, rows);
    this.db.setMeta(`digest:${kind}`, digest);
    return true;
  }

  schedule(kinds, quick) {
    if (!this.running) return this.launch(new Set(kinds), quick);
    const q = (this.queued ??= { kinds: new Set(), quick: false, waiters: [] });
    for (const kind of kinds) q.kinds.add(kind);
    q.quick ||= quick;
    return new Promise((resolve) => q.waiters.push(resolve));
  }

  launch(kinds, quick) {
    this.running = (async () => {
      this.setState("syncing");
      try {
        const changed = await this.pass(kinds, quick);
        this.setState("idle");
        if (changed.length) this.emit("changed", { kinds: changed });
        return changed;
      } catch (e) {
        const signedOut = e.code === codes.not_authorized;
        this.log(`library ${kinds.size ? "sync" : "check"} failed:`, e.message);
        this.setState(signedOut ? "signed_out" : "error", signedOut ? null : e.message);
        return [];
      } finally {
        this.running = null;
        this.progress = null;
        const q = this.queued;
        this.queued = null;
        if (q) this.launch(q.kinds, q.quick).then((changed) => q.waiters.forEach((w) => w(changed)));
      }
    })();
    return this.running;
  }

  async pass(kinds, quick) {
    const changed = [];
    for (const kind of KINDS) {
      if (kinds.has(kind)) {
        if (await this.syncKind(kind)) changed.push(kind);
      } else if (quick && (await this.stale(kind)) && (await this.syncKind(kind))) changed.push(kind);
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

  async stale(kind) {
    const src = SOURCES[kind];
    const body = await this.get(src.path, { ...src.query, offset: 0, limit: src.order ? TOP : 1 });
    const total = body?.meta?.total ?? null;
    if (total != null && total !== this.db.count(src.table)) return true;
    if (!src.order) return false;
    const remote = (body?.data ?? []).map((i) => i.id);
    const local = this.db.topIds(src.table, src.order, remote.length);
    return remote.some((id, i) => id !== local[i]);
  }

  async favourites(kind) {
    const src = SOURCES[kind];
    const ids = new Set();
    for (let offset = 0; ; offset += PAGE) {
      const body = await this.get(src.path, { "filter[inFavorites]": "true", offset, limit: PAGE });
      for (const item of body?.data ?? []) ids.add(item.id);
      if (!body?.next) break;
    }
    const local = this.db.favouriteIds(src.table);
    const settled = (id) => this.pinnedValue(id) === undefined;
    const added = [...ids].filter((id) => !local.has(id) && settled(id));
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

module.exports = { LibrarySync, KINDS, songRecord, albumRecord, artistRecord, playlistRecord, IncompleteError };
