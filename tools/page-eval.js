const fs = require("node:fs");

const path = require("node:path");

if (!process.env.APPLEMUSICD_DEBUG_PORT && fs.statSync(path.join(__dirname, "..", ".git")).isFile()) {
  console.error("in a worktree, set APPLEMUSICD_DEBUG_PORT; port 9333 is the real daemon's page, which is the maintainer's");
  process.exit(2);
}
const port = process.env.APPLEMUSICD_DEBUG_PORT ?? "9333";
const code = process.argv[2] ? fs.readFileSync(process.argv[2], "utf8") : fs.readFileSync(0, "utf8");

(async () => {
  const targets = await (await fetch(`http://127.0.0.1:${port}/json`)).json();
  const page = targets.find((t) => t.url.startsWith("http://127.0.0.1:46819"));
  if (!page) throw new Error("engine page not found; start the daemon with APPLEMUSICD_DEBUG_PORT set");
  const ws = new WebSocket(page.webSocketDebuggerUrl);
  await new Promise((r) => ws.addEventListener("open", r));
  ws.send(
    JSON.stringify({
      id: 1,
      method: "Runtime.evaluate",
      params: { expression: `(async () => { ${code} })()`, awaitPromise: true, returnByValue: true },
    }),
  );
  ws.addEventListener("message", (m) => {
    const d = JSON.parse(m.data);
    if (d.id !== 1) return;
    const r = d.result;
    console.log(JSON.stringify(r?.result?.value ?? r?.exceptionDetails?.exception?.description ?? d, null, 1));
    ws.close();
  });
})();
