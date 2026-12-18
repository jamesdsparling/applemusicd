const test = require("node:test");
const assert = require("node:assert/strict");
const { LibraryDb, sortKey, ftsQuery } = require("../src/library/db");
const { LibrarySync } = require("../src/library/sync");
const { fakeAppleLibrary } = require("../src/core/fake-apple");
const { AmpLibrary } = require("../src/apple/library");
const { AmpClient } = require("../src/apple/client");

function setup(opts) {
  const apple = fakeAppleLibrary(opts);
  const live = new AmpLibrary({ client: { api: apple.get } });
  const db = new LibraryDb();
  let t = 1_000_000;
  const sync = new LibrarySync({ db, get: (p, q) => live.get(p, q), now: () => t, delay: async () => {} });
  const events = [];
  sync.on("changed", (e) => events.push(e.kinds));
  return { apple, db, sync, events, advance: (ms) => (t += ms) };
}

test("sort keys ignore case, accents, leading punctuation and a leading 'the' for artists", () => {
  assert.equal(sortKey("Ólafur"), "olafur");
  assert.equal(sortKey("(What's the Story)"), "what's the story)");
  assert.equal(sortKey("The Beatles", { article: true }), "beatles");
  assert.equal(sortKey("The Beatles"), "the beatles");
  assert.equal(ftsQuery('daft "punk'), '"daft"* "punk"*');
  assert.equal(ftsQuery("  !! "), null);
});

test("catalog id lookups use an index", () => {
  const db = new LibraryDb();
  for (const table of ["songs", "albums", "artists"]) {
    const plan = db.db.prepare(`explain query plan select * from ${table} where catalog_id = ?`).all("1");
    assert.match(plan.map((r) => r.detail).join(" "), /USING INDEX/, table);
  }
});

test("a full sync fills every collection and reports what changed", async () => {
  const { db, sync, events } = setup();
  assert.deepEqual(await sync.full(), ["songs", "albums", "artists", "playlists"]);
  assert.equal(db.count("songs"), 90);
  assert.equal(db.songs({ sort: "added_newest", limit: 1 }).items[0].title, "Song 30.1");
  assert.equal(db.row("songs", "i.3001").uri, "am:library-song:i.3001");
  assert.equal(db.album("l.30").album.catalog_id, null);
  assert.equal(sync.status().state, "idle");
  assert.deepEqual(await sync.full(), []);
  assert.deepEqual(events, [["songs", "albums", "artists", "playlists"]]);
});

test("dropped pages are retried, persistent gaps keep the previous copy", async () => {
  const { apple, db, sync } = setup();
  apple.state.failures.set("/v1/me/library/songs@100", { times: 1, empty: true });
  await sync.full();
  assert.equal(db.count("songs"), 90);
  apple.state.albums[0].attributes.name = "Renamed";
  apple.state.failures.set("/v1/me/library/albums@0", { times: 1, empty: true });
  await sync.full(["albums"]);
  assert.equal(db.count("albums"), 30);
  assert.equal(db.album("l.1").album.title, "Renamed");

  const base = apple.state.songs.slice();
  apple.state.songs.push(...Array.from({ length: 300 }, (_, i) => ({ ...base[i % base.length], id: `i.x${i}` })));
  apple.state.failures.set("/v1/me/library/songs@100", { times: 10, empty: true });
  await sync.full(["songs"]);
  assert.equal(sync.status().state, "error");
  assert.match(sync.status().error, /songs: got/);
  assert.equal(db.count("songs"), 90);
});

test("errors are not retried on top of the client", async () => {
  const { apple, db, sync } = setup();
  apple.state.failures.set("/v1/me/library/songs@0", { times: 1, status: 503 });
  await sync.full(["songs"]);
  assert.equal(sync.status().state, "error");
  assert.equal(apple.state.requests.filter(([path]) => path === "/v1/me/library/songs").length, 1);
  await sync.full(["songs"]);
  assert.equal(db.count("songs"), 90);
});

