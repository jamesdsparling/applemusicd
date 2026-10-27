window.MusicKitHooks = (() => {
  const AAC_PRIMING_SAMPLES = 2112;
  const AAC_FRAME_SAMPLES = 1024;
  const SPLICE_OVERLAP_S = 0.02;

  const playback = (mk) => mk._services?.mediaItemPlayback;
  const player = (mk) => playback(mk)?._currentPlayer;
  const buffer = (mk) => player(mk)?._buffer;
  const protoOf = (o) => o && Object.getPrototypeOf(o);

  function missing(mk) {
    const out = [];
    const pb = playback(mk);
    if (!pb) return ["_services.mediaItemPlayback"];
    if (typeof pb.prepareToPlay !== "function") out.push("mediaItemPlayback.prepareToPlay");
    if (!("_currentPlayer" in pb)) out.push("mediaItemPlayback._currentPlayer");
    if (!("nowPlayingItemIndex" in mk)) out.push("nowPlayingItemIndex");
    return out;
  }

  function missingPlayer(mk) {
    const p = player(mk);
    const out = [];
    if (typeof protoOf(p)?.preloadItem !== "function") out.push("_currentPlayer.preloadItem");
    if (!p || !("_targetElement" in p)) out.push("_currentPlayer._targetElement");
    if (!p?._buffer) out.push("_currentPlayer._buffer");
    else out.push(...missingBuffer(p._buffer));
    return out;
  }

  function missingBuffer(b) {
    const proto = protoOf(b);
    return ["transitionToNextManifest", "revertSeamlessTransition"]
      .filter((name) => typeof proto?.[name] !== "function")
      .map((name) => `_buffer.${name}`);
  }

  function dedupePreloads(mk) {
    const proto = protoOf(player(mk));
    if (!proto?.preloadItem || proto.preloadItem.deduped) return;
    const preloadItem = proto.preloadItem;
    proto.preloadItem = function (item, options) {
      if (this.preloading?.id === item.id) return this.preloading.promise;
      const promise = preloadItem.call(this, item, options).finally(() => {
        if (this.preloading?.promise === promise) this.preloading = null;
      });
      this.preloading = { id: item.id, promise };
      return promise;
    };
    proto.preloadItem.deduped = true;
  }

  function dedupePrepares(mk) {
    const pb = playback(mk);
    if (pb.prepareToPlay.deduped) return;
    const prepareToPlay = pb.prepareToPlay;
    pb.prepareToPlay = function (item, ...rest) {
      if (this.preparing?.item === item) return this.preparing.promise;
      const promise = prepareToPlay.call(this, item, ...rest).finally(() => {
        if (this.preparing?.promise === promise) this.preparing = null;
      });
      this.preparing = { item, promise };
      return promise;
    };
    pb.prepareToPlay.deduped = true;
  }

  function boxes(view, start, end) {
    const out = {};
    for (let at = start; at + 8 <= end; ) {
      const size = view.getUint32(at);
      if (size < 8 || at + size > end) break;
      const type = String.fromCharCode(view.getUint8(at + 4), view.getUint8(at + 5), view.getUint8(at + 6), view.getUint8(at + 7));
      (out[type] ??= []).push([at + 8, at + size]);
      at += size;
    }
    return out;
  }

  function priming(data) {
    const bytes = data instanceof ArrayBuffer ? new Uint8Array(data) : new Uint8Array(data.buffer, data.byteOffset, data.byteLength);
    const view = new DataView(bytes.buffer, bytes.byteOffset, bytes.byteLength);
    const moov = boxes(view, 0, view.byteLength).moov?.[0];
    if (!moov) return null;
    for (const [ts, te] of boxes(view, ...moov).trak ?? []) {
      const trak = boxes(view, ts, te);
      const mdhd = trak.mdia && boxes(view, ...trak.mdia[0]).mdhd?.[0];
      if (!mdhd) continue;
      const timescale = view.getUint32(mdhd[0] + (view.getUint8(mdhd[0]) === 1 ? 20 : 12));
      if (!(timescale > 0)) continue;
      const elst = trak.edts && boxes(view, ...trak.edts[0]).elst?.[0];
      if (!elst || view.getUint32(elst[0] + 4) < 1) return { samples: AAC_PRIMING_SAMPLES, timescale };
      const mediaTime = view.getUint8(elst[0]) === 1 ? Number(view.getBigInt64(elst[0] + 16)) : view.getInt32(elst[0] + 12);
      return { samples: Math.max(mediaTime, 0), timescale };
    }
    return null;
  }

  function trimPriming(buf) {
    const sb = buf.sourceBuffer;
    if (!sb || sb.trimsPriming) return;
    sb.trimsPriming = true;
    const appendBuffer = sb.appendBuffer;
    sb.appendBuffer = function (data) {
      const boundary = buf.primingBoundary == null ? null : buf.primingBoundary - SPLICE_OVERLAP_S;
      if (boundary != null) {
        const p = priming(data);
        if (p != null) {
          buf.primingBoundary = null;
          buf.appendWindowFrom = boundary - (p.samples % AAC_FRAME_SAMPLES) / p.timescale;
          this.timestampOffset = boundary - p.samples / p.timescale;
        }
      }
      const from = buf.appendWindowFrom ?? 0;
      if (this.appendWindowStart !== from) this.appendWindowStart = from;
      return appendBuffer.call(this, data);
    };
  }

  function patchBuffers(mk, onSplice) {
    const proto = protoOf(buffer(mk));
    if (!proto?.transitionToNextManifest || proto.transitionToNextManifest.trimsPriming) return;
    const transition = proto.transitionToNextManifest;
    proto.transitionToNextManifest = function (...args) {
      const result = transition.apply(this, args);
      if (this.nextSeamlessTransition != null) {
        trimPriming(this);
        this.primingBoundary = this.nextSeamlessTransition;
        onSplice(this.nextSeamlessTransition - SPLICE_OVERLAP_S);
      }
      return result;
    };
    proto.transitionToNextManifest.trimsPriming = true;
    const revert = proto.revertSeamlessTransition;
    proto.revertSeamlessTransition = function (...args) {
      if (this.nextSeamlessTransition != null) {
        this.primingBoundary = null;
        this.appendWindowFrom = 0;
        onSplice(null);
      }
      return revert.apply(this, args);
    };
  }

  async function prepareNext(mk, item) {
    if (item.isPreparedToPlay) await player(mk).preloadItem(item);
    else await playback(mk).prepareToPlay(item);
  }

  function armable(mk, onSplice) {
    const gaps = [...missing(mk), ...missingPlayer(mk)];
    if (gaps.length) return { ok: false, missing: gaps };
    dedupePreloads(mk);
    dedupePrepares(mk);
    patchBuffers(mk, onSplice);
    return { ok: true, missing: [] };
  }

  const mediaElement = (mk) => player(mk)?._targetElement;
  const itemIndex = (mk) => mk.nowPlayingItemIndex;

  function pinBitrate(mk) {
    const pin = () => {
      if (mk.bitrate !== MusicKit.PlaybackBitrate.HIGH) mk.bitrate = MusicKit.PlaybackBitrate.HIGH;
    };
    pin();
    mk.addEventListener("playbackBitrateDidChange", pin);
  }

  return { missing, armable, prepareNext, mediaElement, itemIndex, pinBitrate };
})();
