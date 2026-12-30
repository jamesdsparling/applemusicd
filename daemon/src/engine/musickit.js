const { EventEmitter } = require("node:events");
const fs = require("node:fs");
const path = require("node:path");
const { BrowserWindow, ipcMain, net, session } = require("electron");
const { expiryOf } = require("../apple/developer-token");

const PAGE_ORIGIN = "http://127.0.0.1:46819";
const PAGE_URL = `${PAGE_ORIGIN}/`;
const COMMAND_TIMEOUT_MS = 30_000;
const TOKEN_RELOAD_MARGIN_S = Number(process.env.APPLEMUSICD_TOKEN_RELOAD_MARGIN_S ?? 3600);
const IDLE_CHECK_MS = 5 * 60_000;
const CRASH_WINDOW_MS = 5 * 60_000;
const MAX_CRASHES = 3;
const RETRY_BASE_MS = 30_000;
const RETRY_MAX_MS = 10 * 60_000;
const WEB_DIR = path.join(__dirname, "web");
const MUSICKIT_URL = "https://js-cdn.music.apple.com/musickit/v3/musickit.js";
// Used instead of Apple's copy when the checkout has it.
const LOCAL_MUSICKIT = "vendor/musickit-3.2526.0.js";
const FILES = { "/": ["index.html", "text/html"], "/engine.js": ["engine.js", "text/javascript"],
  "/splice-worklet.js": ["splice-worklet.js", "text/javascript"],
  "/hooks.js": ["hooks.js", "text/javascript"],
  [`/${LOCAL_MUSICKIT}`]: [LOCAL_MUSICKIT, "text/javascript"],
};

function pageFile(name) {
  const data = fs.readFileSync(path.join(WEB_DIR, name));
  if (name !== "index.html" || !fs.existsSync(path.join(WEB_DIR, LOCAL_MUSICKIT))) return data;
  return data.toString().replace(MUSICKIT_URL, `/${LOCAL_MUSICKIT}`);
}

function deferred() {
  let resolve, reject;
  const promise = new Promise((res, rej) => {
    resolve = res;
    reject = rej;
  });
  promise.catch(() => {});
  return { promise, resolve, reject };
}

class MusicKitEngine extends EventEmitter {
  constructor({ tokens, log = () => {}, now = Date.now, schedule = setTimeout }) {
    super();
    this.tokens = tokens;
    this.log = log;
    this.now = now;
    this.schedule = schedule;
    this.giveUps = 0;
    this.retryAt = -Infinity;
    this.window = null;
    this.seq = 0;
    this.pending = new Map();
    this.pageTokenExpiry = null;
    this.userToken = null;
    this.playing = false;
    this.volume = null;
    this.crashes = [];
    this.reloading = null;
    this.gate = deferred();
  }

  get ready() {
    return this.gate.promise;
  }

  serve() {
    session.defaultSession.protocol.handle("http", (req) => {
      const url = new URL(req.url);
      if (url.origin !== PAGE_ORIGIN) return net.fetch(req, { bypassCustomProtocolHandlers: true });
      const entry = FILES[url.pathname];
      if (!entry) return new Response(null, { status: 404 });
      return new Response(pageFile(entry[0]), {
        headers: { "content-type": entry[1], "cache-control": "no-store" },
      });
    });
  }

  async start() {
    this.serve();
    const win = new BrowserWindow({
      show: false,
      width: 520,
      height: 700,
      title: "applemusicd",
      webPreferences: {
        preload: path.join(__dirname, "preload.js"),
        contextIsolation: false,
        webSecurity: false,
        backgroundThrottling: false,
      },
    });
    this.window = win;
    win.on("close", (e) => {
      if (!this.quitting) {
        e.preventDefault();
        win.hide();
      }
    });
    win.webContents.setWindowOpenHandler(() => ({ action: "allow" }));
    win.webContents.on("render-process-gone", (_e, d) => this.onCrash(d.reason));
    win.webContents.on("unresponsive", () => this.onCrash("unresponsive"));

    const fromWindow = (fn) => (e, ...a) => {
      if (e.sender === win.webContents) return fn(...a);
    };
    ipcMain.handle(
      "engine:token",
      fromWindow(async () => {
        const token = await this.tokens.get();
        this.pageTokenExpiry = expiryOf(token);
        return token;
      }),
    );
    ipcMain.on(
      "engine:user-token",
      fromWindow((token) => {
        this.userToken = token || null;
      }),
    );
    ipcMain.on("engine:log", fromWindow((m) => this.log("page", m)));
    ipcMain.on(
      "engine:ready",
      fromWindow((info) => {
        this.log("engine ready", JSON.stringify(info));
        this.onReady(info);
      }),
    );
    ipcMain.on(
      "engine:failed",
      fromWindow((msg) => {
        this.log("engine failed", msg);
        this.gate.reject(new Error(msg));
      }),
    );
    ipcMain.on(
      "engine:event",
      fromWindow((ev) => {
        const { type, ...rest } = ev;
        if (type === "state") this.playing = rest.state === "playing" || rest.state === "loading";
        if (type === "ended" || type === "error") this.playing = false;
        if (type === "advanced") this.playing = true;
        this.emit(type, rest);
      }),
    );
    ipcMain.on(
      "engine:reply",
      fromWindow(({ seq, error, code, status, result }) => {
        const p = this.pending.get(seq);
        if (!p) return;
        this.pending.delete(seq);
        clearTimeout(p.timer);
        if (error) p.reject(Object.assign(new Error(error), { code, status }));
        else p.resolve(result);
      }),
    );

    this.idleTimer = setInterval(() => {
      if (!this.playing && this.tokenExpiring()) this.reload("developer token expiring").catch(() => {});
    }, IDLE_CHECK_MS);
    this.idleTimer.unref?.();

    await win.loadURL(PAGE_URL);
    return this.ready;
  }

