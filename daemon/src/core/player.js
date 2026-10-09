const { EventEmitter } = require("node:events");
const { Queue } = require("./queue");
const { RpcError, codes, notFound } = require("./errors");

const RESTART_THRESHOLD_MS = 3000;
const ACTIVE = new Set(["loading", "playing", "paused"]);

class Player extends EventEmitter {
  constructor({ engine, resolver, now = Date.now, log = () => {} }) {
    super();
    this.engine = engine;
    this.resolver = resolver;
    this.now = now;
    this.log = log;
    this.queue = new Queue();
    this.state = "stopped";
    this.currentId = null;
    this.positionMs = 0;
    this.durationMs = null;
    this.updatedAt = now();
    this.volume = 100;
    this.error = null;
    this.lastNotified = null;

    engine.on("state", (e) => this.onEngineState(e));
    engine.on("time", (e) => this.onEngineTime(e));
    engine.on("ended", (e) => this.onEngineEnded(e));
    engine.on("error", (e) => this.onEngineError(e));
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
    };
  }

  currentItem() {
    const item = this.currentId == null ? undefined : this.queue.get(this.currentId);
    return item ? { ...item } : null;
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
    for (const k of ["state", "currentId", "durationMs", "volume", "error"]) if (k in patch) this[k] = patch[k];
    this.updatedAt = this.now();
    const s = this.status();
    const key = JSON.stringify([s.state, s.current_id, s.duration_ms, s.volume, s.error]);
    if (force || key !== this.lastNotified) {
      this.lastNotified = key;
      this.notify("player.changed", s);
    }
    return s;
  }

  queueChanged() {
    this.notify("queue.changed", { version: this.queue.version });
  }

  async startItem(item, { clearError = true } = {}) {
    this.update(
      {
        state: "loading",
        currentId: item.id,
        positionMs: 0,
        durationMs: item.duration_ms ?? null,
        ...(clearError ? { error: null } : {}),
      },
      { force: true },
    );
    this.engine
      .load(item)
      .catch((e) => this.onEngineError({ item_id: item.id, message: e.message ?? String(e) }));
  }

  stopAt(currentId) {
    return this.update({ state: "stopped", currentId, positionMs: 0, durationMs: null }, { force: true });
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
    this.queueChanged();
    return { ids, version: this.queue.version };
  }

  async replace(entries, { play_index = 0 }) {
    if (entries.length && play_index >= entries.length)
      throw new RpcError(codes.invalid_params, `play_index ${play_index} out of range 0..${entries.length - 1}`);
    this.queue.replace(entries);
    this.queueChanged();
    const item = this.queue.at(play_index);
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

  async next() {
    const idx = this.queue.indexOf(this.currentId);
    const item = this.queue.at(idx + 1);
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
    const item = idx > 0 ? this.queue.at(idx - 1) : undefined;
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
    await this.engine.seek(target);
    return this.update({ positionMs: target }, { force: true });
  }

  async setVolume({ volume }) {
    await this.engine.setVolume(volume / 100);
    const changed = volume !== this.volume;
    const s = this.update({ volume });
    if (changed) this.notify("mixer.changed", { volume });
    return s;
  }

  onEngineState({ item_id, state, position_ms, duration_ms }) {
    if (item_id !== this.currentId) return;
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

  advance(opts) {
    const idx = this.queue.indexOf(this.currentId);
    const item = this.queue.at(idx + 1);
    if (item) this.startItem(item, opts);
    else this.stopAt(null);
  }

  onEngineEnded({ item_id }) {
    if (item_id !== this.currentId) return;
    this.advance();
  }

  onEngineError({ item_id, message }) {
    if (item_id !== this.currentId) return;
    this.log("playback error", item_id, message);
    this.update({ error: message });
    this.advance({ clearError: false });
  }
}

module.exports = { Player };
