# Outstanding work

Updated 25 November 2026. This is the root checklist for the remaining Rust
migration and Jellyfin capability roadmap. Unchecked items are incomplete or
lack the required acceptance evidence. Completing a tested slice does not
complete its whole capability. Work resumed on 22 November 2026 at the user’s request.

Read [AGENTS.md](AGENTS.md) and [the handoff](docs/HANDOFF.md) before starting.
Use [STATUS](docs/STATUS.md), [PARITY](docs/PARITY.md),
[VALIDATION](docs/VALIDATION.md), [BENCHMARKS](docs/BENCHMARKS.md),
[ROLLOUT](docs/ROLLOUT.md), [PLAYBACK](docs/PLAYBACK.md) and
[HDR](docs/HDR.md) for contracts, evidence and limitations. Update this list
and those documents together as work is accepted.

## 1. Audit and stabilize the preview

- [ ] Continue contract/reference audits for correctness, security, current
  permissions, SQLite migration/data preservation, resource limits,
  concurrency, cancellation and shutdown. Add behavioral regressions for defects.
- [x] Flag overlapping registered roots inherited from older databases,
  including offline mounts. Local regression and review passed.
- [x] Repeat the N100 matrix for the startup diagnostic and playback claim
  deadline. All eight checks passed after SSH connectivity returned. See
  `docs/validation-n100-progress-retention.json`.
- [x] Detect session expiry when initial direct/audio/native-HLS media loading
  fails before any progress API request can expose the 401 (22 November).
  Bounded, single-flight checks and 12 new browser cases pass in the full
  72-case run; see VALIDATION and `validation-browser-media-expiry.json`.
- [x] Recover from an unanswered playback creation POST after two minutes.
  The timeout and video retry passed in Chromium, Firefox and WebKit.
- [x] Bound the media probe to 30 seconds and provide an in-player retry for
  video and music. Three browser engines passed timeout and retry regressions,
  including music queue advancement.
- [x] Recover stream slots after a lost playback creation response. An
  unclaimed HLS session expires after at most 30 seconds. Slot and workspace
  recovery passed locally and over SSH on the N100.
- [x] Keep current playback preparation usable when a queue cursor update
  fails or stalls. Verified in Chromium, Firefox and Playwright WebKit.
- [x] Measure progress saves during N100 scanning. Three isolated local-disk
  scans produced 450 successful in-scan writes, with a 25.6 ms maximum.
  Production SMB and higher-concurrency workloads remain open.
- [x] Verify cancellation during cold hardware detection. The simulated QSV
  probe is reaped and the workspace removed while the server stays running.
- [x] Verify scheduled pruning of expired progress ordering metadata while
  preserving saved progress and active-client sequence protection.
- [x] Bound subtitle fetches and discard delayed subtitle success and error
  bodies after a title change. Verify track cleanup and timeout recovery.
- [x] Verify duplicate sign-in submissions are ignored and that startup
  recovers when a status retry is followed by a library-load error.
- [x] Verify an in-flight login that read an old password hash cannot create
  a session after a password reset commits.
- [x] Verify a delayed 401 from the previous account cannot sign out the
  active viewer. Existing regressions cover obsolete success and network errors.
- [ ] Complete broader external security/provider review and accessibility
  acceptance. Preserve endpoint-wide permission checks, including artwork,
  subtitles, lists and existing playback sessions.
- [x] Resolve the cleanup-reporting residuals (19 December). Sweeps count
  uninspected locations in `Swept.uninspected`, and an unusable `transcodes/`
  is logged and counted once per sweep. Local regression and mutation check pass.
- [x] Add filesystem watching with safe incremental reconciliation
  (19 December). Watched changes reach the same add/update-only scanner.
  Missing, empty and replaced roots preserve records. Local and N100 inotify
  tests, mutation checks and two reviews pass; see VALIDATION.
- [ ] Validate watching on SMB/NFS mounts, which may not report remote
  changes, and at large directory counts against kernel watch limits.
- [x] Reconcile stale image, benchmark-baseline and historical browser status
  text in LOCAL-VERIFICATION, STATUS, ROLLOUT and PARITY against recorded
  evidence (22 November). Source identities, emulation limits, the arm64
  read-only test correction and unrerun amd64 correction remain explicit.

Queue capture, concurrent cursor updates, unavailable/revoked entries and
restart already have recorded coverage. They are regression obligations,
not newly missing implementations. Multi-client coordination remains below.

## 2. Complete video and audio acceptance

- [x] Implement opt-in 48 kHz six-channel AC-3/E-AC-3 copy for video remux
  into MPEG-TS HLS. Generated single-segment decoded audio matches the source.
