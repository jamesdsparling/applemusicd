const test = require("node:test");
const assert = require("node:assert/strict");
const { CatalogResolver } = require("../src/apple/catalog");
const { combinedResolver } = require("../src/core/resolve");
const { codes } = require("../src/core/errors");

const song = (id, extra = {}, relationships = undefined) => ({
  id,
  type: "songs",
  attributes: {
    name: `Title ${id}`,
    artistName: "Artist",
    albumName: "Album",
    durationInMillis: 1000 * Number(id),
    artwork: { url: "https://is1-ssl.mzstatic.com/x/{w}x{h}bb.jpg" },
    playParams: { id, kind: "song" },
    ...extra,
  },
  ...(relationships ? { relationships } : {}),
});

function setup(routes, { statuses = [], now = Date.now } = {}) {
  const requests = [];
  let refreshes = 0;
  const tokens = {
    current: "t1",
    get: async () => tokens.current,
    refresh: async () => {
      refreshes++;
      tokens.current = "t2";
      return "t2";
    },
  };
  const fetch = async (url, opts) => {
    const u = new URL(url);
    requests.push({ path: u.pathname, query: u.searchParams, headers: opts.headers });
    const status = statuses.shift() ?? 200;
    const route = routes[u.pathname];
    const body = typeof route === "function" ? route(u.searchParams) : route;
    if (status === 200 && body === undefined) return { ok: false, status: 404, json: async () => null };
    return { ok: status < 300, status, json: async () => body };
  };
  const catalog = new CatalogResolver({ tokens, storefront: async () => "gb", fetch, delay: async () => {}, now });
  const resolver = combinedResolver({ catalog, library: null });
  return { catalog, resolver, requests, refreshes: () => refreshes };
}

const songsRoute = (catalog) => (q) => ({
  data: q.get("ids").split(",").filter((id) => catalog[id]).map((id) => catalog[id]),
});

test("maps catalog songs to full song records", async () => {
  const s = song("7", { contentRating: "explicit", trackNumber: 2 }, {
    albums: { data: [{ id: "70" }] },
    artists: { data: [{ id: "700" }] },
  });
  const { resolver, requests } = setup({ "/v1/catalog/gb/songs": songsRoute({ 7: s }) });
  const [e] = await resolver.resolve(["am:song:7"]);
  assert.deepEqual(e, {
    uri: "am:song:7",
    catalog_id: "7",
    library_id: null,
    title: "Title 7",
    artist: "Artist",
    album: "Album",
    album_uri: "am:album:70",
    artist_uri: "am:artist:700",
    album_catalog_id: null,
    artist_catalog_id: null,
    duration_ms: 7000,
    artwork_url: "https://is1-ssl.mzstatic.com/x/{w}x{h}bb.jpg",
    explicit: true,
    track_number: 2,
    disc_number: null,
    favourite: null,
    in_library: null,
  });
  assert.equal(requests[0].query.get("include"), "albums,artists");
  assert.equal(requests[0].headers.Authorization, "Bearer t1");
  assert.equal(requests[0].headers.Origin, "https://music.apple.com");
});

test("caches songs and keeps order and duplicates", async () => {
  const { resolver, requests } = setup({ "/v1/catalog/gb/songs": songsRoute({ 1: song("1"), 2: song("2") }) });
  await resolver.resolve(["am:song:2"]);
  const out = await resolver.resolve(["am:song:1", "am:song:2", "am:song:1"]);
  assert.deepEqual(out.map((e) => e.catalog_id), ["1", "2", "1"]);
  assert.deepEqual(requests.map((r) => r.query.get("ids")), ["2", "1"]);
});

test("unknown ids and uris are not_found", async () => {
  const { resolver } = setup({ "/v1/catalog/gb/songs": songsRoute({ 1: song("1") }) });
  await assert.rejects(resolver.resolve(["am:song:1", "am:song:404"]), { code: codes.not_found, message: /404/ });
  await assert.rejects(resolver.resolve(["am:artist:1"]), { code: codes.not_found });
  await assert.rejects(resolver.resolve(["spotify:track:1"]), { code: codes.not_found });
});

test("401 refreshes the token once and retries", async () => {
  const { resolver, requests, refreshes } = setup({ "/v1/catalog/gb/songs": songsRoute({ 1: song("1") }) }, { statuses: [401] });
  await resolver.resolve(["am:song:1"]);
  assert.equal(refreshes(), 1);
  assert.deepEqual(requests.map((r) => r.headers.Authorization), ["Bearer t1", "Bearer t2"]);
});

