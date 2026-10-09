const { FakeEngine, fakeServices } = require("./core/fake");
const { startDaemon, arg, log } = require("./daemon");

const engine = new FakeEngine({ realtime: true, tickMs: Number(arg("--tick-ms") ?? 250) });
const { resolver, library } = fakeServices();
startDaemon({ engine, resolver, library })
  .then(() => library.start())
  .catch((e) => {
    log(e.message ?? e);
    process.exit(1);
  });
