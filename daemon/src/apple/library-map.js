const { uriOf } = require("../core/uri");

const rel = (item, name) => item.relationships?.[name]?.data?.[0] ?? null;
const bool = (v) => (typeof v === "boolean" ? v : null);

function librarySong(item) {
  const a = item.attributes ?? {};
  const catalogId = a.playParams?.catalogId ?? rel(item, "catalog")?.id ?? null;
  if (!a.playParams && !catalogId) return null;
  return {
    uri: catalogId ? uriOf("song", catalogId) : uriOf("library-song", item.id),
    catalog_id: catalogId,
    library_id: item.id,
    title: a.name ?? item.id,
    artist: a.artistName ?? "",
    album: a.albumName ?? null,
    album_uri: uriOf("library-album", rel(item, "albums")?.id),
    artist_uri: uriOf("library-artist", rel(item, "artists")?.id),
    duration_ms: a.durationInMillis ?? null,
    artwork_url: a.artwork?.url ?? null,
    explicit: a.contentRating === "explicit",
    track_number: a.trackNumber ?? null,
    disc_number: a.discNumber ?? null,
    favourite: bool(a.inFavorites),
    in_library: true,
  };
}

function libraryAlbum(item) {
  const a = item.attributes ?? {};
  const catalog = rel(item, "catalog");
  return {
    uri: uriOf("library-album", item.id),
    catalog_id: catalog?.id ?? null,
    library_id: item.id,
    title: a.name ?? item.id,
    artist: a.artistName ?? "",
    artist_uri: uriOf("library-artist", rel(item, "artists")?.id),
    artwork_url: a.artwork?.url ?? catalog?.attributes?.artwork?.url ?? null,
    release_date: a.releaseDate ?? catalog?.attributes?.releaseDate ?? null,
    track_count: a.trackCount ?? null,
    explicit: a.contentRating === "explicit",
    favourite: bool(a.inFavorites),
    date_added: a.dateAdded ?? null,
    in_library: true,
  };
}

function libraryArtist(item) {
  const a = item.attributes ?? {};
  const catalog = rel(item, "catalog");
  return {
    uri: uriOf("library-artist", item.id),
    catalog_id: catalog?.id ?? null,
    library_id: item.id,
    name: a.name ?? catalog?.attributes?.name ?? item.id,
    artwork_url: catalog?.attributes?.artwork?.url ?? null,
    favourite: bool(a.inFavorites),
  };
}

function libraryPlaylist(item) {
  const a = item.attributes ?? {};
  return {
    uri: uriOf("library-playlist", item.id),
    id: item.id,
    name: a.name ?? item.id,
    description: a.description?.standard ?? a.description?.short ?? null,
    artwork_url: a.artwork?.url ?? null,
  };
}

const trackOrder = (a, b) =>
  (a.disc_number ?? 1) - (b.disc_number ?? 1) || (a.track_number ?? 0) - (b.track_number ?? 0);

module.exports = { librarySong, libraryAlbum, libraryArtist, libraryPlaylist, trackOrder };
