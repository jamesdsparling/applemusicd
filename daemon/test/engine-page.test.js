const test = require("node:test");
const assert = require("node:assert/strict");
const { loadEnginePage, mp4 } = require("./helpers/engine-page");

const A = { id: "a", play_id: "pa" };
const B = { id: "b", play_id: "pb" };
const C = { id: "c", play_id: "pc" };

async function playing(opts) {
  const page = await loadEnginePage(opts);
  await page.op("load", A);
  await page.op("next", B);
  return page;
}

const calls = (page, name) => page.mk.calls.filter((c) => c[0] === name);

test("the page reports the hooks it found when it starts", async () => {
  const page = await loadEnginePage();
  assert.deepEqual(page.info.hooks, { ok: true, missing: [] });
  assert.equal(page.mk.bitrate, 256);
});

test("the next item is armed only in the last 10 seconds and once the duration is known", async () => {
  const page = await playing();
  await page.tick(5, 0);
  assert.equal(calls(page, "playLater").length, 0);
  await page.tick(5, 100);
  assert.equal(calls(page, "playLater").length, 0);
  await page.tick(89, 100);
  assert.equal(calls(page, "playLater").length, 0);
  await page.tick(90.5, 100);
  assert.deepEqual(calls(page, "playLater"), [["playLater", "pb"]]);
  await page.tick(92, 100);
  await page.tick(93, 100);
  assert.equal(calls(page, "playLater").length, 1);
});

test("the next item is prepared after it is queued, through the player when already prepared", async () => {
  const page = await playing();
  await page.tick(95, 100);
  assert.deepEqual(page.mk._services.mediaItemPlayback.prepared, ["pb"]);
  assert.deepEqual(page.mk.player.preloaded, []);
});

test("nothing is armed without a next item", async () => {
  const page = await loadEnginePage();
  await page.op("load", A);
  await page.tick(95, 100);
  assert.equal(calls(page, "playLater").length, 0);
});

test("missing MusicKit internals keep the page on one song at a time", async () => {
  const page = await playing({ mutate: (mk) => delete mk._services.mediaItemPlayback.prepareToPlay });
  assert.equal(page.info.hooks.ok, false);
  assert.deepEqual(page.info.hooks.missing, ["mediaItemPlayback.prepareToPlay"]);
  await page.tick(95, 100);
  assert.equal(calls(page, "playLater").length, 0);
});

test("internals that only show up when arming turn arming off and are reported", async () => {
  const page = await playing({ mutate: (mk) => (mk.player._buffer = null) });
  assert.equal(page.info.hooks.ok, true);
  await page.tick(95, 100);
  assert.equal(calls(page, "playLater").length, 0);
  assert.ok(page.logs.some((l) => l.includes("_currentPlayer._buffer")));
  await page.tick(96, 100);
  assert.equal(calls(page, "playLater").length, 0);
});

test("a different next item after arming reloads the current item at its position", async () => {
  const page = await playing();
  await page.tick(95, 100);
  await page.op("next", C);
  await page.flush();
  assert.deepEqual(calls(page, "setQueue").at(-1), ["setQueue", "pa"]);
  assert.deepEqual(calls(page, "seek").at(-1), ["seek", 95]);
  assert.equal(calls(page, "pause").length, 0);
  await page.tick(96, 100);
  assert.deepEqual(calls(page, "playLater").at(-1), ["playLater", "pc"]);
});

test("a reload after a changed next item keeps a paused player paused", async () => {
  const page = await playing();
  await page.tick(95, 100);
  page.mk.isPlaying = false;
  await page.op("next", C);
  await page.flush();
  assert.equal(calls(page, "pause").length, 1);
});

test("the same next item again does not reload", async () => {
  const page = await playing();
  await page.tick(95, 100);
  await page.op("next", { ...B });
  await page.flush();
  assert.equal(calls(page, "setQueue").length, 1);
});

test("advanced is reported only when MusicKit reaches the armed index", async () => {
  const page = await playing();
  await page.tick(95, 100);
  page.mk.fire("nowPlayingItemDidChange");
  assert.equal(page.events.filter((e) => e.type === "advanced").length, 0);
  page.mk.nowPlayingItemIndex = 1;
  page.mk.fire("nowPlayingItemDidChange");
  assert.deepEqual(page.events.filter((e) => e.type === "advanced"), [{ type: "advanced", item_id: "a", next_id: "b" }]);
  page.mk.fire("nowPlayingItemDidChange");
  assert.equal(page.events.filter((e) => e.type === "advanced").length, 1);
  page.state("playing");
  assert.equal(page.events.at(-1).item_id, "b");
});

test("ended is suppressed while the next item is armed and sent otherwise", async () => {
  const page = await playing();
  await page.tick(95, 100);
  page.state("ended");
  assert.equal(page.events.filter((e) => e.type === "ended").length, 0);
  page.state("completed");
  page.state("ended");
  assert.deepEqual(page.events.filter((e) => e.type === "ended"), [{ type: "ended", item_id: "a" }]);
});

test("ended is sent once per item", async () => {
  const page = await loadEnginePage();
  await page.op("load", A);
  page.state("ended");
  page.state("ended");
  assert.equal(page.events.filter((e) => e.type === "ended").length, 1);
});

function sourceFor(page) {
  const buf = page.mk.player._buffer;
  return { buf, sb: buf.sourceBuffer };
}

async function armed() {
  const page = await playing();
  await page.tick(95, 100);
  return page;
}

