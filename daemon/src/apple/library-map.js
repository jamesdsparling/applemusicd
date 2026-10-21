const { uriOf } = require("../core/uri");
const shapes = require("../core/shapes");

const rel = (item, name) => item.relationships?.[name]?.data?.[0] ?? null;
const bool = (v) => (typeof v === "boolean" ? v : null);
const unsignedArtwork = (url) => (url && /[?&]X-Amz-Signature=/.test(url) ? url.slice(0, url.indexOf("?")) : url);

function songFields(item) {
  const a = item.attributes ?? {};
  return {
    title: a.name ?? item.id,
    artist: a.artistName ?? "",
    album: a.albumName ?? null,
    duration_ms: a.durationInMillis ?? null,
    artwork_url: a.artwork?.url ?? null,
    explicit: a.contentRating === "explicit",
    track_number: a.trackNumber ?? null,
    disc_number: a.discNumber ?? null,
    favourite: bool(a.inFavorites),
  };
}

function albumAttributes(item) {
  const a = item.attributes ?? {};
  return {
    title: a.name ?? item.id,
    artist: a.artistName ?? "",
    track_count: a.trackCount ?? null,
    explicit: a.contentRating === "explicit",
    favourite: bool(a.inFavorites),
  };
}

function albumFields(item) {
  return {
    catalog_id: rel(item, "catalog")?.id ?? null,
    library_id: item.id,
    ...albumAttributes(item),
    date_added: item.attributes?.dateAdded ?? null,
  };
}

function artistFields(item) {
  const a = item.attributes ?? {};
  const catalog = rel(item, "catalog");
  return {
    catalog_id: catalog?.id ?? null,
    library_id: item.id,
    name: a.name ?? catalog?.attributes?.name ?? item.id,
    artwork_url: catalog?.attributes?.artwork?.url ?? null,
    favourite: bool(a.inFavorites),
  };
}

function playlistFields(item) {
  const a = item.attributes ?? {};
  return {
    name: a.name ?? item.id,
    description: a.description?.standard ?? a.description?.short ?? null,
    artwork_url: a.artwork?.url ?? null,
  };
}

function librarySong(item) {
  const a = item.attributes ?? {};
  const catalogId = a.playParams?.catalogId ?? rel(item, "catalog")?.id ?? null;
  if (!a.playParams && !catalogId) return null;
  return shapes.song({
    uri: catalogId ? uriOf("song", catalogId) : uriOf("library-song", item.id),
    catalog_id: catalogId,
    library_id: item.id,
    album_uri: uriOf("library-album", rel(item, "albums")?.id),
    artist_uri: uriOf("library-artist", rel(item, "artists")?.id),
    ...songFields(item),
    in_library: true,
  });
}

function libraryAlbum(item) {
  const a = item.attributes ?? {};
  const catalog = rel(item, "catalog")?.attributes;
  return shapes.album({
    uri: uriOf("library-album", item.id),
    ...albumFields(item),
    artist_uri: uriOf("library-artist", rel(item, "artists")?.id),
    artwork_url: a.artwork?.url ?? catalog?.artwork?.url ?? null,
    release_date: a.releaseDate ?? catalog?.releaseDate ?? null,
    in_library: true,
  });
}

function libraryArtist(item) {
  return shapes.artist({ uri: uriOf("library-artist", item.id), ...artistFields(item) });
}

function libraryPlaylist(item) {
  return { uri: uriOf("library-playlist", item.id), id: item.id, ...playlistFields(item) };
}

const PIN_KINDS = { "library-albums": "album", "library-artists": "artist", "library-playlists": "playlist" };

function libraryPin(item) {
  const kind = PIN_KINDS[item.type];
  if (!kind) return null;
  const a = item.attributes ?? {};
  const catalog = rel(item, "catalog")?.attributes;
  return {
    uri: uriOf(`library-${kind}`, item.id),
    kind,
    title: a.name ?? item.id,
    subtitle: kind === "album" ? (a.artistName ?? "") : "",
    artwork_url: a.artwork?.url ?? catalog?.artwork?.url ?? null,
    action: item.meta?.libraryPin?.action ?? null,
  };
}

function songRecord(item, rank) {
  const a = item.attributes ?? {};
  if (!a.playParams) return null;
  return {
    library_id: item.id,
    catalog_id: a.playParams.catalogId ?? null,
    ...songFields(item),
    library_album_id: rel(item, "albums")?.id ?? null,
    library_artist_id: rel(item, "artists")?.id ?? null,
    added_rank: rank,
  };
}

function albumRecord(item) {
  const a = item.attributes ?? {};
  return {
    ...albumFields(item),
    library_artist_id: rel(item, "artists")?.id ?? null,
    artwork_url: a.artwork?.url ?? null,
    release_date: a.releaseDate ?? null,
  };
}

const artistRecord = artistFields;

function playlistRecord(item) {
  return { library_id: item.id, ...playlistFields(item) };
}

module.exports = {
  rel,
  unsignedArtwork,
  songFields,
  albumAttributes,
  librarySong,
  libraryAlbum,
  libraryArtist,
  libraryPlaylist,
  libraryPin,
  songRecord,
  albumRecord,
  artistRecord,
  playlistRecord,
};
