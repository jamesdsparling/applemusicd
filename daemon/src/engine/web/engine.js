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

  function maybeArm() {
    if (!next || armed || arming || switching || current == null) return;
    const duration = mk.currentPlaybackDuration;
    if (!(duration > 0) || duration - mk.currentPlaybackTime > ARM_REMAINING_S) return;
    const target = next;
    const owner = current;
    arming = (async () => {
      dedupePreloads();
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

    const names = Object.fromEntries(Object.entries(MusicKit.PlaybackStates).map(([k, v]) => [v, k]));
    mk.addEventListener("playbackStateDidChange", (e) => onState(names[e.state]));
    mk.addEventListener("nowPlayingItemDidChange", onItemChange);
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
      async request({ method, path, query }) {
        if (!mk.isAuthorized) throw Object.assign(new Error("not signed in to Apple Music"), { status: 401 });
        const url = new URL(`https://amp-api.music.apple.com${path}`);
        for (const [k, v] of Object.entries(query ?? {})) url.searchParams.set(k, v);
        const res = await fetch(url, {
          method,
          headers: { Authorization: `Bearer ${mk.developerToken}`, "Music-User-Token": mk.musicUserToken },
        });
        const text = await res.text();
        if (!res.ok) throw Object.assign(new Error(`HTTP ${res.status}: ${text.slice(0, 200)}`), { status: res.status });
        return text ? JSON.parse(text) : null;
      },
      async api({ path, query }) {
        if (!mk.isAuthorized) throw Object.assign(new Error("not signed in to Apple Music"), { status: 401 });
        const res = await mk.api.music(path, query);
        return res?.data ?? null;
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