- [x] Verify generated surround copy across multiple segments and seeks.
  AC-3 Matroska and E-AC-3 TS passed sampled A/V checks locally and on N100.
- [ ] Verify surround copy on real media and physical client audio outputs.
- [x] Add optional source audio layout negotiation for automatic direct play
  and remux passthrough, with AAC fallback.
- [x] Add per-codec source audio profile negotiation, including real AAC-LC
  direct and conversion coverage.
- [ ] Broaden sample-rate and codec profile acceptance across real sources and
  device outputs.
- [x] Add exact per-codec source video profile and level matching for automatic
  direct play and remux. Verify H.264 direct and decoded fallback cases.
- [x] Negotiate explicit MPEG-TS HLS support in video and music playback.
- [x] Implement opt-in fragmented MP4 HLS for software video and AAC music
  transcoding. Verify decoded output, initialization assets and range requests.
- [x] Verify sampled fMP4 software video seeks with decoded frame and audio
  alignment on generated MP4, Matroska and MPEG-TS inputs.
- [x] Verify generated fMP4 video playback before and after a seek on local
  Chromium, Firefox and Playwright WebKit with explicit transport negotiation.
- [x] Verify generated fMP4 AAC music playback and a lyric-triggered seek in
  local Chromium, Firefox and Playwright WebKit.
- [x] Verify same-session fMP4 switches between decoded 720p and 480p video
  using controlled hls.js rendition selection in three local browser engines.
- [x] Implement fMP4 H.264 remux with AAC audio and verify decoded generated
  output, including nonzero seeks and surround-to-AAC fallback.
- [x] Verify generated fMP4 remux in local Chromium, Firefox and Playwright
  WebKit, including a seek with copied-video lead-in.
- [ ] Verify autonomous fMP4 bitrate adaptation under controlled bandwidth,
  switching stalls, real-media seeking and physical clients.
  Evaluate fMP4 hardware output with dedicated acceptance.
- [x] Offer opt-in software Constrained Baseline for generated H.264.
- [x] Add opt-in software H.264 Level 3.1 with bounded dimensions and 30 fps.
- [x] Verify sampled Level 3.1 seek and subtitle timing for generated ASS and
  PGS fixtures, including HDR-to-SDR bitmap burn-in.
- [ ] Extend generated output profiles and levels, broaden subtitle/seek
  acceptance, and test other transports and physical clients.
- [ ] Expand decoded-picture and decoded-audio corpus checks with real media,
  containers, long playback, seeking, VFR/delayed tracks and timestamp origins.
- [ ] Improve bounded pre-roll for program-stream/MPEG-TS bitmap subtitle seeks;
  cover VOB cell PTS discontinuities and late first DVD subpictures. Existing
  sequential DVD burn-in is correct for its fixture but expensive at long seeks.
- [ ] Expand subtitle fonts, languages, SSA/ASS effects, duration interpretation,
  extended XSUB alpha/DXSA and real imagery acceptance.
- [ ] Expand HLG/HDR10+ software coverage and real HDR10/HLG/Dolby Vision visual
  acceptance. Existing synthetic PQ/HLG and isolated N100 HDR10 evidence do
  not establish general HDR quality or format support.
- [ ] Complete broader Intel decode/encode paths, HEVC, QSV and physical
  AMD/NVIDIA acceptance. Validate hardware HDR paths and sustained quality
  separately from CPU tests; include GPU-in-container acceptance.
- [ ] Verify real desktop/mobile browsers and devices, codec support, audio
  output, seeks, stalls and sustained playback. Playwright engines are separate
  evidence from physical iOS/Android/TV devices.

Generated surround downmix, legacy containers, long-file A/V seek alignment,
bitmap subtitles and embedded-font ASS already have tested slices. Consult
VALIDATION before extending or repeating them.

## 3. Establish production performance

- [ ] Finish authenticated paired 10k/100k browse/search acceptance against the
  pinned Jellyfin v12.4 baseline, including broader search with equivalent
  result semantics. Warm browse/exact-title diagnostics already exist.
- [ ] Complete repeated sustained saturation and mixed scanning/streaming
  comparisons, with explicit admission errors and concurrency budgets.
- [ ] Run OS-cold trials on an authorized dedicated host with page-cache control.
  Do not evict caches on the shared N100.
- [ ] Measure LAN first decoded frame, seek latency, stalls and sustained
  direct/remux/transcode concurrency on equivalent read-only SMB fixtures.
- [ ] Extend paired startup diagnostics to remux, concurrency and LAN/browser
  decoding. Use real or high-entropy media, equivalent rate control/quality
  and metadata/background work. Current mostly-black CPU fixtures do not
  exercise bitrate targets and use unequal encoder settings.
