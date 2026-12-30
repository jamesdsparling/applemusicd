# Audio output

Measured on 2026-10-21 with castlabs Electron v44.5.1+wvcus, PipeWire 1.x with pipewire-pulse and WirePlumber 0.5.14,
through a separate daemon on null sinks or at volume 0. Streams were inspected with `pw-dump`,
the page with `tools/page-eval.js`.

## Signal path

MusicKit plays one `<audio>` element on an MSE blob, which it creates at the first play. The source is AAC-LC
256 kbps, 44.1 kHz stereo, CENC (Widevine). Chromium decodes it in software (`FFmpegAudioDecoder` behind
`DecryptingDemuxerStream`).

The element does not reach the sound server directly. `engine.js` `createAudio()` opens `new AudioContext()` and
`hookAudio()` routes the element through `createMediaElementSource` into the splice AudioWorklet that hides the
gapless join (#1). The audio that leaves the process is therefore the AudioContext's output:

    AAC 44.1 kHz -> decode (float) -> resample to the context rate (48 kHz) -> AudioWorklet -> audio service -> sound server

The context runs at the output device's preferred rate (48000 Hz here). `baseLatency` was 0.0107 s and
`outputLatency` 0.03–0.19 s. Chromium resamples once (44.1 to 48 kHz) and the sound server may resample again if the
device runs at another rate. `new AudioContext({ sampleRate: 44100 })` would remove Chromium's resampler and let a
44.1 kHz-capable server run the device at the source rate (#80). Bit-perfect or exclusive output is out of reach: the
signal is decoded to float, mixed through Web Audio, and MusicKit's volume is a gain stage.

## Backend selection

Chromium's `AudioManagerLinux` picks in this order: `--disable-audio-output` (fake), CRAS (ChromeOS only), PulseAudio
(libpulse is `dlopen`ed; used if it loads and connects to a server), then ALSA (libasound, linked directly). The order
is inferred from Chromium's `CreateAudioManager()` in `media/audio/linux/audio_manager_linux.cc`, not traced in this
build. The measurements below agree with it, and `strings` on `daemon/node_modules/electron/dist/electron` finds
`libpulse.so.0` and the message "Falling back to ALSA for audio output. PulseAudio is not available or could not be
initialized.", which the Pulse-to-ALSA fallback logs. There is no native PipeWire backend: on
PipeWire it is a PulseAudio client of pipewire-pulse. The audio service runs as an unsandboxed utility process
(`--service-sandbox-type=none`). The Nix devShell exposes libpulseaudio 17.0 and alsa-lib 1.2.15.3 through
`NIX_LD_LIBRARY_PATH` (nix-ld); the packaged `applemusicd` wrapper adds them with `--prefix LD_LIBRARY_PATH`
(`flake.nix`).

Switches whose names appear in the binary (`strings`): `--disable-audio-output`, `--alsa-output-device`, `--alsa-input-device`,
`--audio-buffer-size`. `daemon/src/main.js` sets none of them.

| Setup | Result |
| --- | --- |
| PipeWire + pipewire-pulse (normal) | Plays. Pulse client, F32LE 48000 Hz stereo, `node.latency` 512/48000 (tlength 8192, minreq 2048, prebuf 6152 bytes). |
| Pulse unreachable (`PULSE_SERVER=unix:/nonexistent`), ALSA default = PipeWire ALSA plugin | Plays through ALSA. S16LE 48000 Hz stereo, latency 1024/48000. |
| Pulse unreachable, ALSA only (`ALSA_CONFIG_PATH` with `pcm.!default { type null }`, no sound server involved) | Plays (position advances, state `playing`). The log shows harmless `Invalid CTL hw:N` errors. |
| PulseAudio without PipeWire | Not tested (no PulseAudio here). It is the same libpulse client code, so it should behave like the first row. |

## Choosing a device

- `PULSE_SINK=<sink name>` in the daemon's environment works: the stream gets `target.object` set to it.
- `ALSA_CONFIG_PATH` with a `playback_node` override for the PipeWire ALSA plugin was ignored, because
  `/etc/alsa/conf.d/99-pipewire-default.conf` loads afterwards. The stream went to the default device.
- `navigator.mediaDevices.enumerateDevices()` lists the PipeWire sinks with labels: "Default", the hardware sink and any
  null sinks.
- `HTMLMediaElement.setSinkId()` on MusicKit's element always throws `AbortError: The operation could not be performed
  and was aborted`, whether it is playing, paused or stopped, for the default device too, and even before
  `setMediaKeys`. The cause is the `createMediaElementSource` capture. On a fresh `new Audio()` element it works, with
  Widevine MediaKeys or an MSE source too.
- `AudioContext.setSinkId(deviceId)` on the engine's context works mid-track. It took 2 ms; the old stream went idle, a
  new one linked to the chosen sink, and playback continued. This is the way to offer an output device setting (#78).

## How the stream appears

Through pipewire-pulse: `application.name = applemusicd`, `application.icon-name = applemusicd`,
`node.name = applemusicd`, `media.name = Playback`. There is **no `media.role`**, so role-based policies (ducking,
"Music" routing) don't apply (#77). Through the ALSA plugin: `application.name = "PipeWire ALSA [electron]"`,
`node.name = alsa_playback.electron`, `media.name = "ALSA Playback"`, `client.api = alsa`.

The MPRIS name (`org.mpris.MediaPlayer2.applemusicd`) is ours (`daemon/src/mpris`). Nothing links it to the stream
except the shared process. There is no portal association, since the daemon is not sandboxed.

At MusicKit's volume 0 (the element's volume) Chromium's output went idle or disappeared after a few seconds of
silence, and came back when the volume rose above 0. Since #97 the element stays at 1 and the volume is a `GainNode`:
at gain 0 the stream stays `running` (checked for 20 s on 2026-10-21).

## Device changes mid-track

- **Target sink removed** (`pw-cli destroy` on the null sink the stream was on): pipewire-pulse moves the stream to the
  default sink. If the stream is running, WirePlumber then calls `Pause` on every MPRIS player, ours included
  (`linking.pause-playback`, "Pause media players if their target sink is removed"; seen with `dbus-monitor`, sender
  `wireplumber`). So the player pausing is desktop policy, not MusicKit. Before #97, if the stream was idle (volume 0)
  playback continued. Since #97 the stream doesn't go idle at gain 0, so removing the sink should pause at volume 0
  too (inferred, not tested).
- In one run, after a sink was removed and recreated, the AudioContext stayed `suspended`: the position stuck at 1.56 s
  while the daemon reported `playing`. `ctx.resume()` recovered it. The engine does not watch `statechange` (#79).
- No `devicechange` event reached the page when a null sink was removed.
- **Default device changed**: not tested, because it means changing the maintainer's default sink. A stream without a target
  (the normal case) follows the default; one started with `PULSE_SINK` (or `target.object`) stays where it is.

## Volume

The volume is in the page (#97): `player.setVolume` sends `(volume / 100) ** 3` (a cubic curve like PipeWire's, 50% =
-18 dB) to the page, which sets a `GainNode` between the splice worklet (#1) and the destination and leaves
`mk.volume` at 1 once the media element is routed through the graph (before that, or if MusicKit's internals changed,
the gain goes to `mk.volume`). The MPRIS `Volume` stays the linear slider position (`volume / 100`). Before #97 the
slider set `mk.volume` linearly, so 10% was only -20 dB, and the element's volume is presumably applied before
`createMediaElementSource`, so the worklet saw the attenuated signal while its thresholds are absolute (`SILENT`
0.0003, `LOUD` 0.01). Measured on the lab null sink (same position, 2 s RMS) at slider 50/25/10%: linear
-6.0/-12.0/-19.9 dB, cubic -18.0/-36.1/-59.9 dB. The alternative is the sound server's stream volume (the sink-input
volume pavucontrol and the GNOME mixer show). Measured on 2026-10-21 with a bare Electron page playing a 440 Hz
oscillator into a null sink, started with `PULSE_SINK` and `PULSE_PROP` so the test stream had its own identity and
never touched the `applemusicd` restore entry.

### What was measured

- **An outside volume sticks.** `pactl set-sink-input-volume <id> 50%` (and 30%) took effect and Chromium never reset
  it; the page's own gain stayed independent of it.
- **`PULSE_PROP` works.** `PULSE_PROP='application.id=amtest52 media.role=Music'` in Electron's environment showed up
  on the sink-input as `application.id = "amtest52"` and `media.role = "music"`. That is a one-line way to set the role
  (#77) and a stable id for us.
- **Finding our streams.** The sink-input's `application.process.id` is the audio service utility process
  (`app.getAppMetrics()`, `type: Utility`, `serviceName: audio.mojom.AudioService`), not the main process. One page
  had **two** sink-inputs from that process at once, with identical properties.
- **Streams are recreated.** After `ctx.suspend()` for 12 s one of them was removed, and `ctx.resume()` created a new
  one. The new one came back at the 30% set on the old one, restored by the sound server, not by us. With the default
  identity the restore key is `Output/Audio:application.name:applemusicd` (WirePlumber `stream-properties`), shared by
  every instance, lab daemon included.
- **Change events exist.** `pactl subscribe` reports `Event 'change' on sink-input #<id>` for each outside change, so
  two-way sync (desktop mixer to `mixer.changed`) is possible.
- **No client on the system.** the maintainer's machine has `wpctl`, `pw-cli` and `pw-dump`, but no `pactl` or libpulse
  bindings for node. The daemon has no native dependencies.
- Absolute levels from this harness were not reliable (two streams from one page; captured peaks did not scale with
  the page gain although the page's analyser did), so no curve was measured. pipewire-pulse maps `pa_volume_t` to a
  cubic gain (50% is -18.06 dB) and Chromium's gain is linear.

### Backends

The stream volume exists only when Chromium talks to a sound server: pipewire-pulse or PulseAudio. Through
PipeWire's ALSA plugin the stream is still a PipeWire node (`application.name = "PipeWire ALSA [electron]"`), but a
Pulse client can't see it. On plain ALSA there is no stream volume at all. So the in-page volume has to stay as the
fallback either way.

### What it would take

1. Find our sink-inputs: those whose `application.process.id` is the audio service PID (or with a unique
   `application.id` from `PULSE_PROP`). Handle several at once and their being replaced on suspend, device change
   and engine reload.
2. Set their volume and watch for changes. Options: implement the Pulse native protocol in JS (like `src/mpris` does
   for D-Bus: auth cookie, `GET_SINK_INPUT_INFO_LIST`, `SET_SINK_INPUT_VOLUME`, `SUBSCRIBE`), about the size of the
   D-Bus client; or spawn `pw-dump --monitor` and `wpctl set-volume <id>` (PipeWire only, a process per change,
   output formats not stable). `pactl` would need the pulseaudio package added to the daemon's runtime.
3. Keep the player's volume and the stream volume in step: one of them is the source of truth, and a stream that
   appears restores from WirePlumber's saved value, which may disagree with the player's.
4. Convert curves: the slider would map to the cubic scale (or the restore entry would store our linear value).

### Trade-offs

For the stream volume: the desktop mixer and our slider show the same thing (since #97 the in-page `GainNode` also
keeps the stream running at 0 and the worklet at full scale, so those no longer separate the options), and Spotify's
Linux client is said to work this way (not checked here). Against: a Pulse client in JS or extra runtime tools, a
second path for ALSA, several streams to keep in step, and WirePlumber restoring its own idea of the volume on every
new stream. That includes role entries: the maintainer's `stream-properties` has `Output/Audio:media.role:Music` at
`channelVolumes` 0.027, so a stream with `media.role=Music` (#77) could be restored at a near-silent level. In the
test the `application.id` entry won, but #77 should check which key WirePlumber restores from. mpv defaults to its own
soft volume (`ao-volume` is opt-in; from its manual, not tested). Cider only sets `am.volume`, with an optional curve
(`vol^1.661`, setting `audio.exponentialVolume`; `calculateExponentialVolume` in Cider's `src/utils/index.ts`).

### Recommendation

Done in #97: the in-page volume is a `GainNode` after the worklet with `mk.volume` at 1, one code path for every
backend, and the slider is cubic while MPRIS stays linear. At gain 0 the stream stays `running` instead of going idle.
Set `media.role=Music` through `PULSE_PROP` (#77). Make the stream volume the source of truth only if the maintainer wants our
slider to *be* the desktop mixer's `applemusicd` slider; that is a separate, larger issue.
