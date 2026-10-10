const test = require("node:test");
const assert = require("node:assert/strict");
const { AmpLibrary } = require("../src/apple/library");
const { librarySong } = require("../src/apple/library-map");
const { combinedResolver } = require("../src/core/resolve");
const { codes } = require("../src/core/errors");

function setup(responses) {
  const calls = [];
  const engine = {
    async api(path, query) {
      calls.push([path, query]);
      const r = responses[path];
      if (r instanceof Error) throw r;
      if (r === undefined) throw Object.assign(new Error("not found"), { status: 404 });
      return typeof r === "function" ? r(query) : r;
    },
  };
  return { library: new AmpLibrary({ client: engine }), calls };
}

const libSong = (n, catalogId, extra = {}) => ({
  id: `i.${n}`,
  type: "library-songs",
  attributes: {
    name: `T${n}`,
    artistName: "A",
    playParams: catalogId ? { id: `i.${n}`, catalogId } : { id: `i.${n}` },
    ...extra,
  },
  relationships: { albums: { data: [{ id: "l.1" }] }, artists: { data: [{ id: "r.1" }] } },
});

test("library songs keep library ids and fall back to library uris", () => {
  const matched = librarySong(libSong(1, "11", { inFavorites: true }));
  assert.equal(matched.uri, "am:song:11");
  assert.equal(matched.library_id, "i.1");
  assert.equal(matched.album_uri, "am:library-album:l.1");
  assert.equal(matched.artist_uri, "am:library-artist:r.1");
  assert.equal(matched.favourite, true);
  const upload = librarySong(libSong(2, null));
  assert.equal(upload.uri, "am:library-song:i.2");
  assert.equal(upload.catalog_id, null);
  assert.equal(librarySong({ id: "i.3", attributes: { name: "gone" } }), null);
});

test("library albums carry favourite and date added", async () => {
  const { library, calls } = setup({
    "/v1/me/library/albums/l.1": {
      data: [
        {
          id: "l.1",
          attributes: { name: "RAM", artistName: "Daft Punk", dateAdded: "2026-01-01T00:00:00Z", inFavorites: true },
          relationships: { catalog: { data: [{ id: "617154241" }] } },
        },
      ],
    },
    "/v1/me/library/albums/l.1/tracks": { data: [] },
  });
  const { album } = await library.album({ id: "l.1" });
  assert.deepEqual(
    [album.uri, album.catalog_id, album.favourite, album.date_added],
    ["am:library-album:l.1", "617154241", true, "2026-01-01T00:00:00Z"],
  );
  assert.equal(calls[0][1].extend, "inFavorites,dateAdded");
});

test("library album detail lists its library tracks in disc order", async () => {
  const { library } = setup({
    "/v1/me/library/albums/l.1": { data: [{ id: "l.1", attributes: { name: "RAM" } }] },
    "/v1/me/library/albums/l.1/tracks": {
      data: [libSong(2, "22", { trackNumber: 2, discNumber: 1 }), libSong(1, "11", { trackNumber: 1, discNumber: 1 })],
    },
  });
  const r = await library.album({ id: "l.1" });
  assert.deepEqual(r.tracks.map((t) => t.uri), ["am:song:11", "am:song:22"]);
});

test("library uris expand through the library", async () => {
  const { library } = setup({
    "/v1/me/library/songs": (q) => ({ data: q.ids.split(",").filter((id) => id !== "i.9").map((id) => libSong(id.slice(2), null)) }),
  });
  const resolver = combinedResolver({ library, catalog: { expand: async (p) => p.map(() => []) } });
  const out = await resolver.resolve(["am:library-song:i.5"]);
  assert.deepEqual(out.map((s) => [s.uri, s.library_id]), [["am:library-song:i.5", "i.5"]]);
  await assert.rejects(resolver.resolve(["am:library-song:i.9"]), { code: codes.not_found });
});

test("playlists collect pages of tracks", async () => {
  const { library } = setup({
    "/v1/me/library/playlists/p.1": { data: [{ id: "p.1", attributes: { name: "Mix", description: { standard: "d" } } }] },
    "/v1/me/library/playlists/p.1/tracks": (q) =>
      q.offset === 0 ? { data: [libSong(1, "11"), libSong(2, null)], next: "x" } : { data: [libSong(3, "33")] },
  });
  const r = await library.playlist({ id: "p.1" });
  assert.deepEqual(r.playlist, { uri: "am:library-playlist:p.1", id: "p.1", name: "Mix", description: "d", artwork_url: null });
  assert.deepEqual(r.tracks.map((t) => t.uri), ["am:song:11", "am:library-song:i.2", "am:song:33"]);
});

test("auth failures are not_authorized, others upstream", async () => {
  const unauth = Object.assign(new Error("not signed in to Apple Music"), { status: 401 });
  await assert.rejects(setup({ "/v1/me/library/albums/l.1": unauth }).library.album({ id: "l.1" }), { code: codes.not_authorized });
  await assert.rejects(setup({ "/v1/me/library/artists/r.1": new Error("boom") }).library.artist({ id: "r.1" }), { code: codes.upstream });
});

test("library pins map albums, artists and playlists and skip other types", async () => {
  const { library, calls } = setup({
    "/v1/me/library/pins": {
      data: [
        { id: "p.1", type: "library-playlists", attributes: { name: "Mix" }, meta: { libraryPin: { action: "play" } } },
        { id: "l.1", type: "library-albums", attributes: { name: "Alb", artistName: "Ar" } },
        { id: "r.1", type: "library-artists", attributes: { name: "Ar" } },
        { id: "x", type: "stations", attributes: { name: "Radio" } },
      ],
    },
  });
  const pins = await library.pins();
  assert.deepEqual(
    pins.map((p) => [p.uri, p.kind, p.title, p.subtitle, p.action]),
    [
      ["am:library-playlist:p.1", "playlist", "Mix", "", "play"],
      ["am:library-album:l.1", "album", "Alb", "Ar", null],
      ["am:library-artist:r.1", "artist", "Ar", "", null],
    ],
  );
  assert.equal(calls[0][1].meta, "libraryPin");
});