- [ ] Attribute request-to-FFmpeg spawn, FFmpeg CPU and segment close-to-response
  time. Record server and FFmpeg resources separately.
- [ ] Record hardware, versions, source/binary identity, errors, CPU/RAM and
  repeated-run uncertainty. Profile measured bottlenecks before optimizing.
- [ ] Demonstrate browse/search p95 <150 ms and LAN direct first decoded frame
  <2 s for the accepted workloads; establish remaining budgets from measurements.

Existing warm loopback passes and Rust-only LAN/mixed-load diagnostics do not
certify these production gates or a general Jellyfin speed advantage.

## 4. Complete deployment acceptance

- [ ] Run isolated production-host Nginx/TLS cutover, read-only media mount,
  shutdown/process cleanup, backup/fresh restore and rollback acceptance.
  Native disposable Nginx and retained-binary snapshot rollback already pass.
- [ ] Run N100 containers and GPU-in-container checks after an administrator
  provides an authorized runtime. The test account lacks a runtime and
  rootless user namespaces are blocked.
- [ ] Repeat platform image checks when relevant source changes invalidate prior
  evidence. Recorded 12 November arm64 native and amd64 emulated image smoke,
  plus native N100 amd64 binary smoke, do not certify production deployment.
- [ ] Provision a separate read-only fixture mount for NAS and deployment tests.
  Never substitute household media mounts or delete unrelated Docker data.

## 5. Deliver subsequent parity stages

Audit the complete inventory against the pinned release before claiming parity.

- [ ] Finish music artwork/lyrics/formats and real-device audio acceptance;
  extend the existing album/artist browsing, direct audio and AAC HLS slices.
  Done (20 December): artist images from the artist's own folder, and
  enhanced (word-timed) LRC lyrics (evidence in VALIDATION).
- [ ] Inventory and implement books, comics, photos, music videos and other
  supported library types with their own clients and acceptance scenarios.
  Done (21 December): photo libraries, a first slice. JPEG, PNG, WebP and GIF
  are titled by file name and shown in the web viewer, never played. Hidden
  files and folders are skipped. Cached 320-pixel thumbnails for the grid
  (21 December). EXIF (21 December): a JPEG's year taken, for the year
  filter, and thumbnails turned by its orientation. Not done: full taken
  dates and sorting by them, EXIF from PNG, WebP or HEIC, albums,
  slideshows and RAW or HEIC formats. Music video libraries (21 December): videos read
  like films, with their NFO's `<artist>` names listed and filterable; no
  albums or artist pages. Books and comics remain, blocked on a dependency
  choice (OWNER-ACTIONS: books and comics).
- [x] Offer a film's versions and extras from its folder in movie libraries
  (20 December): `Name (Year) - Label` files are versions, files in
  Trailers/Extras/Behind The Scenes and similar subfolders are extras, each
  still its own item under every access and rating check. Evidence in
  VALIDATION. Extras named by suffix (`-trailer`) also done. Not done:
  versions of TV episodes, merged progress across versions and edition
  metadata from NFO.
- [ ] Richer discovery, filtering, metadata, automated matching and provider
  failure-preservation behavior. Done (20 December): library and smart
  collection filters for watched state, the reader's own stars and newest
  first, under the same access and parental checks (evidence in
  VALIDATION). Also done: genre and year filters and a genre list, from
  NFO `<genre>`, `<year>` and `<premiered>`, a series' `tvshow.nfo` for
  its episodes, and a "(YYYY)" in the file name. Also done: studios from
  NFO `<studio>`, with a filter, a list and smart collections; and cast
  and crew from NFO `<actor>`, `<director>` and `<credits>`, shown on a
  title and as a filter. Also done (21 December): a person's local image
  from the title's `.actors` folder. Also done (21 December): person pages:
  a person's credits in the titles the reader may see, and an image from
  the most recent of them that has one. Not done: person images from
  elsewhere (providers), biographies, and automated
  matching. Versions of TV episodes: not planned, as Jellyfin offers
  multiple versions for films only (recalled, not checked against its
  documentation); edition names come from the existing `Name (Year) -
  Label` versions.
- [x] Add official ratings and per-viewer parental limits enforced across
  browse, search, series, music, lists, media and existing playback sessions
  (19 December). API, browser and query-profile evidence in VALIDATION.
- [x] Per-user star ratings, favourites and preferences, with the same
  enforcement (API, browser and visibility tests; see VALIDATION).
