const { albumInfo, artistInfo } = require("./catalog");
const { songUri } = require("../core/uri");
const { RpcError, codes, notFound } = require("../core/errors");

const DEFAULT_LIMIT = 50;
const PLAYLIST_PAGE = 100;
const PLAYLIST_MAX_TRACKS = 2000;

const catalogOf = (item) => item.relationships?.catalog?.data?.[0];

function libraryAlbum(item) {
  const catalog = catalogOf(item);
  if (!catalog) return null;
  const info = albumInfo(catalog);
  return { ...info, artwork_url: info.artwork_url ?? item.attributes?.artwork?.url ?? null };
}

function libraryArtist(item) {
  const catalog = catalogOf(item);
  if (!catalog) return null;
  const info = artistInfo(catalog);
  return { ...info, name: item.attributes?.name ?? info.name };
}

function playlistInfo(item) {
  const a = item.attributes ?? {};
  return {
    id: item.id,
    name: a.name ?? item.id,
    description: a.description?.standard ?? a.description?.short ?? null,
    artwork_url: a.artwork?.url ?? null,
  };
}

function librarySong(item) {
  const a = item.attributes ?? {};
  const catalogId = a.playParams?.catalogId ?? catalogOf(item)?.id;
  if (!catalogId) return null;
  return {
    uri: songUri(catalogId),
    catalog_id: catalogId,
    title: a.name ?? catalogId,
    artist: a.artistName ?? "",
    album: a.albumName ?? null,
    album_id: null,
    duration_ms: a.durationInMillis ?? null,
    artwork_url: a.artwork?.url ?? null,
    explicit: a.contentRating === "explicit",
    track_number: a.trackNumber ?? null,
    disc_number: a.discNumber ?? null,
  };
}

function page(body, { offset, limit }, map) {
  return {
    items: (body?.data ?? []).map(map).filter(Boolean),
    next: body?.next ? offset + limit : null,
    total: body?.meta?.total ?? null,
  };
}

class PageLibrary {
  constructor({ engine }) {
    this.engine = engine;
  }

  async get(path, query = {}) {
    try {
      return await this.engine.api(path, query);
    } catch (e) {
      if (e.status === 401 || e.status === 403 || /UNAUTHORIZED|USER_TOKEN|not signed in/i.test(`${e.code} ${e.message}`))
        throw new RpcError(codes.not_authorized, "sign in to Apple Music to see your library");
      if (e.status === 404) throw notFound(e.message);
      throw new RpcError(codes.upstream, `Apple Music library request failed: ${e.message}`);
    }
  }

  async list(path, { offset = 0, limit = DEFAULT_LIMIT }, map, include = "catalog") {
    const body = await this.get(path, { offset, limit, ...(include ? { include } : {}) });
    return page(body, { offset, limit }, map);
  }

  albums(p) {
    return this.list("/v1/me/library/albums", p, libraryAlbum);
  }

  artists(p) {
    return this.list("/v1/me/library/artists", p, libraryArtist);
  }

  playlists(p) {
    return this.list("/v1/me/library/playlists", p, playlistInfo, null);
  }

  async playlist({ id }) {
    const meta = await this.get(`/v1/me/library/playlists/${encodeURIComponent(id)}`);
    const item = meta?.data?.[0];
    if (!item) throw notFound(`no library playlist ${id}`);
    const tracks = [];
    for (let offset = 0; offset < PLAYLIST_MAX_TRACKS; offset += PLAYLIST_PAGE) {
      let body;
      try {
        body = await this.get(`/v1/me/library/playlists/${encodeURIComponent(id)}/tracks`, {
          offset,
          limit: PLAYLIST_PAGE,
        });
      } catch (e) {
        if (e.code === codes.not_found && offset === 0) break;
        throw e;
      }
      tracks.push(...(body?.data ?? []).map(librarySong).filter(Boolean));
      if (!body?.next) break;
    }
    return { playlist: playlistInfo(item), tracks };
  }
}

module.exports = { PageLibrary, libraryAlbum, libraryArtist, librarySong, playlistInfo };
