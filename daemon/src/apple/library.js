const { librarySong, libraryAlbum, libraryArtist, libraryPlaylist, libraryPin } = require("./library-map");
const { RpcError, codes, notFound } = require("../core/errors");
const { listAll, trackOrder } = require("../core/util");

const PAGE = 100;
const PLAYLIST_MAX_TRACKS = 2000;
const SONG_INCLUDE = { include: "albums,artists", extend: "inFavorites" };
const ALBUM_INCLUDE = { include: "catalog,artists", extend: "inFavorites,dateAdded" };

class AmpLibrary {
  constructor({ client }) {
    this.client = client;
  }

  async get(path, query = {}) {
    try {
      return await this.client.api(path, query);
    } catch (e) {
      if (e.status === 401 || e.status === 403 || /UNAUTHORIZED|USER_TOKEN|not signed in/i.test(`${e.code} ${e.message}`))
        throw new RpcError(codes.not_authorized, "sign in to Apple Music to see your library");
      if (e.status === 404) throw notFound(e.message);
      throw Object.assign(new RpcError(codes.upstream, `Apple Music library request failed: ${e.message}`), {
        status: e.status ?? null,
        retryAfter: e.retryAfter ?? null,
      });
    }
  }

  async walk(path, query, map, max = Infinity) {
    const first = () =>
      this.get(path, { ...query, offset: 0, limit: PAGE }).catch((e) => {
        if (e.code === codes.not_found) return null;
        throw e;
      });
    const fetchPage = (offset) => (offset === 0 ? first() : this.get(path, { ...query, offset, limit: PAGE }));
    const { items } = await listAll(fetchPage, { size: PAGE, max });
    return items.map(map).filter(Boolean);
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

  async pins() {
    return this.walk("/v1/me/library/pins", { meta: "libraryPin", include: "catalog" }, libraryPin);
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

module.exports = { AmpLibrary };
