const test = require("node:test");
const assert = require("node:assert/strict");
const { CatalogResolver } = require("../src/apple/catalog");
const { codes } = require("../src/core/errors");

const song = (id, extra = {}) => ({
  id,
  type: "songs",
  attributes: {
    name: `Title ${id}`,
    artistName: "Artist",
    albumName: "Album",
    durationInMillis: 1000 * Number(id),
    artwork: { url: "https://is1-ssl.mzstatic.com/x/{w}x{h}bb.jpg" },
    ...extra,
  },
});

function setup(catalog, { statuses = [] } = {}) {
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
    requests.push({ url, headers: opts.headers });
    const status = statuses.shift() ?? 200;
    const ids = new URL(url).searchParams.get("ids").split(",");
    return {
      ok: status < 300,
      status,
      json: async () => ({ data: ids.filter((id) => catalog[id]).map((id) => catalog[id]) }),
    };
  };
  const resolver = new CatalogResolver({ tokens, storefront: async () => "gb", fetch });
  return { resolver, requests, refreshes: () => refreshes };
}

test("maps catalog attributes to queue entries", async () => {
  const { resolver, requests } = setup({ 7: song("7", { contentRating: "explicit" }) });
  const [e] = await resolver.resolve(["am:song:7"]);
  assert.deepEqual(e, {
    uri: "am:song:7",
    catalog_id: "7",
    title: "Title 7",
    artist: "Artist",
    album: "Album",
    duration_ms: 7000,
    artwork_url: "https://is1-ssl.mzstatic.com/x/{w}x{h}bb.jpg",
    explicit: true,
  });
  assert.equal(requests[0].url, "https://api.music.apple.com/v1/catalog/gb/songs?ids=7");
  assert.equal(requests[0].headers.Authorization, "Bearer t1");
  assert.equal(requests[0].headers.Origin, "https://music.apple.com");
});

test("caches songs and keeps order and duplicates", async () => {
  const { resolver, requests } = setup({ 1: song("1"), 2: song("2") });
  await resolver.resolve(["am:song:2"]);
  const out = await resolver.resolve(["am:song:1", "am:song:2", "am:song:1"]);
  assert.deepEqual(out.map((e) => e.catalog_id), ["1", "2", "1"]);
  assert.deepEqual(requests.map((r) => new URL(r.url).searchParams.get("ids")), ["2", "1"]);
});

test("unknown ids are not_found", async () => {
  const { resolver } = setup({ 1: song("1") });
  await assert.rejects(resolver.resolve(["am:song:1", "am:song:404"]), {
    code: codes.not_found,
    message: /404/,
  });
});

test("401 refreshes the token once and retries", async () => {
  const { resolver, requests, refreshes } = setup({ 1: song("1") }, { statuses: [401] });
  await resolver.resolve(["am:song:1"]);
  assert.equal(refreshes(), 1);
  assert.deepEqual(requests.map((r) => r.headers.Authorization), ["Bearer t1", "Bearer t2"]);
});

test("persistent failures are upstream errors", async () => {
  const a = setup({ 1: song("1") }, { statuses: [401, 401] });
  await assert.rejects(a.resolver.resolve(["am:song:1"]), { code: codes.upstream, message: /401/ });
  const b = setup({ 1: song("1") }, { statuses: [503] });
  await assert.rejects(b.resolver.resolve(["am:song:1"]), { code: codes.upstream, message: /503/ });
});

test("large requests are batched", async () => {
  const catalog = Object.fromEntries(Array.from({ length: 250 }, (_, i) => [String(i + 1), song(String(i + 1))]));
  const { resolver, requests } = setup(catalog);
  const out = await resolver.resolve(Object.keys(catalog).map((id) => `am:song:${id}`));
  assert.equal(out.length, 250);
  assert.equal(requests.length, 3);
});

function routed(routes) {
  const requests = [];
  const tokens = { get: async () => "t", refresh: async () => "t" };
  const fetch = async (url) => {
    const u = new URL(url);
    requests.push(u.pathname + u.search);
    const body = routes[u.pathname];
    return { ok: body !== undefined, status: body === undefined ? 404 : 200, json: async () => body };
  };
  return { resolver: new CatalogResolver({ tokens, storefront: async () => "gb", fetch }), requests };
}

const playableSong = (id, attrs = {}) => song(id, { playParams: { id, kind: "song" }, ...attrs });

const albumBody = {
  data: [
    {
      id: "50",
      type: "albums",
      attributes: {
        name: "Record",
        artistName: "Band",
        releaseDate: "2013-05-17",
        trackCount: 3,
        artwork: { url: "art/{w}x{h}" },
      },
      relationships: {
        artists: { data: [{ id: "9", type: "artists" }] },
        tracks: {
          data: [
            playableSong("3", { trackNumber: 1, discNumber: 2 }),
            playableSong("1", { trackNumber: 1, discNumber: 1 }),
            { id: "v1", type: "music-videos", attributes: { playParams: {} } },
            playableSong("2", { trackNumber: 2, discNumber: 1 }),
          ],
        },
      },
    },
  ],
};

test("albums expand to playable tracks in disc order", async () => {
  const { resolver, requests } = routed({ "/v1/catalog/gb/albums/50": albumBody });
  const detail = await resolver.album({ id: "50" });
  assert.equal(detail.album.title, "Record");
  assert.equal(detail.album.artist_id, "9");
  assert.equal(detail.album.release_date, "2013-05-17");
  assert.deepEqual(detail.tracks.map((t) => t.catalog_id), ["1", "2", "3"]);
  assert.equal(detail.tracks[0].album_id, "50");
  const entries = await resolver.resolve(["am:album:50", "am:song:2"]);
  assert.deepEqual(entries.map((e) => e.uri), ["am:song:1", "am:song:2", "am:song:3", "am:song:2"]);
  assert.equal(requests.length, 1);
  await assert.rejects(resolver.resolve(["am:album:51"]), { code: codes.not_found });
});

test("search maps songs, albums and artists", async () => {
  const { resolver, requests } = routed({
    "/v1/catalog/gb/search": {
      results: {
        songs: { data: [playableSong("4", { url: "https://music.apple.com/gb/album/x/77?i=4" }), song("5")] },
        albums: { data: albumBody.data },
        artists: { data: [{ id: "9", type: "artists", attributes: { name: "Band" } }] },
      },
    },
  });
  const r = await resolver.search({ term: "a b", limit: 3 });
  assert.deepEqual(r.songs.map((s) => [s.catalog_id, s.album_id]), [["4", "77"]]);
  assert.equal(r.albums[0].uri, "am:album:50");
  assert.deepEqual(r.artists, [{ id: "9", name: "Band", artwork_url: null }]);
  assert.match(requests[0], /term=a\+b&types=songs%2Calbums%2Cartists&limit=3/);
});

test("artist albums are sorted newest first", async () => {
  const album = (id, date) => ({ id, type: "albums", attributes: { name: id, releaseDate: date } });
  const { resolver } = routed({
    "/v1/catalog/gb/artists/9": { data: [{ id: "9", type: "artists", attributes: { name: "Band" } }] },
    "/v1/catalog/gb/artists/9/albums": { data: [album("old", "2001-01-01"), album("new", "2020-01-01")] },
  });
  const r = await resolver.artist({ id: "9" });
  assert.deepEqual(r.albums.map((a) => a.id), ["new", "old"]);
  await assert.rejects(resolver.artist({ id: "8" }), { code: codes.not_found });
});
