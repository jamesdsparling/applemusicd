# Apple Music API findings

Observed against a real library through `MusicKit.getInstance().api.music()` in the engine page
(run the daemon with `APPLEMUSICD_DEBUG_PORT=9333` to evaluate code there over DevTools), and
cross-checked against Cider 2.

## Developer token

MusicKit JS v3 exposes `developerToken` as a read-only getter; a configured instance cannot take
a new token. The daemon reloads the engine page before the token expires instead.

## Stream quality

MusicKit picks the bitrate from `navigator.connection.downlink`, which reads about 0.05 Mbps in the hidden
Electron window, so it falls back to `PlaybackBitrate.STANDARD` (64 kbps, `*.rmsl.aac.wa.mp4` segments).
The engine pins `mk.bitrate = PlaybackBitrate.HIGH` (256 kbps AAC, `*.rmhq.aac.wa.mp4`) and re-applies it on
`playbackBitrateDidChange`.

## Seamless transitions

The engine page loads a vendored MusicKit (`daemon/src/engine/web/vendor/musickit-3.2526.0.js`, from the unversioned
`js-cdn.music.apple.com/musickit/v3/musickit.js`, which Apple serves under no versioned URL). Every private member below
is touched only in `web/hooks.js`; at startup the engine checks the stable ones and reports `hooks` in `engine ready`,
and before arming a next item it checks the player and buffer ones. If any is missing, it plays one song at a time.
The page loads Apple's current MusicKit 3, so an update there can change this behaviour.

MusicKit JS v3 (3.2526) plays songs through `AudioPlayer`, which feeds an `MseBuffer` (MSE `SourceBuffer`,
segments of 430 AAC frames). With the `seamless-audio-transitions` bag feature (on), it appends the next queue
item's segments to the same buffer and switches `nowPlayingItem` at the boundary without `ended`/`loading`. Each
fresh `setQueue` + `play()` instead costs about 1 s of silence.

- The next item's manifest is set by `AudioPlayer.preloadItem(item)`, which returns early when the player has
  no `MseBuffer` yet. The `Preloader` calls it ~15 ms before the buffer exists when a queue starts, and nobody
  retries, so a queue of `[a, b]` still gaps (~470 ms).
- `preloadItem` needs a prepared item (`mediaItemPlayback.prepareToPlay(item)` fetches its playback info first);
  on an unprepared item it loads a manifest without segments, the buffer runs dry and MusicKit stops.
- Two concurrent `preloadItem` calls for one item both load it; the second goes through
  `revertSeamlessTransition(true)`, which leaves `isAtEndOfStream` set so no segment of the next item is fetched
  and playback stalls at the boundary. Swapping an armed next item for another stalls the same way.
- Seeking while a transition is armed is fine. After the switch, `currentPlaybackTime`/`Duration` are relative to
  the new item; `nowPlayingItemIndex` gives its queue position.
- Chromium MSE ignores AAC encoder priming. The HIGH init segments have no `edts/elst` and the playlist has no
  `iTunSMPB`, so the engine assumes Apple's 2112 samples (at the `mdhd` timescale) and moves the next item's
  `timestampOffset` back by that, with `appendWindowStart` at the start of the AAC frame holding the first audible
  sample (MSE drops frames that start before the window), like Cider 2.
- The boundary MusicKit uses is the playlist's nominal end, but the last ~20 ms of each track is unmarked encoder
  padding (the catalog duration includes it). The engine starts the next item 20 ms early; Chromium splices it over
  the padding (`Audio buffer splice … Trimmed tail of overlapped buffer` in the `Media` DevTools log). About 10 ms
  of exact digital silence remains at every join measured (the AAC overlap-add at the splice).
