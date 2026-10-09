const { ipcRenderer } = require("electron");

const fmt = (x) => (typeof x === "string" ? x : x instanceof Error ? `${x.name}: ${x.message}` : JSON.stringify(x));

window.bridge = {
  config: () => ipcRenderer.invoke("config"),
  log: (...a) => ipcRenderer.send("log", a.map(fmt).join(" ")),
  show: () => ipcRenderer.send("show"),
  hide: () => ipcRenderer.send("hide"),
  pass: () => ipcRenderer.send("pass"),
  fail: (e) => ipcRenderer.send("fail", fmt(e)),
};