- [x] Shared and smart collections with the same enforcement: lists shared
  read-only with every account and smart collections from library filters,
  each run under the reader's access (API and browser tests; see
  VALIDATION). Sharing with chosen accounts done (21 December); sharing with
  account groups, which administrators keep, done (21 December).
- [x] Administrator Activity view: server sessions with a stop action, plays
  including direct play,
  playback history with bounded retention, per-account totals and the state
  of scheduled work (API and browser tests; see VALIDATION).
- [x] Administrator-set intervals for the library scan and Live TV refresh,
  applied without a restart, and play history exported as CSV (API and
  browser tests; see VALIDATION).
- [ ] Notifications (email, push, webhooks), which need an owner-chosen
  delivery channel; other reports. Done (20 December): the library scan
  and Live TV refresh can run daily at a time of day in the server's time
  zone instead of by interval (evidence in VALIDATION). Done (21
  December): schedules per library, as a library left out of scheduled
  scans and a scan of one library (evidence in VALIDATION).
- [x] Implement Live TV/IPTV tuners, XMLTV/guide ingestion and playback
  (M3U tuners, XMLTV guide, per-viewer access, live HLS sessions; local
  fixtures only, see VALIDATION).
- [ ] Validate Live TV against a real licensed IPTV source or tuner and an
  XMLTV feed (owner action), including long sessions on the N100.
- [x] Live TV channel logos fetched, checked and cached by the server, shown
  in the channel list (API and browser tests; see VALIDATION).
- [ ] Live TV: hardware-accelerated live transcoding and HDHomeRun/tuner
  discovery.
- [x] Implement DVR scheduling, conflicts, retention and recovery to a separate,
  explicitly configured recording folder (`OVL_RECORDINGS`; 20 December).
  Evidence in VALIDATION. Not done: series and keyword rules, padding,
  per-recording retention, and acceptance against a real source.
- [x] Sign-in management: each account lists its signed-in devices and signs
  one or all others out; administrators sign an account out everywhere
  (API and browser tests; see VALIDATION).
- [ ] Implement DLNA, casting, remote control, playback device management and
  synchronized playback with current authorization and interoperability tests.
- [ ] Build first-party native mobile/TV clients and complete real-device tests.
- [ ] Obtain product selection before committing to plugin-equivalent providers,
  credentials, accounts, terms or major scope choices. Candidates remain
  OpenSubtitles, intro/credit detection, watched-state scrobbling, LDAP/OIDC,
  reporting, DLNA and additional metadata providers; see PARITY.

Jellyfin API compatibility and loading existing Jellyfin plugin binaries are
excluded. Rust is the chosen backend; retain Svelte and introduce no Go builds.

## External prerequisites

[OWNER-ACTIONS](docs/OWNER-ACTIONS.md) lists each one with the smallest action
that unblocks it.

- [ ] Separate read-only N100 fixture mount and representative real media,
  including HDR content, for NAS/visual acceptance.
- [ ] Additional dedicated Docker storage or an authorized builder for fresh
  images. The 24 November cached-container check reported zero free space;
  do not delete unrelated images, volumes or caches.
- [ ] Administrator-provided isolated container runtime for N100 container/GPU runs.
- [ ] Separate LAN client and physical mobile/TV/other GPU devices as required.
- [ ] Dedicated authorized host/page-cache control for OS-cold measurements.
- [ ] Node/Playwright and dependencies on a Linux test host for Linux browsers.
- [ ] Product decisions and explicit connection/terms authorization for selected
  external integrations. Continue independent core work while these are pending.

## Completion requirements for each increment

- [ ] Add meaningful success/failure/boundary regression coverage and regenerate
  frontend types with `python3 scripts/generate-types.py` after OpenAPI changes.
- [ ] Run `make verify-local` with prerequisites from
  [LOCAL-VERIFICATION](docs/LOCAL-VERIFICATION.md). This includes npm ci/check/build,
  Rust format/Clippy/workspace tests, Python regressions, generated-type checks,
  benchmark crate checks, explicit CPU ignored media tests, browser workflows
  and disposable Nginx acceptance. Discover any additional available suites.
- [ ] Run relevant isolated N100 SSH checks with `scripts/validate_n100.py`.
  Keep CPU, physical GPU, platform and performance evidence separate.
- [ ] Obtain independent read-only adversarial review, address findings and
  obtain follow-up review of fixes as required by AGENTS.md.
- [ ] Update evidence and outstanding items. Record blocked/unrun checks and the
  minimum external action required; never treat scaffolding as acceptance.
- [ ] Keep hosted Actions disabled. Do not push, publish or dispatch workflows
  without the applicable explicit authorization. Do not push the historical
  local-only unredacted migration branch; see HANDOFF.
