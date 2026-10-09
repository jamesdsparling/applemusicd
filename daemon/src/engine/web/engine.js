(() => {
  const bridge = window.bridge;
  const TIME_EVENT_INTERVAL_MS = 1000;
  let mk = null;
  let currentId = null;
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
    if (currentId == null || switching || endedFor === currentId) return;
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
      case "completed":
        emitEnded();
        break;
    }
  }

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
    mk.addEventListener("playbackTimeDidChange", () => {
      const now = Date.now();
      if (now - lastTimeEvent < TIME_EVENT_INTERVAL_MS) return;
      lastTimeEvent = now;
      emit("time", { position_ms: ms(mk.currentPlaybackTime), duration_ms: ms(mk.currentPlaybackDuration) || null });
    });
    mk.addEventListener("mediaPlaybackError", (e) => emit("error", { message: e?.message ?? e?.errorCode ?? String(e) }));

    const ops = {
      load({ id, play_id, start_ms }) {
        const gen = ++loadGen;
        const run = loadChain.then(async () => {
          if (gen !== loadGen) return;
          currentId = id;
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
      async stop() {
        loadGen++;
        currentId = null;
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
