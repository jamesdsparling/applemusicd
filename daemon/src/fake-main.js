const { Player } = require("./core/player");
const { FakeEngine, fakeResolver } = require("./core/fake");
const { startServer, defaultSocketPath } = require("./rpc/server");

function arg(name) {
  const i = process.argv.indexOf(name);
  return i >= 0 ? process.argv[i + 1] : undefined;
}

async function main() {
  const socketPath = arg("--socket") ?? defaultSocketPath();
  const tickMs = Number(arg("--tick-ms") ?? 250);
  const engine = new FakeEngine({ realtime: true, tickMs });
  const log = (...a) => console.error("[applemusicd]", ...a);
  const player = new Player({ engine, resolver: fakeResolver, log });
  const handle = await startServer({ player, socketPath, log });
  console.log(`listening ${socketPath}`);
  const shutdown = () => handle.close().then(() => process.exit(0));
  process.on("SIGINT", shutdown);
  process.on("SIGTERM", shutdown);
}

main().catch((e) => {
  console.error(e.message ?? e);
  process.exit(1);
});
