const net = require("node:net");
const fs = require("node:fs");
const path = require("node:path");
const { RpcError, codes } = require("../core/errors");
const { createValidators, schema } = require("./validate");
const pkg = require("../../package.json");

const MAX_LINE = 1 << 20;
const MAX_BUFFERED = 8 << 20;

function handlers(player, library) {
  return {
    "system.ping": () => ({}),
    "system.version": () => ({ daemon: pkg.version, protocol: schema.protocol }),
    "system.subscribe": (p, conn) => {
      conn.topics = new Set(p.topics);
      return {};
    },
    "queue.get": () => player.queueSnapshot(),
    "queue.add": { prepare: (p) => player.resolve(p), run: (p, _conn, entries) => player.insert(entries, p) },
    "queue.remove": (p) => player.remove(p),
    "queue.move": (p) => player.move(p),
    "queue.clear": () => player.clear(),
    "queue.set": { prepare: (p) => player.resolve(p), run: (p, _conn, entries) => player.replace(entries, p) },
    "catalog.search": { read: (p) => player.resolver.search(p) },
    "catalog.album": { read: (p) => player.resolver.album(p) },
    "catalog.artist": { read: (p) => player.resolver.artist(p) },
    "library.songs": { read: async (p) => library.songs(p) },
    "library.albums": { read: async (p) => library.albums(p) },
    "library.search": { read: (p) => library.search(p) },
    "library.status": { read: async () => library.status() },
    "library.sync": { read: () => library.refresh() },
    "library.set_favourite": { read: (p) => library.setFavourite(p) },
    "library.set_in_library": { read: (p) => library.setInLibrary(p) },
    "library.artists": { read: async (p) => library.artists(p) },
    "library.playlists": { read: async (p) => library.playlists(p) },
    "library.pins": { read: () => library.pins() },
    "library.set_pinned": { read: (p) => library.setPinned(p) },
    "library.album": { read: (p) => library.album(p) },
    "library.artist": { read: (p) => library.artist(p) },
    "library.playlist": { read: (p) => library.playlist(p) },
    "player.status": () => player.status(),
    "player.play": (p) => player.play(p),
    "player.pause": () => player.pause(),
    "player.toggle": () => player.toggle(),
    "player.stop": () => player.stop(),
    "player.next": () => player.next(),
    "player.previous": () => player.previous(),
    "player.seek": (p) => player.seek(p),
    "player.set_volume": (p) => player.setVolume(p),
    "player.set_mode": (p) => player.setMode(p),
  };
}

async function clearStaleSocket(socketPath) {
  if (!fs.existsSync(socketPath)) return;
  const alive = await new Promise((resolve) => {
    const s = net.connect(socketPath);
    s.once("connect", () => {
      s.destroy();
      resolve(true);
    });
    s.once("error", () => resolve(false));
  });
  if (alive) {
    const err = new Error(`another daemon is listening on ${socketPath}`);
    err.code = "DAEMON_RUNNING";
    throw err;
  }
  fs.unlinkSync(socketPath);
}

async function startServer({ player, library, socketPath, log = () => {}, maxBuffered = MAX_BUFFERED }) {
  const validators = createValidators();
  const table = handlers(player, library);
  const conns = new Set();
  let chain = Promise.resolve();
  const serialize = (fn) => {
    const run = chain.then(fn, fn);
    chain = run.catch(() => {});
    return run;
  };

  const broadcast = (method, params) => {
    const topic = method.split(".")[0];
    const line = JSON.stringify({ jsonrpc: "2.0", method, params }) + "\n";
    for (const c of conns) {
      if (!c.topics.has(topic)) continue;
      if (c.socket.writableLength > maxBuffered) {
        log("closing connection: subscriber is not reading");
        c.socket.destroy();
        conns.delete(c);
        continue;
      }
      c.socket.write(line);
    }
  };
  player.on("notification", broadcast);
  library?.on?.("changed", (e) => {
    broadcast("library.changed", e);
    if (e.kinds.length) player.libraryChanged();
  });

  function errorObject(e, method) {
    if (e instanceof RpcError) return { code: e.code, message: e.message };
    log("internal error", method, e);
    return { code: codes.internal_error, message: String(e?.message ?? e) };
  }

  function handleLine(line, conn, send) {
    let msg;
    try {
      msg = JSON.parse(line);
    } catch {
      send({ jsonrpc: "2.0", id: null, error: { code: codes.parse_error, message: "parse error" } });
      return;
    }
    const isObject = msg !== null && typeof msg === "object" && !Array.isArray(msg);
    const id = isObject && "id" in msg ? msg.id : undefined;
    const reply = (body) => {
      if (id !== undefined) send({ jsonrpc: "2.0", id, ...body });
    };
    const fail = (e) => reply({ error: errorObject(e, msg?.method) });

    if (!isObject || msg.jsonrpc !== "2.0" || typeof msg.method !== "string")
      return fail(new RpcError(codes.invalid_request, "invalid request"));
    const handler = table[msg.method];
    if (!handler) return fail(new RpcError(codes.method_not_found, `unknown method ${msg.method}`));
    const params = msg.params ?? {};
    const v = validators.methods[msg.method].params;
    if (!v(params)) return fail(new RpcError(codes.invalid_params, validators.describe(v)));
    if (handler.read) {
      Promise.resolve()
        .then(() => handler.read(params))
        .then((result) => reply({ result }), fail);
      return;
    }
    const { prepare, run } = typeof handler === "function" ? { run: handler } : handler;
    (async () => {
      try {
        const prepared = prepare ? await prepare(params) : undefined;
        await serialize(async () => {
          try {
            reply({ result: await run(params, conn, prepared) });
          } catch (e) {
            fail(e);
          }
        });
      } catch (e) {
        fail(e);
      }
    })();
  }

  const server = net.createServer((socket) => {
    const conn = { socket, topics: new Set() };
    conns.add(conn);
    let buf = "";
    socket.setEncoding("utf8");
    socket.on("data", (chunk) => {
      buf += chunk;
      let nl;
      while ((nl = buf.indexOf("\n")) >= 0) {
        const line = buf.slice(0, nl).trim();
        buf = buf.slice(nl + 1);
        if (!line) continue;
        handleLine(line, conn, (res) => {
          if (!socket.destroyed) socket.write(JSON.stringify(res) + "\n");
        });
      }
      if (buf.length > MAX_LINE) {
        log("closing connection: line too long");
        socket.destroy();
      }
    });
    socket.on("close", () => conns.delete(conn));
    socket.on("error", () => conns.delete(conn));
  });

  fs.mkdirSync(path.dirname(socketPath), { recursive: true, mode: 0o700 });
  await clearStaleSocket(socketPath);
  await new Promise((resolve, reject) => {
    server.once("error", reject);
    server.listen(socketPath, resolve);
  });
  fs.chmodSync(socketPath, 0o600);

  return {
    server,
    close: () =>
      new Promise((resolve) => {
        for (const c of conns) c.socket.destroy();
        server.close(() => resolve());
      }),
  };
}

function defaultSocketPath() {
  const dir = process.env.XDG_RUNTIME_DIR || path.join("/tmp", `applemusicd-${process.getuid()}`);
  return path.join(dir, "applemusicd", "socket");
}

module.exports = { startServer, defaultSocketPath };
