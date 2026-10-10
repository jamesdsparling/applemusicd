const RING = 8192;
const DELAY_S = 0.03;
const FADE_S = 0.0015;
const MIN_HOLE_S = 0.002;
const MAX_HOLE_S = 0.02;
const WINDOW_S = 0.3;
const SILENT = 0.0003;
const LOUD = 0.01;
const REGROW_RATE = 0.995;

class SpliceProcessor extends AudioWorkletProcessor {
  constructor() {
    super();
    this.delay = Math.round(DELAY_S * sampleRate);
    this.fade = Math.round(FADE_S * sampleRate);
    this.minHole = Math.round(MIN_HOLE_S * sampleRate);
    this.maxHole = Math.round(MAX_HOLE_S * sampleRate);
    this.ring = [new Float32Array(RING), new Float32Array(RING)];
    this.written = 0;
    this.read = -this.delay;
    this.target = this.delay;
    this.zeros = 0;
    this.level = 0;
    this.holeLevel = 0;
    this.windowFrom = Infinity;
    this.windowTo = -Infinity;
    this.cut = null;
    this.fading = null;
    this.port.onmessage = (e) => {
      const { expect } = e.data;
      if (expect == null) {
        this.windowFrom = Infinity;
        this.windowTo = -Infinity;
        return;
      }
      this.windowFrom = currentTime + expect - WINDOW_S;
      this.windowTo = currentTime + expect + WINDOW_S;
    };
  }

  at(c, i) {
    const j = Math.floor(i);
    const f = i - j;
    const r = this.ring[c];
    const a = r[((j % RING) + RING) % RING];
    if (f === 0) return a;
    return a + (r[(((j + 1) % RING) + RING) % RING] - a) * f;
  }

  observe(l, r, index) {
    const m = Math.max(Math.abs(l), Math.abs(r));
    if (m < SILENT) {
      this.zeros++;
      return;
    }
    const run = this.zeros;
    const start = index - run;
    this.zeros = 0;
    this.level = Math.max(m * 0.5, this.level * 0.9995);
    if (run < this.minHole || run > this.maxHole || this.holeLevel < LOUD) {
      this.holeLevel = this.level;
      return;
    }
    if (currentTime < this.windowFrom || currentTime > this.windowTo || this.cut) {
      this.holeLevel = this.level;
      return;
    }
    if (this.read > start - this.fade) {
      this.port.postMessage({ spliceMissed: run });
      return;
    }
    this.cut = { from: start - this.fade, to: index, run };
  }

  process(inputs, outputs) {
    const input = inputs[0];
    const output = outputs[0];
    const n = output[0].length;
    const channels = output.length;
    for (let i = 0; i < n; i++) {
      const l = input[0]?.[i] ?? 0;
      const r = input[1]?.[i] ?? l;
      this.ring[0][this.written % RING] = l;
      this.ring[1][this.written % RING] = r;
      this.observe(l, r, this.written);
      this.written++;
      if (this.cut && this.read >= this.cut.from && !this.fading) {
        this.fading = { i: 0, from: this.read, to: this.cut.to };
        this.port.postMessage({ spliced: this.cut.run });
        this.cut = null;
      }
      for (let c = 0; c < channels; c++) {
        const src = c < 2 ? c : 0;
        let v;
        if (this.fading) {
          const t = this.fading.i / this.fade;
          v = this.at(src, this.fading.from + this.fading.i) * (1 - t) + this.at(src, this.fading.to + this.fading.i) * t;
        } else {
          v = this.at(src, this.read);
        }
        output[c][i] = v;
      }
      if (this.fading) {
        this.fading.i++;
        if (this.fading.i >= this.fade) {
          this.read = this.fading.to + this.fade;
          this.fading = null;
        }
      } else {
        const lag = this.written - this.read;
        this.read += lag > this.target + 1 ? 1 : lag < this.target - 1 ? REGROW_RATE : 1;
      }
    }
    return true;
  }
}

registerProcessor("splice", SpliceProcessor);
