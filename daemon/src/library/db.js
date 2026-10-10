const { DatabaseSync } = require("node:sqlite");
const { uriOf } = require("../core/uri");

const SCHEMA_VERSION = 3;

const SCHEMA = `
create table if not exists meta(key text primary key, value text);
create table if not exists songs(
  library_id text primary key, catalog_id text, title text not null, artist text not null, album text,
  library_album_id text, library_artist_id text, duration_ms integer, artwork_url text, explicit integer not null,
  track_number integer, disc_number integer, favourite integer, added_rank integer,
  sort_title text, sort_artist text, sort_album text);
create index if not exists songs_album on songs(library_album_id);
create table if not exists albums(
  library_id text primary key, catalog_id text, title text not null, artist text not null, library_artist_id text,
  artwork_url text, release_date text, track_count integer, explicit integer not null, favourite integer,
  date_added text, sort_title text, sort_artist text);
create index if not exists albums_artist on albums(library_artist_id);
create table if not exists artists(
  library_id text primary key, catalog_id text, name text not null, artwork_url text, sort_name text, favourite integer);
create table if not exists playlists(
  library_id text primary key, name text not null, description text, artwork_url text, position integer, sort_name text);
create table if not exists playlist_cache(library_id text primary key, detail text not null, fetched_at integer not null);
create virtual table if not exists search using fts5(
  kind unindexed, ref unindexed, title, artist, album, tokenize = 'unicode61 remove_diacritics 2');
`;

const VIEWS = `
create view if not exists song_rows as
  select s.*,
    (select catalog_id from albums where library_id = s.library_album_id) as album_catalog_id,
    (select catalog_id from artists where library_id = s.library_artist_id) as artist_catalog_id
  from songs s;
`;

const INDEXES = `
create index if not exists songs_catalog on songs(catalog_id);
create index if not exists albums_catalog on albums(catalog_id);
create index if not exists artists_catalog on artists(catalog_id);
create index if not exists songs_order_title on songs(sort_title, sort_artist, library_id);
create index if not exists songs_order_artist on songs(sort_artist, sort_album, disc_number, track_number, library_id);
create index if not exists songs_order_added on songs(added_rank, library_id);
create index if not exists songs_order_added_desc on songs(added_rank desc, library_id);
create index if not exists albums_order_title on albums(sort_title, sort_artist, library_id);
create index if not exists albums_order_artist on albums(sort_artist, release_date, sort_title, library_id);
create index if not exists albums_order_added on albums(date_added, library_id);
create index if not exists albums_order_added_desc on albums(date_added desc, library_id);
create index if not exists artists_order on artists(sort_name, library_id);
`;

function sortKey(s, { article = false } = {}) {
  let k = (s ?? "").normalize("NFKD").replace(/[̀-ͯ]/g, "").toLowerCase().trim();
  k = k.replace(/^[^\p{L}\p{N}]+/u, "");
  if (article) k = k.replace(/^the\s+/, "");
  return k;
}

const fromInt = (v) => (v == null ? null : v === 1);
const int = (v) => (v == null ? null : v ? 1 : 0);

const SONG_ORDER = {
  title: "sort_title, sort_artist, library_id",
  artist: "sort_artist, sort_album, disc_number, track_number, library_id",
  added_newest: "added_rank, library_id",
  added_oldest: "added_rank desc, library_id",
};

const ALBUM_ORDER = {
  title: "sort_title, sort_artist, library_id",
  artist: "sort_artist, release_date, sort_title, library_id",
  added_newest: "date_added desc, library_id",
  added_oldest: "date_added, library_id",
};

