const { EventEmitter } = require("node:events");
const { Queue } = require("./queue");
const { RpcError, codes, notFound } = require("./errors");

const RESTART_THRESHOLD_MS = 3000;
const ACTIVE = new Set(["loading", "playing", "paused"]);

class Player extends EventEmitter {
  constructor({ engine, resolver, now = Date.now, random = Math.random, log = () => {} }) {
    super();
    this.engine = engine;
    this.resolver = resolver;
    this.now = now;
    this.random = random;
    this.log = log;
    this.repeat = "off";
    this.shuffle = false;
    this.unshuffled = [];
    this.queue = new Queue();
    this.state = "stopped";
    this.currentId = null;
    this.positionMs = 0;
    this.durationMs = null;
    this.updatedAt = now();
    this.volume = 100;
    this.error = null;
    this.lastNotified = null;
    this.resumeAt = null;
    this.nextId = null;

    engine.on("state", (e) => this.onEngineState(e));
    engine.on("time", (e) => this.onEngineTime(e));
    engine.on("ended", (e) => this.onEngineEnded(e));
    engine.on("advanced", (e) => this.onEngineAdvanced(e));
    engine.on("error", (e) => this.onEngineError(e));
    engine.on("reset", (e) => this.onEngineReset(e));
  }

  notify(method, params) {
    this.emit("notification", method, params);
  }

  status() {
    return {
      state: this.state,
      current_id: this.currentId,
      position_ms: Math.round(this.positionMs),
      duration_ms: this.durationMs,
      updated_at: this.updatedAt,
      rate: this.state === "playing" ? 1 : 0,
      volume: this.volume,
      error: this.error,
      current: this.currentItem(),
      repeat: this.repeat,
      shuffle: this.shuffle,
    };
  }

  annotate(item) {
    return this.resolver?.annotate ? { ...this.resolver.annotate(item), id: item.id } : { ...item };
  }

  currentItem() {
    const item = this.currentId == null ? undefined : this.queue.get(this.currentId);
    return item ? this.annotate(item) : null;
  }

  queueSnapshot() {
    const snap = this.queue.snapshot();
    return { ...snap, items: snap.items.map((i) => this.annotate(i)) };
  }

  libraryChanged() {
    if (this.currentId != null) this.notify("player.changed", this.status());
  }

  isActive() {
    return ACTIVE.has(this.state);
  }

  currentPosition() {
    const elapsed = this.state === "playing" ? this.now() - this.updatedAt : 0;
    const pos = this.positionMs + elapsed;
    return this.durationMs == null ? pos : Math.min(pos, this.durationMs);
  }

  update(patch, { force = false } = {}) {
    if ("positionMs" in patch || this.state === "playing") this.positionMs = patch.positionMs ?? this.currentPosition();
    for (const k of ["state", "currentId", "durationMs", "volume", "error", "repeat", "shuffle"])
      if (k in patch) this[k] = patch[k];
    this.updatedAt = this.now();
    const key = JSON.stringify([this.state, this.currentId, this.durationMs, this.volume, this.error, this.repeat, this.shuffle]);
    this.syncNext();
    if (!force && key === this.lastNotified) return;
    this.lastNotified = key;
    this.notify("player.changed", this.status());
  }

  queueChanged() {
    this.notify("queue.changed", { version: this.queue.version });
    this.syncNext();
  }

  syncNext() {
    const item = this.isActive() && this.repeat !== "one" ? this.following({ wrap: true }) : undefined;
    const id = item?.id ?? null;
    if (id === this.nextId || !this.engine.setNext) return;
    this.nextId = id;
    this.engine.setNext(item ?? null).catch((e) => {
      if (!e?.reset) this.log("could not queue the next item", e.message ?? String(e));
    });
  }

  async startItem(item, { clearError = true, startMs = 0 } = {}) {
    this.resumeAt = null;
    this.update(
      {
        state: "loading",
        currentId: item.id,
        positionMs: startMs,
        durationMs: item.duration_ms ?? null,
        ...(clearError ? { error: null } : {}),
      },
      { force: true },
    );
    this.engine
      .load(item, { startMs })
      .catch((e) => {
        if (!e?.reset) this.onEngineError({ item_id: item.id, message: e.message ?? String(e) });
      });
  }