test("a page whose fetch times out once still syncs through the client", async () => {
  const apple = fakeAppleLibrary();
  const base = apple.state.songs.slice();
  apple.state.songs.push(...Array.from({ length: 300 }, (_, i) => ({ ...base[i % base.length], id: `i.x${i}` })));
  let thrown = 0;
  const fetch = async (url) => {
    const query = Object.fromEntries(url.searchParams);
    if (url.pathname === "/v1/me/library/songs" && query.offset === "100" && !thrown++) throw new Error("The operation was aborted due to timeout");
    const body = await apple.get(url.pathname, query);
    return { status: 200, ok: true, headers: new Headers(), text: async () => JSON.stringify(body) };
  };
  const client = new AmpClient({ tokens: { get: async () => "dev" }, userToken: () => "user", fetch, delay: async () => {} });
  const live = new AmpLibrary({ client });
  const db = new LibraryDb();
  const sync = new LibrarySync({ db, get: (p, q) => live.get(p, q), delay: async () => {} });
  await sync.full(["songs"]);
  assert.equal(thrown, 2);
  assert.equal(sync.status().state, "idle");
  assert.equal(db.count("songs"), 390);
});

test("a tick queued behind a rate-limited pass does not run during the cooldown", async () => {
  const { apple, sync } = setup();
  apple.state.failures.set("/v1/me/library/songs@0", { times: 1, status: 429 });
  const full = sync.full(["songs"]);
  const tick = sync.quick();
  await full;
  apple.state.requests.length = 0;
  assert.deepEqual(await tick, []);
  assert.equal(apple.state.requests.length, 0);
  assert.match(sync.status().error, /rate limited/);
});

test("a 429 stops the whole pass and ticks wait for the cooldown", async () => {
  const { apple, sync, advance } = setup();
  const base = apple.state.songs.slice();
  apple.state.songs.push(...Array.from({ length: 400 }, (_, i) => ({ ...base[i % base.length], id: `i.x${i}` })));
  apple.state.failures.set("/v1/me/library/songs@100", { times: 1, status: 429 });
  apple.state.requests.length = 0;
  await sync.full();
  assert.equal(sync.status().state, "error");
  assert.match(sync.status().error, /rate limited/);
  assert.ok(apple.state.requests.length <= 5, `${apple.state.requests.length} requests`);
  assert.ok(!apple.state.requests.some(([path]) => /albums|artists|playlists/.test(path)));

  apple.state.requests.length = 0;
  advance(15 * 60_000);
  assert.deepEqual(await sync.tick(), []);
  assert.equal(apple.state.requests.length, 0);
  advance(16 * 60_000);
  await sync.tick();
  assert.equal(sync.status().state, "idle");
  assert.equal(sync.status().counts.songs, 490);
});

test("repeated 429s double the cooldown and Retry-After can lengthen it", async () => {
  const { sync, advance } = setup();
  const get = sync.get;
  const limit = (retryAfter) => {
    sync.get = async () => {
      sync.get = get;
      throw Object.assign(new Error("HTTP 429"), { status: 429, retryAfter });
    };
  };
  limit();
  await sync.full();
  assert.equal(sync.cooldownUntil, 1_000_000 + 30 * 60_000);
  advance(31 * 60_000);
  limit();
  await sync.tick();
  assert.equal(sync.cooldownUntil - 1_000_000, 31 * 60_000 + 60 * 60_000);
  advance(61 * 60_000);
  limit(5 * 60 * 60_000);
  await sync.tick();
  assert.equal(sync.cooldownUntil - 1_000_000, 92 * 60_000 + 5 * 60 * 60_000);
});

