const song = (fields) => ({
  catalog_id: null,
  library_id: null,
  artist: "",
  album: null,
  album_uri: null,
  artist_uri: null,
  album_catalog_id: null,
  artist_catalog_id: null,
  duration_ms: null,
  artwork_url: null,
  explicit: false,
  track_number: null,
  disc_number: null,
  favourite: null,
  in_library: null,
  ...fields,
});

const album = (fields) => ({
  catalog_id: null,
  library_id: null,
  artist: "",
  artist_uri: null,
  artwork_url: null,
  release_date: null,
  track_count: null,
  explicit: false,
  favourite: null,
  date_added: null,
  in_library: null,
  ...fields,
});

const artist = (fields) => ({
  catalog_id: null,
  library_id: null,
  artwork_url: null,
  favourite: null,
  ...fields,
});

module.exports = { song, album, artist };
