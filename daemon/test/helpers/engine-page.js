const fs = require("node:fs");
const path = require("node:path");
const vm = require("node:vm");

const WEB = path.join(__dirname, "../../src/engine/web");
const flush = () => new Promise((resolve) => setImmediate(resolve));

class FakeBuffer {
  constructor() {
    this.sourceBuffer = {
      appendWindowStart: 0,
      timestampOffset: 0,
      appended: [],
      appendBuffer(data) {
        this.appended.push({ data, appendWindowStart: this.appendWindowStart, timestampOffset: this.timestampOffset });
      },
    };
    this.nextSeamlessTransition = null;
    this.reverted = 0;
  }
  transitionToNextManifest() {}
  revertSeamlessTransition() {
    this.reverted++;
  }
}

class FakePlayer {
  constructor() {
    this._targetElement = null;
    this._buffer = new FakeBuffer();
    this.preloaded = [];
  }
  preloadItem(item) {
    this.preloaded.push(item.id);
    return Promise.resolve();
  }
}

class FakeTarget {
  constructor() {
    this.listeners = {};
  }
  addEventListener(name, fn) {
    (this.listeners[name] ??= []).push(fn);
  }
  fire(name) {
    for (const fn of this.listeners[name] ?? []) fn({});
  }
}

class FakeAudioContext extends FakeTarget {
  constructor() {
    super();
    this.state = "running";
    this.resumes = 0;
    this.audioWorklet = { addModule: async () => {} };
    this.destination = {};
    this.currentTime = 0;
    this.gains = [];
  }
  createGain() {
    const node = { gain: { value: 1, setTargetAtTime: (v) => (node.gain.value = v) }, connect: (to) => to };
    this.gains.push(node);
    return node;
  }
  createMediaElementSource() {
    return { connect() {} };
  }
  suspend({ quiet = false } = {}) {
    this.state = "suspended";
    if (!quiet) this.fire("statechange");
  }
  async resume() {
    this.resumes++;
    this.state = "running";
    this.fire("statechange");
  }
}

function fakeMusicKit() {
  const listeners = {};
  const player = new FakePlayer();
  const calls = [];
  const items = [];
  const mk = {
    calls,
    player,
    listeners,
    isAuthorized: true,
    isPlaying: true,
    currentPlaybackTime: 0,
    currentPlaybackDuration: 0,
    nowPlayingItemIndex: 0,
    bitrate: 0,
    volume: 1,
    musicUserToken: "u",
    storefrontId: "gb",
    queue: { get length() { return items.length; }, item: (i) => items[i] },
    items,
    _services: {
      mediaItemPlayback: {
        _currentPlayer: player,
        prepared: [],
        prepareToPlay(item) {
          this.prepared.push(item.id);
          return Promise.resolve();
        },
      },
    },
    addEventListener(name, fn) {
      (listeners[name] ??= []).push(fn);
    },
    fire(name, payload = {}) {
      for (const fn of listeners[name] ?? []) fn(payload);
    },
    async setQueue({ song }) {
      calls.push(["setQueue", song]);
      items.length = 0;
      items.push({ id: song, isPreparedToPlay: true });
    },
    async playLater({ song }) {
      calls.push(["playLater", song]);
      items.push({ id: song, isPreparedToPlay: false });
    },
    async play() {
      calls.push(["play"]);
      mk.isPlaying = true;
    },
    async pause() {
      calls.push(["pause"]);
      mk.isPlaying = false;
    },
    async seekToTime(s) {
      calls.push(["seek", s]);
      mk.currentPlaybackTime = s;
    },
    async stop() {
      calls.push(["stop"]);
    },
  };
  return mk;
}

async function loadEnginePage({ mutate } = {}) {
  const mk = fakeMusicKit();
  if (mutate) mutate(mk);
  const events = [];
  const logs = [];
  let handler = null;
  let clock = 1_000_000;
  let ready;
  const readyPromise = new Promise((resolve) => (ready = resolve));
  const bridge = {
    token: async () => "dev",
    userToken() {},
    event: (e) => events.push(JSON.parse(JSON.stringify(e))),
    log: (...a) => logs.push(a.join(" ")),
    onCommand: (fn) => (handler = fn),
    reply() {},
    ready: (info) => ready(JSON.parse(JSON.stringify(info))),
    failed: (e) => ready(Promise.reject(e)),
  };
  const contexts = [];
  const mediaDevices = new FakeTarget();
  const sandbox = {
    bridge,
    AudioContext: class extends FakeAudioContext {
      constructor() {
        super();
        contexts.push(this);
      }
    },
    AudioWorkletNode: class {
      constructor() {
        this.port = { postMessage() {} };
      }
      connect(to) {
        return to;
      }
    },
    navigator: { mediaDevices },
    console,
    Date: { now: () => clock },
    setInterval: () => 0,
    setTimeout: () => 0,
    document: { addEventListener() {} },
    MusicKit: {
      version: "test",
      PlaybackStates: { playing: 2, paused: 3, loading: 1, ended: 5, completed: 10 },
      PlaybackBitrate: { HIGH: 256 },
      configure: async () => mk,
    },
  };
  sandbox.window = sandbox;
  vm.createContext(sandbox);
  for (const file of ["hooks.js", "engine.js"]) {
    vm.runInContext(fs.readFileSync(path.join(WEB, file), "utf8"), sandbox, { filename: file });
  }
  const info = await readyPromise;
  const page = {
    mk,
    events,
    logs,
    info,
    hooks: sandbox.MusicKitHooks,
    contexts,
    mediaDevices,
    async attachAudio() {
      mk.player._targetElement = { paused: false, currentTime: 0, playbackRate: 1 };
      page.state("playing");
      await flush();
      return mk.player._targetElement;
    },
    op: (op, args = {}) => handler({ seq: 1, op, args }),
    async tick(position, duration) {
      mk.currentPlaybackTime = position;
      if (duration != null) mk.currentPlaybackDuration = duration;
      clock += 1000;
      mk.fire("playbackTimeDidChange");
      await flush();
    },
    state: (name) => mk.fire("playbackStateDidChange", { state: sandbox.MusicKit.PlaybackStates[name] }),
    flush,
  };
  return page;
}

function box(type, ...parts) {
  const body = Buffer.concat(parts);
  const head = Buffer.alloc(8);
  head.writeUInt32BE(8 + body.length);
  head.write(type, 4, "latin1");
  return Buffer.concat([head, body]);
}

function u32(...values) {
  const b = Buffer.alloc(values.length * 4);
  values.forEach((v, i) => b.writeUInt32BE(v, i * 4));
  return b;
}

function mp4({ timescale, mediaTime }) {
  const mdhd = box("mdhd", u32(0, 0, 0, timescale, 0));
  const elst = mediaTime == null ? [] : [box("edts", box("elst", u32(0, 1, 0, mediaTime, 0x10000)))];
  return box("moov", box("trak", ...elst, box("mdia", mdhd)));
}

module.exports = { loadEnginePage, mp4, flush };