function songRow(r) {
  return {
    uri: r.catalog_id ? uriOf("song", r.catalog_id) : uriOf("library-song", r.library_id),
    catalog_id: r.catalog_id,
    library_id: r.library_id,
    title: r.title,
    artist: r.artist,
    album: r.album,
    album_uri: uriOf("library-album", r.library_album_id),
    artist_uri: uriOf("library-artist", r.library_artist_id),
    album_catalog_id: r.album_catalog_id ?? null,
    artist_catalog_id: r.artist_catalog_id ?? null,
    duration_ms: r.duration_ms,
    artwork_url: r.artwork_url,
    explicit: r.explicit === 1,
    track_number: r.track_number,
    disc_number: r.disc_number,
    favourite: fromInt(r.favourite),
    in_library: true,
  };
}

function albumRow(r) {
  return {
    uri: uriOf("library-album", r.library_id),
    catalog_id: r.catalog_id,
    library_id: r.library_id,
    title: r.title,
    artist: r.artist,
    artist_uri: uriOf("library-artist", r.library_artist_id),
    artwork_url: r.artwork_url,
    release_date: r.release_date,
    track_count: r.track_count,
    explicit: r.explicit === 1,
    favourite: fromInt(r.favourite),
    date_added: r.date_added,
    in_library: true,
  };
}

function artistRow(r) {
  return {
    uri: uriOf("library-artist", r.library_id),
    catalog_id: r.catalog_id,
    library_id: r.library_id,
    name: r.name,
    artwork_url: r.artwork_url,
    favourite: fromInt(r.favourite),
  };
}

function playlistRow(r) {
  return {
    uri: uriOf("library-playlist", r.library_id),
    id: r.library_id,
    name: r.name,
    description: r.description,
    artwork_url: r.artwork_url,
  };
}

const ROW = { songs: songRow, albums: albumRow, artists: artistRow };

function ftsQuery(term) {
  const tokens = term
    .normalize("NFKC")
    .split(/[^\p{L}\p{N}]+/u)
    .filter(Boolean)
    .slice(0, 8);
  return tokens.length ? tokens.map((t) => `"${t.replaceAll('"', "")}"*`).join(" ") : null;
}

class LibraryDb {
  constructor(path = ":memory:") {
    this.db = new DatabaseSync(path);
    this.db.exec("pragma journal_mode = wal; pragma synchronous = normal;");
    const version = Number(this.db.prepare("pragma user_version").get().user_version);
    if (version !== SCHEMA_VERSION) {
      this.db.exec(`
        drop table if exists meta; drop table if exists songs; drop table if exists albums;
        drop table if exists artists; drop table if exists playlists; drop table if exists playlist_cache; drop table if exists search;`);
      this.db.exec(SCHEMA);
      this.db.exec(`pragma user_version = ${SCHEMA_VERSION}`);
    }
    this.db.exec(VIEWS);
    this.db.exec(INDEXES);
    this.statements = new Map();
  }

  stmt(sql) {
    let s = this.statements.get(sql);
    if (!s) {
      s = this.db.prepare(sql);
      this.statements.set(sql, s);
    }
    return s;
  }

  close() {
    this.db.close();
  }

  transaction(fn) {
    this.db.exec("begin");
    try {
      const out = fn();
      this.db.exec("commit");
      return out;
    } catch (e) {
      this.db.exec("rollback");
      throw e;
    }
  }

  getMeta(key) {
    return this.stmt("select value from meta where key = ?").get(key)?.value ?? null;
  }

  setMeta(key, value) {
    this.stmt("insert into meta(key, value) values (?, ?) on conflict(key) do update set value = excluded.value").run(key, String(value));
  }

  count(table) {
    return Number(this.stmt(`select count(*) as n from ${table}`).get().n);
  }