test("the quick check picks up additions and favourite changes cheaply", async () => {
  const { apple, db, sync, events } = setup();
  await sync.full();
  events.length = 0;
  apple.state.requests.length = 0;
  assert.deepEqual(await sync.quick(), []);
  assert.ok(apple.state.requests.every(([, q]) => q.offset === 0 || q["filter[inFavorites]"]));

  const album = structuredClone(apple.state.albums[0]);
  album.id = "l.99";
  album.attributes.name = "Brand New";
  album.attributes.dateAdded = "2026-02-01T00:00:00Z";
  apple.state.albums.push(album);
  apple.state.albums[1].attributes.inFavorites = !apple.state.albums[1].attributes.inFavorites;
  assert.deepEqual(await sync.quick(), ["albums"]);
  assert.equal(db.albums({ sort: "added_newest", limit: 1 }).items[0].title, "Brand New");

  apple.state.songs[0].attributes.inFavorites = !apple.state.songs[0].attributes.inFavorites;
  assert.deepEqual(await sync.quick(), ["songs"]);
  assert.equal(db.row("songs", apple.state.songs[0].id).favourite, apple.state.songs[0].attributes.inFavorites);
});

test("the quick check does not re-list songs Apple lists without play params", async () => {
  const { apple, db, sync } = setup();
  delete apple.state.songs.find((s) => s.id === "i.3001").attributes.playParams;
  delete apple.state.songs[50].attributes.playParams;
  await sync.full();
  assert.equal(db.count("songs"), 88);
  apple.state.requests.length = 0;
  assert.deepEqual(await sync.quick(), []);
  const listings = apple.state.requests.filter(([p, q]) => p.endsWith("/songs") && !q["filter[inFavorites]"]);
  assert.deepEqual(listings.map(([, q]) => q.limit), [25]);

  apple.state.songs.push({ ...structuredClone(apple.state.songs[1]), id: "i.new" });
  assert.deepEqual(await sync.quick(), ["songs"]);
  assert.equal(db.count("songs"), 89);
});

test("the quick check compares albums with Apple's last order, not with the dates it reports", async () => {
  const apple = fakeAppleLibrary();
  const get = async (path, query) => {
    const body = await apple.get(path, query);
    if (path.endsWith("/albums") && query.sort === "-dateAdded" && query.offset === 0) {
      const [a, b, ...rest] = body.data;
      body.data = [b, a, ...rest];
    }
    return body;
  };
  const live = new AmpLibrary({ client: { api: get } });
  const sync = new LibrarySync({ db: new LibraryDb(), get: (p, q) => live.get(p, q), delay: async () => {} });
  await sync.full();
  apple.state.requests.length = 0;
  assert.deepEqual(await sync.quick(), []);
  const listings = apple.state.requests.filter(([p, q]) => p.endsWith("/albums") && !q["filter[inFavorites]"]);
  assert.deepEqual(listings.map(([, q]) => q.limit), [25]);
});

test("signing out is reported as its own state", async () => {
  const { apple, sync } = setup();
  apple.state.failures.set("/v1/me/library/songs@0", { times: 5, status: 401, message: "not signed in" });
  await sync.full();
  assert.equal(sync.status().state, "signed_out");
  assert.equal(sync.status().error, null);
});

test("tick runs a full sync when the last one is old", async () => {
  const { sync, db, advance } = setup();
  await sync.tick();
  const full = db.getMeta("full_at");
  advance(60_000);
  await sync.tick();
  assert.equal(db.getMeta("full_at"), full);
  advance(7 * 60 * 60_000);
  await sync.tick();
  assert.notEqual(db.getMeta("full_at"), full);
});

test("re-signed upload artwork does not count as a change until the stored signatures get old", async () => {
  const { apple, db, sync, advance } = setup();
  let n = 0;
  const sign = () => {
    n += 1;
    const url = `https://store-033.blobstore.apple.com/sq/68/image?X-Amz-Date=2026102${n}T000000Z&X-Amz-Expires=86400&X-Amz-Signature=${n}`;
    apple.state.songs[0].attributes.artwork = { url };
    apple.state.albums[0].attributes.artwork = { url };
    return url;
  };
  sign();
  await sync.full();
  advance(6 * 60 * 60_000);
  sign();
  assert.deepEqual(await sync.full(), []);
  advance(7 * 60 * 60_000);
  const url = sign();
  assert.deepEqual(await sync.full(), ["songs", "albums"]);
  assert.equal(db.row("songs", apple.state.songs[0].id).artwork_url, url);
  apple.state.songs[0].attributes.artwork = { url: url.replace("/68/", "/69/") };
  assert.deepEqual(await sync.full(), ["songs"]);
});

