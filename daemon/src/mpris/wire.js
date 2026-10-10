const ALIGN = { y: 1, b: 4, n: 2, q: 2, i: 4, u: 4, x: 8, t: 8, d: 8, s: 4, o: 4, g: 1, a: 4, "(": 8, "{": 8, v: 1 };

function parseSig(sig) {
  const out = [];
  let i = 0;
  const one = () => {
    const start = i;
    const c = sig[i++];
    if (c === "a") one();
    else if (c === "(" || c === "{") {
      const close = c === "(" ? ")" : "}";
      while (sig[i] !== close) one();
      i++;
    }
    return sig.slice(start, i);
  };
  while (i < sig.length) out.push(one());
  return out;
}

class Writer {
  constructor() {
    this.parts = [];
    this.len = 0;
  }
  pad(n) {
    const p = (n - (this.len % n)) % n;
    if (p) this.push(Buffer.alloc(p));
  }
  push(b) {
    this.parts.push(b);
    this.len += b.length;
  }
  num(size, fn, v) {
    this.pad(size);
    const b = Buffer.alloc(size);
    b[fn](v);
    this.push(b);
  }
  str(s, lenBytes) {
    const b = Buffer.from(s, "utf8");
    if (lenBytes === 4) this.num(4, "writeUInt32LE", b.length);
    else this.push(Buffer.from([b.length]));
    this.push(b);
    this.push(Buffer.alloc(1));
  }
  write(sig, v) {
    const c = sig[0];
    switch (c) {
      case "y": return this.push(Buffer.from([v]));
      case "b": return this.num(4, "writeUInt32LE", v ? 1 : 0);
      case "n": return this.num(2, "writeInt16LE", v);
      case "q": return this.num(2, "writeUInt16LE", v);
      case "i": return this.num(4, "writeInt32LE", v);
      case "u": return this.num(4, "writeUInt32LE", v);
      case "x": return this.num(8, "writeBigInt64LE", BigInt(Math.trunc(v)));
      case "t": return this.num(8, "writeBigUInt64LE", BigInt(Math.trunc(v)));
      case "d": return this.num(8, "writeDoubleLE", v);
      case "s":
      case "o":
        this.pad(4);
        return this.str(v, 4);
      case "g": return this.str(v, 1);
      case "v":
        this.str(v.sig, 1);
        return this.write(v.sig, v.value);
      case "a": {
        const el = sig.slice(1);
        this.pad(4);
        const lenAt = this.parts.length;
        this.push(Buffer.alloc(4));
        this.pad(ALIGN[el[0]]);
        const start = this.len;
        for (const item of v) this.write(el, item);
        const lenBuf = Buffer.alloc(4);
        lenBuf.writeUInt32LE(this.len - start);
        this.parts[lenAt] = lenBuf;
        return;
      }
      case "(": {
        this.pad(8);
        const types = parseSig(sig.slice(1, -1));
        types.forEach((t, k) => this.write(t, v[k]));
        return;
      }
      case "{": {
        this.pad(8);
        const [kt, vt] = parseSig(sig.slice(1, -1));
        this.write(kt, v[0]);
        return this.write(vt, v[1]);
      }
      default:
        throw new Error(`unsupported signature ${sig}`);
    }
  }
  bytes() {
    return Buffer.concat(this.parts);
  }
}

