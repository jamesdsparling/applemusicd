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

test("the retry backoff grows while the page keeps crashing and resets once it stays up", async () => {
  const timers = [];
  let now = 0;
  const engine = new MusicKitEngine({ tokens: {}, now: () => now, schedule: (fn, ms) => timers.push([fn, ms]) });
  engine.window = { loadURL: async () => {} };
  engine.ready.catch(() => {});
  const giveUp = () => {
    for (let i = 0; i < 4; i++) engine.onCrash("crashed");
    engine.ready.catch(() => {});
    const [fn, ms] = timers.at(-1);
    now += ms;
    fn();
    return ms;
  };
  const first = giveUp();
  const second = giveUp();
  assert.ok(second > first);
  now += 60 * 60_000;
  assert.equal(giveUp(), first);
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
