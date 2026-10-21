const test = require("node:test");
const assert = require("node:assert/strict");
const net = require("node:net");
const fs = require("node:fs");
const os = require("node:os");
const path = require("node:path");
const { Player } = require("../src/core/player");
const { FakeEngine, fakeResolver, fakeServices } = require("../src/core/fake");
const { startServer } = require("../src/rpc/server");
const { createValidators, schema } = require("../src/rpc/validate");

const validators = createValidators();
const flush = () => new Promise((r) => setImmediate(r));

function tmpSocket() {
  const dir = fs.mkdtempSync(path.join(os.tmpdir(), "amd-test-"));
  return path.join(dir, "run", "socket");
}

class Client {
  constructor(socketPath) {
    this.socket = net.connect(socketPath);
    this.nextId = 1;
    this.pending = new Map();
    this.notifications = [];
    this.raw = [];
    let buf = "";
    this.socket.setEncoding("utf8");
    this.socket.on("data", (chunk) => {
      buf += chunk;
      let nl;
      while ((nl = buf.indexOf("\n")) >= 0) {
        const msg = JSON.parse(buf.slice(0, nl));
        buf = buf.slice(nl + 1);
        this.raw.push(msg);
        if ("method" in msg) {
          const v = validators.notifications[msg.method];
          assert.ok(v, `unknown notification ${msg.method}`);
          assert.ok(v(msg.params), `${msg.method}: ${validators.describe(v)}`);
          this.notifications.push(msg);
        } else this.pending.get(msg.id)?.(msg);
      }
    });
  }

  ready() {
    return new Promise((r) => this.socket.once("connect", r));
  }

  send(obj) {
    this.socket.write(JSON.stringify(obj) + "\n");
  }

  rawRequest(obj) {
    return new Promise((resolve) => {
      this.pending.set(obj.id, resolve);
      this.send(obj);
    });
  }

  async call(method, params) {
    const id = this.nextId++;
    const res = await this.rawRequest({ jsonrpc: "2.0", id, method, ...(params ? { params } : {}) });
    if (res.error) {
      const e = new Error(res.error.message);
      e.code = res.error.code;
      throw e;
    }
    const v = validators.methods[method].result;
    assert.ok(v(res.result), `${method} result: ${validators.describe(v)} ${JSON.stringify(res.result)}`);
    return res.result;
  }

  close() {
    this.socket.destroy();
  }
}

async function setup(t, { resolver } = {}) {
  const socketPath = tmpSocket();
  const engine = new FakeEngine();
  const services = fakeServices();
  const player = new Player({ engine, resolver: resolver ?? services.resolver });
  const library = services.library;
  const handle = await startServer({ player, library, socketPath });
  const clients = [];
  const connect = async () => {
    const c = new Client(socketPath);
    clients.push(c);
    await c.ready();
    return c;
  };
  t.after(async () => {
    clients.forEach((c) => c.close());
    await handle.close();
  });
  return { socketPath, engine, player, library, apple: services.apple, connect };
}

test("ping and version", async (t) => {
  const { connect } = await setup(t);
  const c = await connect();
  assert.deepEqual(await c.call("system.ping"), {});
  assert.equal((await c.call("system.version")).protocol, schema.protocol);
});

test("socket is private", async (t) => {
  const { socketPath } = await setup(t);
  assert.equal(fs.statSync(socketPath).mode & 0o777, 0o600);
});

test("parse error, invalid request, unknown method", async (t) => {
  const { connect } = await setup(t);
  const c = await connect();
  const got = new Promise((r) => c.pending.set(null, r));
  c.socket.write("{nope\n");
  assert.equal((await got).error.code, schema.errors.parse_error);
  assert.equal((await c.rawRequest({ id: 5, method: "system.ping" })).error.code, schema.errors.invalid_request);
  await assert.rejects(c.call("system.nope"), { code: schema.errors.method_not_found });
});