test("recent local favourite changes survive a sync that still reports the old state", async () => {
  const { apple, db, sync, advance } = setup();
  await sync.full();
  db.setFavourites("albums", ["l.1"], true);
  sync.pin(["l.1"], true);
  assert.deepEqual(await sync.quick(), []);
  assert.equal(db.album("l.1").album.favourite, true);
  await sync.full(["albums"]);
  assert.equal(db.album("l.1").album.favourite, true);
  advance(10 * 60_000);
  assert.deepEqual(await sync.quick(), ["albums"]);
  assert.equal(db.album("l.1").album.favourite, apple.state.albums[0].attributes.inFavorites);
});

test("items repeated across pages while the library shifts are stored once", async () => {
  const { apple, db, sync } = setup();
  const realGet = apple.get;
  apple.get = async (path, query) => {
    const body = await realGet(path, query);
    if (path === "/v1/me/library/songs" && query.offset === 0) body.data = [...body.data, body.data[0]];
    return body;
  };
  const live = new AmpLibrary({ client: { api: apple.get } });
  sync.get = (p, q) => live.get(p, q);
  await sync.full(["songs"]);
  assert.equal(sync.status().state, "idle");
  assert.equal(db.count("songs"), 90);
});

function gated(sync, match) {
  const inner = sync.get;
  let open;
  const gate = new Promise((r) => (open = r));
  let reached;
  const arrived = new Promise((r) => (reached = r));
  sync.get = async (p, q) => {
    const body = await inner(p, q);
    if (match(p, q)) {
      reached();
      await gate;
    }
    return body;
  };
  return { open, arrived, restore: () => (sync.get = inner) };
}

test("a sync requested while another runs is queued, not dropped", async () => {
  const { db, sync } = setup();
  const g = gated(sync, (p) => p === "/v1/me/library/albums");
  const first = sync.full(["albums"]);
  await g.arrived;
  const second = sync.full(["songs"]);
  g.restore();
  g.open();
  assert.deepEqual(await first, ["albums"]);
  assert.deepEqual(await second, ["songs"]);
  assert.equal(db.count("songs"), 90);
});

test("only a sync of every kind counts as the full sync", async () => {
  const { db, sync, advance } = setup();
  await sync.full();
  const full = db.getMeta("full_at");
  advance(60_000);
  await sync.full(["songs", "albums", "artists"]);
  assert.equal(db.getMeta("full_at"), full);
});

test("a removal made while a sync is fetching is not undone by it", async () => {
  const { MirrorLibrary } = require("../src/library");
  const apple = fakeAppleLibrary();
  const live = new AmpLibrary({ client: { api: (p, q) => apple.get(p, q) } });
  const mirror = new MirrorLibrary({ live, write: apple.write, delay: async () => {}, resyncDelay: 60_000 });
  await mirror.sync.full();
  assert.ok(mirror.db.album("l.5"));
  apple.state.albums[0].attributes.name = "Renamed";
  const g = gated(mirror.sync, (p) => p === "/v1/me/library/albums");
  const running = mirror.sync.full(["songs", "albums"]);
  await g.arrived;
  await mirror.setInLibrary({ uri: "am:library-album:l.5", in_library: false });
  g.restore();
  g.open();
  await running;
  mirror.stop();
  assert.equal(mirror.db.album("l.5"), null);
  assert.equal(mirror.db.row("songs", "i.501"), null);
});

