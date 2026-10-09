const { appleHeaders } = require("./headers");
const { parseUri, songUri, albumUri } = require("../core/uri");
const { RpcError, codes, notFound } = require("../core/errors");

const API = "https://api.music.apple.com/v1";
const BATCH = 100;
const ARTIST_ALBUMS_PAGE = 100;

function songInfo(song) {
  const a = song.attributes ?? {};
  return {
    uri: songUri(song.id),
    catalog_id: song.id,
    title: a.name ?? song.id,
    artist: a.artistName ?? "",
    album: a.albumName ?? null,
    album_id: song.relationships?.albums?.data?.[0]?.id ?? albumIdFromUrl(a.url),
    duration_ms: a.durationInMillis ?? null,
    artwork_url: a.artwork?.url ?? null,
    explicit: a.contentRating === "explicit",
    track_number: a.trackNumber ?? null,
    disc_number: a.discNumber ?? null,
  };
}

function albumIdFromUrl(url) {
  const m = /\/album\/[^/]+\/(\d+)/.exec(url ?? "");
  return m ? m[1] : null;
}

function albumInfo(album) {
  const a = album.attributes ?? {};
  return {
    uri: albumUri(album.id),
    id: album.id,
    title: a.name ?? album.id,
    artist: a.artistName ?? "",
    artist_id: album.relationships?.artists?.data?.[0]?.id ?? null,
    artwork_url: a.artwork?.url ?? null,
    release_date: a.releaseDate ?? null,
    track_count: a.trackCount ?? null,
    explicit: a.contentRating === "explicit",
  };
}

function artistInfo(artist) {
  const a = artist.attributes ?? {};
  return { id: artist.id, name: a.name ?? artist.id, artwork_url: a.artwork?.url ?? null };
}

function toEntry(uri, song) {
  const s = songInfo(song);
  return {
    uri,
    catalog_id: s.catalog_id,
    title: s.title,
    artist: s.artist,
    album: s.album,
    duration_ms: s.duration_ms,
    artwork_url: s.artwork_url,
    explicit: s.explicit,
  };
}

const playable = (song) => song.type === "songs" && song.attributes?.playParams != null;

const trackOrder = (a, b) =>
  (a.attributes?.discNumber ?? 1) - (b.attributes?.discNumber ?? 1) ||
  (a.attributes?.trackNumber ?? 0) - (b.attributes?.trackNumber ?? 0);

class CatalogResolver {
  constructor({ tokens, storefront, fetch = globalThis.fetch, log = () => {} }) {
    this.tokens = tokens;
    this.storefront = storefront;
    this.fetch = fetch;
    this.log = log;
    this.cache = new Map();
    this.albums = new Map();
  }

  async request(path) {
    const url = `${API}/catalog/${await this.storefront()}${path}`;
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
      if (res.status === 401 && attempt === 0) {
        this.log("catalog request unauthorized, refreshing developer token");
        await this.tokens.refresh();
        continue;
      }
      if (res.status === 404) return null;
      if (!res.ok) throw new RpcError(codes.upstream, `Apple Music API returned ${res.status}`);
      return res.json();
    }
  }

  async fetchSongs(ids) {
    for (let i = 0; i < ids.length; i += BATCH) {
      const chunk = ids.slice(i, i + BATCH);
      const body = await this.request(`/songs?ids=${chunk.join(",")}`);
      for (const song of body?.data ?? []) this.cache.set(song.id, song);
    }
  }

  async fetchAlbum(id) {
    if (this.albums.has(id)) return this.albums.get(id);
    const body = await this.request(`/albums/${id}?include=tracks,artists`);
    const album = body?.data?.[0];
    if (!album) throw notFound(`no catalog album ${id}`);
    const tracks = (album.relationships?.tracks?.data ?? []).filter(playable).sort(trackOrder);
    for (const t of tracks) this.cache.set(t.id, t);
    const entry = { album, tracks };
    this.albums.set(id, entry);
    return entry;
  }

  async resolve(uris) {
    const parsed = uris.map(parseUri);
    const albums = new Map();
    for (const { kind, id } of parsed) if (kind === "album" && !albums.has(id)) albums.set(id, await this.fetchAlbum(id));
    const songIds = parsed.filter((p) => p.kind === "song").map((p) => p.id);
    const missing = [...new Set(songIds.filter((id) => !this.cache.has(id)))];
    if (missing.length) await this.fetchSongs(missing);
    const unknown = [...new Set(songIds.filter((id) => !this.cache.has(id)))];
    if (unknown.length) throw notFound(`not in the catalog: ${unknown.join(", ")}`);
    return parsed.flatMap(({ kind, id }, i) =>
      kind === "album"
        ? albums.get(id).tracks.map((t) => toEntry(songUri(t.id), t))
        : [toEntry(uris[i], this.cache.get(id))],
    );
  }

  async search({ term, limit = 10 }) {
    const q = new URLSearchParams({ term, types: "songs,albums,artists", limit: String(limit) });
    const body = await this.request(`/search?${q}`);
    const r = body?.results ?? {};
    for (const s of r.songs?.data ?? []) this.cache.set(s.id, s);
    return {
      songs: (r.songs?.data ?? []).filter(playable).map(songInfo),
      albums: (r.albums?.data ?? []).map(albumInfo),
      artists: (r.artists?.data ?? []).map(artistInfo),
    };
  }

  async album({ id }) {
    const { album, tracks } = await this.fetchAlbum(id);
    return { album: albumInfo(album), tracks: tracks.map(songInfo).map((s) => ({ ...s, album_id: id })) };
  }

  async artist({ id }) {
    const [body, albums] = await Promise.all([
      this.request(`/artists/${id}`),
      this.request(`/artists/${id}/albums?limit=${ARTIST_ALBUMS_PAGE}`),
    ]);
    const artist = body?.data?.[0];
    if (!artist) throw notFound(`no catalog artist ${id}`);
    const list = (albums?.data ?? []).map(albumInfo);
    list.sort((a, b) => (b.release_date ?? "").localeCompare(a.release_date ?? ""));
    return { artist: artistInfo(artist), albums: list };
  }
}

module.exports = { CatalogResolver, toEntry, songInfo, albumInfo, artistInfo };