test("params are validated against the schema", async (t) => {
  const { connect } = await setup(t);
  const c = await connect();
  await assert.rejects(c.call("queue.add", { uris: "am:song:1" }), { code: schema.errors.invalid_params });
  await assert.rejects(c.call("queue.add", { uris: [], extra: 1 }), { code: schema.errors.invalid_params });
  await assert.rejects(c.call("queue.add", { uris: ["am:song:1"], at: "later" }), { code: schema.errors.invalid_params });
  await assert.rejects(c.call("queue.add", { uris: ["am:song:1"], at: 5 }), { code: schema.errors.invalid_params });
  await assert.rejects(c.call("player.set_volume", { volume: 101 }), { code: schema.errors.invalid_params });
  await assert.rejects(c.call("player.seek", { position_ms: -1 }), { code: schema.errors.invalid_params });
  await assert.rejects(c.call("system.ping", { x: 1 }), { code: schema.errors.invalid_params });
});

test("domain errors carry their codes", async (t) => {
  const { connect } = await setup(t);
  const c = await connect();
  await assert.rejects(c.call("queue.add", { uris: ["bogus"] }), { code: schema.errors.not_found });
  await assert.rejects(c.call("queue.remove", { ids: [42] }), { code: schema.errors.not_found });
  await assert.rejects(c.call("player.seek", { offset_ms: 1000 }), { code: schema.errors.playback });
});

test("full flow with schema-valid results", async (t) => {
  const { connect } = await setup(t);
  const c = await connect();
  const { ids } = await c.call("queue.add", { uris: ["am:song:1", "am:song:2"] });
  assert.deepEqual(ids, [1, 2]);
  const q = await c.call("queue.get");
  assert.equal(q.items.length, 2);
  assert.equal((await c.call("player.play")).current_id, 1);
  await flush();
  assert.equal((await c.call("player.status")).state, "playing");
  assert.equal((await c.call("player.seek", { position_ms: 30_000 })).position_ms, 30_000);
  assert.equal((await c.call("player.pause")).state, "paused");
  assert.equal((await c.call("player.next")).current_id, 2);
  assert.equal((await c.call("player.set_volume", { volume: 25 })).volume, 25);
  assert.equal((await c.call("queue.move", { id: 2, to: 0 })).version, 2);
  assert.equal((await c.call("queue.clear")).version, 3);
  assert.equal((await c.call("player.stop")).state, "stopped");
});

test("notifications only reach subscribed topics", async (t) => {
  const { connect } = await setup(t);
  const quiet = await connect();
  const queueOnly = await connect();
  const all = await connect();
  await queueOnly.call("system.subscribe", { topics: ["queue"] });
  await all.call("system.subscribe", { topics: ["player", "queue", "mixer"] });
  await quiet.call("queue.add", { uris: ["am:song:1"] });
  await quiet.call("player.play");
  await quiet.call("player.set_volume", { volume: 10 });
  await flush();
  await quiet.call("system.ping");
  await all.call("system.ping");
  await queueOnly.call("system.ping");
  assert.deepEqual(quiet.notifications, []);
  assert.deepEqual(queueOnly.notifications.map((n) => n.method), ["queue.changed"]);
  const methods = new Set(all.notifications.map((n) => n.method));
  assert.deepEqual([...methods].sort(), ["mixer.changed", "player.changed", "queue.changed"]);
});

test("requests without id get no response", async (t) => {
  const { connect, player } = await setup(t);
  const c = await connect();
  c.send({ jsonrpc: "2.0", method: "player.set_volume", params: { volume: 5 } });
  await c.call("system.ping");
  assert.equal(player.status().volume, 5);
  assert.equal(c.raw.length, 1);
});

