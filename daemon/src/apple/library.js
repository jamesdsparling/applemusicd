const { librarySong, libraryAlbum, libraryArtist, libraryPlaylist, trackOrder } = require("./library-map");
const { RpcError, codes, notFound } = require("../core/errors");

const DEFAULT_LIMIT = 50;
const PAGE = 100;
const PLAYLIST_MAX_TRACKS = 2000;
const SONG_INCLUDE = { include: "albums,artists,catalog", extend: "inFavorites" };
const ALBUM_INCLUDE = { include: "catalog,artists", extend: "inFavorites,dateAdded" };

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

  async walk(path, query, map, max = Infinity) {
    const out = [];
    for (let offset = 0; offset < max; offset += PAGE) {
      let body;
      try {
        body = await this.get(path, { ...query, offset, limit: PAGE });
      } catch (e) {
        if (e.code === codes.not_found && offset === 0) break;
        throw e;
      }
      out.push(...(body?.data ?? []).map(map).filter(Boolean));
      if (!body?.next) break;
    }
    return out;
  }

  async list(path, { offset = 0, limit = DEFAULT_LIMIT }, map, query) {
    const body = await this.get(path, { offset, limit, ...query });
    return page(body, { offset, limit }, map);
  }

  albums(p) {
    return this.list("/v1/me/library/albums", p, libraryAlbum, ALBUM_INCLUDE);
  }

  artists(p) {
    return this.list("/v1/me/library/artists", p, libraryArtist, { include: "catalog" });
  }

  playlists(p) {
    return this.list("/v1/me/library/playlists", p, libraryPlaylist, {});
  }

  async album({ id }) {
    const body = await this.get(`/v1/me/library/albums/${encodeURIComponent(id)}`, ALBUM_INCLUDE);
    const item = body?.data?.[0];
    if (!item) throw notFound(`no library album ${id}`);
    const tracks = await this.walk(`/v1/me/library/albums/${encodeURIComponent(id)}/tracks`, SONG_INCLUDE, librarySong);
    return { album: libraryAlbum(item), tracks: tracks.sort(trackOrder) };
  }

  async artist({ id }) {
    const body = await this.get(`/v1/me/library/artists/${encodeURIComponent(id)}`, { include: "catalog" });
    const item = body?.data?.[0];
    if (!item) throw notFound(`no library artist ${id}`);
    const albums = await this.walk(`/v1/me/library/artists/${encodeURIComponent(id)}/albums`, ALBUM_INCLUDE, libraryAlbum);
    albums.sort((a, b) => (b.release_date ?? "").localeCompare(a.release_date ?? ""));
    return { artist: libraryArtist(item), albums };
  }

  async playlist({ id }) {
    const meta = await this.get(`/v1/me/library/playlists/${encodeURIComponent(id)}`);
    const item = meta?.data?.[0];
    if (!item) throw notFound(`no library playlist ${id}`);
    const tracks = await this.walk(
      `/v1/me/library/playlists/${encodeURIComponent(id)}/tracks`,
      SONG_INCLUDE,
      librarySong,
      PLAYLIST_MAX_TRACKS,
    );
    return { playlist: libraryPlaylist(item), tracks };
  }

  async expand(parsed) {
    const songIds = [...new Set(parsed.filter((p) => p.kind === "library-song").map((p) => p.id))];
    const songs = new Map();
    for (let i = 0; i < songIds.length; i += PAGE) {
      const body = await this.get("/v1/me/library/songs", { ids: songIds.slice(i, i + PAGE).join(","), ...SONG_INCLUDE });
      for (const item of body?.data ?? []) {
        const s = librarySong(item);
        if (s) songs.set(item.id, s);
      }
    }
    const unknown = songIds.filter((id) => !songs.has(id));
    if (unknown.length) throw notFound(`not in the library: ${unknown.join(", ")}`);
    const out = [];
    for (const { kind, id } of parsed) {
      if (kind === "library-album") out.push((await this.album({ id })).tracks);
      else out.push([songs.get(id)]);
    }
    return out;
  }
}

module.exports = { PageLibrary };
