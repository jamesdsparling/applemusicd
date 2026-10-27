const { appleHeaders } = require("./headers");
const { retryDelay, unreachableDelay } = require("./client");
const { uriOf } = require("../core/uri");
const shapes = require("../core/shapes");
const { rel, songFields, albumAttributes } = require("./library-map");
const { Lru } = require("../core/lru");
const { RpcError, codes, notFound } = require("../core/errors");
const { sleep, listAll, trackOrder } = require("../core/util");

const API = "https://api.music.apple.com/v1";
const BATCH = 100;
const ARTIST_ALBUMS_PAGE = 100;
const ARTIST_ALBUMS_MAX = 1000;
const TOP_SONGS_PAGE = 100;
const SONG_CACHE = 5000;
const ALBUM_CACHE = 300;
const SEARCH_CACHE = 100;
const ARTIST_CACHE = 50;
const BRIEF_TTL = 10 * 60_000;

const firstId = (resource, name) => rel(resource, name)?.id ?? null;

function albumIdFromUrl(url) {
  const m = /\/album\/[^/]+\/(\d+)/.exec(url ?? "");
  return m ? m[1] : null;
}

function songInfo(song, { albumId = null, artistId = null } = {}) {
  return shapes.song({
    uri: uriOf("song", song.id),
    catalog_id: song.id,
    album_uri: uriOf("album", firstId(song, "albums") ?? albumId ?? albumIdFromUrl(song.attributes?.url)),
    artist_uri: uriOf("artist", firstId(song, "artists") ?? artistId),
    ...songFields(song),
  });
}

function albumInfo(album) {
  const a = album.attributes ?? {};
  return shapes.album({
    uri: uriOf("album", album.id),
    catalog_id: album.id,
    artist_uri: uriOf("artist", firstId(album, "artists")),
    artwork_url: a.artwork?.url ?? null,
    release_date: a.releaseDate ?? null,
    ...albumAttributes(album),
  });
}

function artistInfo(artist) {
  const a = artist.attributes ?? {};
  return shapes.artist({
    uri: uriOf("artist", artist.id),
    catalog_id: artist.id,
    name: a.name ?? artist.id,
    artwork_url: a.artwork?.url ?? null,
  });
}

const playable = (song) => song.type === "songs" && song.attributes?.playParams != null;

class CatalogResolver {
  constructor({ tokens, storefront, fetch = globalThis.fetch, log = () => {}, delay = sleep, now = Date.now, random = Math.random }) {
    this.tokens = tokens;
    this.delay = delay;
    this.now = now;
    this.random = random;
    this.albumFetches = new Map();
    this.storefront = storefront;
    this.fetch = fetch;
    this.log = log;
    this.songs = new Lru(SONG_CACHE);
    this.albums = new Lru(ALBUM_CACHE);
    this.searches = new Lru(SEARCH_CACHE);
    this.artists = new Lru(ARTIST_CACHE);
  }

  brief(cache, key, load) {
    const hit = cache.get(key);
    if (hit && this.now() - hit.at < BRIEF_TTL) return hit.value;
    const value = load();
    const entry = { at: this.now(), value };
    cache.set(key, entry);
    value.catch(() => {
      entry.at = -Infinity;
    });
    return value;
  }

  async request(path) {
    const url = path.startsWith("/v1/") ? `https://api.music.apple.com${path}` : `${API}/catalog/${await this.storefront()}${path}`;
    let unauthorized = false;
    for (let attempt = 0; ; attempt++) {
      const token = await this.tokens.get();
      let res;
      try {
        res = await this.fetch(url, {
          headers: appleHeaders(url, { Authorization: `Bearer ${token}` }),
          signal: AbortSignal.timeout(15_000),
        });
      } catch (e) {
        const wait = unreachableDelay(attempt, this);
        if (wait == null) throw new RpcError(codes.upstream, `Apple Music API unreachable: ${e.message ?? e}`);
        this.log(`catalog request failed (${e.message ?? e}), retrying in ${wait} ms`);
        await this.delay(wait);
        continue;
      }
      if (res.status === 401 && !unauthorized) {
        unauthorized = true;
        this.log("catalog request unauthorized, refreshing developer token");
        await this.tokens.refresh();
        continue;
      }
      if (res.status === 404) return null;
      const wait = retryDelay(res, attempt, this);
      if (wait != null) {
        if (res.status === 429) this.log(`catalog request rate limited, retrying in ${wait} ms`);
        await this.delay(wait);
        continue;
      }
      if (!res.ok) throw new RpcError(codes.upstream, `Apple Music API returned ${res.status}`);
      return res.json();
    }
  }

