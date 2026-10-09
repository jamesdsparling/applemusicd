const test = require("node:test");
const assert = require("node:assert/strict");
const { PageLibrary } = require("../src/apple/library");
const { codes } = require("../src/core/errors");

function setup(responses) {
  const calls = [];
  const engine = {
    async api(path, query) {
      calls.push([path, query]);
      const r = responses[path];
      if (r instanceof Error) throw r;
      return typeof r === "function" ? r(query) : r;
    },
  };
  return { library: new PageLibrary({ engine }), calls };
}

const catalogAlbum = { id: "617154241", type: "albums", attributes: { name: "RAM", artistName: "Daft Punk" } };

test("library albums map to catalog albums and skip unmatched ones", async () => {
  const { library, calls } = setup({
    "/v1/me/library/albums": {
      data: [
        { id: "l.1", attributes: { name: "RAM", artwork: { url: "lib/{w}x{h}" } }, relationships: { catalog: { data: [catalogAlbum] } } },
        { id: "l.2", attributes: { name: "Uploaded" }, relationships: { catalog: { data: [] } } },
      ],
      next: "/v1/me/library/albums?offset=2",
      meta: { total: 40 },
    },
  });
  const page = await library.albums({ offset: 0, limit: 2 });
  assert.deepEqual(page.items.map((a) => [a.id, a.uri, a.artwork_url]), [["617154241", "am:album:617154241", "lib/{w}x{h}"]]);
  assert.equal(page.next, 2);
  assert.equal(page.total, 40);
  assert.deepEqual(calls[0], ["/v1/me/library/albums", { offset: 0, limit: 2, include: "catalog" }]);
});

test("playlists collect pages of tracks by catalog id", async () => {
  const track = (n, catalogId) => ({
    id: `i.${n}`,
    attributes: { name: `T${n}`, artistName: "A", playParams: catalogId ? { catalogId } : { id: `i.${n}` } },
  });
  const { library } = setup({
    "/v1/me/library/playlists/p.1": { data: [{ id: "p.1", attributes: { name: "Mix", description: { standard: "d" } } }] },
    "/v1/me/library/playlists/p.1/tracks": (q) =>
      q.offset === 0 ? { data: [track(1, "11"), track(2)], next: "x" } : { data: [track(3, "33")] },
  });
  const r = await library.playlist({ id: "p.1" });
  assert.deepEqual(r.playlist, { id: "p.1", name: "Mix", description: "d", artwork_url: null });
  assert.deepEqual(r.tracks.map((t) => t.uri), ["am:song:11", "am:song:33"]);
});

test("auth failures are not_authorized, others upstream", async () => {
  const unauth = Object.assign(new Error("not signed in to Apple Music"), { status: 401 });
  const a = setup({ "/v1/me/library/albums": unauth });
  await assert.rejects(a.library.albums({}), { code: codes.not_authorized });
  const b = setup({ "/v1/me/library/artists": new Error("boom") });
  await assert.rejects(b.library.artists({}), { code: codes.upstream });
});