class Reader {
  constructor(buf, pos = 0) {
    this.buf = buf;
    this.pos = pos;
  }
  align(n) {
    this.pos += (n - (this.pos % n)) % n;
  }
  num(size, fn) {
    this.align(size);
    const v = this.buf[fn](this.pos);
    this.pos += size;
    return v;
  }
  str(lenBytes) {
    const n = lenBytes === 4 ? this.num(4, "readUInt32LE") : this.buf[this.pos++];
    const s = this.buf.toString("utf8", this.pos, this.pos + n);
    this.pos += n + 1;
    return s;
  }
  read(sig) {
    const c = sig[0];
    switch (c) {
      case "y": return this.buf[this.pos++];
      case "b": return this.num(4, "readUInt32LE") !== 0;
      case "n": return this.num(2, "readInt16LE");
      case "q": return this.num(2, "readUInt16LE");
      case "i": return this.num(4, "readInt32LE");
      case "u": return this.num(4, "readUInt32LE");
      case "x": return Number(this.num(8, "readBigInt64LE"));
      case "t": return Number(this.num(8, "readBigUInt64LE"));
      case "d": return this.num(8, "readDoubleLE");
      case "s":
      case "o":
        return this.str(4);
      case "g": return this.str(1);
      case "v": {
        const s = this.str(1);
        return { sig: s, value: this.read(s) };
      }
      case "a": {
        const el = sig.slice(1);
        const n = this.num(4, "readUInt32LE");
        this.align(ALIGN[el[0]]);
        const end = this.pos + n;
        const out = [];
        while (this.pos < end) out.push(this.read(el));
        return out;
      }
      case "(": {
        this.align(8);
        return parseSig(sig.slice(1, -1)).map((t) => this.read(t));
      }
      case "{": {
        this.align(8);
        const [kt, vt] = parseSig(sig.slice(1, -1));
        return [this.read(kt), this.read(vt)];
      }
      default:
        throw new Error(`unsupported signature ${sig}`);
    }
  }
}

const TYPES = { method_call: 1, method_return: 2, error: 3, signal: 4 };
const FIELDS = { path: 1, interface: 2, member: 3, error_name: 4, reply_serial: 5, destination: 6, sender: 7, signature: 8 };
const FIELD_SIG = { 1: "o", 2: "s", 3: "s", 4: "s", 5: "u", 6: "s", 7: "s", 8: "g" };
const FIELD_NAMES = Object.fromEntries(Object.entries(FIELDS).map(([k, v]) => [v, k]));

function encode(msg, serial) {
  const body = new Writer();
  const types = parseSig(msg.signature ?? "");
  types.forEach((t, i) => body.write(t, msg.body[i]));
  const bodyBytes = body.bytes();
  const fields = [];
  for (const [name, code] of Object.entries(FIELDS)) {
    if (name === "signature") continue;
    if (msg[name] !== undefined) fields.push([code, { sig: FIELD_SIG[code], value: msg[name] }]);
  }
  if (types.length) fields.push([FIELDS.signature, { sig: "g", value: msg.signature }]);
  const w = new Writer();
  w.push(Buffer.from([0x6c, TYPES[msg.type], msg.flags ?? 0, 1]));
  w.num(4, "writeUInt32LE", bodyBytes.length);
  w.num(4, "writeUInt32LE", serial);
  w.write("a(yv)", fields);
  w.pad(8);
  return Buffer.concat([w.bytes(), bodyBytes]);
}

function frameLength(buf) {
  if (buf.length < 16) return 0;
  const bodyLen = buf.readUInt32LE(4);
  const fieldsLen = buf.readUInt32LE(12);
  const headerLen = Math.ceil((16 + fieldsLen) / 8) * 8;
  const total = headerLen + bodyLen;
  return buf.length >= total ? total : 0;
}

function decode(buf) {
  const r = new Reader(buf, 4);
  const bodyLen = r.num(4, "readUInt32LE");
  const serial = r.num(4, "readUInt32LE");
  const fields = r.read("a(yv)");
  r.align(8);
  const msg = { type: ["", "method_call", "method_return", "error", "signal"][buf[1]], flags: buf[2], serial, body: [] };
  for (const [code, v] of fields) if (FIELD_NAMES[code]) msg[FIELD_NAMES[code]] = v.value;
  if (msg.signature) {
    const br = new Reader(buf.subarray(0, r.pos + bodyLen), r.pos);
    msg.body = parseSig(msg.signature).map((t) => br.read(t));
  }
  return msg;
}

module.exports = { encode, decode, frameLength, parseSig };