test("persistent failures are upstream errors", async () => {
  const routes = { "/v1/catalog/gb/songs": songsRoute({ 1: song("1") }) };
  await assert.rejects(setup(routes, { statuses: [401, 401] }).resolver.resolve(["am:song:1"]), { code: codes.upstream });
  await assert.rejects(setup(routes, { statuses: [503, 503, 503, 503] }).resolver.resolve(["am:song:1"]), { code: codes.upstream });
  await assert.rejects(setup(routes, { statuses: [400] }).resolver.resolve(["am:song:1"]), { code: codes.upstream });
});

test("rate limits and server errors are retried", async () => {
  const routes = { "/v1/catalog/gb/songs": songsRoute({ 1: song("1") }) };
  const { resolver, requests } = setup(routes, { statuses: [429, 503] });
  const [e] = await resolver.resolve(["am:song:1"]);
  assert.equal(e.catalog_id, "1");
  assert.equal(requests.length, 3);
});

test("concurrent opens of one album fetch it once", async () => {
  const album = { id: "5", type: "albums", attributes: { name: "A" }, relationships: { tracks: { data: [song("1")] } } };
  const { catalog, requests } = setup({ "/v1/catalog/gb/albums/5": { data: [album] } });
  const [a, b] = await Promise.all([catalog.album({ id: "5" }), catalog.album({ id: "5" })]);
  assert.equal(a, b);
  assert.equal(requests.length, 1);
});

test("large requests are batched", async () => {
  const catalog = Object.fromEntries(Array.from({ length: 250 }, (_, i) => [String(i + 1), song(String(i + 1))]));
  const { resolver, requests } = setup({ "/v1/catalog/gb/songs": songsRoute(catalog) });
  const out = await resolver.resolve(Object.keys(catalog).map((id) => `am:song:${id}`));
  assert.equal(out.length, 250);
  assert.equal(requests.length, 3);
});

const albumBody = {
  data: [
    {
      id: "50",
      type: "albums",
      attributes: { name: "Record", artistName: "Band", releaseDate: "2013-05-17", trackCount: 3, artwork: { url: "art/{w}x{h}" } },
      relationships: {
        artists: { data: [{ id: "9", type: "artists" }] },
        tracks: {
          data: [
            song("3", { trackNumber: 1, discNumber: 2 }, { artists: { data: [{ id: "8" }] } }),
            song("1", { trackNumber: 1, discNumber: 1 }),
            { id: "v1", type: "music-videos", attributes: { playParams: {} } },
            song("2", { trackNumber: 2, discNumber: 1 }),
          ],
        },
      },
    },
  ],
};

test("albums expand to playable tracks in disc order with album and artist links", async () => {
  const { catalog, resolver, requests } = setup({ "/v1/catalog/gb/albums/50": albumBody });
  const detail = await catalog.album({ id: "50" });
  assert.equal(detail.album.artist_uri, "am:artist:9");
  assert.deepEqual(detail.tracks.map((t) => [t.catalog_id, t.album_uri, t.artist_uri]), [
    ["1", "am:album:50", "am:artist:9"],
    ["2", "am:album:50", "am:artist:9"],
    ["3", "am:album:50", "am:artist:8"],
  ]);
  const entries = await resolver.resolve(["am:album:50", "am:song:2"]);
  assert.deepEqual(entries.map((e) => e.uri), ["am:song:1", "am:song:2", "am:song:3", "am:song:2"]);
  assert.equal(requests.length, 1);
  await assert.rejects(resolver.resolve(["am:album:51"]), { code: codes.not_found });
});

test("search maps songs, albums and artists", async () => {
  const { catalog, requests } = setup({
    "/v1/catalog/gb/search": {
      results: {
        songs: { data: [song("4", { url: "https://music.apple.com/gb/album/x/77?i=4" }), { id: "5", type: "songs", attributes: {} }] },
        albums: { data: albumBody.data },
        artists: { data: [{ id: "9", type: "artists", attributes: { name: "Band" } }] },
      },
    },
  });
  const r = await catalog.search({ term: "a b", limit: 3 });
  assert.deepEqual(r.songs.map((s) => [s.catalog_id, s.album_uri]), [["4", "am:album:77"]]);
  assert.equal(r.albums[0].uri, "am:album:50");
  assert.deepEqual(r.artists, [
    { uri: "am:artist:9", catalog_id: "9", library_id: null, name: "Band", artwork_url: null, favourite: null },
  ]);
  assert.equal(requests[0].query.get("term"), "a b");
  assert.equal(requests[0].query.get("include[songs]"), "artists,albums");
});

