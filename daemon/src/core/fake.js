const { EventEmitter } = require("node:events");
const { parseSongUri } = require("./uri");
const { notFound } = require("./errors");

const fakeResolver = {
  async resolve(uris) {
    return uris.map((uri) => {
      const catalog_id = parseSongUri(uri);
      if (catalog_id === "0") throw notFound(`no catalog song ${catalog_id}`);
      return {
        uri,
        catalog_id,
        title: `Song ${catalog_id}`,
        artist: "Fake Artist",
        album: "Fake Album",
        duration_ms: 180000,
        artwork_url: null,
        explicit: false,
      };
    });
  },
};

class FakeEngine extends EventEmitter {
  constructor({ realtime = false, tickMs = 250, failCatalogIds = [] } = {}) {
    super();
    this.realtime = realtime;
    this.tickMs = tickMs;
    this.failCatalogIds = new Set(failCatalogIds);
    this.calls = [];
    this.item = null;
    this.position = 0;
    this.playing = false;
    this.volume = 1;
    this.timer = null;
  }

  record(...call) {
    this.calls.push(call);
  }

  async load(item) {
    this.record("load", item.id);
    this.item = item;
    this.position = 0;
    this.playing = false;
    this.wantPlay = true;
    const id = item.id;
    setImmediate(() => {
      if (this.item?.id !== id || !this.wantPlay) return;
      if (this.failCatalogIds.has(item.catalog_id)) {
        this.emit("error", { item_id: id, message: `fake failure for ${item.catalog_id}` });
        return;
      }
      this.playing = true;
      this.emit("state", { item_id: id, state: "playing", position_ms: 0, duration_ms: item.duration_ms });
    });
    this.startClock();
  }

  async play() {
    this.record("play");
    this.playing = true;
    this.wantPlay = true;
  }

  async pause() {
    this.record("pause");
    this.playing = false;
    this.wantPlay = false;
  }

  async stop() {
    this.record("stop");
    this.playing = false;
    this.item = null;
    this.stopClock();
  }

  async seek(ms) {
    this.record("seek", ms);
    this.position = ms;
  }

  async setVolume(v) {
    this.record("volume", v);
    this.volume = v;
  }

  finish() {
    if (this.item) this.emit("ended", { item_id: this.item.id });
  }

  startClock() {
    if (!this.realtime || this.timer) return;
    this.timer = setInterval(() => {
      if (!this.playing || !this.item) return;
      this.position += this.tickMs;
      const duration = this.item.duration_ms;
      if (duration != null && this.position >= duration) {
        this.playing = false;
        this.emit("ended", { item_id: this.item.id });
        return;
      }
      this.emit("time", { item_id: this.item.id, position_ms: this.position });
    }, this.tickMs);
    this.timer.unref?.();
  }

  stopClock() {
    clearInterval(this.timer);
    this.timer = null;
  }
}

module.exports = { FakeEngine, fakeResolver };
