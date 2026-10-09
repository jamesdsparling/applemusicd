const path = require("node:path");
const { app, components, session } = require("electron");
const { TokenSource } = require("./apple/token");
const { installAppleHeaders } = require("./apple/headers");
const { MusicKitEngine } = require("./engine/musickit");
const { parseSongUri } = require("./core/uri");
const { startDaemon, log } = require("./daemon");

app.setPath("userData", path.join(__dirname, "..", ".state"));
app.commandLine.appendSwitch("autoplay-policy", "no-user-gesture-required");
app.commandLine.appendSwitch("ozone-platform-hint", "auto");

const placeholderResolver = {
  async resolve(uris) {
    return uris.map((uri) => {
      const catalog_id = parseSongUri(uri);
      return {
        uri,
        catalog_id,
        title: uri,
        artist: "",
        album: null,
        duration_ms: null,
        artwork_url: null,
        explicit: false,
      };
    });
  },
};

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
    const engine = new MusicKitEngine({ tokens, log });
    await startDaemon({ engine, resolver: placeholderResolver, onShutdown: () => engine.close() });
    await engine.start();
  } catch (e) {
    log("startup failed:", e.message ?? e);
    app.exit(1);
  }
});