  replaceSongs(songs) {
    this.transaction(() => {
      this.db.exec("delete from songs; delete from search where kind = 'song';");
      const ins = this.stmt(`insert into songs values (?,?,?,?,?,?,?,?,?,?,?,?,?,?,?,?,?)`);
      const fts = this.stmt(`insert into search(kind, ref, title, artist, album) values ('song', ?, ?, ?, ?)`);
      for (const s of songs) {
        ins.run(
          s.library_id, s.catalog_id, s.title, s.artist, s.album, s.library_album_id, s.library_artist_id,
          s.duration_ms, s.artwork_url, int(s.explicit) ?? 0, s.track_number, s.disc_number, int(s.favourite),
          s.added_rank, sortKey(s.title), sortKey(s.artist, { article: true }), sortKey(s.album),
        );
        fts.run(s.library_id, s.title, s.artist, s.album ?? "");
      }
    });
  }

  replaceAlbums(albums) {
    this.transaction(() => {
      this.db.exec("delete from albums; delete from search where kind = 'album';");
      const ins = this.stmt(`insert into albums values (?,?,?,?,?,?,?,?,?,?,?,?,?)`);
      const fts = this.stmt(`insert into search(kind, ref, title, artist, album) values ('album', ?, ?, ?, '')`);
      for (const a of albums) {
        ins.run(
          a.library_id, a.catalog_id, a.title, a.artist, a.library_artist_id, a.artwork_url, a.release_date,
          a.track_count, int(a.explicit) ?? 0, int(a.favourite), a.date_added, sortKey(a.title),
          sortKey(a.artist, { article: true }),
        );
        fts.run(a.library_id, a.title, a.artist);
      }
    });
  }

  replaceArtists(artists) {
    this.transaction(() => {
      this.db.exec("delete from artists; delete from search where kind = 'artist';");
      const ins = this.stmt(`insert into artists values (?,?,?,?,?,?)`);
      const fts = this.stmt(`insert into search(kind, ref, title, artist, album) values ('artist', ?, '', ?, '')`);
      for (const a of artists) {
        ins.run(a.library_id, a.catalog_id, a.name, a.artwork_url, sortKey(a.name, { article: true }), int(a.favourite));
        fts.run(a.library_id, a.name);
      }
    });
  }

  replacePlaylists(playlists) {
    this.transaction(() => {
      this.db.exec("delete from playlists");
      const ins = this.stmt(`insert into playlists values (?,?,?,?,?,?)`);
      playlists.forEach((p, i) => ins.run(p.library_id, p.name, p.description, p.artwork_url, i, sortKey(p.name)));
      this.db.exec("delete from playlist_cache where library_id not in (select library_id from playlists)");
    });
  }

  cachedPlaylist(id) {
    const r = this.stmt("select detail, fetched_at from playlist_cache where library_id = ?").get(id);
    return r ? { detail: JSON.parse(r.detail), fetchedAt: Number(r.fetched_at) } : null;
  }

  cachePlaylist(id, detail, fetchedAt) {
    this.stmt(
      "insert into playlist_cache values (?, ?, ?) on conflict(library_id) do update set detail = excluded.detail, fetched_at = excluded.fetched_at",
    ).run(id, JSON.stringify(detail), fetchedAt);
  }

  uncachePlaylist(id) {
    this.stmt("delete from playlist_cache where library_id = ?").run(id);
  }

  setFavourites(table, ids, favourite) {
    const upd = this.stmt(`update ${table} set favourite = ? where library_id = ?`);
    this.transaction(() => {
      for (const id of ids) upd.run(int(favourite), id);
    });
  }

  favouriteIds(table) {
    return new Set(this.stmt(`select library_id from ${table} where favourite = 1`).all().map((r) => r.library_id));
  }

  idsForCatalog(table, catalogId) {
    return this.stmt(`select library_id from ${table} where catalog_id = ?`).all(catalogId).map((r) => r.library_id);
  }

  topIds(table, order, n) {
    return this.stmt(`select library_id from ${table} order by ${order} limit ?`).all(n).map((r) => r.library_id);
  }

