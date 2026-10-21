# Audio output

Measured on 2026-10-21 with castlabs Electron v44.5.1+wvcus, PipeWire 1.x with pipewire-pulse and WirePlumber 0.5.14,
through the lab daemon (`tools/lab-daemon.sh`) on null sinks or at volume 0. Streams were inspected with `pw-dump`,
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

At volume 0 (MusicKit's volume, the element's volume) Chromium's output goes idle or disappears after a few seconds of
silence, and comes back when the volume rises above 0. A sound-server stream volume (#52) would not have this effect.

## Device changes mid-track

- **Target sink removed** (`pw-cli destroy` on the null sink the stream was on): pipewire-pulse moves the stream to the
  default sink. If the stream is running, WirePlumber then calls `Pause` on every MPRIS player, ours included
  (`linking.pause-playback`, "Pause media players if their target sink is removed"; seen with `dbus-monitor`, sender
  `wireplumber`). So the player pausing is desktop policy, not MusicKit. If the stream was idle (volume 0) playback
  continued.
- In one run, after a sink was removed and recreated, the AudioContext stayed `suspended`: the position stuck at 1.56 s
  while the daemon reported `playing`. `ctx.resume()` recovered it. The engine does not watch `statechange` (#79).
- No `devicechange` event reached the page when a null sink was removed.
- **Default device changed**: not tested, because it means changing James's default sink. A stream without a target
  (the normal case) follows the default; one started with `PULSE_SINK` (or `target.object`) stays where it is.
