const net = require("node:net");
const path = require("node:path");

const [method, params = "{}"] = process.argv.slice(2);
if (!method) {
  console.error("usage: node tools/rpc.js <method> [json params]");
  process.exit(2);
}
const fs = require("node:fs");
if (!process.env.APPLEMUSICD_SOCKET && fs.statSync(path.join(__dirname, "..", ".git")).isFile()) {
  console.error("in a worktree, set APPLEMUSICD_SOCKET to your fake daemon (run-gui.sh prints it); the real daemon is the maintainer's");
  process.exit(2);
}
const runtime = process.env.XDG_RUNTIME_DIR || path.join("/tmp", `applemusicd-${process.getuid()}`);
const socket = process.env.APPLEMUSICD_SOCKET ?? path.join(runtime, "applemusicd", "socket");
const started = process.hrtime.bigint();
const s = net.connect(socket);
let buf = "";
s.setEncoding("utf8");
s.on("data", (chunk) => {
  buf += chunk;
  for (let nl; (nl = buf.indexOf("\n")) >= 0; buf = buf.slice(nl + 1)) {
    const msg = JSON.parse(buf.slice(0, nl));
    if (msg.id !== 1) continue;
    console.log(JSON.stringify(msg.error ?? msg.result, null, 1));
    if (process.env.TIMING) console.error(`${Number(process.hrtime.bigint() - started) / 1e6} ms`);
    s.end();
  }
});
s.on("connect", () => s.write(JSON.stringify({ jsonrpc: "2.0", id: 1, method, params: JSON.parse(params) }) + "\n"));
