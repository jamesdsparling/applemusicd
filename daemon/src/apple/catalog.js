const { appleHeaders } = require("./headers");
const { uriOf } = require("../core/uri");
const { Lru } = require("../core/lru");
const { RpcError, codes, notFound } = require("../core/errors");
const { sleep } = require("../core/util");

const API = "https://api.music.apple.com/v1";
const BATCH = 100;
const ARTIST_ALBUMS_PAGE = 100;
const ARTIST_ALBUMS_MAX = 1000;
const SONG_CACHE = 5000;
const ALBUM_CACHE = 300;
const RETRIES = 3;
const RETRYABLE = (status) => status === 429 || status >= 500;

const firstId = (resource, rel) => resource.relationships?.[rel]?.data?.[0]?.id ?? null;

function albumIdFromUrl(url) {
  const m = /\/album\/[^/]+\/(\d+)/.exec(url ?? "");
  return m ? m[1] : null;
}

function songInfo(song, { albumId = null, artistId = null } = {}) {
  const a = song.attributes ?? {};
  return {
    uri: uriOf("song", song.id),
    catalog_id: song.id,
    library_id: null,
    title: a.name ?? song.id,
    artist: a.artistName ?? "",
    album: a.albumName ?? null,
    album_uri: uriOf("album", firstId(song, "albums") ?? albumId ?? albumIdFromUrl(a.url)),
    artist_uri: uriOf("artist", firstId(song, "artists") ?? artistId),
    duration_ms: a.durationInMillis ?? null,
    artwork_url: a.artwork?.url ?? null,
    explicit: a.contentRating === "explicit",
    track_number: a.trackNumber ?? null,
    disc_number: a.discNumber ?? null,
    favourite: typeof a.inFavorites === "boolean" ? a.inFavorites : null,
    in_library: null,
  };
}

function albumInfo(album) {
  const a = album.attributes ?? {};
  return {
    uri: uriOf("album", album.id),
    catalog_id: album.id,
    library_id: null,
    title: a.name ?? album.id,
    artist: a.artistName ?? "",
    artist_uri: uriOf("artist", firstId(album, "artists")),
    artwork_url: a.artwork?.url ?? null,
    release_date: a.releaseDate ?? null,
    track_count: a.trackCount ?? null,
    explicit: a.contentRating === "explicit",
    favourite: typeof a.inFavorites === "boolean" ? a.inFavorites : null,
    date_added: null,
    in_library: null,
  };
}

function artistInfo(artist) {
  const a = artist.attributes ?? {};
  return {
    uri: uriOf("artist", artist.id),
    catalog_id: artist.id,
    library_id: null,
    name: a.name ?? artist.id,
    artwork_url: a.artwork?.url ?? null,
    favourite: null,
  };
}

const playable = (song) => song.type === "songs" && song.attributes?.playParams != null;

const trackOrder = (a, b) =>
  (a.attributes?.discNumber ?? 1) - (b.attributes?.discNumber ?? 1) ||
  (a.attributes?.trackNumber ?? 0) - (b.attributes?.trackNumber ?? 0);

class CatalogResolver {
  constructor({ tokens, storefront, fetch = globalThis.fetch, log = () => {}, delay = sleep }) {
    this.tokens = tokens;
    this.delay = delay;
    this.albumFetches = new Map();
    this.storefront = storefront;
    this.fetch = fetch;
    this.log = log;
    this.songs = new Lru(SONG_CACHE);
    this.albums = new Lru(ALBUM_CACHE);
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
        throw new RpcError(codes.upstream, `Apple Music API unreachable: ${e.message ?? e}`);
      }
      if (res.status === 401 && !unauthorized) {
        unauthorized = true;
        this.log("catalog request unauthorized, refreshing developer token");
        await this.tokens.refresh();
        continue;
      }
      if (res.status === 404) return null;
      if (RETRYABLE(res.status) && attempt < RETRIES) {
        await this.delay(1000 * (attempt + 1));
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
      .sort(trackOrder)
      .map((t) => songInfo(t, { albumId: id, artistId }));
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
    const body = await this.request(`/artists/${encodeURIComponent(id)}`);
    const artist = body?.data?.[0];
    if (!artist) throw notFound(`no catalog artist ${id}`);
    const albums = [];
    for (let offset = 0; offset < ARTIST_ALBUMS_MAX; offset += ARTIST_ALBUMS_PAGE) {
      const page = await this.request(
        `/artists/${encodeURIComponent(id)}/albums?limit=${ARTIST_ALBUMS_PAGE}&offset=${offset}`,
      );
      albums.push(...(page?.data ?? []).map(albumInfo));
      if (!page?.next) break;
    }
    albums.sort((a, b) => (b.release_date ?? "").localeCompare(a.release_date ?? ""));
    return { artist: artistInfo(artist), albums };
  }
}

module.exports = { CatalogResolver, songInfo, albumInfo, artistInfo };