test("a transition trims the priming samples at the boundary", async () => {
  const page = await armed();
  const { buf, sb } = sourceFor(page);
  buf.nextSeamlessTransition = 100;
  buf.transitionToNextManifest();
  sb.appendBuffer(mp4({ timescale: 44100, mediaTime: 2112 }));
  const at = sb.appended[0];
  const boundary = 100 - 0.02;
  assert.ok(Math.abs(at.timestampOffset - (boundary - 2112 / 44100)) < 1e-9);
  assert.ok(Math.abs(at.appendWindowStart - (boundary - (2112 % 1024) / 44100)) < 1e-9);
  sb.appendBuffer(mp4({ timescale: 44100, mediaTime: 2112 }));
  assert.equal(sb.appended[1].appendWindowStart, at.appendWindowStart);
});

test("a track without an edit list is assumed to carry the standard AAC priming", async () => {
  const page = await armed();
  const { buf, sb } = sourceFor(page);
  buf.nextSeamlessTransition = 50;
  buf.transitionToNextManifest();
  sb.appendBuffer(mp4({ timescale: 48000, mediaTime: null }));
  assert.ok(Math.abs(sb.appended[0].timestampOffset - (49.98 - 2112 / 48000)) < 1e-9);
});

test("data without a moov box leaves the splice pending for the next append", async () => {
  const page = await armed();
  const { buf, sb } = sourceFor(page);
  buf.nextSeamlessTransition = 100;
  buf.transitionToNextManifest();
  sb.appendBuffer(Buffer.alloc(16));
  assert.equal(sb.appended[0].timestampOffset, 0);
  assert.equal(buf.primingBoundary, 100);
  sb.appendBuffer(mp4({ timescale: 44100, mediaTime: 2112 }));
  assert.equal(buf.primingBoundary, null);
});

test("a transition that is not seamless is left alone", async () => {
  const page = await armed();
  const { buf, sb } = sourceFor(page);
  buf.transitionToNextManifest();
  sb.appendBuffer(mp4({ timescale: 44100, mediaTime: 2112 }));
  assert.equal(sb.appended[0].timestampOffset, 0);
  assert.equal(sb.appended[0].appendWindowStart, 0);
});

test("reverting a seamless transition clears the append window", async () => {
  const page = await armed();
  const { buf, sb } = sourceFor(page);
  buf.nextSeamlessTransition = 100;
  buf.transitionToNextManifest();
  sb.appendBuffer(mp4({ timescale: 44100, mediaTime: 2112 }));
  buf.revertSeamlessTransition();
  assert.equal(buf.reverted, 1);
  assert.equal(buf.primingBoundary, null);
  assert.equal(buf.appendWindowFrom, 0);
  sb.appendBuffer(mp4({ timescale: 44100, mediaTime: 2112 }));
  assert.equal(sb.appended.at(-1).appendWindowStart, 0);
});

test("preloading the same item twice shares one preload", async () => {
  const page = await armed();
  const player = page.mk.player;
  const item = { id: "x" };
  const first = player.preloadItem(item);
  const second = player.preloadItem(item);
  assert.equal(first, second);
  assert.deepEqual(player.preloaded, ["x"]);
  await first;
  player.preloadItem(item);
  assert.deepEqual(player.preloaded, ["x", "x"]);
});

test("MusicKit preparing the queued item itself shares one prepare with the page", async () => {
  let finish;
  const page = await playing({
    mutate: (mk) => {
      const pb = mk._services.mediaItemPlayback;
      pb.prepareToPlay = function (item) {
        this.prepared.push(item.id);
        return new Promise((resolve) => (finish = resolve));
      };
      const playLater = mk.playLater;
      mk.playLater = async (args) => {
        await playLater(args);
        pb.prepareToPlay(mk.queue.item(mk.queue.length - 1));
      };
    },
  });
  await page.tick(95, 100);
  assert.deepEqual(page.mk._services.mediaItemPlayback.prepared, ["pb"]);
  finish();
  await page.flush();
});

test("loading a new item clears the armed state", async () => {
  const page = await armed();
  await page.op("load", C);
  page.mk.nowPlayingItemIndex = 1;
  page.mk.fire("nowPlayingItemDidChange");
  assert.equal(page.events.filter((e) => e.type === "advanced").length, 0);
});

test("a suspended audio output is resumed while playing", async () => {
  const page = await playing();
  await page.attachAudio();
  const [context] = page.contexts;
  context.suspend();
  await page.flush();
  assert.equal(context.state, "running");
  assert.equal(context.resumes, 1);
});

test("a suspended audio output is left alone while paused and resumed when playback starts", async () => {
  const page = await playing();
  const element = await page.attachAudio();
  const [context] = page.contexts;
  element.paused = true;
  context.suspend();
  await page.flush();
  assert.equal(context.state, "suspended");
  element.paused = false;
  page.state("playing");
  await page.flush();
  assert.equal(context.state, "running");
});

test("a device change resumes an audio output that was suspended without notice", async () => {
  const page = await playing();
  await page.attachAudio();
  const [context] = page.contexts;
  context.suspend({ quiet: true });
  page.mediaDevices.fire("devicechange");
  await page.flush();
  assert.equal(context.state, "running");
});

test("the volume stays on the element until the audio is routed through the gain node", async () => {
  const page = await playing();
  await page.op("volume", { volume: 0.25 });
  assert.equal(page.mk.volume, 0.25);
  await page.attachAudio();
  const [gain] = page.contexts[0].gains;
  assert.equal(page.mk.volume, 1);
  assert.equal(gain.gain.value, 0.25);
  await page.op("volume", { volume: 0.5 });
  assert.equal(page.mk.volume, 1);
  assert.equal(gain.gain.value, 0.5);
});
