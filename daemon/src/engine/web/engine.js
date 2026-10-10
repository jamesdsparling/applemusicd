(() => {
  const bridge = window.bridge;
  const TIME_EVENT_INTERVAL_MS = 1000;
  const ARM_REMAINING_S = 10;
  const AAC_PRIMING_SAMPLES = 2112;
  const AAC_FRAME_SAMPLES = 1024;
  const SPLICE_OVERLAP_S = 0.02;
  let mk = null;
  let currentId = null;
  let current = null;
  let next = null;
  let armed = null;
  let arming = null;
  let endedFor = null;
  let lastTimeEvent = 0;
  let loadGen = 0;
  let pausedGen = -1;
  let loadChain = Promise.resolve();
  let spliceAt = null;
  let audio = null;
  let audioReady = null;

  const ms = (s) => (Number.isFinite(s) ? Math.round(s * 1000) : null);

  let switching = false;

  function emit(type, extra = {}) {
    if (currentId == null || switching) return;
    bridge.event({ type, item_id: currentId, ...extra });
  }

  function emitEnded() {
    if (currentId == null || switching || armed || endedFor === currentId) return;
    endedFor = currentId;
    emit("ended");
  }

  function onState(name) {
    const timing = { position_ms: ms(mk.currentPlaybackTime), duration_ms: ms(mk.currentPlaybackDuration) || null };
    switch (name) {
      case "playing":
        emit("state", { state: "playing", ...timing });
        break;
      case "paused":
        emit("state", { state: "paused", ...timing });
        break;
      case "loading":
      case "waiting":
      case "stalled":
        emit("state", { state: "loading" });
        break;
      case "ended":
        emitEnded();
        break;
      case "completed":
        armed = null;
        emitEnded();
        break;
    }
  }

  function dedupePreloads() {
    const player = mk._services.mediaItemPlayback._currentPlayer;
    const proto = player && Object.getPrototypeOf(player);
    if (!proto?.preloadItem || proto.preloadItem.deduped) return;
    const preloadItem = proto.preloadItem;
    proto.preloadItem = function (item, options) {
      if (this.preloading?.id === item.id) return this.preloading.promise;
      const promise = preloadItem.call(this, item, options).finally(() => {
        if (this.preloading?.promise === promise) this.preloading = null;
      });
      this.preloading = { id: item.id, promise };
      return promise;
    };
    proto.preloadItem.deduped = true;
  }

  function boxes(view, start, end) {
    const out = {};
    for (let at = start; at + 8 <= end; ) {
      const size = view.getUint32(at);
      if (size < 8 || at + size > end) break;
      const type = String.fromCharCode(view.getUint8(at + 4), view.getUint8(at + 5), view.getUint8(at + 6), view.getUint8(at + 7));
      (out[type] ??= []).push([at + 8, at + size]);
      at += size;
    }
    return out;
  }

  function priming(data) {
    const bytes = data instanceof ArrayBuffer ? new Uint8Array(data) : new Uint8Array(data.buffer, data.byteOffset, data.byteLength);
    const view = new DataView(bytes.buffer, bytes.byteOffset, bytes.byteLength);
    const moov = boxes(view, 0, view.byteLength).moov?.[0];
    if (!moov) return null;
    for (const [ts, te] of boxes(view, ...moov).trak ?? []) {
      const trak = boxes(view, ts, te);
      const mdhd = trak.mdia && boxes(view, ...trak.mdia[0]).mdhd?.[0];
      if (!mdhd) continue;
      const timescale = view.getUint32(mdhd[0] + (view.getUint8(mdhd[0]) === 1 ? 20 : 12));
      if (!(timescale > 0)) continue;
      const elst = trak.edts && boxes(view, ...trak.edts[0]).elst?.[0];
      if (!elst || view.getUint32(elst[0] + 4) < 1) return { samples: AAC_PRIMING_SAMPLES, timescale };
      const mediaTime = view.getUint8(elst[0]) === 1 ? Number(view.getBigInt64(elst[0] + 16)) : view.getInt32(elst[0] + 12);
      return { samples: Math.max(mediaTime, 0), timescale };
    }
    return null;
  }

  function trimPriming(buffer) {
    const sb = buffer.sourceBuffer;
    if (!sb || sb.trimsPriming) return;
    sb.trimsPriming = true;
    const appendBuffer = sb.appendBuffer;
    sb.appendBuffer = function (data) {
      const boundary = buffer.primingBoundary == null ? null : buffer.primingBoundary - SPLICE_OVERLAP_S;
      if (boundary != null) {
        const p = priming(data);
        if (p != null) {
          buffer.primingBoundary = null;
          buffer.appendWindowFrom = boundary - (p.samples % AAC_FRAME_SAMPLES) / p.timescale;
          this.timestampOffset = boundary - p.samples / p.timescale;
        }
      }
      const from = buffer.appendWindowFrom ?? 0;
      if (this.appendWindowStart !== from) this.appendWindowStart = from;
      return appendBuffer.call(this, data);
    };
  }

  function patchBuffers() {
    const buffer = mk._services.mediaItemPlayback._currentPlayer?._buffer;
    const proto = buffer && Object.getPrototypeOf(buffer);
    if (!proto?.transitionToNextManifest || proto.transitionToNextManifest.trimsPriming) return;
    const transition = proto.transitionToNextManifest;
    proto.transitionToNextManifest = function (...args) {
      const result = transition.apply(this, args);
      if (this.nextSeamlessTransition != null) {
        trimPriming(this);
        this.primingBoundary = this.nextSeamlessTransition;
        spliceAt = this.nextSeamlessTransition - SPLICE_OVERLAP_S;
      }
      return result;
    };
    proto.transitionToNextManifest.trimsPriming = true;
    const revert = proto.revertSeamlessTransition;
    proto.revertSeamlessTransition = function (...args) {
      if (this.nextSeamlessTransition != null) {
        this.primingBoundary = null;
        this.appendWindowFrom = 0;
        spliceAt = null;
      }
      return revert.apply(this, args);
    };
  }

  async function createAudio() {
    const context = new AudioContext();
    await context.audioWorklet.addModule("/splice-worklet.js");
    const node = new AudioWorkletNode(context, "splice", { outputChannelCount: [2] });
    node.port.onmessage = (e) => bridge.log("splice worklet:", JSON.stringify(e.data));
    node.connect(context.destination);
    return { context, node, element: null };
  }

  async function hookAudio() {
    const element = mk._services.mediaItemPlayback._currentPlayer?._targetElement;
    if (!element || hooked.has(element)) return;
    hooked.add(element);
    audioReady ??= createAudio();
    const created = await audioReady;
    created.context.createMediaElementSource(element).connect(created.node);
    created.element = element;
    audio = created;
    if (created.context.state !== "running") await created.context.resume();
  }

  const hooked = new WeakSet();

  function reportSplice() {
    if (!audio?.element) return;
    const expect = spliceAt == null ? null : (spliceAt - audio.element.currentTime) / (audio.element.playbackRate || 1);
    audio.node.port.postMessage({ expect: expect != null && expect > -1 ? expect : null });
  }

  function maybeArm() {
    if (!next || armed || arming || switching || current == null) return;
    const duration = mk.currentPlaybackDuration;
    if (!(duration > 0) || duration - mk.currentPlaybackTime > ARM_REMAINING_S) return;
    const target = next;
    const owner = current;
    arming = (async () => {
      dedupePreloads();
      patchBuffers();
      await mk.playLater({ song: target.play_id });
      const index = mk.queue.length - 1;
      const item = mk.queue.item(index);
      if (current !== owner || !item) return;
      armed = { ...target, index };
      const playback = mk._services.mediaItemPlayback;
      if (item.isPreparedToPlay) await playback._currentPlayer.preloadItem(item);
      else await playback.prepareToPlay(item);
    })()
      .catch((e) => bridge.log("could not queue the next item:", e?.message ?? String(e)))
      .finally(() => {
        arming = null;
        if (armed && armed.id !== next?.id) disarm();
      });
  }

  function disarm() {
    if (!armed || current == null) return;
    bridge.log("next item changed after it was queued, reloading the current item");
    const wasPlaying = mk.isPlaying;
    const start_ms = ms(mk.currentPlaybackTime) ?? 0;
    armed = null;
    ops.load({ ...current, start_ms }).then(() => (wasPlaying ? null : ops.pause())).catch(() => {});
  }

  function onItemChange() {
    if (!armed || switching || mk.nowPlayingItemIndex !== armed.index) return;
    const from = currentId;
    current = { id: armed.id, play_id: armed.play_id };
    currentId = current.id;
    armed = null;
    endedFor = null;
    const passed = spliceAt;
    setTimeout(() => {
      if (spliceAt === passed) spliceAt = null;
    }, 1000);
    bridge.event({ type: "advanced", item_id: from, next_id: currentId });
  }

  let ops;

  async function init() {
    const developerToken = await bridge.token();
    mk = await MusicKit.configure({ developerToken, app: { name: "applemusicd", build: "0.0.1" } });
    mk.autoplayEnabled = false;
    const pinBitrate = () => {
      if (mk.bitrate !== MusicKit.PlaybackBitrate.HIGH) mk.bitrate = MusicKit.PlaybackBitrate.HIGH;
    };
    pinBitrate();
    mk.addEventListener("playbackBitrateDidChange", pinBitrate);
    if (!mk.isAuthorized) {
      bridge.log("not authorized, showing login");
      bridge.show();
      await mk.authorize();
      bridge.hide();
    }
    const reportUserToken = () => bridge.userToken(mk.isAuthorized ? mk.musicUserToken : null);
    reportUserToken();
    mk.addEventListener("authorizationStatusDidChange", reportUserToken);

    const names = Object.fromEntries(Object.entries(MusicKit.PlaybackStates).map(([k, v]) => [v, k]));
    mk.addEventListener("playbackStateDidChange", (e) => onState(names[e.state]));
    mk.addEventListener("nowPlayingItemDidChange", onItemChange);
    mk.addEventListener("playbackStateDidChange", () => hookAudio().catch((e) => bridge.log("audio hook failed:", e?.message ?? String(e))));
    setInterval(reportSplice, 50);
    mk.addEventListener("playbackTimeDidChange", () => {
      const now = Date.now();
      if (now - lastTimeEvent < TIME_EVENT_INTERVAL_MS) return;
      maybeArm();
      lastTimeEvent = now;
      emit("time", { position_ms: ms(mk.currentPlaybackTime), duration_ms: ms(mk.currentPlaybackDuration) || null });
    });
    mk.addEventListener("mediaPlaybackError", (e) => emit("error", { message: e?.message ?? e?.errorCode ?? String(e) }));

    ops = {
      load({ id, play_id, start_ms }) {
        const gen = ++loadGen;
        const run = loadChain.then(async () => {
          if (gen !== loadGen) return;
          currentId = id;
          current = { id, play_id };
          armed = null;
          endedFor = null;
          switching = true;
          try {
            await mk.setQueue({ song: play_id });
          } finally {
            switching = false;
          }
          if (gen !== loadGen || pausedGen === gen) return;
          await mk.play();
          if (start_ms > 0 && gen === loadGen) await mk.seekToTime(start_ms / 1000);
        });
        loadChain = run.catch(() => {});
        return run;
      },
      play() {
        pausedGen = -1;
        return mk.play();
      },
      pause() {
        pausedGen = loadGen;
        return mk.pause();
      },
      next(args) {
        next = args?.id != null ? { id: args.id, play_id: args.play_id } : null;
        if (armed && !arming && armed.id !== next?.id) disarm();
        else maybeArm();
      },
      async stop() {
        loadGen++;
        currentId = null;
        current = null;
        armed = null;
        await loadChain;
        await mk.stop();
      },
      seek: ({ position_ms }) => mk.seekToTime(position_ms / 1000),
      volume({ volume }) {
        mk.volume = volume;
      },
    };

    bridge.onCommand(async ({ seq, op, args }) => {
      try {
        if (!ops[op]) throw new Error(`unknown engine op ${op}`);
        const result = await ops[op](args ?? {});
        bridge.reply(seq, { result: result ?? null });
      } catch (e) {
        const status = e?.status ?? e?.data?.status ?? e?.response?.status ?? null;
        bridge.reply(seq, { error: e?.message || e?.errorCode || String(e), code: e?.errorCode ?? null, status });
      }
    });

    bridge.ready({ storefront: mk.storefrontId, musickit: MusicKit.version, bitrate: mk.bitrate });
  }

  const start = () => init().catch((e) => bridge.failed(e));
  if (typeof MusicKit !== "undefined" && MusicKit.configure) start();
  else document.addEventListener("musickitloaded", start);
})();