  stopAt(currentId) {
    this.resumeAt = null;
    this.update({ state: "stopped", currentId, positionMs: 0, durationMs: null }, { force: true });
  }

  resolve({ uris }) {
    return this.resolver.resolve(uris);
  }

  async addUris(params) {
    return this.insert(await this.resolve(params), params);
  }

  insertIndex(at) {
    if (at === undefined || at === "end") return this.queue.items.length;
    if (at === "next") return this.queue.indexOf(this.currentId) + 1;
    return at;
  }

  insert(entries, { at }) {
    const ids = this.queue.add(entries, this.insertIndex(at));
    if (this.shuffle) this.unshuffled.push(...ids);
    this.queueChanged();
    return { ids, version: this.queue.version };
  }

  async replace(entries, { play_index, shuffle }) {
    if (shuffle !== undefined) this.setShuffle(shuffle);
    if (play_index === undefined) play_index = shuffle && entries.length ? Math.floor(this.random() * entries.length) : 0;
    if (entries.length && play_index >= entries.length)
      throw new RpcError(codes.invalid_params, `play_index ${play_index} out of range 0..${entries.length - 1}`);
    this.queue.replace(entries);
    const item = this.queue.at(play_index);
    if (this.shuffle && item) {
      this.unshuffled = this.queue.items.map((i) => i.id);
      this.queue.reorder([item, ...this.shuffled(this.queue.items.filter((i) => i !== item))]);
    }
    this.queueChanged();
    if (item) await this.startItem(item);
    else {
      if (this.isActive()) await this.engine.stop();
      this.stopAt(null);
    }
    return this.status();
  }

  async remove({ ids }) {
    const oldItems = this.queue.items;
    const dropping = new Set(ids);
    const removingCurrent = this.currentId != null && dropping.has(this.currentId);
    const successor = removingCurrent
      ? oldItems.slice(oldItems.findIndex((i) => i.id === this.currentId) + 1).find((i) => !dropping.has(i.id))
      : undefined;
    const version = this.queue.remove(ids);
    this.queueChanged();
    if (removingCurrent) {
      if (successor && (this.state === "playing" || this.state === "loading")) await this.startItem(successor);
      else {
        await this.engine.stop();
        this.stopAt(successor?.id ?? null);
      }
    }
    return { version };
  }

  move({ id, to }) {
    const version = this.queue.move(id, to);
    this.queueChanged();
    return { version };
  }

  async clear() {
    const version = this.queue.clear();
    this.queueChanged();
    if (this.currentId != null) {
      await this.engine.stop();
      this.stopAt(null);
    }
    return { version };
  }

  async play({ id } = {}) {
    if (id !== undefined) {
      const item = this.queue.get(id);
      if (!item) throw notFound(`no queue item ${id}`);
      await this.startItem(item);
    } else if (this.state === "paused" && this.resumeAt != null) {
      const item = this.queue.get(this.currentId);
      if (item) await this.startItem(item, { startMs: this.resumeAt });
    } else if (this.state === "paused") {
      await this.engine.play();
      this.update({ state: "playing" });
    } else if (this.state === "stopped") {
      const item = this.queue.get(this.currentId) ?? this.queue.at(0);
      if (item) await this.startItem(item);
    }
    return this.status();
  }

  async pause() {
    if (this.state === "playing" || this.state === "loading") {
      await this.engine.pause();
      this.update({ state: "paused", positionMs: this.currentPosition() });
    }
    return this.status();
  }

  async toggle() {
    return this.state === "playing" || this.state === "loading" ? this.pause() : this.play();
  }

  async stop() {
    if (this.isActive()) {
      await this.engine.stop();
      this.stopAt(this.currentId);
    }
    return this.status();
  }

  shuffled(items) {
    const out = [...items];
    for (let i = out.length - 1; i > 0; i--) {
      const j = Math.floor(this.random() * (i + 1));
      [out[i], out[j]] = [out[j], out[i]];
    }
    return out;
  }

  setShuffle(on) {
    if (on === this.shuffle) return;
    const items = this.queue.items;
    if (on) {
      this.unshuffled = items.map((i) => i.id);
      const idx = this.queue.indexOf(this.currentId);
      this.queue.reorder([...items.slice(0, idx + 1), ...this.shuffled(items.slice(idx + 1))]);
    } else {
      const rank = new Map(this.unshuffled.map((id, i) => [id, i]));
      const order = (i) => rank.get(i.id) ?? Infinity;
      this.queue.reorder(
        items
          .map((item, i) => [item, i])
          .sort(([a, ai], [b, bi]) => order(a) - order(b) || ai - bi)
          .map(([item]) => item),
      );
      this.unshuffled = [];
    }
    this.shuffle = on;
    if (items.length) this.queueChanged();
  }