- MusicKit's media element (`_currentPlayer._targetElement`, EME/Widevine) can feed Web Audio: a
  `createMediaElementSource` tap sees real samples. The engine routes it through an `AudioWorklet`
  (`web/splice-worklet.js`) with a 30 ms delay line; around the splice time (`nextSeamlessTransition` minus the
  overlap, sent as a ±300 ms window) it looks for a run of 2–20 ms of exact zeros after loud audio and removes it with
  a 1.5 ms crossfade. The delay then shrinks by ~12 ms and regrows at 0.995x read speed (~2.5 s). The element stays at
  volume 1; the volume is a `GainNode` after the worklet (#97). An element can be wrapped once, so each new one is
  hooked once.
- Debug logs: set `localStorage` `mk-console-logging=1` and `mk-logging-levels=*=debug`, then reload the page.

## Library albums `/v1/me/library/albums`

- `extend=inFavorites,dateAdded` adds `inFavorites` (explicit album favourite) and `dateAdded`.
- `filter[inFavorites]=true` returns only favourited albums.
- `sort` accepts `name`, `-name`, `dateAdded`, `-dateAdded`; `artistName` is rejected.
- `include=catalog` adds the catalog album relationship.

## Library songs `/v1/me/library/songs`

- `extend=inFavorites` works; `extend=dateAdded` does not add a date, but `sort=-dateAdded`
  orders by it, so the position in that listing is the only date-added signal.
- `playParams.catalogId` is missing for uploaded or unmatched songs (177 of 3325 here). They still
  play with `setQueue({ song: "i.…" })` using the library id.
- Uploaded songs have signed, expiring artwork URLs rather than `{w}x{h}` templates.
- `include=albums,artists,catalog` adds library album (`l.…`), library artist (`r.…`) and catalog ids.

## Favourites

- Add: `POST /v1/me/favorites?ids[albums]=<catalog id>` (also `ids[songs]`, `ids[artists]`); 202, applied
  asynchronously (a read straight after can still show the old state).
- Remove: `DELETE` to the same URL. It must go to `amp-api.music.apple.com`: `api.music.apple.com` answers
  400 "Insufficient Permissions", and `mk.api.music` fails on the empty 204 body, so send it with `fetch`
  plus the developer and Music-User-Token headers. Cider does the same.
- Use the catalog id; library ids (`l.…`) are rejected. Cider falls back to the library type only when no
  catalog id exists.
- Read: `inFavorites` attribute on library and catalog resources when extended; `filter[inFavorites]=true`
  works on library songs as well as albums.

## Adding and removing library items

- Add: `POST amp-api /v1/me/library?ids[songs]=<catalog id>` (also `ids[albums]`); 202, and the song is listed
  first in `/v1/me/library/songs?sort=-dateAdded` straight away.
- Remove: `DELETE amp-api /v1/me/library/songs/<library id>` (or `albums/<l.…>`); a direct read of the library id
  returns `NOT_FOUND` right after.
- `relate[songs]=library` on catalog songs does not report library membership; use the local copy instead.

## Artists

- Library artists accept `extend=inFavorites` and `filter[inFavorites]=true` (no `meta.total` on the filtered list).
- Catalog artists accept `extend=inFavorites`; favourite them with `POST/DELETE /v1/me/favorites?ids[artists]=<catalog id>`.

- Catalog artist views: `GET /v1/catalog/<sf>/artists/<id>?views=essential-albums` returns the albums under
  `data[0].views["essential-albums"].data`. The complete top songs come from the view endpoint
  `/artists/<id>/view/top-songs?limit=100&offset=N`, paged like any list (`next`, `meta.total`); the daemon follows `next` until exhausted, as Cider 2 does, with no cap.
  The maintainer confirmed both paths work against the real API; Cider 2 requests `/view/top-songs` with `limit=100` and
  follows `next` until exhausted, which the daemon copies. Inferred only: that artists without the view return
  an error rather than an empty list, so the daemon treats a failing top-songs request as empty.

## Sync

There is no incremental change feed. Cider re-lists the whole library with parallel 100-item pages,
treats an empty page against a non-zero `meta.total` as a dropped (429) page, and keeps the result
in IndexedDB. A sequential 100-item walk of 3325 songs took about 34 s.

## Request volume and rate limits

- Apple publishes no numbers: limits are per developer token, a 429 clears "shortly after the request rate has
  reduced", and Apple documents no Retry-After header (no 429 has been observed, #57). Catalog and library
  (amp-api) calls both use Cider's developer token, so the bucket may be shared with every Cider user.
- Measured (#57, 3.3k-song library): startup about 62 requests; full sync about 73; a quick check should be about 13
  (4 stale probes and favourites) but measured 62 until #101-#103 are fixed; library.* RPCs are local;
  catalog.search 1, catalog.album 1, catalog.artist 5; each played track makes 6 page API calls (catalog 1,
  webPlayback 1, licence 1, activity 3) plus CDN segments. #57 saw a second webPlayback POST for the preloaded next
  track; since #107 it is 1 per track, preloaded or not (measured live in #114 over 6 gapless transitions).
- `meta.total` on library songs counts songs without `playParams` (unplayable), which we drop, so it is higher than
  the stored row count whenever any song lacks them (3328 vs 3293 in #57).
- `sort=-dateAdded` on library albums is not ordered by the `dateAdded` attribute; compare against the order of the
  previous listing, not against `date_added`.
- Artwork of uploaded items is a presigned blobstore URL that changes on every request (X-Amz-Date/Signature); do
  not hash it when detecting changes.

## Calling from Node

Library reads and writes go from the daemon to `amp-api.music.apple.com` with the developer token, the
`Music-User-Token` the page reports after authorising, and the `Origin`/`Referer` from `apple/headers.js`
(`apple/client.js`). The page only plays.
