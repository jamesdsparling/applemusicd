const path = require("node:path");
const { app, components, session } = require("electron");
const { TokenSource } = require("./apple/developer-token");
const { installAppleHeaders } = require("./apple/headers");
const { MusicKitEngine } = require("./engine/musickit");
const { CatalogResolver } = require("./apple/catalog");
const { AmpLibrary } = require("./apple/library");
const { AmpClient } = require("./apple/client");
const { combinedResolver } = require("./core/resolve");
const { LibraryDb } = require("./library/db");
const { MirrorLibrary } = require("./library");
const { startDaemon, log } = require("./daemon");

app.setPath("userData", process.env.APPLEMUSICD_STATE_DIR ?? path.join(__dirname, "..", ".state"));
process.env.PULSE_PROP = ["media.role=Music", process.env.PULSE_PROP].filter(Boolean).join(" ");
app.commandLine.appendSwitch("autoplay-policy", "no-user-gesture-required");
app.commandLine.appendSwitch("ozone-platform-hint", "auto");
app.commandLine.appendSwitch("disable-features", "HardwareMediaKeyHandling");
if (process.env.APPLEMUSICD_DEBUG_PORT) {
  app.commandLine.appendSwitch("remote-debugging-address", "127.0.0.1");
  app.commandLine.appendSwitch("remote-debugging-port", process.env.APPLEMUSICD_DEBUG_PORT);
}

if (!app.requestSingleInstanceLock()) {
  log("applemusicd is already running");
  app.exit(1);
}

app.on("window-all-closed", () => {});

app.whenReady().then(async () => {
  try {
    await components.whenReady();
    log("widevine", JSON.stringify(components.status()));
    installAppleHeaders(session.defaultSession);
    const tokens = new TokenSource({ log });
    await tokens.get();
    const engine = new MusicKitEngine({ tokens, log });
    const catalog = new CatalogResolver({ tokens, storefront: async () => (await engine.ready).storefront ?? "us", log });
    const db = new LibraryDb(path.join(app.getPath("userData"), "library.sqlite"));
    const amp = new AmpClient({ tokens, userToken: () => engine.userToken, log });
    const library = new MirrorLibrary({
      db,
      live: new AmpLibrary({ client: amp }),
      write: (method, apiPath, query) => amp.request(method, apiPath, query),
      log,
    });
    const resolver = combinedResolver({ catalog, library });
    await startDaemon({
      engine,
      resolver,
      library,
      mpris: process.env.APPLEMUSICD_MPRIS_NAME ?? "applemusicd",
      onShutdown: () => {
        library.stop();
        db.close();
        engine.close();
      },
    });
    await engine.start();
    library.start();
  } catch (e) {
    log("startup failed:", e.message ?? e);
    app.exit(e.code === "DAEMON_RUNNING" ? 0 : 1);
  }
});