test("messages split across and packed into chunks", async (t) => {
  const { connect } = await setup(t);
  const c = await connect();
  const results = [];
  c.pending.set(1, (m) => results.push(m.id));
  c.pending.set(2, (m) => results.push(m.id));
  const done = new Promise((r) => c.pending.set(3, (m) => r(results.push(m.id))));
  const a = JSON.stringify({ jsonrpc: "2.0", id: 1, method: "system.ping" });
  const b = JSON.stringify({ jsonrpc: "2.0", id: 2, method: "system.ping" });
  const d = JSON.stringify({ jsonrpc: "2.0", id: 3, method: "system.ping" });
  c.socket.write(a.slice(0, 10));
  await flush();
  c.socket.write(a.slice(10) + "\n" + b + "\n" + d.slice(0, 5));
  await flush();
  c.socket.write(d.slice(5) + "\n");
  await done;
  assert.deepEqual(results.sort(), [1, 2, 3]);
});

test("stale socket is replaced, live one refused", async (t) => {
  const { socketPath, player } = await setup(t);
  await assert.rejects(startServer({ player, socketPath }), (e) => e.code === "DAEMON_RUNNING" && /another daemon/.test(e.message));
  const stale = tmpSocket();
  fs.mkdirSync(path.dirname(stale), { recursive: true });
  fs.writeFileSync(stale, "");
  const handle = await startServer({ player, socketPath: stale });
  await handle.close();
});

test("a subscriber that stops reading is disconnected", async () => {
  const socketPath = tmpSocket();
  const player = new Player({ engine: new FakeEngine(), resolver: fakeResolver });
  const handle = await startServer({ player, socketPath, maxBuffered: 64 * 1024 });
  const socket = net.connect(socketPath);
  await new Promise((r) => socket.once("connect", r));
  socket.write(JSON.stringify({ jsonrpc: "2.0", id: 1, method: "system.subscribe", params: { topics: ["player"] } }) + "\n");
  await new Promise((r) => socket.once("data", r));
  socket.pause();
  const closed = new Promise((r) => socket.once("close", () => r(true)));
  socket.on("error", () => {});
  const big = "x".repeat(16 * 1024);
  for (let i = 0; i < 2000; i++) {
    player.emit("notification", "player.changed", { big });
    if (i % 50 === 0) await flush();
  }
  socket.resume();
  const result = await Promise.race([closed, new Promise((r) => setTimeout(() => r(false), 3000))]);
  socket.destroy();
  await handle.close();
  assert.equal(result, true);
});

test("responses precede notifications caused by later requests", async (t) => {
  const { connect } = await setup(t);
  const c = await connect();
  await c.call("system.subscribe", { topics: ["queue"] });
  c.raw.length = 0;
  const lines = [1, 2, 3].map((id) =>
    JSON.stringify({ jsonrpc: "2.0", id: 10 + id, method: "queue.add", params: { uris: [`am:song:${id}`] } }),
  );
  const done = new Promise((r) => c.pending.set(13, r));
  c.pending.set(11, () => {});
  c.pending.set(12, () => {});
  c.socket.write(lines.join("\n") + "\n");
  await done;
  const seq = c.raw.map((m) => ("id" in m ? `r${m.id}` : `n${m.params.version}`));
  assert.deepEqual(seq, ["n1", "r11", "n2", "r12", "n3", "r13"]);
});

test("a slow catalog lookup does not block other requests", async (t) => {
  let release;
  const gate = new Promise((r) => (release = r));
  const slowResolver = {
    async resolve(uris) {
      await gate;
      return fakeResolver.resolve(uris);
    },
  };
  const { connect } = await setup(t, { resolver: slowResolver });
  const c = await connect();
  const adding = c.call("queue.add", { uris: ["am:song:1"] });
  assert.equal((await c.call("player.set_volume", { volume: 7 })).volume, 7);
  assert.equal((await c.call("queue.get")).items.length, 0);
  release();
  assert.deepEqual((await adding).ids, [1]);
});

test("resolve failures are reported without touching the queue", async (t) => {
  const { connect } = await setup(t);
  const c = await connect();
  await assert.rejects(c.call("queue.add", { uris: ["am:song:0"] }), { code: schema.errors.not_found });
  assert.equal((await c.call("queue.get")).version, 0);
});