test("artist albums follow pages and are sorted newest first", async () => {
  const album = (id, date) => ({ id, type: "albums", attributes: { name: id, releaseDate: date } });
  const { catalog, requests } = setup({
    "/v1/catalog/gb/artists/9": {
      data: [
        {
          id: "9",
          type: "artists",
          attributes: { name: "Band" },
          views: { "essential-albums": { data: [album("best", "1999-01-01")] } },
        },
      ],
    },
    "/v1/catalog/gb/artists/9/view/top-songs": (q) =>
      q.get("offset") === "0" ? { data: [song("2"), song("1")], next: "/more" } : { data: [song("3")] },
    "/v1/catalog/gb/artists/9/albums": (q) =>
      q.get("offset") === "0"
        ? { data: [album("old", "2001-01-01")], next: "/more" }
        : { data: [album("new", "2020-01-01")] },
  });
  const r = await catalog.artist({ id: "9" });
  assert.deepEqual(r.albums.map((a) => a.catalog_id), ["new", "old"]);
  assert.deepEqual(r.essential_albums.map((a) => a.catalog_id), ["best"]);
  assert.deepEqual(r.top_songs.map((t) => [t.catalog_id, t.artist_uri]), [["2", "am:artist:9"], ["1", "am:artist:9"], ["3", "am:artist:9"]]);
  assert.equal(requests[0].query.get("views"), "essential-albums");
  assert.equal(requests.length, 5);
  await assert.rejects(catalog.artist({ id: "8" }), { code: codes.not_found });
});

test("artist paging requests each page once with the full page size when next drops limit", async () => {
  const album = (id) => ({ id, type: "albums", attributes: { name: id } });
  const page = (from, n) => Array.from({ length: n }, (_, i) => song(String(from + i + 1)));
  const { catalog, requests } = setup({
    "/v1/catalog/gb/artists/657515": { data: [{ id: "657515", type: "artists", attributes: { name: "Band" } }] },
    "/v1/catalog/gb/artists/657515/albums": (q) =>
      q.get("offset") === "0" ? { data: Array.from({ length: 46 }, (_, i) => album(`a${i}`)), next: null } : undefined,
    "/v1/catalog/gb/artists/657515/view/top-songs": (q) => {
      const offset = Number(q.get("offset"));
      const next = `/v1/catalog/gb/artists/657515/view/top-songs?offset=${offset + 100}`;
      return offset < 200 ? { data: page(offset, 100), next } : { data: page(offset, 12) };
    },
  });
  const r = await catalog.artist({ id: "657515" });
  assert.equal(r.albums.length, 46);
  assert.equal(r.top_songs.length, 212);
  const pages = requests.filter((q) => q.path !== "/v1/catalog/gb/artists/657515");
  assert.deepEqual(pages.map((q) => [q.path.split("/").pop(), q.query.get("offset"), q.query.get("limit")]), [
    ["albums", "0", "100"],
    ["top-songs", "0", "100"],
    ["top-songs", "100", "100"],
    ["top-songs", "200", "100"],
  ]);
  assert.equal(requests.length, 5);
});

test("search and artist results are cached for ten minutes per term and id", async () => {
  let clock = 0;
  const { catalog, requests } = setup(
    {
      "/v1/catalog/gb/search": { results: { songs: { data: [song("4")] } } },
      "/v1/catalog/gb/artists/9": { data: [{ id: "9", type: "artists", attributes: { name: "Band" } }] },
      "/v1/catalog/gb/artists/9/albums": { data: [] },
      "/v1/catalog/gb/artists/9/view/top-songs": { data: [] },
    },
    { now: () => clock },
  );
  const [a, b] = await Promise.all([catalog.search({ term: "x" }), catalog.search({ term: "x" })]);
  assert.equal(a, b);
  await catalog.search({ term: "x" });
  assert.equal(requests.length, 1);
  await catalog.search({ term: "y" });
  await catalog.search({ term: "x", limit: 3 });
  assert.equal(requests.length, 3);
  await catalog.artist({ id: "9" });
  await catalog.artist({ id: "9" });
  assert.equal(requests.length, 6);
  clock = 10 * 60_000;
  await catalog.search({ term: "x" });
  await catalog.artist({ id: "9" });
  assert.equal(requests.length, 10);
});

test("a failed search or artist request is not cached", async () => {
  const { catalog, requests } = setup(
    { "/v1/catalog/gb/search": { results: {} } },
    { statuses: [400] },
  );
  await assert.rejects(catalog.search({ term: "x" }), { code: codes.upstream });
  await catalog.search({ term: "x" });
  assert.equal(requests.length, 2);
  await assert.rejects(catalog.artist({ id: "8" }), { code: codes.not_found });
  const one = requests.length - 2;
  await assert.rejects(catalog.artist({ id: "8" }), { code: codes.not_found });
  assert.equal(requests.length, 2 + 2 * one);
});
