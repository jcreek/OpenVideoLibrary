# Implementation status

Rust is the chosen product backend. This checkout is a Rust-only preview with a
Svelte client; it is not full Jellyfin parity or a stable release. See
[architecture decision](ADR-001-rust.md), [parity matrix](PARITY.md) and
[validation](VALIDATION.md). Performance superiority remains unproven.

## Implemented in Rust

- Cargo production workspace separate from the historical benchmark prototype;
  Axum/Tokio HTTP services and a bounded dedicated SQLite owner thread.
- SQLite WAL, transactional v1→v2 migration, existing v2 data preservation,
  exclusive data-directory locking and rejection of future database versions.
- Compatible bcrypt accounts, hashed/expiring sessions, cookie/bearer auth, CSRF
  headers, bounded hashing, login rate limits, administrators, viewers and grants.
- Indexed browse/search, series/seasons, manual metadata, watch/resume state and
  continue watching. Explicit bounded TMDB matching and optional artwork cache.
- Serialized incremental scans with NFO import and read-only media. No deletion
  during reconciliation; missing/empty mounts preserve records and mark offline.
  Filesystem watching (on by default) reconciles changed paths through the same
  scanner; interval scans remain the fallback, including for network mounts.
- Photo libraries (first slice): JPEG, PNG, WebP and GIF files are titled by
  file name, hidden and NAS system folders skipped, shown in the grid as
  cached 320-pixel thumbnails and whole in a web viewer; a picture never
  starts a playback session. No EXIF.
- Music video libraries: videos played like films, with their NFO's artists
  listed and usable as a person filter.
- Person pages: narrowing the library to a person shows their image and
  their part in each title, from the credits the reader may see.
- Account groups: administrators keep named groups of accounts, and a list
  can be shared with groups as well as with chosen accounts.
- Permission checks and symlink containment on media access, artwork, subtitles,
  metadata operations, progress, list entries and playback session requests.
- Direct/range playback, remux, single/adaptive HLS, audio selection, text subtitles,
  subtitle burn-in, seek restart and explainable playback negotiation using client
  capability reports. HDR detection and bounded software tone mapping to BT.709.
- QSV/VAAPI/NVENC runtime encoder smoke selection, SDR hardware decode/scale/encode
  arguments and CPU retry before master publication. N100 VAAPI SDR has synthetic
  frame/audio checks. Opt-in limited-range HDR10 tone mapping has calibrated
  picture/seek/audio/API evidence with an isolated full Intel driver, and a runtime
  picture probe rejects the installed silent-black driver. See `HDR.md`; other
  hardware/HDR paths remain unverified.
- Bounded process output, deadlines, kill/reap on cancellation, storage reservations,
  sampled workspace quotas and idle cleanup. Shutdown waits for tracked work.
- Official content ratings from NFO `<mpaa>` tags or administrators, and
  per-viewer parental age limits (optionally hiding unrated titles) enforced
  on browse, search, series, music, lists, media files and existing playback
  sessions. Administrators are never limited. Unrecognised labels are hidden
  from every limited viewer. An unusable NFO keeps the last rating. Rolling
  back to an older binary drops enforcement (see VALIDATION).
- Per-account favourites and 1–5 star ratings (`/items/{id}/user-data`,
  `/items?favorites=true`), checked against current visibility, and one
  bounded per-account preferences object (`/me/preferences`) that keeps the
  web player's mode and adaptive choice.
- Personal collections, ordered playlists, persistent queue cursors, revision
  conflicts, atomic cursor-only updates, account ownership and current-access filtering; Svelte create/add/
  remove/reorder/resume controls and automatic next-item queue playback.
- An administrator Activity view: the sessions the server runs (remux,
  transcode, Live TV; direct play has none), with a stop action; plays per
  account over 30 days, including direct play; recent plays (kept 90 days,
  at most 100,000); and the state of the library scan, Live TV refresh and
  cleanup. Administrators set the scan and refresh intervals there, or a
  daily time in the server's time zone instead (applied at once, kept across
  restarts), and download the play history as CSV.
- Signed-in devices: every account lists its sign-ins (browser, sign-in and
  expiry times) and signs one or all others out; administrators sign an
  account out everywhere.