test("playlist tracks are cached and refreshed in the background", async () => {
  const { MirrorLibrary } = require("../src/library/index");
  const apple = fakeAppleLibrary();
  const live = new AmpLibrary({ client: { api: apple.get } });
  let t = 1_000_000;
  const library = new MirrorLibrary({ db: new LibraryDb(), live, write: async () => {}, now: () => t });
  const events = [];
  library.on("changed", (e) => events.push(e.kinds));
  const count = () => apple.state.requests.filter((r) => String(r[0] ?? r.path ?? r).includes("playlists/p.1/tracks")).length;

  const first = await library.playlist({ id: "p.1" });
  assert.equal(first.tracks.length, 5);
  const fetched = count();
  assert.ok(fetched > 0);

  await library.playlist({ id: "p.1" });
  assert.equal(count(), fetched);

  t += 120_000;
  apple.state.playlistTracks["p.1"] = apple.state.playlistTracks["p.1"].slice(0, 3);
  const stale = await library.playlist({ id: "p.1" });
  assert.equal(stale.tracks.length, 5);
  await Promise.all(library.refreshing.values());
  assert.deepEqual(events, [["playlists"]]);
  assert.equal((await library.playlist({ id: "p.1" })).tracks.length, 3);
});

test("an added song that Apple lists late still reaches the mirror", async () => {
  const { MirrorLibrary } = require("../src/library");
  const apple = fakeAppleLibrary({ applyAfter: 3 });
  const live = new AmpLibrary({ client: { api: (p, q) => apple.get(p, q) } });
  const mirror = new MirrorLibrary({ live, write: apple.write, delay: async () => {}, resyncDelay: 60_000 });
  await mirror.sync.full();
  await mirror.setInLibrary({ uri: "am:song:777", in_library: true });
  for (let i = 0; i < 50 && !mirror.db.byCatalog("songs", "777"); i++) await new Promise((r) => setImmediate(r));
  mirror.stop();
  assert.ok(mirror.db.byCatalog("songs", "777"));
});

test("an added song that the newest-items listing shows before the full listing still reaches the mirror", async () => {
  const { MirrorLibrary } = require("../src/library");
  const apple = fakeAppleLibrary();
  let hidden = 3;
  const get = async (p, q) => {
    const body = await apple.get(p, q);
    if (p === "/v1/me/library/songs" && q.include && hidden > 0) {
      hidden--;
      return { ...body, data: body.data.filter((i) => i.id !== "i.add777"), meta: { total: body.meta.total - 1 } };
    }
    return body;
  };
  const live = new AmpLibrary({ client: { api: get } });
  const mirror = new MirrorLibrary({ live, write: apple.write, delay: async () => {}, resyncDelay: 60_000 });
  await mirror.sync.full();
  hidden = 3;
  await mirror.setInLibrary({ uri: "am:song:777", in_library: true });
  for (let i = 0; i < 200 && !mirror.db.byCatalog("songs", "777"); i++) await new Promise((r) => setImmediate(r));
  mirror.stop();
  assert.ok(mirror.db.byCatalog("songs", "777"));
});

async function listedAfter(uri, in_library) {
  const { MirrorLibrary } = require("../src/library");
  const apple = fakeAppleLibrary();
  const live = new AmpLibrary({ client: { api: (p, q) => apple.get(p, q) } });
  const mirror = new MirrorLibrary({ live, write: apple.write, delay: async () => {}, resyncDelay: 0 });
  await mirror.sync.full();
  apple.state.requests.length = 0;
  await mirror.setInLibrary({ uri, in_library });
  for (let i = 0; i < 200 && !apple.state.requests.some(([p, q]) => q.limit === 100); i++) await new Promise((r) => setTimeout(r, 1));
  while (mirror.sync.running) await mirror.sync.running;
  mirror.stop();
  const listed = new Set(apple.state.requests.filter(([, q]) => q.limit === 100).map(([p]) => p.replace("/v1/me/library/", "")));
  const probed = new Set(apple.state.requests.filter(([, q]) => q.limit < 100 && q.offset === 0).map(([p]) => p.replace("/v1/me/library/", "")));
  return { listed: [...listed].sort(), probed: [...probed].sort(), mirror };
}

test("adding a song re-lists only songs and probes albums and artists", async () => {
  const { listed, probed, mirror } = await listedAfter("am:song:777", true);
  assert.ok(mirror.db.byCatalog("songs", "777"));
  assert.deepEqual(listed, ["songs"]);
  assert.deepEqual(probed, ["albums", "artists"]);
});

