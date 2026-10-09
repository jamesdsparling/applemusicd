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
