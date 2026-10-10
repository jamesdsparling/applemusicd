const { FakeEngine, fakeServices } = require("./core/fake");
const { startDaemon, arg, log } = require("./daemon");

const engine = new FakeEngine({ realtime: true, tickMs: Number(arg("--tick-ms") ?? 250) });
const { resolver, library } = fakeServices();
if (arg("--protocol")) require("./rpc/validate").schema.protocol = Number(arg("--protocol"));
startDaemon({ engine, resolver, library, mpris: arg("--mpris") })
  .then(() => library.start())
  .catch((e) => {
    log(e.message ?? e);
    process.exit(1);
  });
