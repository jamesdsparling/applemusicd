const { ipcRenderer } = require("electron");

const fmt = (x) => (typeof x === "string" ? x : x instanceof Error ? `${x.name}: ${x.message}` : JSON.stringify(x));

window.bridge = {
  token: () => ipcRenderer.invoke("engine:token"),
  userToken: (token) => ipcRenderer.send("engine:user-token", token),
  log: (...a) => ipcRenderer.send("engine:log", a.map(fmt).join(" ")),
  show: () => ipcRenderer.send("engine:show"),
  hide: () => ipcRenderer.send("engine:hide"),
  ready: (info) => ipcRenderer.send("engine:ready", info),
  failed: (e) => ipcRenderer.send("engine:failed", fmt(e)),
  event: (ev) => ipcRenderer.send("engine:event", ev),
  reply: (seq, reply) => ipcRenderer.send("engine:reply", { seq, ...reply }),
  onCommand: (fn) => ipcRenderer.on("engine:command", (_e, cmd) => fn(cmd)),
};
