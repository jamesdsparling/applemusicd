const test = require("node:test");
const assert = require("node:assert/strict");
const { Player } = require("../src/core/player");
const { FakeEngine, fakeResolver } = require("../src/core/fake");
const { codes } = require("../src/core/errors");

const flush = () => new Promise((r) => setImmediate(r));

function setup(opts = {}) {
  let t = 1_000_000;
  const clock = { now: () => t, advance: (ms) => (t += ms) };
  const engine = new FakeEngine(opts);
  const random = opts.random ?? (() => 0);
  const player = new Player({ engine, resolver: fakeResolver, now: clock.now, random });
  const events = [];
  player.on("notification", (method, params) => events.push([method, params]));
  return { player, engine, clock, events };
}

async function withSongs(ctx, ...ids) {
  return (await ctx.player.addUris({ uris: ids.map((n) => `am:song:${n}`) })).ids;
}

test("add resolves metadata and notifies queue", async () => {
  const ctx = setup();
  const ids = await withSongs(ctx, 11, 22);
  assert.deepEqual(ids, [1, 2]);
  assert.equal(ctx.player.queue.at(0).title, "Song 11");
  assert.deepEqual(ctx.events, [["queue.changed", { version: 1 }]]);
});

test("add rejects unsupported uris without touching the queue", async () => {
  const ctx = setup();
  await assert.rejects(ctx.player.addUris({ uris: ["spotify:track:1"] }), { code: codes.not_found });
  await assert.rejects(ctx.player.addUris({ uris: ["am:song:0"] }), { code: codes.not_found });
  assert.equal(ctx.player.queue.version, 0);
});

test("add next stacks after the current item, newest first", async () => {
  const ctx = setup();
  await withSongs(ctx, 1, 2, 3);
  await ctx.player.play({ id: 2 });
  await ctx.player.addUris({ uris: ["am:song:4"], at: "next" });
  await ctx.player.addUris({ uris: ["am:song:5", "am:song:6"], at: "next" });
  await ctx.player.addUris({ uris: ["am:song:7"], at: "end" });
  await ctx.player.addUris({ uris: ["am:song:8"], at: 0 });
  assert.deepEqual(
    ctx.player.queue.items.map((i) => i.catalog_id),
    ["8", "1", "2", "5", "6", "4", "3", "7"],
  );
});

test("add next without a current item goes to the front", async () => {
  const ctx = setup();
  await ctx.player.addUris({ uris: ["am:song:1"], at: "next" });
  await ctx.player.addUris({ uris: ["am:song:2"], at: "next" });
  assert.deepEqual(ctx.player.queue.items.map((i) => i.catalog_id), ["2", "1"]);
});

test("play from stopped starts the first item", async () => {
  const ctx = setup();
  await withSongs(ctx, 1, 2);
  const s = await ctx.player.play();
  assert.equal(s.state, "loading");
  assert.equal(s.current_id, 1);
  await flush();
  assert.equal(ctx.player.status().state, "playing");
  assert.deepEqual(ctx.engine.calls, [["load", 1]]);
});

test("play with id jumps to that item", async () => {
  const ctx = setup();
  await withSongs(ctx, 1, 2, 3);
  await ctx.player.play({ id: 3 });
  assert.equal(ctx.player.status().current_id, 3);
  await assert.rejects(ctx.player.play({ id: 99 }), { code: codes.not_found });
});

test("play on empty queue is a no-op", async () => {
  const ctx = setup();
  const s = await ctx.player.play();
  assert.equal(s.state, "stopped");
  assert.deepEqual(ctx.engine.calls, []);
});

test("pause freezes position, play resumes", async () => {
  const ctx = setup();
  await withSongs(ctx, 1);
  await ctx.player.play();
  await flush();
  ctx.clock.advance(5000);
  const paused = await ctx.player.pause();
  assert.equal(paused.state, "paused");
  assert.equal(paused.position_ms, 5000);
  assert.equal(paused.rate, 0);
  ctx.clock.advance(10_000);
  assert.equal(ctx.player.currentPosition(), 5000);
  const resumed = await ctx.player.play();
  assert.equal(resumed.state, "playing");
  assert.deepEqual(ctx.engine.calls.slice(1), [["pause"], ["play"]]);
});

test("toggle alternates", async () => {
  const ctx = setup();
  await withSongs(ctx, 1);
  await ctx.player.toggle();
  await flush();
  assert.equal((await ctx.player.toggle()).state, "paused");
  assert.equal((await ctx.player.toggle()).state, "playing");
});