  page(table, map, { where = "", args = [], order, offset = 0, limit = 50 }) {
    const filter = where ? `where ${where}` : "";
    const total = Number(this.stmt(`select count(*) as n from ${table} ${filter}`).get(...args).n);
    const rows = this.stmt(`select * from ${table === "songs" ? "song_rows" : table} ${filter} order by ${order} limit ? offset ?`).all(...args, limit, offset);
    return { items: rows.map(map), next: offset + rows.length < total ? offset + rows.length : null, total };
  }

  songs({ offset, limit, sort = "title", favourites_only = false } = {}) {
    return this.page("songs", songRow, {
      where: favourites_only ? "favourite = 1" : "",
      order: SONG_ORDER[sort] ?? SONG_ORDER.title,
      offset,
      limit,
    });
  }

  albums({ offset, limit, sort = "title", favourites_only = false } = {}) {
    return this.page("albums", albumRow, {
      where: favourites_only ? "favourite = 1" : "",
      order: ALBUM_ORDER[sort] ?? ALBUM_ORDER.title,
      offset,
      limit,
    });
  }

  artists({ offset, limit, favourites_only = false } = {}) {
    return this.page("artists", artistRow, {
      where: favourites_only ? "favourite = 1" : "",
      order: "sort_name, library_id",
      offset,
      limit,
    });
  }

  playlists({ offset, limit } = {}) {
    return this.page("playlists", playlistRow, { order: "position", offset, limit });
  }

  songsByCatalog(ids) {
    const out = new Map();
    for (const id of ids) {
      const song = this.byCatalog("songs", id);
      if (song) out.set(id, song);
    }
    return out;
  }

  row(table, id) {
    const r = this.stmt(`select * from ${table} where library_id = ?`).get(id);
    return r ? ROW[table](r) : null;
  }

  byCatalog(table, catalogId) {
    const r = this.stmt(`select * from ${table} where catalog_id = ? limit 1`).get(catalogId);
    return r ? ROW[table](r) : null;
  }

  remove(table, ids) {
    const kind = { songs: "song", albums: "album", artists: "artist" }[table];
    this.transaction(() => {
      for (const id of ids) {
        this.stmt(`delete from ${table} where library_id = ?`).run(id);
        this.stmt("delete from search where kind = ? and ref = ?").run(kind, id);
        if (table === "albums") {
          const songs = this.stmt("select library_id from songs where library_album_id = ?").all(id);
          for (const s of songs) this.stmt("delete from search where kind = 'song' and ref = ?").run(s.library_id);
          this.stmt("delete from songs where library_album_id = ?").run(id);
        }
      }
    });
  }

  album(id) {
    const r = this.stmt("select * from albums where library_id = ?").get(id);
    if (!r) return null;
    const tracks = this.stmt("select * from song_rows where library_album_id = ? order by coalesce(disc_number, 1), track_number, sort_title")
      .all(id)
      .map(songRow);
    return { album: albumRow(r), tracks };
  }

  artist(id) {
    const r = this.stmt("select * from artists where library_id = ?").get(id);
    if (!r) return null;
    const albums = this.stmt("select * from albums where library_artist_id = ? order by release_date desc, sort_title")
      .all(id)
      .map(albumRow);
    const songs = this.stmt(
      "select * from song_rows where library_artist_id = ? order by sort_album, coalesce(disc_number, 1), track_number, sort_title",
    )
      .all(id)
      .map(songRow);
    return { artist: artistRow(r), albums, songs };
  }

  search(term, limit = 25) {
    const q = ftsQuery(term);
    if (!q) return { songs: [], albums: [], artists: [] };
    const hits = (kind, table, map) =>
      this.stmt(
          `select t.* from search s join ${table === "songs" ? "song_rows" : table} t on t.library_id = s.ref
           where search match ? and s.kind = ? order by rank limit ?`,
        )
        .all(q, kind, limit)
        .map(map);
    return { songs: hits("song", "songs", songRow), albums: hits("album", "albums", albumRow), artists: hits("artist", "artists", artistRow) };
  }
}

module.exports = { LibraryDb, sortKey, ftsQuery };
