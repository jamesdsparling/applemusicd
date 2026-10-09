(() => {
  const bridge = window.bridge;
  const TIME_EVENT_INTERVAL_MS = 1000;
  let mk = null;
  let currentId = null;
  let endedFor = null;
  let lastTimeEvent = 0;
  let loadGen = 0;
  let pausedGen = -1;

  const ms = (s) => (Number.isFinite(s) ? Math.round(s * 1000) : null);

  function emit(type, extra = {}) {
    if (currentId == null) return;
    bridge.event({ type, item_id: currentId, ...extra });
  }

  function emitEnded() {
    if (currentId == null || endedFor === currentId) return;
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
      async load({ id, catalog_id }) {
        const gen = ++loadGen;
        currentId = id;
        endedFor = null;
        await mk.setQueue({ song: catalog_id });
        if (gen !== loadGen || pausedGen === gen) return;
        await mk.play();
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
        currentId = null;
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
        await ops[op](args ?? {});
        bridge.reply(seq, null);
      } catch (e) {
        bridge.reply(seq, e?.message ?? e?.errorCode ?? String(e));
      }
    });

    bridge.ready({ storefront: mk.storefrontId, musickit: MusicKit.version });
  }

  const start = () => init().catch((e) => bridge.failed(e));
  if (typeof MusicKit !== "undefined" && MusicKit.configure) start();
  else document.addEventListener("musickitloaded", start);
})();