  async onReady(info) {
    this.gate.resolve(info);
    if (this.volume != null) {
      try {
        await this.command("volume", { volume: this.volume });
      } catch (e) {
        this.log("could not restore volume after reload", e.message);
      }
    }
  }

  tokenExpiring() {
    return this.pageTokenExpiry != null && this.pageTokenExpiry - this.now() / 1000 < TOKEN_RELOAD_MARGIN_S;
  }

  rejectPending(reason) {
    for (const [seq, p] of this.pending) {
      clearTimeout(p.timer);
      p.reject(Object.assign(new Error(reason), { reset: true }));
      this.pending.delete(seq);
    }
  }

  reload(reason, { reset = true } = {}) {
    if (this.reloading) return this.reloading;
    this.log("reloading engine page:", reason);
    this.playing = false;
    this.gate = deferred();
    this.rejectPending(`engine page reloading: ${reason}`);
    this.reloading = (async () => {
      try {
        await this.window.loadURL(PAGE_URL);
        await this.ready;
        if (reset) this.emit("reset", { reason });
      } finally {
        this.reloading = null;
      }
    })();
    return this.reloading;
  }

  onCrash(reason) {
    if (this.quitting) return;
    const now = this.now();
    this.crashes = this.crashes.filter((t) => now - t < CRASH_WINDOW_MS);
    if (now - this.retryAt > CRASH_WINDOW_MS) this.giveUps = 0;
    this.crashes.push(now);
    this.log("engine page failed:", reason);
    if (this.crashes.length > MAX_CRASHES) {
      const err = new Error(`engine page keeps failing (${reason})`);
      this.gate.reject(err);
      this.rejectPending(err.message);
      this.emit("reset", { reason });
      const wait = Math.min(RETRY_BASE_MS * 2 ** this.giveUps++, RETRY_MAX_MS);
      this.crashes = [];
      this.retryAt = now + wait;
      this.log(`retrying the engine page in ${wait / 1000} s`);
      this.schedule(() => !this.quitting && this.reload(`retry after ${reason}`).catch((e) => this.log("engine reload failed:", e.message)), wait);
      return;
    }
    this.reload(`page ${reason}`).catch((e) => this.log("engine reload failed:", e.message));
  }

  async command(op, args) {
    await this.ready;
    const seq = ++this.seq;
    return new Promise((resolve, reject) => {
      const timer = setTimeout(() => {
        this.pending.delete(seq);
        reject(new Error(`engine ${op} timed out`));
      }, COMMAND_TIMEOUT_MS);
      this.pending.set(seq, { resolve, reject, timer });
      this.window.webContents.send("engine:command", { seq, op, args });
    });
  }

  async load(item, { startMs = 0 } = {}) {
    if (this.tokenExpiring()) await this.reload("developer token expiring", { reset: false });
    this.playing = true;
    return this.command("load", { id: item.id, play_id: item.catalog_id ?? item.library_id, start_ms: startMs });
  }

  setNext(item) {
    if (item && this.tokenExpiring()) item = null;
    return this.command("next", item ? { id: item.id, play_id: item.catalog_id ?? item.library_id } : {});
  }

  play() {
    return this.command("play");
  }

  pause() {
    return this.command("pause");
  }

  stop() {
    return this.command("stop");
  }

  seek(position_ms) {
    return this.command("seek", { position_ms });
  }

  setVolume(volume) {
    this.volume = volume;
    return this.command("volume", { volume });
  }

  close() {
    this.quitting = true;
    clearInterval(this.idleTimer);
    this.window?.destroy();
  }
}

module.exports = { MusicKitEngine };
