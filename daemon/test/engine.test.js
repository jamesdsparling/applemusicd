const test = require("node:test");
const assert = require("node:assert/strict");
const { MusicKitEngine } = require("../src/engine/musickit");

test("an engine page that keeps crashing is retried after a backoff", async () => {
  const timers = [];
  const engine = new MusicKitEngine({ tokens: {}, now: () => 0, schedule: (fn, ms) => timers.push([fn, ms]) });
  engine.window = { loadURL: async () => {} };
  for (let i = 0; i < 4; i++) engine.onCrash("crashed");
  await assert.rejects(engine.ready, /keeps failing/);
  assert.equal(timers.length, 1);
  assert.ok(timers[0][1] > 0);
  timers[0][0]();
  engine.onReady({ ok: true });
  assert.deepEqual(await engine.ready, { ok: true });
});

test("commands cut short by a reload are marked as resets", async () => {
  const engine = new MusicKitEngine({ tokens: {} });
  const sent = [];
  engine.window = { loadURL: async () => {}, webContents: { send: (...a) => sent.push(a) } };
  engine.gate.resolve({});
  const pending = engine.command("load", {});
  await new Promise((r) => setImmediate(r));
  engine.reload("crashed");
  await assert.rejects(pending, (e) => e.reset === true);
});
