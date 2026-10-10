const net = require("node:net");
const { EventEmitter } = require("node:events");
const { encode, decode, frameLength } = require("./wire");

function busPath(address = process.env.DBUS_SESSION_BUS_ADDRESS) {
  for (const part of (address ?? "").split(";")) {
    const m = /^unix:(?:path=([^,]+)|abstract=([^,]+))/.exec(part);
    if (m) return m[1] ?? `\0${m[2]}`;
  }
  throw new Error("no session bus address");
}

class Bus extends EventEmitter {
  constructor() {
    super();
    this.serial = 1;
    this.pending = new Map();
    this.objects = new Map();
    this.buf = Buffer.alloc(0);
  }

  async connect(address) {
    this.socket = net.connect(busPath(address));
    await new Promise((resolve, reject) => {
      this.socket.once("connect", resolve);
      this.socket.once("error", reject);
    });
    const uid = Buffer.from(String(process.getuid())).toString("hex");
    this.socket.write(`\0AUTH EXTERNAL ${uid}\r\n`);
    await new Promise((resolve, reject) => {
      this.socket.once("data", (d) => {
        if (!d.toString().startsWith("OK")) return reject(new Error(`bus auth failed: ${d}`));
        this.socket.write("BEGIN\r\n");
        resolve();
      });
    });
    this.socket.on("data", (d) => this.onData(d));
    this.socket.on("close", () => this.emit("close"));
    this.socket.on("error", (e) => this.emit("error", e));
    const [name] = await this.call({ destination: "org.freedesktop.DBus", path: "/org/freedesktop/DBus", interface: "org.freedesktop.DBus", member: "Hello" });
    this.uniqueName = name;
    return this;
  }

  send(msg) {
    const serial = this.serial++;
    this.socket.write(encode(msg, serial));
    return serial;
  }

  call({ signature = "", body = [], ...rest }) {
    const serial = this.send({ type: "method_call", signature, body, ...rest });
    return new Promise((resolve, reject) => this.pending.set(serial, { resolve, reject }));
  }

  requestName(name) {
    return this.call({
      destination: "org.freedesktop.DBus",
      path: "/org/freedesktop/DBus",
      interface: "org.freedesktop.DBus",
      member: "RequestName",
      signature: "su",
      body: [name, 4],
    }).then(([code]) => code);
  }

  export(path, interfaces) {
    this.objects.set(path, interfaces);
  }

  emitSignal(path, iface, member, signature, body) {
    this.send({ type: "signal", path, interface: iface, member, signature, body });
  }

  onData(d) {
    this.buf = Buffer.concat([this.buf, d]);
    for (let n = frameLength(this.buf); n; n = frameLength(this.buf)) {
      const frame = this.buf.subarray(0, n);
      this.buf = this.buf.subarray(n);
      try {
        this.onMessage(decode(frame));
      } catch (e) {
        this.emit("warn", e);
      }
    }
  }

  onMessage(msg) {
    if (msg.type === "method_return" || msg.type === "error") {
      const p = this.pending.get(msg.reply_serial);
      if (!p) return;
      this.pending.delete(msg.reply_serial);
      if (msg.type === "error") p.reject(new Error(`${msg.error_name}: ${msg.body[0] ?? ""}`));
      else p.resolve(msg.body);
    } else if (msg.type === "method_call") {
      this.dispatch(msg);
    }
  }

  reply(msg, signature, body) {
    if (msg.flags & 1) return;
    this.send({ type: "method_return", destination: msg.sender, reply_serial: msg.serial, signature, body });
  }

  fail(msg, name, text) {
    if (msg.flags & 1) return;
    this.send({ type: "error", destination: msg.sender, reply_serial: msg.serial, error_name: name, signature: "s", body: [text] });
  }

  async dispatch(msg) {
    const ifaces = this.objects.get(msg.path);
    if (!ifaces) return this.fail(msg, "org.freedesktop.DBus.Error.UnknownObject", msg.path);
    try {
      if (msg.interface === "org.freedesktop.DBus.Properties") return this.properties(msg, ifaces);
      if (msg.interface === "org.freedesktop.DBus.Introspectable") return this.reply(msg, "s", [introspect(ifaces)]);
      const iface = ifaces[msg.interface];
      const m = iface?.methods?.[msg.member];
      if (!m) return this.fail(msg, "org.freedesktop.DBus.Error.UnknownMethod", `${msg.interface}.${msg.member}`);
      const out = await m.handler(...msg.body);
      this.reply(msg, m.out ?? "", m.out ? [out] : []);
    } catch (e) {
      this.fail(msg, "org.freedesktop.DBus.Error.Failed", e.message ?? String(e));
    }
  }

  properties(msg, ifaces) {
    const find = (name) => {
      const i = ifaces[name];
      if (!i) throw new Error(`unknown interface ${name}`);
      return i;
    };
    const wrap = (p) => ({ sig: p.sig, value: p.get() });
    if (msg.member === "Get") {
      const p = find(msg.body[0]).properties?.[msg.body[1]];
      if (!p) throw new Error(`unknown property ${msg.body[1]}`);
      return this.reply(msg, "v", [wrap(p)]);
    }
    if (msg.member === "GetAll") {
      const props = find(msg.body[0]).properties ?? {};
      return this.reply(msg, "a{sv}", [Object.entries(props).map(([k, p]) => [k, wrap(p)])]);
    }
    if (msg.member === "Set") {
      const p = find(msg.body[0]).properties?.[msg.body[1]];
      if (!p?.set) throw new Error(`property ${msg.body[1]} is read-only`);
      p.set(msg.body[2].value);
      return this.reply(msg, "", []);
    }
    throw new Error(`unknown method ${msg.member}`);
  }

  close() {
    this.socket?.destroy();
  }
}

function introspect(ifaces) {
  const out = ['<node>'];
  for (const [name, i] of Object.entries(ifaces)) {
    out.push(`<interface name="${name}">`);
    for (const [m, d] of Object.entries(i.methods ?? {})) {
      out.push(`<method name="${m}">`);
      for (const t of d.in ?? []) out.push(`<arg type="${t}" direction="in"/>`);
      if (d.out) out.push(`<arg type="${d.out}" direction="out"/>`);
      out.push("</method>");
    }
    for (const [p, d] of Object.entries(i.properties ?? {}))
      out.push(`<property name="${p}" type="${d.sig}" access="${d.set ? "readwrite" : "read"}"/>`);
    for (const [s, sig] of Object.entries(i.signals ?? {})) out.push(`<signal name="${s}"><arg type="${sig}"/></signal>`);
    out.push("</interface>");
  }
  out.push("</node>");
  return out.join("");
}

module.exports = { Bus };