- Collections and playlists their owner shares read-only with every account,
  and smart collections saved from the library's filters (search, library,
  series, favourites, continue playing, watched state, star rating, newest
  first) and run for each reader. Both show
  each reader only what its own grants and parental limit allow.
- Additive list tables preserve the v2 schema and existing backup format. Live WAL
  backup/verified fresh-directory restore preserve list data and revoke sessions.
- Structured HTTP response timing, database admission wait logs, scan duration and
  playlist preparation timing, plus untrusted client first-frame/seek/stall events.
- Rust-only Make targets, pinned toolchain, CI and multi-stage Docker packaging.

## Evidence and limits

Current test results are in `VALIDATION.md`. Real generated-media software tests
cover remux, adaptive HLS, alternate audio, embedded/external subtitles, burn-in
and a tagged synthetic HDR fixture converted to BT.709. They do not establish
HDR visual quality, Dolby Vision coverage, GPU performance or every media format.

The short authenticated production API smoke report records 3,600 requests with
zero errors on a shared macOS development host. It is neither N100/SMB acceptance
nor a Jellyfin comparison. Historical N100/VAAPI results describe the earlier
application/prototypes and must not be attributed to this Rust implementation.

Early local image builds failed with `no space left on device`. Later,
explicitly authorized build-cache pruning allowed the recorded 12 November
arm64 native and amd64 emulated image smokes to pass. The amd64 image binary
also passed a native N100 smoke. These source-specific results, the arm64
read-only test correction and the unrerun amd64 correction are detailed in
VALIDATION.md. Later source changes need fresh image acceptance. Earlier hosted
native image evidence at `97bc011` remains historical. Production-host
containers, GPU-in-container and production cutover remain pending. No unrelated
images or volumes were deleted; hosted Actions remain disabled. A new cached-
container check on 22 November again found zero Docker storage available;
fresh image builds need dedicated storage or another authorized builder.

Library media reach FFmpeg, ffprobe and the file server only through anchored,
symlink-free handles. Library inputs are also confined to local files and
single-file demuxers. The former text-subtitle residual is closed. libass's
`subtitles` filter opens its file without FFmpeg's input whitelists, so it no
longer reads library media. A confined FFmpeg first copies the selected track
and its font attachments into the session directory. The filter reads only
that server-written file. See "Confined text-subtitle extraction" in
VALIDATION.md.

## Remaining acceptance and parity

- Real N100/SMB cold-cache, mixed/sustained load, LAN first-frame/seek/stall and
  concurrency measurements against the pinned Jellyfin baseline. Initial gates:
  browse/search p95 <150 ms and LAN direct first decoded frame <2 s.
- Broader Intel and physical AMD/NVIDIA validation, additional hardware HDR
  pipelines, Dolby Vision and broader audio/subtitle/font/container/visual-quality coverage;
  synthetic PQ/HLG and a six-container software slice now pass.
- Real mobile devices, additional desktop/browser codec coverage, accessibility,
  multi-client queue/session coordination and broader security/provider review.
- Production-host Nginx deployment and rollback; native amd64/ARM64 CI image
  smoke and a disposable real Nginx/TLS backup/restore drill pass for their
  recorded source snapshots. No registry publication occurred.
- Live TV: administrators add M3U tuners with optional XMLTV guides (http(s)
  or local files, size and time bounded, refreshed every 12 hours, last good
  copy kept on failure). Viewers need a per-account grant; viewers who hide
  unrated titles are refused. Live HLS sessions share the stream limit,
  storage reservation, quotas and idle cleanup, keep a rolling six-segment
  window, open only network protocols, and end when access is removed.
  Verified with local fixtures only. Channel logos and DVR recordings to a
  separate configured folder are implemented (see VALIDATION); tuner
  discovery and hardware live transcoding are not.
- Library filters cover watched state, the reader's stars, newest first,
  and genre, studio, person and year read from NFOs (episodes also from their series'
  `tvshow.nfo`, and a year in brackets in the file name), in the library
  view and smart collections.
- Other media types, further discovery (person pages, person images
  beyond local `.actors` folders, automated matching) and user
  controls, DLNA/casting, selected plugin-equivalent integrations and own
  native clients remain subsequent stages.

No full-parity, Jellyfin speedup, certified stream-capacity or stable-release claim
has been established. Plugin selection and all later-stage acceptance are explicit
follow-up work, tracked in the parity matrix rather than silently dropped.

