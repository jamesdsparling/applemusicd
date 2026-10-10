const { Player } = require("./core/player");
const { startMpris } = require("./mpris");
const { startServer, defaultSocketPath } = require("./rpc/server");

function arg(name, argv = process.argv) {
  const i = argv.indexOf(name);
  return i >= 0 ? argv[i + 1] : undefined;
}

const log = (...a) => console.error(`[${new Date().toISOString().slice(11, 23)}]`, ...a);

async function startDaemon({ engine, resolver, library, mpris, socketPath = arg("--socket") ?? defaultSocketPath(), onShutdown }) {
  const player = new Player({ engine, resolver, log });
  const handle = await startServer({ player, library, socketPath, log });
  log(`listening ${socketPath}`);
  let mprisHandle;
  if (mpris) mprisHandle = await startMpris({ player, name: mpris, log }).catch((e) => log("mpris unavailable:", e.message));
  const shutdown = async () => {
    mprisHandle?.close();
    await handle.close();
    await onShutdown?.();
    process.exit(0);
  };
  process.on("SIGINT", shutdown);
  process.on("SIGTERM", shutdown);
  return { player, handle, socketPath };
}

module.exports = { startDaemon, arg, log };