test("catalog methods return schema-valid results", async (t) => {
  const { connect } = await setup(t);
  const c = await connect();
  const r = await c.call("catalog.search", { term: "hello", limit: 2 });
  assert.deepEqual(r.songs.map((s) => s.title), ["hello 1", "hello 2"]);
  assert.equal(r.albums[0].uri, "am:album:1");
  const album = await c.call("catalog.album", { id: "7" });
  assert.deepEqual(album.tracks.map((s) => s.track_number), [1, 2, 3]);
  const artist = await c.call("catalog.artist", { id: "1" });
  assert.equal(artist.albums.length, 3);
  await assert.rejects(c.call("catalog.album", { id: "0" }), { code: schema.errors.not_found });
  await assert.rejects(c.call("catalog.search", { term: "" }), { code: schema.errors.invalid_params });
  await assert.rejects(c.call("catalog.search", { term: "x", limit: 26 }), { code: schema.errors.invalid_params });
});

test("queue.set replaces the queue, expands albums and plays from play_index", async (t) => {
  const { connect } = await setup(t);
  const c = await connect();
  await c.call("queue.add", { uris: ["am:song:1"] });
  const s = await c.call("queue.set", { uris: ["am:song:5", "am:album:7"], play_index: 2 });
  const q = await c.call("queue.get");
  assert.deepEqual(q.items.map((i) => i.uri), ["am:song:5", "am:song:701", "am:song:702", "am:song:703"]);
  assert.equal(s.current.uri, "am:song:702");
  await assert.rejects(c.call("queue.set", { uris: ["am:song:5"], play_index: 1 }), {
    code: schema.errors.invalid_params,
  });
  await c.call("queue.add", { uris: ["am:album:8"], at: "next" });
  const q2 = await c.call("queue.get");
  assert.deepEqual(q2.items.slice(3, 6).map((i) => i.uri), ["am:song:801", "am:song:802", "am:song:803"]);
});

test("player.set_mode validates and reports modes", async (t) => {
  const { connect } = await setup(t);
  const c = await connect();
  const s = await c.call("player.set_mode", { repeat: "one", shuffle: true });
  assert.equal(s.repeat, "one");
  assert.equal(s.shuffle, true);
  assert.equal((await c.call("player.set_mode", {})).repeat, "one");
  await assert.rejects(c.call("player.set_mode", { repeat: "twice" }), { code: schema.errors.invalid_params });
});

test("library methods serve the synced copy with sort, filter and search", async (t) => {
  const { connect, library } = await setup(t);
  const c = await connect();
  await c.call("system.subscribe", { topics: ["library"] });
  assert.equal((await c.call("library.status")).counts.albums, 0);
  await library.sync.full();
  const changed = () => c.notifications.find((n) => n.method === "library.changed" && n.params.kinds.length);
  for (let i = 0; i < 100 && !changed(); i++) await new Promise((r) => setTimeout(r, 10));
  const note = changed();
  assert.deepEqual(note.params.kinds, ["songs", "albums", "artists", "playlists"]);
  const status = await c.call("library.status");
  assert.deepEqual(status.counts, { songs: 90, albums: 30, artists: 7, playlists: 2 });
  assert.equal(status.state, "idle");
  const first = await c.call("library.albums", { limit: 20 });
  assert.equal(first.items.length, 20);
  assert.equal(first.next, 20);
  assert.equal(first.total, 30);
  assert.equal(first.items[0].title, "Album 01");
  const newest = await c.call("library.albums", { sort: "added_newest", limit: 1 });
  assert.equal(newest.items[0].title, "Album 30");
  const favs = await c.call("library.albums", { favourites_only: true, limit: 100 });
  assert.equal(favs.total, 10);
  assert.ok(favs.items.every((a) => a.favourite));
  const byArtist = await c.call("library.songs", { sort: "artist", limit: 3 });
  assert.deepEqual(byArtist.items.map((s) => s.artist), ["ABBA", "ABBA", "ABBA"]);
  const artists = await c.call("library.artists", {});
  assert.deepEqual(artists.items.map((a) => a.name), ["ABBA", "The Beatles", "Daft Punk", "Ólafur Arnalds", "Tchaikovsky", "the xx", "Zero 7"]);
  const found = await c.call("library.search", { term: "olafur" });
  assert.equal(found.artists[0].name, "Ólafur Arnalds");
  assert.ok(found.songs.length > 0);
  const playlist = await c.call("library.playlist", { id: "p.1" });
  assert.equal(playlist.tracks.length, 5);
  await assert.rejects(c.call("library.playlist", { id: "p.99" }), { code: schema.errors.not_found });
  await assert.rejects(c.call("library.albums", { limit: 501 }), { code: schema.errors.invalid_params });
  await assert.rejects(c.call("library.albums", { sort: "colour" }), { code: schema.errors.invalid_params });
});

