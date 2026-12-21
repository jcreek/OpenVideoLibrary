# Jellyfin capability and acceptance matrix

Target: Jellyfin **v12.4**, published 26 October 2026. GitHub release and Docker
manifest were checked directly on 9 November 2026; see `jellyfin-baseline.json`.
The immutable image is pinned in `bench/jellyfin.compose.yaml`. The pinned container comparison remains unrun. Native extracted Jellyfin
and Rust diagnostics have been measured on the N100; see BENCHMARKS.md for
workload equivalence limits and remaining production acceptance.

Statuses describe the Rust application only: **verified** means the named local
automated scenario passed, **implemented** means code exists without that external
acceptance, **partial** means coverage is incomplete, **missing** means not built.
A locally verified slice does not imply parity with every Jellyfin behavior.

| Area | Rust status | Acceptance / remaining gap |
| --- | --- | --- |
| Setup, login, logout, cookies, password hashing, sessions | Verified slice | API tests: CSRF, account migration, session revocation; initial direct/audio/native-HLS expiry and bounded session-check browser regressions (`validation-browser-media-expiry.json`); external security review pending |
| Users and per-library access | Verified slice | API tests: viewer isolation, grant revocation and parental limits |
| Library scans and incremental updates | Verified slice | API tests: NFO import, existing metadata and unavailable-root preservation. Filesystem watching: local-disk tests (see VALIDATION); NAS, remote-change, nested-mount and large-tree behavior unverified |
| Movies/TV, series and seasons | Verified slice | Browse/search API tests and browser workflow; film versions and extras from folder layout (API and browser tests); extras also by name suffix (`-trailer`, by the recalled Jellyfin rule, unverified, with version names winning); merged progress missing; TV episode versions not planned (as recalled, Jellyfin offers versions for films only; unchecked) |
| Search and continue watching | Partial | FTS prefix search and per-user progress; library filters for watched state, the reader's stars, newest first, genre, studio, person and year (from NFOs, series `tvshow.nfo` and file names; also in smart collections), with genre and studio lists and a title's cast and crew, each with a local image from a `.actors` folder beside the title or up to two folders above it (a series'). Person pages (credits in the titles the reader may see, most recent first, with an image from the most recent title that has one) built. Images from providers, biographies, automated matching and full-scale acceptance pending |
| Local metadata/artwork, manual edits | Partial | NFO and edits tested; artwork routes implemented; broader corpus pending |
| Online metadata providers | Partial | Explicit TMDB match/cache implemented; provider integration and automated matching pending |
| Direct play and HTTP ranges | Verified slice | Byte-range/permissions tests and pixel-format-aware automatic negotiation; generated H.264 10-bit/4:4:4 conversion slice; generated H.264 source-profile/level direct-copy and fallback tests; explicit MPEG-TS or software fMP4 HLS is supported; opt-in generated software Constrained Baseline is supported; opt-in Level 3.1 caps dimensions and cadence; other output levels, profiles/transports, devices and LAN startup remain pending |
| Remux and audio track selection | Verified slice | Six-container/AAC/Opus/MP2/MP3/PCM generated software slice; opt-in fMP4 H.264 video copy with AAC output, sampled multi-fragment seeks and generated desktop lead-in seeking; generated AAC 5.1 to mono/stereo channel-tone slice and channel-count and optional sample-rate-ceiling negotiation; opt-in 48 kHz six-channel AC-3/E-AC-3 MPEG-TS HLS remux has single-segment decoded equality and sampled multi-segment/seek A/V coverage; optional exact source-layout and per-codec audio profile allowlists are supported; physical devices and the broader audio matrix remain open; generated AC-3/E-AC-3/DTS/TrueHD 5.1 and FLAC/PCM/Opus/AAC 7.1 stereo downmix routing, DTS 5.1 mono downmix routing, and MPEG-1/2 PS/TS, WMV/ASF, FLV, Ogg Theora, AV1 and HEVC conversion corpus (`validation-n100-media-corpus.json`) |
| Single/adaptive SDR HLS and seeking | Verified slice | Real-media master/variants and browser transcoding; generated 10-minute B-frame MP4/Matroska/MPEG-TS and 45 s-GOP seek matrix verifies decoded frame and A/V beep alignment for remux and transcode (`validation-n100-keyframe-seek.json`); sampled fMP4 CPU transcode seeks verify decoded frame and beep timing; explicitly negotiated generated fMP4 video plays before and after seeking in local Chromium, Firefox and WebKit; controlled fMP4 720p/480p switches decode within one hls.js session in three local engines; autonomous adaptation, long playback/stalls, real-media and LAN seek latency pending |
| Text and burned-in subtitles | Verified slice | Embedded text, external SRT and generated PGS/DVD/DVB/XSUB burn-in (selection, clear, frequent-keyframe seek, single/adaptive; PGS/DVD/DVB SDR/PQ-black-base and XSUB opaque SDR); original embedded-font ASS geometry/style/seek/audio slice; MP4 `mov_text` burn-in through confined extraction; extended XSUB alpha, long-file/SMB seek I/O/latency, SSA, broader fonts/effects/languages and timestamp corpus pending; DVD VOB `dvd_subtitle` burn-in uses sequential composition (correct cue timing; long-file seek cost about 23x real time on N100) |
| HDR detection and software tone mapping | Verified slice | Tagged synthetic PQ and HLG HEVC converted to BT.709; Dolby Vision and visual quality corpus pending |
| Hardware SDR decode/scale/encode | Verified slice | N100 VAAPI H.264 synthetic graph: decoded SSIM and alternate audio tested; QSV/NVENC, HEVC, broader quality and sustained acceptance pending |
| Hardware HDR tone mapping | Verified slice | Opt-in VAAPI limited-range HDR10; N100 calibrated multi-frame picture/seek/audio/API tests with isolated full driver; installed black-output driver rejected. HLG/Dolby Vision, broader visual corpus, devices and container GPU acceptance pending; see HDR.md |
| Personal, shared and smart collections and ordered playlists | Verified slice | API ordering/ownership/conflicts plus browser persistence. Lists shared read-only with every account, and smart collections from library filters (up to 200 titles), each filtered by the reader's grants, parental limits and favourites: API and three-engine browser tests. Sharing with chosen accounts (up to 50, by name) and with account groups kept by administrators (up to 20 per list; membership read at each read): API and three-engine browser tests. Smart rules beyond the library filters missing |
| Persistent playback queues | Verified slice | Atomic cursor conflicts, offline/revoked-entry preservation and restart tested on N100; twelve local Chrome/Firefox/WebKit cases passed, plus four full Chromium cases; delayed lifecycle operations covered; queue add keeps the clicked title during in-flight requests (`validation-browser-queue-repeats.json`); broader session coordination missing |
| Backup/restore and rollback | Verified slice | Live WAL snapshot preserves list expansion and revokes restored sessions; disposable native Nginx and retained-binary snapshot rollback verified, production cutover pending |
| Desktop web | Partial | Automated browser results recorded separately; accessibility and larger codec/device matrix pending |
| Mobile web | Partial | Responsive UI exists; real iOS/Android acceptance pending |
| Native mobile/TV apps | Missing | Later clients; existing Jellyfin apps are explicitly unsupported |
| Music, albums/artists, lyrics, audio queues | Partial | Music scans, bounded embedded tag display, capability-checked direct audio and AAC HLS fallback (generated fMP4 music and lyric seek verified in local Chromium, Firefox and WebKit), shared queues and sibling LRC/TXT and embedded MP3/FLAC/Ogg/M4A lyrics, local plus embedded MP3/FLAC/M4A/Ogg covers, artist images from the artist's own folder, and enhanced (word-timed) LRC. Album and disc/track browsing from bounded tag indexing. A library-scoped album artist directory with album and all-track views. Broader artwork, broader embedded lyrics and real-device audio acceptance remain open; see [Jellyfin music](https://jellyfin.org/docs/general/server/media/music/) |
| Photo libraries | Partial | JPEG/PNG/WebP/GIF indexed by file name under the usual grants, rating checks and read-only roots; cached 320-pixel FFmpeg thumbnails for the grid; a web viewer that never starts playback; a JPEG's EXIF year taken (for the year filter) and orientation (for thumbnails). No full taken dates, EXIF from other formats, albums, slideshows, RAW or HEIC |
| Music video libraries | Partial | Videos indexed and played like films; NFO `<artist>` names listed with cast and crew and usable as a person filter, under the usual grants. No album, artist pages or artist artwork |
| Books, comics and other supported libraries | Missing | Inventory per pinned release and add media-specific clients/tests |
| Live TV/IPTV and guide data | Partial | M3U tuners, XMLTV guide, per-viewer access, server-fetched channel logos and live HLS playback against local fixtures; DVR recordings (scheduled from the guide, conflicts, retention, restart recovery) to a separately configured folder; no real-source acceptance, series rules, tuner discovery or hardware live transcoding |
| DVR, scheduling, conflicts, retention | Missing | Write only to a dedicated recording destination, never read-only library mounts |
| DLNA, casting and remote control | Missing | Discovery/device interoperability and current authorization tests |
| Session/device management, synchronized playback | Partial | Signed-in devices per account with single and all-others sign-out, and administrator sign-out everywhere (API, restore and three-engine browser tests). Playback device management, remote control and synchronized playback missing |
| Parental rules, ratings and per-user preferences | Partial | Official ratings (NFO `<mpaa>` or manual) and per-viewer age limits enforced on every browse, list, media and existing-session path: API and three-engine browser tests. Per-account favourites, 1–5 star ratings and a stored preferences object follow current visibility (API and three-engine browser tests). Schedules, shared/smart collections and rating systems beyond those listed in VALIDATION missing |
| Tasks, notifications, reporting and administration | Partial | Bounded scans and structured logs. Administrator Activity view: server sessions (remux, transcode, Live TV) with a stop action, plays per account over 30 days, recent plays (90-day, 100,000-row retention) and the state of scheduled work; administrator-set intervals or daily times (server time zone) for the library scan and Live TV refresh, applied at once and kept across restarts; play history exported as CSV (API and three-engine browser tests). Notifications (email, push, webhooks; owner-chosen channel), per-library schedules and other reports missing |
| Deployment and platform packaging | Implemented | Disposable N100 native Nginx/TLS, live restore and same-binary data rollback pass; Linux amd64/ARM64 CI smoke passed at 97bc011; retained-binary snapshot rollback passed on the N100; 12 November Linux amd64/arm64 image snapshots smoke-tested locally (`validation-image-*-current.json`; amd64 under emulation); production mount/TLS pending |
| Plugin-equivalent integrations | Missing | Explicit selection required before implementation; no .NET binary loading |

## Plugin capability candidates (unselected)

| Candidate | Intended capability | Selection/acceptance requirement |
| --- | --- | --- |
| OpenSubtitles | Optional external subtitle retrieval | Provider terms, bounded requests, no writes to media mounts |
| Intro/credit detection | Skip markers and playback navigation | Corpus accuracy, background CPU budget, UI controls |
| Trakt-style scrobbling | Optional external watched-state sync | Explicit connection, retries, conflict and privacy behavior |
| LDAP/OIDC authentication | External identity integration | Identity mapping, library permissions and session revocation |
| Playback reporting | Optional history/usage reporting | Retention, authorization and overhead budget |
| First-party DLNA capability | Device discovery and streaming | Own integration; protocol/device test matrix |
| Additional metadata providers | Matching/artwork alternatives | Provider selection, attribution and failure preservation |

These are capability candidates, not promises of compatibility with plugin
binaries. Core live TV and DVR are not counted as third-party plugin parity.

## Delivery gates

1. Rust preview: existing API/data preservation plus video/list slices; no parity claim.
2. Video-complete release: HDR/audio/subtitle corpus, queues, real desktop/mobile
   browsers, N100 performance and deployment acceptance.
3. Additional media and account/discovery features with per-feature budgets.
4. Live TV/DVR, DLNA/casting and session coordination.
5. Selected integrations and native device clients.

Do not mark full parity until the release-specific inventory is complete and every
required row has scenario evidence. Re-audit this matrix when the target Jellyfin
version changes. See the [official docs](https://jellyfin.org/docs/),
[live TV docs](https://jellyfin.org/docs/general/server/live-tv/) and
[plugin catalog documentation](https://jellyfin.org/docs/general/server/plugins/).

### Player lifecycle acceptance update (2026-11-10)

Local browser coverage now includes stale probe/progress/Apply/cursor responses
and deletion of obsolete HLS sessions after switching titles. Twelve scenarios
pass across Chrome, Firefox and WebKit. This strengthens personal queue/player
correctness; multi-client session coordination and real-device acceptance remain
open. Physical N100 SDR/HDR evidence is separately recorded in
`validation-n100-player.json`, without expanding the supported hardware scope.