test("ended advances, last item stops", async () => {
  const ctx = setup();
  await withSongs(ctx, 1, 2);
  await ctx.player.play();
  await flush();
  ctx.engine.finish();
  assert.equal(ctx.player.status().current_id, 2);
  await flush();
  ctx.engine.finish();
  await flush();
  const s = ctx.player.status();
  assert.equal(s.state, "stopped");
  assert.equal(s.current_id, null);
});

test("engine error records message and skips", async () => {
  const ctx = setup({ failCatalogIds: ["1"] });
  await withSongs(ctx, 1, 2);
  await ctx.player.play();
  await flush();
  await flush();
  const s = ctx.player.status();
  assert.equal(s.current_id, 2);
  assert.match(s.error, /fake failure/);
});

test("errors on every item end stopped, not looping", async () => {
  const ctx = setup({ failCatalogIds: ["1", "2"] });
  await withSongs(ctx, 1, 2);
  await ctx.player.play();
  for (let i = 0; i < 5; i++) await flush();
  const s = ctx.player.status();
  assert.equal(s.state, "stopped");
  assert.ok(s.error);
});

test("next and previous", async () => {
  const ctx = setup();
  await withSongs(ctx, 1, 2, 3);
  await ctx.player.play();
  await flush();
  assert.equal((await ctx.player.next()).current_id, 2);
  await flush();
  assert.equal((await ctx.player.previous()).current_id, 1);
  await flush();
  ctx.clock.advance(10_000);
  const restarted = await ctx.player.previous();
  assert.equal(restarted.current_id, 1);
  assert.equal(restarted.position_ms, 0);
  await ctx.player.next();
  await ctx.player.next();
  const end = await ctx.player.next();
  assert.equal(end.state, "stopped");
  assert.equal(end.current_id, null);
});

test("next while stopped only moves the cursor", async () => {
  const ctx = setup();
  await withSongs(ctx, 1, 2);
  await ctx.player.play();
  await flush();
  await ctx.player.stop();
  const s = await ctx.player.next();
  assert.equal(s.state, "stopped");
  assert.equal(s.current_id, 2);
  assert.equal(ctx.engine.calls.filter((c) => c[0] === "load").length, 1);
});

test("seek absolute, relative and clamped", async () => {
  const ctx = setup();
  await withSongs(ctx, 1);
  await assert.rejects(ctx.player.seek({ position_ms: 1 }), { code: codes.playback });
  await ctx.player.play();
  await flush();
  assert.equal((await ctx.player.seek({ position_ms: 60_000 })).position_ms, 60_000);
  assert.equal((await ctx.player.seek({ offset_ms: -90_000 })).position_ms, 0);
  assert.equal((await ctx.player.seek({ offset_ms: 999_999 })).position_ms, 180_000);
});

test("volume updates engine on a cubic curve and notifies mixer once", async () => {
  const ctx = setup();
  await ctx.player.setVolume({ volume: 50 });
  await ctx.player.setVolume({ volume: 50 });
  assert.deepEqual(ctx.engine.calls, [["volume", 0.125], ["volume", 0.125]]);
  assert.equal(ctx.events.filter(([m]) => m === "mixer.changed").length, 1);
  assert.equal(ctx.player.status().volume, 50);
});

test("removing the playing item plays its successor", async () => {
  const ctx = setup();
  const [a, b, c] = await withSongs(ctx, 1, 2, 3);
  await ctx.player.play({ id: b });
  await flush();
  await ctx.player.remove({ ids: [b] });
  assert.equal(ctx.player.status().current_id, c);
  await ctx.player.remove({ ids: [c] });
  assert.equal(ctx.player.status().state, "stopped");
  assert.deepEqual(ctx.player.queue.items.map((i) => i.id), [a]);
});

test("clear stops playback", async () => {
  const ctx = setup();
  await withSongs(ctx, 1);
  await ctx.player.play();
  await flush();
  await ctx.player.clear();
  const s = ctx.player.status();
  assert.equal(s.state, "stopped");
  assert.equal(s.current_id, null);
});

test("stale engine events for other items are ignored", async () => {
  const ctx = setup();
  await withSongs(ctx, 1, 2);
  await ctx.player.play({ id: 2 });
  await flush();
  ctx.engine.emit("ended", { item_id: 1 });
  ctx.engine.emit("state", { item_id: 1, state: "paused" });
  const s = ctx.player.status();
  assert.equal(s.current_id, 2);
  assert.equal(s.state, "playing");
});

test("time events update position without notifying", async () => {
  const ctx = setup();
  await withSongs(ctx, 1);
  await ctx.player.play();
  await flush();
  const before = ctx.events.length;
  ctx.engine.emit("time", { item_id: 1, position_ms: 42_000 });
  assert.equal(ctx.player.status().position_ms, 42_000);
  assert.equal(ctx.events.length, before);
});