test("library detail, uploads in the queue and favourites", async (t) => {
  const { connect, library, apple } = await setup(t);
  const c = await connect();
  await library.sync.full();
  const album = await c.call("library.album", { id: "l.4" });
  assert.equal(album.album.uri, "am:library-album:l.4");
  const catalogAlbum = await c.call("catalog.album", { id: "6" });
  assert.equal(catalogAlbum.album.favourite, true);
  assert.equal(catalogAlbum.album.library_id, "l.6");
  await c.call("queue.add", { uris: ["am:song:402"] });
  const local = (await c.call("queue.get")).items.at(-1);
  assert.equal(local.library_id, "i.402");
  assert.equal(local.album_uri, "am:library-album:l.4");
  await c.call("queue.clear");
  assert.deepEqual(album.tracks.map((s) => s.uri), ["am:song:401", "am:song:402", "am:song:403"]);
  const artist = await c.call("library.artist", { id: "r.1" });
  assert.equal(artist.artist.name, "The Beatles");
  assert.ok(artist.albums.every((a) => a.artist === "The Beatles"));
  assert.ok(artist.songs.length > 0 && artist.songs.every((s) => s.artist_uri === "am:library-artist:r.1"));
  await c.call("queue.add", { uris: ["am:library-album:l.30", "am:library-song:i.402"] });
  const q = await c.call("queue.get");
  assert.deepEqual(q.items.map((i) => i.uri), [
    "am:library-song:i.3001",
    "am:library-song:i.3002",
    "am:library-song:i.3003",
    "am:song:402",
  ]);
  assert.equal((await c.call("library.album", { id: "l.4" })).album.favourite, false);
  await c.call("library.set_favourite", { uri: "am:library-album:l.4", favourite: true });
  assert.deepEqual(apple.state.requests.at(-1), ["POST /v1/me/favorites", { "ids[albums]": "4" }]);
  assert.equal((await c.call("library.album", { id: "l.4" })).album.favourite, true);
  await c.call("library.set_favourite", { uri: "am:library-song:i.3001", favourite: true });
  assert.deepEqual(apple.state.requests.at(-1), ["POST /v1/me/favorites", { "ids[library-songs]": "i.3001" }]);
  await assert.rejects(c.call("library.set_favourite", { uri: "am:playlist:1", favourite: true }), {
    code: schema.errors.not_found,
  });
});