The continuation audit fixed filtered-queue entry loss and positional cursor
errors. Queue cursor updates preserve offline/revoked entries and survive restart;
concurrent updates are covered by a Linux N100 regression over SSH. See the
continuation evidence in `VALIDATION.md`; this does not complete the later parity
stages or production performance gates.

The N100 production API diagnostic now includes 80 trials / 80,000 requests and
17,643 errors at high offered concurrency. It is retained with its interference
limitations and is not release acceptance. Query plans motivated order-preserving
browse/broad-search changes. Their isolated N100 profile records 80,000 requests
and 10,148 errors at offered concurrency 100; 100k broad search still misses the
150 ms gate at concurrency 10/50. The bounded exact-match-ID cache's equivalent N100 run has zero errors through
concurrency 50, with 100k search p95 median 7.36 ms at concurrency 10 and 36.92 ms
at concurrency 50. Its concurrency-100 trials still produce 7,523 HTTP 503 errors.
These are warm loopback diagnostics, not complete production acceptance.
Startup now rejects symlinked owned storage and overlapping media/data paths.
Actual TCP cancellation is covered by stalled-upload and stalled-direct-reader
SIGTERM tests, alongside the expanded software container/PQ/HLG corpus.

Player lifecycle operations now reject stale asynchronous continuations and clean
up obsolete HLS sessions. Twelve local Chrome/Firefox/WebKit scenarios cover
delayed probe, progress, settings, queue cursor and playback creation. A fresh
isolated SSH N100 run passes integration/software and separate physical VAAPI
SDR/HDR checks; see `validation-n100-player.json`. Hosted Actions are disabled by
user direction; `make verify-local` is the default verification entry point.

Automatic playback now considers per-codec source pixel formats. Conservative
clients transcode H.264 10-bit/4:4:4 instead of receiving an incompatible copied
stream; explicit native-client reports can admit additional formats. Unknown
source formats fall back to transcoding. See `PLAYBACK.md` for the contract and
remaining profile/level/device limitations.

The pixel-format increment passes the full local verification command and eight
isolated N100 SSH checks, with software and physical GPU evidence recorded
separately in `validation-n100-pixel-formats.json`. The generated corpus has eight
cases across six containers, adding actual H.264 10-bit and 4:4:4 sources and
checking converted format plus RGB/audio output.

Bitmap subtitle burn-in now uses a bitmap composition graph rather than a text
filter. The generated PGS/DVD/DVB/XSUB regression covers 70 playback sessions with two
tracks, cue timing, seeks across frequent keyframes and single/adaptive output.
PGS/DVD/DVB include an SDR/PQ-black-base slice; XSUB covers SDR and opaque
DXSB-style cues. Indexed Matroska/AVI uses subtitle-only preroll; MPEG-TS uses
sequential decode-and-trim for correct timing. Long-file/SMB seek I/O and latency,
extended XSUB alpha, broader fonts/styles and HDR imagery remain unaccepted.
See `PLAYBACK.md`.

Text tracks now offer software burn-in alongside browser text; ASS/SSA labels
identify the styling-preserving choice. Text burn-in now restores both the
requested seek and source timestamp origin around rendering. An original-font
ASS regression covers font fallback discrimination, red glyph geometry, two
tracks, cue clearing and timed audio at zero/five-second origins. Broader effects,
languages, SSA, VFR/delayed tracks and duration interpretation remain open; see
`PLAYBACK.md`.

Automatic direct playback now enforces a known audio channel count against an
optional 1–8-channel client limit (default stereo); the web client reports two.
HLS converts to AAC stereo or reported mono. Generated 5.1 channel-tone and
alternate-track decoding tests cover downmix routing and a seeked conversion.
Surround passthrough, layout/profile/sample-rate negotiation and real devices
remain unaccepted; see `PLAYBACK.md`.

Automatic HLS fallback now rejects explicitly incompatible H.264, output
pixel format or AAC capability reports before allocating a session. This
validates codec and pixel format support, with transport and device
acceptance still separate.

Playback now distinguishes playable video from embedded artwork and timed
thumbnails. HDR frame probing and HLS encoding use the selected stream index.
Artwork-only media cannot allocate a video conversion session.

A disposable native N100 Nginx drill now verifies the deployment locations,
TLS, request limits, live backup/restore, same-binary snapshot rollback and
graceful shutdown. Current images and production cutover remain unaccepted.