test("pause during loading stays paused", async () => {
  const ctx = setup();
  await withSongs(ctx, 1);
  await ctx.player.play();
  await ctx.player.pause();
  await flush();
  assert.equal(ctx.player.status().state, "paused");
  await ctx.player.play();
  assert.equal(ctx.player.status().state, "playing");
});

test("play returns before the engine finishes loading", async () => {
  const ctx = setup();
  await withSongs(ctx, 1);
  let finishLoad;
  ctx.engine.load = () => new Promise((r) => (finishLoad = r));
  const s = await ctx.player.play();
  assert.equal(s.state, "loading");
  assert.equal(typeof finishLoad, "function");
});

test("rejected load counts as a playback error", async () => {
  const ctx = setup();
  await withSongs(ctx, 1, 2);
  ctx.engine.load = async (item) => {
    if (item.catalog_id === "1") throw new Error("not available");
  };
  await ctx.player.play();
  await flush();
  const s = ctx.player.status();
  assert.equal(s.current_id, 2);
  assert.equal(s.error, "not available");
});

test("status carries the current item", async () => {
  const ctx = setup();
  assert.equal(ctx.player.status().current, null);
  await withSongs(ctx, 4, 5);
  await ctx.player.play({ id: 2 });
  assert.equal(ctx.player.status().current.title, "Song 5");
  const changed = ctx.events.filter(([m]) => m === "player.changed").at(-1)[1];
  assert.equal(changed.current.catalog_id, "5");
});

const order = (ctx) => ctx.player.queue.items.map((i) => i.catalog_id);

test("repeat one restarts the item when it ends but next still advances", async () => {
  const ctx = setup();
  await withSongs(ctx, 1, 2);
  await ctx.player.play();
  await ctx.player.setMode({ repeat: "one" });
  ctx.engine.finish();
  assert.equal(ctx.player.status().current_id, 1);
  assert.deepEqual(ctx.engine.calls.filter((c) => c[0] === "load"), [["load", 1], ["load", 1]]);
  assert.equal((await ctx.player.next()).current_id, 2);
});

test("repeat all wraps next, previous and the end of the queue", async () => {
  const ctx = setup();
  await withSongs(ctx, 1, 2);
  await ctx.player.setMode({ repeat: "all" });
  await ctx.player.play({ id: 2 });
  ctx.engine.finish();
  assert.equal(ctx.player.status().current_id, 1);
  assert.equal((await ctx.player.previous()).current_id, 2);
  assert.equal((await ctx.player.next()).current_id, 1);
});

test("repeat all does not loop over items that all fail", async () => {
  const ctx = setup({ failCatalogIds: ["1", "2"] });
  await withSongs(ctx, 1, 2);
  await ctx.player.setMode({ repeat: "all" });
  await ctx.player.play();
  for (let i = 0; i < 5; i++) await flush();
  assert.equal(ctx.player.status().state, "stopped");
});

test("shuffle reorders items after the current one and restores the order", async () => {
  const ctx = setup({ random: () => 0 });
  await withSongs(ctx, 1, 2, 3, 4, 5);
  await ctx.player.play({ id: 2 });
  ctx.events.length = 0;
  const s = await ctx.player.setMode({ shuffle: true });
  assert.equal(s.shuffle, true);
  assert.deepEqual(order(ctx), ["1", "2", "4", "5", "3"]);
  assert.deepEqual(ctx.events.map((e) => e[0]), ["queue.changed", "player.changed"]);
  await ctx.player.addUris({ uris: ["am:song:6"], at: "next" });
  await ctx.player.setMode({ shuffle: false });
  assert.deepEqual(order(ctx), ["1", "2", "3", "4", "5", "6"]);
});

test("queue.set with shuffle on starts at the chosen item and shuffles the rest", async () => {
  const ctx = setup({ random: () => 0 });
  await ctx.player.setMode({ shuffle: true, repeat: "all" });
  const entries = await ctx.player.resolve({ uris: ["am:song:1", "am:song:2", "am:song:3"] });
  const s = await ctx.player.replace(entries, { play_index: 1 });
  assert.equal(s.current.catalog_id, "2");
  assert.equal(s.repeat, "all");
  assert.deepEqual(order(ctx), ["2", "3", "1"]);
  await ctx.player.setMode({ shuffle: false });
  assert.deepEqual(order(ctx), ["1", "2", "3"]);
});

