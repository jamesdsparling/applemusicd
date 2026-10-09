const { FakeEngine, fakeResolver } = require("./core/fake");
const { startDaemon, arg, log } = require("./daemon");

const engine = new FakeEngine({ realtime: true, tickMs: Number(arg("--tick-ms") ?? 250) });
startDaemon({ engine, resolver: fakeResolver }).catch((e) => {
  log(e.message ?? e);
  process.exit(1);
});