test("adding an album re-lists only albums while the other kinds are unchanged", async () => {
  const { listed, probed, mirror } = await listedAfter("am:album:888", true);
  assert.ok(mirror.db.byCatalog("albums", "888"));
  assert.deepEqual(listed, ["albums"]);
  assert.deepEqual(probed, ["artists", "songs"]);
});

test("removing a song re-lists only songs and probes albums and artists", async () => {
  const { listed, probed, mirror } = await listedAfter("am:library-song:i.701", false);
  assert.equal(mirror.db.row("songs", "i.701"), null);
  assert.deepEqual(listed, ["songs"]);
  assert.deepEqual(probed, ["albums", "artists"]);
});

test("library songs carry the catalog ids of their album and artist when matched", async () => {
  const { db, sync } = setup();
  await sync.full();
  const album = db.album("l.1");
  const song = album.tracks[0];
  assert.equal(song.album_catalog_id, album.album.catalog_id);
  const artistId = song.artist_uri.replace("am:library-artist:", "");
  assert.equal(song.artist_catalog_id, db.artist(artistId).artist.catalog_id);
  assert.equal(db.songs({ limit: 1 }).items[0].album_catalog_id !== undefined, true);
  const unmatched = db.album("l.30").tracks[0];
  assert.equal(unmatched.album_catalog_id, null);
});

test("library playlist uris expand to the playlist's tracks", async () => {
  const { fakeServices } = require("../src/core/fake");
  const { codes } = require("../src/core/errors");
  const { library, resolver, apple } = fakeServices();
  await library.sync.full();
  library.stop();
  const ids = (id) => apple.state.playlistTracks[id].map((s) => s.id);
  const out = await resolver.resolve(["am:library-song:i.501", "am:library-playlist:p.1", "am:library-playlist:p.2"]);
  assert.deepEqual(
    out.map((s) => s.library_id),
    ["i.501", ...ids("p.1"), ...ids("p.2")],
  );
  await assert.rejects(resolver.resolve(["am:library-playlist:p.9"]), { code: codes.not_found });
});

test("queue.set and queue.add reject an empty library playlist and leave the queue alone", async () => {
  const fs = require("node:fs");
  const os = require("node:os");
  const path = require("node:path");
  const net = require("node:net");
  const { fakeServices, FakeEngine } = require("../src/core/fake");
  const { Player } = require("../src/core/player");
  const { startServer } = require("../src/rpc/server");
  const { codes } = require("../src/core/errors");
  const { library, resolver, apple } = fakeServices();
  await library.sync.full();
  library.stop();
  apple.state.playlistTracks["p.2"] = [];
  const player = new Player({ engine: new FakeEngine(), resolver });
  const socketPath = path.join(fs.mkdtempSync(path.join(os.tmpdir(), "amd-test-")), "socket");
  const handle = await startServer({ player, library, socketPath });
  const socket = net.connect(socketPath);
  socket.setEncoding("utf8");
  const replies = new Map();
  let buf = "";
  socket.on("data", (chunk) => {
    buf += chunk;
    let nl;
    while ((nl = buf.indexOf("\n")) >= 0) {
      const msg = JSON.parse(buf.slice(0, nl));
      buf = buf.slice(nl + 1);
      replies.get(msg.id)?.(msg);
    }
  });
  let next = 1;
  const call = (method, params) =>
    new Promise((resolve) => {
      const id = next++;
      replies.set(id, resolve);
      socket.write(JSON.stringify({ jsonrpc: "2.0", id, method, params }) + "\n");
    });
  try {
    await call("queue.set", { uris: ["am:library-playlist:p.1"] });
    const before = await call("queue.get", {});
    for (const method of ["queue.set", "queue.add"]) {
      const reply = await call(method, { uris: ["am:library-playlist:p.2"] });
      assert.equal(reply.error?.code, codes.not_found, method);
      assert.match(reply.error.message, /playlist is empty/);
    }
    assert.deepEqual((await call("queue.get", {})).result, before.result);
    assert.equal(before.result.items.length, 5);
  } finally {
    socket.destroy();
    await handle.close();
  }
});