  async setMode({ repeat, shuffle }) {
    if (shuffle !== undefined) this.setShuffle(shuffle);
    this.update(repeat !== undefined ? { repeat } : {});
    return this.status();
  }

  following({ wrap }) {
    const idx = this.queue.indexOf(this.currentId);
    return this.queue.at(idx + 1) ?? (wrap && this.repeat === "all" ? this.queue.at(0) : undefined);
  }

  async next() {
    const item = this.following({ wrap: true });
    if (!item) {
      if (this.isActive()) await this.engine.stop();
      this.stopAt(null);
    } else if (this.isActive()) await this.startItem(item);
    else this.update({ currentId: item.id, positionMs: 0, durationMs: null });
    return this.status();
  }

  async previous() {
    if (this.isActive() && this.currentPosition() > RESTART_THRESHOLD_MS)
      return this.seek({ position_ms: 0 });
    const idx = this.queue.indexOf(this.currentId);
    const last = this.repeat === "all" ? this.queue.at(this.queue.items.length - 1) : undefined;
    const item = idx > 0 ? this.queue.at(idx - 1) : last;
    if (!item) return this.isActive() ? this.seek({ position_ms: 0 }) : this.status();
    if (this.isActive()) await this.startItem(item);
    else this.update({ currentId: item.id, positionMs: 0, durationMs: null });
    return this.status();
  }

  async seek(params) {
    if (!this.isActive()) throw new RpcError(codes.playback, "nothing is playing");
    let target = "position_ms" in params ? params.position_ms : this.currentPosition() + params.offset_ms;
    target = Math.max(0, target);
    if (this.durationMs != null) target = Math.min(target, this.durationMs);
    if (this.resumeAt != null) this.resumeAt = target;
    else await this.engine.seek(target);
    this.update({ positionMs: target }, { force: true });
    return this.status();
  }

  async setVolume({ volume }) {
    await this.engine.setVolume((volume / 100) ** 3);
    const changed = volume !== this.volume;
    this.update({ volume });
    if (changed) this.notify("mixer.changed", { volume });
    return this.status();
  }

  onEngineReset({ reason }) {
    this.nextId = null;
    if (!this.isActive()) return;
    this.log("engine reset while active:", reason);
    const position = this.currentPosition();
    this.update({ state: "paused", positionMs: position }, { force: true });
    this.resumeAt = position;
  }

  onEngineState({ item_id, state, position_ms, duration_ms }) {
    if (item_id !== this.currentId) return;
    if (state === "playing") this.resumeAt = null;
    const patch = { state };
    if (position_ms != null) patch.positionMs = position_ms;
    if (duration_ms != null) patch.durationMs = duration_ms;
    this.update(patch);
  }

  onEngineTime({ item_id, position_ms, duration_ms }) {
    if (item_id !== this.currentId) return;
    this.positionMs = position_ms;
    this.updatedAt = this.now();
    if (duration_ms != null && duration_ms !== this.durationMs) this.update({ durationMs: duration_ms });
  }

  advance({ wrap = true, ...opts } = {}) {
    const item = this.following({ wrap });
    if (item) this.startItem(item, opts);
    else this.stopAt(null);
  }

  onEngineEnded({ item_id }) {
    if (item_id !== this.currentId) return;
    const current = this.queue.get(this.currentId);
    if (this.repeat === "one" && current) this.startItem(current);
    else this.advance();
  }

  onEngineAdvanced({ item_id, next_id }) {
    if (item_id !== this.currentId) return;
    const item = this.queue.get(next_id);
    if (!item) return this.advance();
    this.resumeAt = null;
    this.update(
      { state: "playing", currentId: item.id, positionMs: 0, durationMs: item.duration_ms ?? null, error: null },
      { force: true },
    );
  }

  onEngineError({ item_id, message }) {
    if (item_id !== this.currentId) return;
    this.log("playback error", item_id, message);
    this.update({ error: message });
    this.advance({ wrap: false, clearError: false });
  }
}

module.exports = { Player };
