(() => {
  const bridge = window.bridge;
  const TIME_EVENT_INTERVAL_MS = 1000;
  const ARM_REMAINING_S = 10;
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
  let volume = 1;
  let hooks = { ok: false, missing: [] };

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

  async function createAudio() {
    const context = new AudioContext();
    await context.audioWorklet.addModule("/splice-worklet.js");
    const node = new AudioWorkletNode(context, "splice", { outputChannelCount: [2] });
    node.port.onmessage = (e) => bridge.log("splice worklet:", JSON.stringify(e.data));
    const gain = context.createGain();
    gain.gain.value = volume;
    node.connect(gain).connect(context.destination);
    context.addEventListener("statechange", keepRunning);
    navigator.mediaDevices?.addEventListener("devicechange", keepRunning);
    return { context, node, gain, element: null };
  }

  function applyVolume() {
    if (!audio?.element) {
      mk.volume = volume;
      return;
    }
    audio.gain.gain.setTargetAtTime(volume, audio.context.currentTime, 0.01);
    mk.volume = 1;
  }

  function keepRunning() {
    const context = audio?.context;
    if (context?.state !== "suspended" || !audio.element || audio.element.paused) return;
    bridge.log("audio output suspended while playing, resuming it");
    context.resume().catch((e) => bridge.log("could not resume the audio output:", e?.message ?? String(e)));
  }

  async function hookAudio() {
    const element = MusicKitHooks.mediaElement(mk);
    if (!element || hooked.has(element)) return keepRunning();
    hooked.add(element);
    audioReady ??= createAudio();
    const created = await audioReady;
    created.context.createMediaElementSource(element).connect(created.node);
    created.element = element;
    audio = created;
    applyVolume();
    if (created.context.state !== "running") await created.context.resume();
  }

  const hooked = new WeakSet();

  function reportSplice() {
    if (!audio?.element) return;
    const expect = spliceAt == null ? null : (spliceAt - audio.element.currentTime) / (audio.element.playbackRate || 1);
    audio.node.port.postMessage({ expect: expect != null && expect > -1 ? expect : null });
  }

  function maybeArm() {
    if (!hooks.ok || !next || armed || arming || switching || current == null) return;
    const duration = mk.currentPlaybackDuration;
    if (!(duration > 0) || duration - mk.currentPlaybackTime > ARM_REMAINING_S) return;
    const target = next;
    const owner = current;
    arming = (async () => {
      const armable = MusicKitHooks.armable(mk, (at) => (spliceAt = at));
      if (!armable.ok) {
        hooks = armable;
        bridge.log("MusicKit internals changed, playing one song at a time; missing:", armable.missing.join(", "));
        return;
      }
      await mk.playLater({ song: target.play_id });
      const index = mk.queue.length - 1;
      const item = mk.queue.item(index);
      if (current !== owner || !item) return;
      armed = { ...target, index };
      await MusicKitHooks.prepareNext(mk, item);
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
    if (!armed || switching || MusicKitHooks.itemIndex(mk) !== armed.index) return;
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
    MusicKitHooks.pinBitrate(mk);
    const gaps = MusicKitHooks.missing(mk);
    hooks = { ok: gaps.length === 0, missing: gaps };
    if (gaps.length) bridge.log("MusicKit internals changed, playing one song at a time; missing:", gaps.join(", "));
    if (!mk.isAuthorized) {
      bridge.log("not authorized, showing login");
      await mk.authorize();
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
      volume(args) {
        volume = args.volume;
        applyVolume();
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

    bridge.ready({ storefront: mk.storefrontId, musickit: MusicKit.version, bitrate: mk.bitrate, hooks });
  }

  const start = () => init().catch((e) => bridge.failed(e));
  if (typeof MusicKit !== "undefined" && MusicKit.configure) start();
  else document.addEventListener("musickitloaded", start);
})();