test("an engine reset pauses at the current position and play reloads from there", async () => {
  const ctx = setup();
  await withSongs(ctx, 1, 2);
  await ctx.player.play();
  await flush();
  ctx.clock.advance(42_000);
  ctx.engine.emit("reset", { reason: "page crashed" });
  const s = ctx.player.status();
  assert.equal(s.state, "paused");
  assert.equal(s.position_ms, 42_000);
  assert.equal(s.current_id, 1);
  await ctx.player.seek({ position_ms: 50_000 });
  assert.ok(!ctx.engine.calls.some((c) => c[0] === "seek"));
  const resumed = await ctx.player.play();
  assert.equal(resumed.state, "loading");
  assert.equal(resumed.position_ms, 50_000);
  assert.deepEqual(ctx.engine.loads.at(-1), [1, 50_000]);
  await flush();
  assert.equal(ctx.player.status().state, "playing");
});

test("a load cut short by an engine reload stays on the same item", async () => {
  const ctx = setup();
  await withSongs(ctx, 1, 2);
  ctx.engine.load = () => Promise.reject(Object.assign(new Error("engine page reloading: crashed"), { reset: true }));
  await ctx.player.play();
  await flush();
  ctx.engine.emit("reset", { reason: "crashed" });
  const s = ctx.player.status();
  assert.equal(s.current_id, 1);
  assert.equal(s.state, "paused");
  assert.equal(s.error, null);
});

test("repeated engine states do not rebuild the status", async () => {
  const ctx = setup();
  await withSongs(ctx, 1);
  await ctx.player.play();
  await flush();
  let annotated = 0;
  ctx.player.resolver = { annotate: (item) => (annotated++, item) };
  for (let i = 0; i < 5; i++) ctx.engine.emit("state", { item_id: 1, state: "playing", position_ms: 1000 });
  assert.equal(annotated, 0);
});

test("an engine reset while stopped changes nothing", async () => {
  const ctx = setup();
  await withSongs(ctx, 1);
  ctx.events.length = 0;
  ctx.engine.emit("reset", { reason: "token" });
  assert.equal(ctx.player.status().state, "stopped");
  assert.deepEqual(ctx.events, []);
});

const nextId = (ctx) => ctx.engine.next?.id ?? null;

test("a gapless transition moves to the next item without loading it", async () => {
  const ctx = setup();
  await withSongs(ctx, 1, 2, 3);
  await ctx.player.play();
  await flush();
  assert.equal(nextId(ctx), 2);
  ctx.engine.finish();
  const s = ctx.player.status();
  assert.equal(s.current_id, 2);
  assert.equal(s.state, "playing");
  assert.equal(s.position_ms, 0);
  assert.deepEqual(ctx.engine.calls.filter((c) => c[0] === "load"), [["load", 1]]);
  assert.equal(nextId(ctx), 3);
});

test("the engine's next item follows queue edits, repeat modes and stopping", async () => {
  const ctx = setup();
  await withSongs(ctx, 1, 2, 3);
  assert.equal(nextId(ctx), null);
  await ctx.player.play();
  assert.equal(nextId(ctx), 2);
  ctx.player.move({ id: 3, to: 1 });
  assert.equal(nextId(ctx), 3);
  await ctx.player.remove({ ids: [3] });
  assert.equal(nextId(ctx), 2);
  await ctx.player.setMode({ repeat: "one" });
  assert.equal(nextId(ctx), null);
  await ctx.player.setMode({ repeat: "all" });
  await ctx.player.play({ id: 2 });
  assert.equal(nextId(ctx), 1);
  await ctx.player.stop();
  assert.equal(nextId(ctx), null);
});

test("an advance to an item no longer in the queue plays the following one", async () => {
  const ctx = setup();
  await withSongs(ctx, 1, 2, 3);
  await ctx.player.play();
  await flush();
  await ctx.player.remove({ ids: [2] });
  ctx.engine.emit("advanced", { item_id: 1, next_id: 2 });
  assert.equal(ctx.player.status().current_id, 3);
  assert.deepEqual(ctx.engine.calls.filter((c) => c[0] === "load"), [["load", 1], ["load", 3]]);
});

test("the next item is sent again after the engine page resets", async () => {
  const ctx = setup();
  await withSongs(ctx, 1, 2);
  await ctx.player.play();
  await flush();
  ctx.engine.next = null;
  ctx.engine.emit("reset", { reason: "crashed" });
  await ctx.player.play();
  assert.equal(nextId(ctx), 2);
});

test("queue.set with shuffle turns it on and starts at a random item", async () => {
  const ctx = setup({ random: () => 0.7 });
  const entries = await ctx.player.resolve({ uris: ["am:song:1", "am:song:2", "am:song:3"] });
  const s = await ctx.player.replace(entries, { shuffle: true });
  assert.equal(s.shuffle, true);
  assert.equal(s.current.catalog_id, "3");
});