  async fetchSongs(ids) {
    for (let i = 0; i < ids.length; i += BATCH) {
      const chunk = ids.slice(i, i + BATCH);
      const body = await this.request(`/songs?ids=${chunk.join(",")}&include=albums,artists`);
      for (const song of body?.data ?? []) this.songs.set(song.id, songInfo(song));
    }
  }

  fetchAlbum(id) {
    const cached = this.albums.get(id);
    if (cached) return Promise.resolve(cached);
    let pending = this.albumFetches.get(id);
    if (!pending) {
      pending = this.loadAlbum(id).finally(() => this.albumFetches.delete(id));
      this.albumFetches.set(id, pending);
    }
    return pending;
  }

  async loadAlbum(id) {
    const body = await this.request(`/albums/${encodeURIComponent(id)}?include=tracks,artists&include[songs]=artists`);
    const album = body?.data?.[0];
    if (!album) throw notFound(`no catalog album ${id}`);
    const info = albumInfo(album);
    const artistId = firstId(album, "artists");
    const tracks = (album.relationships?.tracks?.data ?? [])
      .filter(playable)
      .map((t) => songInfo(t, { albumId: id, artistId }))
      .sort(trackOrder);
    for (const t of tracks) this.songs.set(t.catalog_id, t);
    const entry = { album: info, tracks };
    this.albums.set(id, entry);
    return entry;
  }

  async expand(parsed) {
    const songIds = [...new Set(parsed.filter((p) => p.kind === "song").map((p) => p.id))];
    const missing = songIds.filter((id) => !this.songs.has(id));
    if (missing.length) await this.fetchSongs(missing);
    const unknown = songIds.filter((id) => !this.songs.has(id));
    if (unknown.length) throw notFound(`not in the catalog: ${unknown.join(", ")}`);
    const out = [];
    for (const { kind, id } of parsed) {
      if (kind === "album") out.push((await this.fetchAlbum(id)).tracks);
      else out.push([this.songs.get(id)]);
    }
    return out;
  }

  async search({ term, limit = 10 }) {
    return this.brief(this.searches, JSON.stringify([await this.storefront(), term, limit]), () => this.loadSearch(term, limit));
  }

  async loadSearch(term, limit) {
    const q = new URLSearchParams({
      term,
      types: "songs,albums,artists",
      limit: String(limit),
      "include[songs]": "artists,albums",
      "include[albums]": "artists",
    });
    const body = await this.request(`/search?${q}`);
    const r = body?.results ?? {};
    const songs = (r.songs?.data ?? []).filter(playable).map((s) => songInfo(s));
    for (const s of songs) this.songs.set(s.catalog_id, s);
    return {
      songs,
      albums: (r.albums?.data ?? []).map(albumInfo),
      artists: (r.artists?.data ?? []).map(artistInfo),
    };
  }

  async album({ id }) {
    return this.fetchAlbum(id);
  }

  async artist({ id }) {
    return this.brief(this.artists, JSON.stringify([await this.storefront(), id]), () => this.loadArtist(id));
  }

  async loadArtist(id) {
    const path = `/artists/${encodeURIComponent(id)}`;
    const [body, albumPages, top] = await Promise.all([
      this.request(`${path}?views=essential-albums`),
      listAll((offset) => this.request(`${path}/albums?limit=${ARTIST_ALBUMS_PAGE}&offset=${offset}`), {
        size: ARTIST_ALBUMS_PAGE,
        max: ARTIST_ALBUMS_MAX,
      }),
      listAll((offset) => this.request(`${path}/view/top-songs?limit=${TOP_SONGS_PAGE}&offset=${offset}`), {
        size: TOP_SONGS_PAGE,
      }).catch((e) => {
        this.log(`top songs for artist ${id}: ${e.message}`);
        return { items: [] };
      }),
    ]);
    const artist = body?.data?.[0];
    if (!artist) throw notFound(`no catalog artist ${id}`);
    const albums = albumPages.items.map(albumInfo);
    albums.sort((a, b) => (b.release_date ?? "").localeCompare(a.release_date ?? ""));
    const top_songs = top.items.filter(playable).map((t) => songInfo(t, { artistId: id }));
    const essential_albums = (artist.views?.["essential-albums"]?.data ?? []).map(albumInfo);
    return { artist: artistInfo(artist), albums, top_songs, essential_albums };
  }
}

module.exports = { CatalogResolver };
