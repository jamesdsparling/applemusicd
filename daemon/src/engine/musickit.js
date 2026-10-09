const { EventEmitter } = require("node:events");
const http = require("node:http");
const fs = require("node:fs");
const path = require("node:path");
const { BrowserWindow, ipcMain } = require("electron");

const PAGE_PORT = 46819;
const COMMAND_TIMEOUT_MS = 30_000;
const WEB_DIR = path.join(__dirname, "web");
const FILES = { "/": ["index.html", "text/html"], "/engine.js": ["engine.js", "text/javascript"] };

class MusicKitEngine extends EventEmitter {
  constructor({ tokens, log = () => {} }) {
    super();
    this.tokens = tokens;
    this.log = log;
    this.window = null;
    this.seq = 0;
    this.pending = new Map();
    this.ready = new Promise((resolve, reject) => {
      this.markReady = resolve;
      this.markFailed = reject;
    });
    this.ready.catch(() => {});
  }

  serve() {
    const server = http.createServer((req, res) => {
      const entry = FILES[req.url];
      if (!entry) {
        res.writeHead(404).end();
        return;
      }
      res.writeHead(200, { "content-type": entry[1], "cache-control": "no-store" });
      res.end(fs.readFileSync(path.join(WEB_DIR, entry[0])));
    });
    return new Promise((resolve, reject) => {
      server.once("error", reject);
      server.listen(PAGE_PORT, "127.0.0.1", () => resolve(server));
    });
  }

  async start() {
    this.server = await this.serve();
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
    win.webContents.on("render-process-gone", (_e, d) => {
      this.log("engine page crashed", d.reason);
      this.markFailed(new Error(`engine page crashed: ${d.reason}`));
    });

    const fromWindow = (fn) => (e, ...a) => {
      if (e.sender === win.webContents) fn(...a);
    };
    ipcMain.handle("engine:token", (e) => (e.sender === win.webContents ? this.tokens.get() : null));
    ipcMain.on("engine:log", fromWindow((m) => this.log("page", m)));
    ipcMain.on("engine:show", fromWindow(() => win.show()));
    ipcMain.on("engine:hide", fromWindow(() => win.hide()));
    ipcMain.on(
      "engine:ready",
      fromWindow((info) => {
        this.log("engine ready", JSON.stringify(info));
        this.markReady(info);
      }),
    );
    ipcMain.on(
      "engine:failed",
      fromWindow((msg) => {
        this.log("engine failed", msg);
        this.markFailed(new Error(msg));
      }),
    );
    ipcMain.on(
      "engine:event",
      fromWindow((ev) => {
        const { type, ...rest } = ev;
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

    await win.loadURL(`http://127.0.0.1:${PAGE_PORT}/`);
    return this.ready;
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

  load(item) {
    return this.command("load", { id: item.id, catalog_id: item.catalog_id });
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
    return this.command("volume", { volume });
  }

  api(path, query) {
    return this.command("api", { path, query });
  }

  close() {
    this.quitting = true;
    this.server?.close();
    this.window?.destroy();
  }
}

module.exports = { MusicKitEngine, PAGE_PORT };
