const { Bus } = require("./bus");

const ROOT = "org.mpris.MediaPlayer2";
const PLAYER = "org.mpris.MediaPlayer2.Player";
const PATH = "/org/mpris/MediaPlayer2";
const NO_TRACK = "/org/mpris/MediaPlayer2/TrackList/NoTrack";
const LOOP = { off: "None", one: "Track", all: "Playlist" };
const LOOP_BACK = Object.fromEntries(Object.entries(LOOP).map(([k, v]) => [v, k]));
const STATUS = { playing: "Playing", loading: "Playing", paused: "Paused", stopped: "Stopped" };

const str = (value) => ({ sig: "s", value });

function metadata(item) {
  if (!item) return [["mpris:trackid", { sig: "o", value: NO_TRACK }]];
  const out = [["mpris:trackid", { sig: "o", value: `/dev/applemusicd/track/${item.id}` }]];
  if (item.duration_ms != null) out.push(["mpris:length", { sig: "x", value: item.duration_ms * 1000 }]);
  if (item.artwork_url) out.push(["mpris:artUrl", str(item.artwork_url.replace("{w}", "600").replace("{h}", "600"))]);
  if (item.title) out.push(["xesam:title", str(item.title)]);
  if (item.artist) out.push(["xesam:artist", { sig: "as", value: [item.artist] }]);
  if (item.album) out.push(["xesam:album", str(item.album)]);
  if (item.track_number != null) out.push(["xesam:trackNumber", { sig: "i", value: item.track_number }]);
  if (item.disc_number != null) out.push(["xesam:discNumber", { sig: "i", value: item.disc_number }]);
  return out;
}

async function startMpris({ player, name = "applemusicd", address, log = () => {}, now = Date.now }) {
  const bus = new Bus();
  bus.on("warn", (e) => log("mpris: bad message", e.message));
  bus.on("error", (e) => log("mpris: bus error", e.message));
  await bus.connect(address);
  const status = () => player.status();
  const active = () => player.isActive();
  const hasItems = () => player.queue.items.length > 0;
  const props = {
    PlaybackStatus: { sig: "s", get: () => STATUS[player.state] ?? "Stopped" },
    LoopStatus: { sig: "s", get: () => LOOP[player.repeat], set: (v) => player.setMode({ repeat: LOOP_BACK[v] ?? "off" }) },
    Rate: { sig: "d", get: () => 1 },
    Shuffle: { sig: "b", get: () => player.shuffle, set: (v) => player.setMode({ shuffle: v }) },
    Metadata: { sig: "a{sv}", get: () => metadata(status().current) },
    Volume: { sig: "d", get: () => player.volume / 100, set: (v) => player.setVolume({ volume: Math.round(Math.min(1, Math.max(0, v)) * 100) }) },
    Position: { sig: "x", get: () => Math.round(player.currentPosition() * 1000) },
    MinimumRate: { sig: "d", get: () => 1 },
    MaximumRate: { sig: "d", get: () => 1 },
    CanGoNext: { sig: "b", get: () => hasItems() },
    CanGoPrevious: { sig: "b", get: () => hasItems() },
    CanPlay: { sig: "b", get: () => hasItems() },
    CanPause: { sig: "b", get: () => active() },
    CanSeek: { sig: "b", get: () => active() },
    CanControl: { sig: "b", get: () => true },
  };
  const method = (fn, inSig = []) => ({ in: inSig, handler: async (...a) => void (await fn(...a)) });
  const seekTo = async (ms) => {
    await player.seek({ position_ms: Math.max(0, Math.round(ms / 1000)) });
  };
  bus.export(PATH, {
    [ROOT]: {
      methods: { Raise: method(() => {}), Quit: method(() => {}) },
      properties: {
        CanQuit: { sig: "b", get: () => false },
        CanRaise: { sig: "b", get: () => false },
        HasTrackList: { sig: "b", get: () => false },
        Identity: { sig: "s", get: () => "Apple Music" },
        DesktopEntry: { sig: "s", get: () => "dev.applemusicd.Player" },
        SupportedUriSchemes: { sig: "as", get: () => ["am"] },
        SupportedMimeTypes: { sig: "as", get: () => [] },
      },
    },
    [PLAYER]: {
      methods: {
        Next: method(() => player.next()),
        Previous: method(() => player.previous()),
        Pause: method(() => player.pause()),
        PlayPause: method(() => player.toggle()),
        Stop: method(() => player.stop()),
        Play: method(() => player.play()),
        Seek: method((us) => player.seek({ offset_ms: Math.round(us / 1000) }), ["x"]),
        SetPosition: method((_track, us) => seekTo(us), ["o", "x"]),
        OpenUri: method(async (uri) => player.replace(await player.resolve({ uris: [uri] }), { play_index: 0 }), ["s"]),
      },
      properties: props,
      signals: { Seeked: "x" },
    },
  });

  const code = await bus.requestName(`${ROOT}.${name}`);
  if (code !== 1) {
    bus.close();
    throw new Error(`could not own ${ROOT}.${name} (code ${code})`);
  }

  let last = null;
  let predicted = null;
  const changed = (names) => {
    const body = [PLAYER, names.map((n) => [n, { sig: props[n].sig, value: props[n].get() }]), []];
    bus.emitSignal(PATH, "org.freedesktop.DBus.Properties", "PropertiesChanged", "sa{sv}as", body);
  };
  const snapshot = () => ({
    PlaybackStatus: props.PlaybackStatus.get(),
    LoopStatus: props.LoopStatus.get(),
    Shuffle: props.Shuffle.get(),
    Metadata: JSON.stringify(props.Metadata.get()),
    Volume: props.Volume.get(),
    CanGoNext: props.CanGoNext.get(),
    CanGoPrevious: props.CanGoPrevious.get(),
    CanPlay: props.CanPlay.get(),
    CanPause: props.CanPause.get(),
    CanSeek: props.CanSeek.get(),
  });
  const onNotification = (method) => {
    if (method !== "player.changed" && method !== "queue.changed") return;
    const snap = snapshot();
    const diff = last ? Object.keys(snap).filter((k) => snap[k] !== last[k]) : [];
    last = snap;
    if (diff.length) changed(diff);
    if (method === "player.changed") {
      const pos = props.Position.get();
      if (predicted && Math.abs(pos - (predicted.pos + (predicted.playing ? (now() - predicted.at) * 1000 : 0))) > 1_500_000)
        bus.emitSignal(PATH, PLAYER, "Seeked", "x", [pos]);
      predicted = { pos, at: now(), playing: player.state === "playing" };
    }
  };
  onNotification("player.changed");
  player.on("notification", onNotification);
  log(`mpris ${ROOT}.${name}`);
  return {
    bus,
    close() {
      player.off("notification", onNotification);
      bus.close();
    },
  };
}

module.exports = { startMpris, metadata };