Music libraries now have a direct audio preview with bounded tag display,
native web controls and shared progress/queues. Classification preserves
the legacy SQLite schema version through an additive table. AAC HLS fallback is available for clients that advertise support. Local UTF-8 LRC/TXT lyrics
are supported with click-to-seek for timed lines.

Media resolution and scanning now reject a library root whose resolved
path differs from its registered path. A replaced root becomes unavailable
without deleting media or queue records. See `ROLLOUT.md` for legacy path
recovery. This does not eliminate every concurrent pathname-open race.

When a music track has no sidecar, embedded MP3, FLAC, Ogg and M4A lyrics can
use the same bounded display and timing parser. Ordinary probe responses
continue to omit lyric text.

Music scans now build a bounded tag index for artist and album browsing, with
album artist grouping, disc/track ordering and current grant checks. Artist
cards show `artist.jpg` (or `folder.jpg`) from the artist's own folder.

Clients can optionally report an audio sample-rate ceiling for automatic
direct-play negotiation and AAC output. The web client leaves it unset.

The native N100 Nginx drill also passed a retained-to-candidate upgrade
and a rollback to the retained binary from the pre-upgrade snapshot.
Production cutover and current container image acceptance remain open.

Initial direct-video, music and native-HLS load failures now perform a bounded,
single-flight session check, closing the gap before progress can start. The
72-case local browser run and full local checks pass; N100 backend/software and
physical VAAPI checks pass separately at unchanged Rust source. See the
22 November evidence in VALIDATION.md. Linux browsers, physical clients and
production deployment remain separate acceptance.

Video remux can copy explicitly supported 48 kHz six-channel AC-3 and E-AC-3
into MPEG-TS HLS. The generated single-segment fixtures verify decoded audio
equality. Default web playback, video transcodes and music HLS use AAC.
Generated multi-segment and seek samples pass for AC-3 Matroska and E-AC-3 TS.
Broader media and real-device acceptance remain open.

The probe reports audio channel layouts. Clients can opt into an exact
source-layout allowlist for automatic direct playback and HLS passthrough.
Generated surround checks verify AAC fallback when that allowlist rejects
the track. See the layout negotiation evidence in VALIDATION.md.

Clients can restrict source audio profiles per codec. The generated AAC-LC
fixture validates direct playback when accepted and stereo AAC fallback when
rejected. Broader source profiles and physical client outputs remain open.

Automatic direct play and remux honor optional exact source video profile and
level lists per codec. Generated H.264 output constraints remain open.

Clients can explicitly select fragmented MP4 HLS for H.264 remux or software
video and AAC music transcodes. MPEG-TS remains the default and is required
for surround passthrough. An empty transport list rejects HLS allocation. Eligible direct play
is independent of the list. Generated multi-fragment seek samples verify
decoded video and audio alignment after nonzero starts. The local desktop
browser regressions request fMP4 explicitly and verify video playback
before and after seeking, music playback after a timed lyric jump, and
controlled 720p to 480p and back switching within one hls.js video session.
The desktop remux workflow verifies keyframe lead-in seeking and source
progress offsets. On Apple WebKit the player now uses native HLS for every
remux, including the default MPEG-TS transport. This is Playwright WebKit
evidence on macOS, not Safari, iOS or device evidence. A bounded hold of the
first native variant playlist cut local WebKit native remux startup and seek
from about 4.2–4.8 s to 0.27–1.05 s (medians, generated fixture, loopback).
Slow-encoder and Safari/iOS startup are unmeasured. An explicit `play()` at
`canplay` and a 1 s two-segment hold for hls.js removed the fMP4 hls.js
startup delay (about 4.3 s in Firefox and WebKit) and its follow-on stalls for
fast local remux of a generated file over loopback; slow encoders, where the
hold gives no benefit or up to 1 s extra startup, are unmeasured.

Video transcodes can explicitly select software H.264 Constrained Baseline.
Generated SDR and HDR-to-SDR fixtures verify the actual profile. Output level
limits and physical client acceptance remain open.

Opt-in generated H.264 Level 3.1 uses software Constrained Baseline with a
bounded picture size and constant 30 fps. The adaptive generated fixture
passed locally and on N100. Physical clients remain to be verified.
