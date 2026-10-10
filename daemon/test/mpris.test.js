const test = require("node:test");
const assert = require("node:assert/strict");
const { spawn, spawnSync } = require("node:child_process");
const { Player } = require("../src/core/player");
const { FakeEngine, fakeResolver } = require("../src/core/fake");
const { startMpris } = require("../src/mpris");
const { Bus } = require("../src/mpris/bus");
const { encode, decode, frameLength } = require("../src/mpris/wire");

const flush = () => new Promise((r) => setTimeout(r, 30));
const hasDaemon = spawnSync("dbus-daemon", ["--version"]).status === 0;

test("wire codec round-trips nested values", () => {
  const msg = {
    type: "signal",
    path: "/a/b",
    interface: "x.y",
    member: "M",
    signature: "sa{sv}asx",
    body: ["s", [["k", { sig: "as", value: ["a", "b"] }], ["n", { sig: "x", value: 5_000_000_000 }]], ["q"], 7],
  };
  const buf = encode(msg, 9);
  assert.equal(frameLength(buf), buf.length);
  const back = decode(buf);
  assert.equal(back.serial, 9);
  assert.equal(back.member, "M");
  assert.deepEqual(back.body, msg.body);
});

test("mpris exposes and controls the player over the bus", { skip: !hasDaemon }, async (t) => {
  const daemon = spawn("dbus-daemon", ["--session", "--nofork", "--print-address"], { stdio: ["ignore", "pipe", "inherit"] });
  t.after(() => daemon.kill());
  const address = await new Promise((resolve) => daemon.stdout.once("data", (d) => resolve(d.toString().trim())));

  const player = new Player({ engine: new FakeEngine(), resolver: fakeResolver });
  await player.addUris({ uris: ["am:song:11", "am:song:22"] });
  const mpris = await startMpris({ player, name: "test", address });
  t.after(() => mpris.close());

  const client = await new Bus().connect(address);
  t.after(() => client.close());
  const signals = [];
  client.onMessage = ((orig) => (msg) => (msg.type === "signal" ? signals.push(msg) : orig(msg)))(client.onMessage.bind(client));
  await client.call({ destination: "org.freedesktop.DBus", path: "/org/freedesktop/DBus", interface: "org.freedesktop.DBus", member: "AddMatch", signature: "s", body: ["type='signal'"] });
  const dest = "org.mpris.MediaPlayer2.test";
  const path = "/org/mpris/MediaPlayer2";
  const player_if = "org.mpris.MediaPlayer2.Player";
  const call = (iface, member, signature, body) => client.call({ destination: dest, path, interface: iface, member, signature, body });
  const get = async (name) => (await call("org.freedesktop.DBus.Properties", "Get", "ss", [player_if, name]))[0].value;

  assert.equal(await get("PlaybackStatus"), "Stopped");
  assert.equal(await get("CanPlay"), true);
  assert.equal((await call("org.freedesktop.DBus.Properties", "Get", "ss", ["org.mpris.MediaPlayer2", "Identity"]))[0].value, "Apple Music");

  await call(player_if, "PlayPause", "", []);
  await flush();
  assert.equal(player.state === "stopped", false);
  assert.equal(await get("PlaybackStatus"), "Playing");
  const meta = Object.fromEntries(await get("Metadata"));
  assert.equal(meta["xesam:title"].value, "Song 11");
  assert.match(meta["mpris:trackid"].value, /^\/dev\/applemusicd\/track\/\d+$/);
  assert.ok(signals.some((s) => s.member === "PropertiesChanged" && s.body[0] === player_if));

  await call("org.freedesktop.DBus.Properties", "Set", "ssv", [player_if, "Volume", { sig: "d", value: 0.5 }]);
  assert.equal(player.volume, 50);
  await call("org.freedesktop.DBus.Properties", "Set", "ssv", [player_if, "Shuffle", { sig: "b", value: true }]);
  assert.equal(player.shuffle, true);
  await call("org.freedesktop.DBus.Properties", "Set", "ssv", [player_if, "LoopStatus", { sig: "s", value: "Playlist" }]);
  assert.equal(player.repeat, "all");

  await call(player_if, "Next", "", []);
  await flush();
  assert.equal((Object.fromEntries(await get("Metadata")))["xesam:title"].value, "Song 22");
  await call(player_if, "Pause", "", []);
  await flush();
  assert.equal(await get("PlaybackStatus"), "Paused");
  await assert.rejects(call(player_if, "Nope", "", []), /UnknownMethod/);
});