test("pins are listed, pinned and unpinned, and the limit is explained", async (t) => {
  const { connect } = await setup(t);
  const c = await connect();
  const first = await c.call("library.pins");
  assert.equal(first.limit, 6);
  assert.deepEqual(first.items.map((p) => p.uri), ["am:library-playlist:p.1"]);
  await c.call("library.set_pinned", { uri: "am:library-album:l.4", pinned: true });
  assert.deepEqual((await c.call("library.pins")).items.map((p) => p.uri), ["am:library-playlist:p.1", "am:library-album:l.4"]);
  for (const n of [5, 6, 7, 8]) await c.call("library.set_pinned", { uri: `am:library-album:l.${n}`, pinned: true });
  await assert.rejects(c.call("library.set_pinned", { uri: "am:library-album:l.9", pinned: true }), {
    code: schema.errors.upstream,
    message: /allows 6 pinned items/,
  });
  await c.call("library.set_pinned", { uri: "am:library-album:l.4", pinned: false });
  assert.equal((await c.call("library.pins")).items.length, 5);
  await assert.rejects(c.call("library.set_pinned", { uri: "am:album:4", pinned: true }), { code: schema.errors.not_found });
});

test("artist favourites, adding to and removing from the library, and a live current track", async (t) => {
  const { connect, library, apple } = await setup(t);
  const c = await connect();
  await library.sync.full();
  await c.call("system.subscribe", { topics: ["player"] });

  const favArtists = await c.call("library.artists", { favourites_only: true });
  assert.deepEqual(favArtists.items.map((a) => a.name), ["The Beatles", "Daft Punk", "Tchaikovsky", "the xx"]);
  assert.ok(favArtists.items.every((a) => a.favourite));
  await c.call("library.set_favourite", { uri: "am:library-artist:r.2", favourite: true });
  assert.deepEqual(apple.state.requests.at(-1), ["POST /v1/me/favorites", { "ids[artists]": "101" }]);
  assert.equal((await c.call("library.artist", { id: "r.2" })).artist.favourite, true);

  await c.call("queue.add", { uris: ["am:song:403"] });
  const playing = await c.call("player.play");
  assert.equal(playing.current.in_library, true);
  assert.equal(playing.current.favourite, false);
  c.notifications.length = 0;
  await c.call("library.set_favourite", { uri: "am:song:403", favourite: true });
  for (let i = 0; i < 100 && !c.notifications.length; i++) await new Promise((r) => setTimeout(r, 10));
  assert.equal(c.notifications.at(-1).params.current.favourite, true);
  assert.equal((await c.call("queue.get")).items[0].favourite, true);

  await c.call("library.set_in_library", { uri: "am:song:403", in_library: false });
  assert.deepEqual(apple.state.requests.at(-1), ["DELETE /v1/me/library/songs/i.403", {}]);
  assert.equal((await c.call("player.status")).current.in_library, false);
  assert.deepEqual((await c.call("library.album", { id: "l.4" })).tracks.map((s) => s.uri), ["am:song:401", "am:song:402"]);

  await c.call("library.set_in_library", { uri: "am:song:777", in_library: true });
  assert.deepEqual(apple.state.requests.findLast((r) => r[0].startsWith("POST")), ["POST /v1/me/library", { "ids[songs]": "777" }]);
  const found = (await c.call("catalog.search", { term: "x" })).songs;
  assert.ok(found.every((s) => typeof s.in_library === "boolean"));
  await library.sync.full(["songs"]);
  assert.equal((await c.call("library.songs", { sort: "added_newest", limit: 1 })).items[0].uri, "am:song:777");

  await c.call("library.set_in_library", { uri: "am:song:888", in_library: true });
  await c.call("library.set_in_library", { uri: "am:song:888", in_library: false });
  assert.deepEqual(apple.state.requests.at(-1), ["DELETE /v1/me/library/songs/i.add888", {}]);
  assert.equal(apple.state.songs.some((s) => s.id === "i.add888"), false);
  await c.call("library.set_in_library", { uri: "am:song:999", in_library: false });
  assert.notEqual(apple.state.requests.at(-1)[0], "DELETE /v1/me/library/songs/i.add999");

  await c.call("library.set_in_library", { uri: "am:library-album:l.5", in_library: false });
  assert.deepEqual(apple.state.requests.at(-1), ["DELETE /v1/me/library/albums/l.5", {}]);
  assert.equal((await c.call("library.albums", { limit: 100 })).items.some((a) => a.library_id === "l.5"), false);
});
