# Rust preview validation — 10 November 2026

Current evidence is recorded in the dated increments below; later source-matched
artifacts supersede earlier counts without expanding their platform scope.
Source hashes and platform scope belong to each captured artifact; historical
application/prototype reports do not certify this implementation. The migration
is published on `main` through a stack of six reviewed PRs; no registry image or stable
release is published.

## Initial preview checkpoint (historical)

The following table and notes record the initial shared macOS ARM64 preview.
Later continuation checkpoints supersede their counts and unrun statuses; they
are retained to distinguish historical runs from current-source acceptance.

| Check | Result |
| --- | --- |
| Rust workspace check and optimized release build | Passed, Rust 1.99.1 |
| rustfmt and Clippy with warnings denied | Passed |
| Rust integration suite including explicitly enabled generated-media tests | 14 passed, zero ignored in that run |
| Transactional v1→v2 migration, legacy `$2a$` bcrypt, sessions and watch state | Passed |
| Future schema refusal, exclusive data-directory lock | Passed |
| SQLite admission backpressure / responsive runtime under overload | Passed |
| Authorization, CSRF, range requests, grant/session revocation and rate limits | Passed |
| Media symlink escape rejection and offline NAS record preservation | Passed |
| Incremental scans, NFO import and manual metadata preservation | Passed |
| Personal list ownership, ordering, revision conflicts and access filtering | Passed |
| Subprocess timeout, stdout limit, dropped-request cancellation and reaping | Passed |
| Live WAL backup/restore, preserved lists and restored-session revocation | Passed |
| Real FFmpeg remux, adaptive HLS, alternate audio, text subtitles and burn-in | Passed with local FFmpeg 6.0 |
| Synthetic PQ HEVC software conversion to BT.709 | Passed; not HDR visual-quality or GPU acceptance |
| Svelte/TypeScript diagnostics and production web build | Passed; zero diagnostics |
| Generated frontend contract types current | Passed |
| Python backup and query regression tests | 3 passed |
| Chrome 156.0.8078.80 household and persistent-queue workflows | Both passed |
| Firefox 159.0 household and persistent-queue workflows | Both passed |
| Playwright WebKit 27.2 household and persistent-queue workflows | Both passed |
| Separate Rust benchmark prototype check/format | Passed |
| Production authenticated API smoke benchmark | 12 trials / 3,600 requests; zero errors; warm loopback, 10k items, concurrency 1/10 |
| Rust native ARM64 Docker image build | Attempted; failed on Docker storage: `no space left on device` |
| Rust amd64 image / multi-architecture deployment / real Nginx | Unrun |
| N100 physical VAAPI SDR graph | Short synthetic quality/audio slice passed; see continuation evidence |
| Hardware HDR / sustained N100 playback / other GPUs | Unrun for Rust |
| N100 cold-cache / sustained mixed workload / pinned Jellyfin comparison | Unrun for production Rust |
| Real iOS/Android/TV devices and external security review | Pending |
| Registry or GitHub publication | Not performed |

Compact browser-version/case evidence is in `validation-browser.json`. Queue
coverage includes create/add/reorder, automatic next episode, persisted cursor
and reload. Desktop engine automation does not certify real mobile/TV devices or
every Safari release. The media tests use a small synthetic corpus and do not
establish complete audio, subtitle, HDR or container coverage.

The API smoke report `benchmarks/rust-production-local.json` includes hardware,
compiler, bundled SQLite version, source/binary hashes, errors, resource samples
and repeated-run latency variation. A shared warm development-host smoke run is
not a benchmark of Jellyfin or a stream-capacity guarantee.

Runtime GPU smoke detection and pre-publication software fallback are implemented,
and the N100 VAAPI SDR graph has a short physical test. Hardware HDR tone mapping remains
missing. Software HDR has not passed a visual-quality corpus.

The container build was stopped by the existing Docker storage limit before the
Rust image could be verified. No images/volumes were deleted to make room. Build
and packaging definitions existed; at that checkpoint GitHub CI had not run.
Later Linux CI evidence is recorded separately below.

The web build retains lazy HLS loading; its HLS chunk produces Vite's >500 kB
warning. npm reports three low-severity development dependency findings. No
zero-finding audit, full parity or stable-release certification is claimed.

## Migration continuation audit (chronological checkpoints)

The supplied preview was imported on `rust-migration`; the remote had no branches.
The initial audit re-ran formatting and the normal Rust suite (12 passed, two media
tests ignored). The cursor regression adds simultaneous-write, offline-file,
revoked-grant and restart coverage: 13 non-media tests pass on the Intel N100 over
SSH. Both explicitly enabled software-media tests also pass there with FFmpeg
6.1.1, and locally using the existing FFmpeg 6.0 tool installation. These are CPU
checks, separate from physical acceleration acceptance.

The queue client now uses a revision-checked cursor endpoint, retains hidden
entries, uses persisted positions and refuses replacement edits of a filtered
list. Nine browser cases passed (the original two plus offline-entry preservation
in each of Chrome, Firefox and Playwright WebKit). Python regressions: three
passed. Web check/build and normal Clippy passed; the lazy HLS chunk warning and
three low-severity npm findings remain.

The N100 workspace is isolated from the historical application. The Rust
tests use disposable fixtures and do not touch household media mounts;
deployment must expose media read-only. No host remount, shared cache eviction, unrelated
Docker cleanup, or household service restart was performed.

Physical acceptance is deliberately separate:

```sh
python3 scripts/validate_n100.py --host USER@HOST --key KEY --workspace /ABSOLUTE/WORKSPACE \
  --output results/n100-validation.json
OVL_ACCELERATOR=vaapi cargo test --locked --features gpu-tests --test hardware -- --ignored --nocapture
```

The short N100 VAAPI H.264 SDR decode/scale/encode fixture measured mean SSIM
0.973485 across 84 decoded frames and selected 880 Hz alternate audio. It executes
the application's graph without CPU fallback. This is synthetic SDR evidence,
not HEVC/HDR quality, sustained capacity, AMD/NVIDIA or a visual review. The first
run's zero-crossing audio assertion failed because AAC ringing distorted that
measurement; the accepted test uses dominant spectral frequency and signal RMS.
`docs/validation-n100.json` records commands, source identity, environment and
individual exit codes. Vainfo is not installed; kernel driver and package metadata
are recorded alongside the actual graph execution.

An earlier source snapshot recorded 16 passing non-media integration tests, two
passing CPU-media tests, a passing physical VAAPI graph, formatting and all-feature
Clippy. The nine browser workflows were rerun successfully after the playback
negotiation change.

The shutdown audit now drains and joins the SQLite owner, rejects retained Db
clones after shutdown and tracks password hashing. Future schema refusal preserves
database bytes and does not switch its journal mode. Browser container negotiation
no longer treats FFprobe's Matroska/WebM demuxer aliases as interchangeable.

The initial N100 warm API diagnostic completed 80 trials / 80,000 requests.
It recorded high-load errors and latency gate failures; the raw report is
`benchmarks/rust-production-n100-initial.json`. Some trials overlap acceptance builds/tests;
it must not be used as clean production acceptance. The bundled-SQLite local
profile `benchmarks/rust-sql-local-initial.json` identifies a full-library sort in
unfiltered browse, motivating an order-preserving title-index change. A bounded census now selects the index for broad, unfiltered search while sparse
searches retain their selective plan. Correlated FTS was profiled and rejected.

Docker's existing VM filesystem was inspected through a read-only container:
16 GiB total, 100% used, zero free. No pruning was performed. CI now builds and
runs disposable image acceptance for both Linux architectures, retaining result
artifacts. Those jobs are not yet evidence of passing builds or deployment.

The expanded local CPU corpus now passes MP4/AAC, Matroska/AAC, WebM/Opus,
MPEG-TS/MP2, AVI/MP3 and MOV/PCM negotiation, decoded test-pattern pixels and audio
RMS checks. The synthetic software HDR test now exercises both PQ and HLG inputs
and verifies BT.709 output tags. This does not establish HDR visual fidelity,
Dolby Vision, surround passthrough, bitmap subtitles or font coverage.

A real cached ARM64 Nginx 1.30.5 container passed TLS, secure cookies, CSRF,
byte-range/content-range, request-size limits, live WAL backup/fresh restore,
restored-session revocation, queue preservation and clean Rust SIGTERM checks.
`scripts/test_nginx.py` reproduces the disposable drill; `validation-nginx.json`
records evidence. The backend for the local run is macOS Rust; this is not Linux
image or production-host deployment certification. Nginx startup initially failed
because fastcgi/uwsgi/scgi temporary paths used the read-only root; all temporary
paths are now explicitly on the bounded tmpfs. CI runs the same drill on Linux.

Stopping a session now cancels its owned work even when the source disappears or
permissions are lost; the API still returns 404 when current access is absent.
Segment waits also require the session's original library on every check.

A later expanded N100 CPU run exposed a session idle-expiry failure while an
actively authorized request waited for its playlist during concurrent diagnostic
load. This is recorded as a failure, not a pass. Segment waits now refresh their
activity timestamp; a clean N100 rerun is still required for that source. The
normal local suite passes 17 tests; three explicit CPU-media tests pass locally.

An isolated rootless-runtime check on N100 found no container daemon or uidmap
helper, and `unshare -Ur true` failed with `Operation not permitted`. No namespace
policy, OS package, service or shared mount configuration was changed. Pinned
Jellyfin image and Linux deployment acceptance need an authorized container
runtime or another isolated equivalent environment.

The VAAPI HDR10 feasibility probe succeeded on N100 using mastering-display/CLL
metadata and hardware decode, `tonemap_vaapi`, scale and H.264 encode, followed by
software decode of the result. `validation-n100-hdr-probe.json` records the probe.
The server still uses software HDR: the probe does not establish visual quality,
HLG/Dolby Vision handling or a tested production HDR negotiation/fallback path.

Direct/range/artwork/HLS response bodies now end on server cancellation, so a
stalled media peer cannot retain the response for the rest of a movie during
shutdown. The local regression holds an unread direct response across shutdown
and verifies that it ends within one second.

The clean N100 rerun after the active-wait fix passed all recorded checks, including
three CPU-media tests. The earlier concurrent failure remains in
`validation-n100-concurrent-failure.json`; it has not been erased or relabeled.
A subsequent local storage audit rejects symlinked database/cache/workspace roots
before SQLite or startup cleanup runs, separates library paths from application
data, and confines cached artwork to its owned directory. Those newest guards
still require the next source-specific N100 validation after the API profile ends.

Real TCP SIGTERM regression coverage now holds both an incomplete request body and
an unread 64MiB sparse direct-media response. The listener cancels blocked socket
reads/writes while preserving actual client addresses for login rate limiting.
Both cases exit cleanly within the five-second test deadline; response-body-only
cancellation is not treated as sufficient proof of stalled-peer shutdown.

The latest local stabilization snapshot passes 21 API integration tests plus the
real-socket shutdown test (two peer-stall scenarios). Three explicit CPU-media
tests, all-feature Clippy, web install/check/build and nine desktop browser cases
also pass. The newest storage/transport changes are newer than the last captured
N100 validation artifact; they are not silently attributed to that earlier run.

The latest real Nginx/TLS restore drill also passes against the cancellation-aware
server, recorded by binary hash. Docker's cached tag/manifest lookup failed, so
the rerun used the exact already-cached native Nginx image ID; no image pull,
prune or unrelated data deletion was used to obtain that result.

## Bounded search cache increment

The current local source passes web install/check/build, format, all-target/all-
feature Clippy, 23 normal API tests plus the real-socket shutdown test, all three
explicit CPU-media tests, three Python regression tests, contract regeneration,
the separate benchmark crate check/format and nine Chrome/Firefox/WebKit cases.
The real cached Nginx/TLS backup/restore drill also passes, with the binary hash
in `validation-nginx.json`. The first local CPU-media invocation failed because
FFmpeg was absent from PATH; rerunning with the existing ffmpeg-static and
ffprobe-static binaries passed. It was an environment failure, not a skipped test.

New coverage checks live progress/grant changes, metadata invalidation, external
writes against populated cache membership, eight-term eviction, genuine SQLite
page-quota failure, and complete tail results beyond the 100,000-match cache cap.
Independent read-only adversarial review found two coverage gaps and a cross-PR
CI cancellation issue; all three were fixed and the reviewer confirmed no
remaining blocking finding in this increment's scope. This is not a full external
security review of the product.

`validation-n100.json` captures a complete SSH Linux validation of the current
cache implementation including both added review regressions: 23 normal API
tests, shutdown, format/Clippy, three CPU-media tests and the physical VAAPI SDR
test pass. The earlier 22-test cache snapshot was superseded after performance
measurement finished. Software PQ/HLG success is separate from
physical SDR evidence; hardware HDR acceptance remains missing.

GitHub run 42647295810 at source `e76268b` passed Linux verification and amd64
container smoke acceptance (`validation-linux-amd64-initial.json`). Its emulated ARM64
job was still live at that observation and was later cancelled as superseded.
A subsequent workflow revision removes
duplicate branch-push/PR runs, retains main push and manual execution, groups
supersession by PR number, bounds job runtime and uses native ARM runners.
That revised workflow has passed actionlint and launched as run 42651686557;
all native image and verification jobs subsequently passed.

The cache's N100 diagnostic completed all 80 trials/80,000 requests with zero
errors through concurrency 50 and 7,523 HTTP 503s at concurrency 100. The harness
exited nonzero as required. At 100k, search p95 median is 7.36 ms at concurrency
10 and 36.92 ms at concurrency 50 (worst per-run 42.10 ms). See
`benchmarks/rust-production-n100-cached.json` and `BENCHMARKS.md` for per-run
uncertainty, resources, source identities and limits. This does not complete
cold-cache, LAN, mixed-load, playback or pinned-Jellyfin acceptance.

The native amd64 and ARM64 image jobs in run 42651686557 subsequently both passed
at source `97bc011`. `validation-linux-amd64.json` and
`validation-linux-arm64.json` retain image IDs, architectures, source/run
provenance and API/range/read-only-mount/grant/queue/SIGTERM checks. This resolves
the multi-architecture build/smoke gap without deleting Docker data. It does not
validate production-host Nginx, rollback to the prior application or physical GPU
behavior inside those images. The separate verification job also passed,
including Linux browser/software-media checks and the disposable Nginx/TLS
backup/restore drill; `validation-nginx-linux.json` retains its artifact with
source provenance. It remains an isolated CI drill, not the N100 deployment.

## Guarded VAAPI HDR10 increment

The current source passes local web install/check/build, format, all-target/all-
feature Clippy, 24 normal API tests plus the real-socket shutdown test, three
original CPU-media tests and the new CPU-only simulated-HDR-fault test, three
Python regressions, contract regeneration, benchmark-crate check/format, nine
Chrome/Firefox/WebKit cases and the disposable real Nginx/TLS restore drill.
The latter records its binary hash in `validation-nginx.json`. The existing
three low-severity development dependency findings and HLS bundle-size warning
remain; no clean dependency audit is claimed.

`validation-n100-hdr-full-driver.json` records the final-source SSH N100 run:
format, Clippy, 24 normal API tests, socket shutdown, all four explicit CPU-media
checks, physical SDR and physical HDR pass. Physical checks explicitly select the
isolated full Intel driver; its path and SHA-256 are recorded. The HDR test checks
actual PQ luminance/color tiles, first/middle/final frames, two output sizes,
seeking, alternate audio, BT.709 tags, the runtime picture guard and authenticated
playback. The API session records VAAPI rather than CPU fallback.

`validation-n100-hdr-driver-rejection.json` separately passes the negative physical
check against the installed free Intel media driver. `validation-n100-hdr-graphs.json`
records seven successful encodes with black decoded output under that driver;
`validation-n100-hdr-full-driver-graphs.json` records the same graphs with distinct
luminance values using the isolated full driver. The initial metadata-guard failure
is retained in `validation-n100-hdr-first.json`. An earlier exit/decode-only HDR
feasibility probe is insufficient acceptance and is superseded by these picture
checks. No system driver, service, namespace policy or shared mount was changed.

Runtime HDR remains opt-in, requires successful frame-side metadata inspection
and known color/range properties, and rejects silent-black drivers. CPU override
and subtitle software conversion remain intact. New real HTTP fault coverage
checks forced CPU, probe rejection, hardware failure before master publication,
no CPU replacement after publication, and cancellation during probe initialization.
DELETE must reap the child/remove the workspace within the test deadline while
the server is still alive; a separate SIGTERM case verifies shutdown cleanup.

Independent adversarial review identified missing range/frame-probe guards,
first-frame-only checks and fallback/cancellation coverage gaps. The implementation
and regressions address them, including a follow-up correction preventing SIGTERM
from masking ineffective DELETE cancellation. This scoped review is not a complete
external product security audit.

See `HDR.md` for exact admission rules, driver provenance and reproducible commands.
The calibrated synthetic slice does not establish real-film perceptual quality,
HLG hardware, Dolby Vision, other physical GPUs, real displays, sustained HDR
performance or GPU-in-container deployment. Existing native Linux image and Linux
Nginx artifacts still apply to their recorded earlier source; current-source CI
has not yet run at this checkpoint. The full parity roadmap remains incomplete.

## Local-only verification policy — 10 November 2026

Hosted workflow 412257201 is disabled by user direction, and automatic push/PR
triggers have been removed. No run was active when disabled. `make verify-local`
preserves the verification inventory without hosted execution or image pulls;
physical N100 and image checks remain separate. See `LOCAL-VERIFICATION.md`.
The workflow syntax passes actionlint, the local script passes `bash -n`, and an
independent read-only review found no issue in this configuration change.

The last hosted run, 42657120330 at `9572feb`, passed native amd64/ARM64 image
checks but failed the Chromium persistent-queue case; eight browser cases passed.
The Linux Nginx step was therefore unrun. This failure is preserved and remains
under local investigation. The earlier macOS browser pass does not override it.
Local Docker storage and N100 container-runtime constraints still block fresh
local multi-architecture image acceptance. No unrelated data was deleted and no
hosted replacement run will be started without explicit authorization.

## Playback lifecycle continuation — 2026-11-10

Generation guards now prevent stale probe, progress, close, Apply and queue-cursor
continuations from replacing newer player intent. Late playback POST responses
remain observable and their obsolete server sessions are deleted before another
creation proceeds. Completed cleanup chains discard historical result arrays.
The browser harness drains stdout/stderr into a bounded 64 KiB tail and attaches
it on failure.

Local evidence: npm ci/check/build, Rust format, Clippy (including all features),
24 API tests plus socket shutdown, three Python regressions, generated-contract
consistency, benchmark crate check/format and four CPU media/fault tests passed.
The final frontend was checked/built again after review fixes. All twelve browser
scenarios passed across installed Chrome, Firefox and Playwright WebKit, including
delayed probe, close-save, Apply-save, queue cursor and late HLS-session cleanup.
Earlier attempts exposed a WATCHED-badge selector defect and unsafe in-flight
route teardown in the new test; both were corrected before this passing run.
The original Linux Chromium failure remains historical evidence, not a claimed
Linux rerun. Hosted Actions remain disabled.

`validation-n100-player.json` records all eight checks passing over SSH in an
isolated workspace: environment, driver identity, format, Clippy, integration,
software media, physical SDR and physical HDR. Physical checks use the existing
process-local full Intel driver; they are distinct from CPU media tests and do
not establish production stream capacity. `validation-nginx-player.json` records
a passing cached ARM64 Nginx TLS/range/CSRF/backup/restore/shutdown drill against
the local macOS Rust binary. It is not Linux production deployment acceptance.

Independent read-only adversarial review found and verified fixes for delayed
queue intent, delayed Apply saves and retained cleanup history; no scoped blocking
finding remains. Fresh local images remain blocked by Docker storage. No
unrelated data was deleted; no hosted run was dispatched. Broader platform,
real-device, LAN/cold/mixed-load, pinned-Jellyfin and parity requirements remain
open as documented in STATUS/PARITY.

The optional macOS bundled Chromium headless-shell attempt failed all four cases
because its cached bundle cannot find `icudtl.dat` and its GPU process aborts.
This is not a passing browser result; installed Chrome's four cases pass. The full
bundled Chromium then passed all four scenarios (13.6 seconds); Linux Chromium
remains unrun. The headless-shell failure is retained as a separate environment
defect, not waived or relabelled.

Final end-to-end confirmation: `make verify-local` exited zero using the installed
full Chromium channel, Firefox, WebKit, FFmpeg/FFprobe and cached Nginx image
`b972f831f200`. All twelve browser scenarios passed in 37.3 seconds. The explicit
environment was `PLAYWRIGHT_CHROMIUM_CHANNEL=chromium`,
`PLAYWRIGHT_BROWSERS_PATH=<browser-cache>`,
`OVL_NGINX_IMAGE=b972f831f200`, with local FFmpeg/FFprobe tools on PATH.
`validation-browser-player.json` preserves the terminal browser report.

## Pixel-format negotiation continuation — 2026-11-10

Automatic playback now checks source pixel format as well as codec. The optional
OpenAPI `Capabilities.video_pixel_formats` map permits explicit per-codec native
client reports. Absent reports retain a conservative 8-bit 4:2:0 baseline; empty
allowlists reject copying and unknown source pixel formats require conversion.
Manual modes remain overrides. The generated frontend contract and Svelte
capability reports were updated together; see `PLAYBACK.md`.

The expanded generated software corpus has eight cases across six containers,
including actual H.264 `yuv420p10le` and `yuv444p` sources. Conservative automatic
requests convert these to H.264 `yuv420p`. Tests probe that output, compare decoded
source/output RGB (mean absolute byte error <12), and retain decoded audio checks.
Unit regressions cover old request payloads, legacy `CanPlayMP4`, unknown formats,
empty per-codec lists and explicit native-client formats for direct/remux. This
is a synthetic quality slice, not a full profile/level/real-device certification.

The full local `make verify-local` command exited zero: npm ci/check/build; Rust
format and Clippy including all features; 25 API tests and socket shutdown; three
Python regressions; generated-type consistency; benchmark crate check/format;
four explicitly run CPU media/fault tests; twelve full Chromium/Firefox/WebKit
scenarios (37.4 seconds, no failures/skips/retries); cached ARM64 Nginx TLS/range/
CSRF/backup/restore/shutdown acceptance against the local macOS binary. Browser
and Nginx reports are `validation-browser-pixel-formats.json` and
`validation-nginx-pixel-formats.json`. This does not rerun Linux images, Linux
Chromium, real mobile devices, production deployment or performance acceptance.
The cached headless-shell defect from the previous slice remains separate.

Independent read-only review requested probing the converted output format; that
regression was added and passed, with no remaining scoped blocking findings.
Hosted Actions remain disabled. Publishing remains subject to the pending user
approval; no remote push or PR edit was retried.

`validation-n100-pixel-formats.json` is terminal with all eight SSH checks passing:
environment/driver identity, format, Clippy, integration, software media, physical
SDR and physical HDR. The current source hash is recorded in the artifact. The
positive physical tests use the existing process-local full Intel driver and do
not change the system driver or services. The separate negative system-driver
check is recorded in `validation-n100-pixel-driver-rejection.json`; its result
must be read independently from positive GPU acceptance. These checks do not
certify sustained stream capacity, other GPUs, GPU containers or full HDR quality.

## Bitmap subtitle continuation — 2026-11-10

The previous burn-in graph passed all codecs to a text filter. Running that graph
on the original generated PGS fixture fails with FFmpeg's “Only text based
subtitles are currently supported”. Bitmap codec routing now composes the decoded
subtitle once before adaptive scaling, with two complex-filter threads. HDR base
video receives software SDR tone mapping before bitmap composition. Existing
process admission, cancellation/reaping, workspace quotas and permission checks
remain in force; selected subtitles still use CPU encoding.

The new explicitly ignored software test generates original two-track PGS
display sets, then tests sixteen sessions across SDR and tagged PQ black-base
HEVC, single/adaptive output and starts at 0, 1.5 and 3.5 seconds. Decoded pixels
verify opaque and half-transparent cues, wrong-track absence and explicit cue
clearing in 720p/480p outputs. Audio power, BT.709/yuv420p output for the HDR slice,
invalid-track rejection without session allocation and DELETE cleanup are checked.
This is PGS acceptance for a generated slice, not DVD/DVB/XSUB/font/style or broad
HDR quality acceptance. The frame sampler decodes forward using output-side
FFmpeg seeking; input-side HLS seeking was found to shift sampled timestamps.

Final local `make verify-local` exited zero: npm ci/check/build; Rust format and
Clippy including all features; 25 API tests plus socket shutdown; three Python
regressions; generated-contract consistency; benchmark crate check/format; five
explicit CPU media/fault tests; twelve full Chromium/Firefox/WebKit scenarios
(37.4 seconds, no failures/skips/retries); cached ARM64 Nginx TLS/range/CSRF/backup/
restore/shutdown drill against the local macOS binary. Browser/Nginx reports are
`validation-browser-bitmap.json` and `validation-nginx-bitmap.json`.

An initial full run failed Clippy on fixed-size audio chunk iteration in the new
test. It was corrected to the pinned toolchain's array-chunk API. The terminal
initial SSH snapshot is retained as `validation-n100-bitmap-initial.json`; its
Clippy check failed even though its other checks passed. It is not acceptance
of the final source. The corrected source is validated separately.

Independent read-only adversarial review requested distinguishing unverified
bitmap codecs and the combined HDR branch. Documentation retains the codec
limits, and the PQ black-base plus subtitle test was added. Alpha and single-
rendition coverage also pass. No scoped blocking review findings remain.
Hosted Actions remain disabled; no remote publication was retried. Linux images,
Linux Chromium, real devices, production deployment, sustained/cold/mixed/LAN
performance and broader parity still require their recorded remaining evidence.

The corrected `validation-n100-bitmap.json` is terminal: all eight SSH checks
passed, including format/Clippy, integration, software media and separate physical
VAAPI SDR/HDR tests using the existing isolated full Intel driver. Its recorded
Rust source hash matches the final checkout. This does not establish physical
GPU bitmap rendering; subtitle composition/encoding remains the software path.
The physical tests revalidate the existing independent SDR/HDR pipeline.

The separate current-source system-driver rejection also passed; see
`validation-n100-bitmap-driver-rejection.json`. No driver was installed or changed.

## Styled text subtitle continuation — 2026-11-10

The new generated ASS regression reproduced missing cues when starting playback
at 1.5 seconds. Restoring the requested seek around rendering fixed zero-based
sources; an additional real Matroska fixture with a five-second timestamp origin
then reproduced missing cues at playback start zero. The final fix restores both
the source origin and rounded input seek only around text rendering, then removes
that offset before encoding. The additive OpenAPI-owned probe field
`format.start_time` preserves the raw origin; generated frontend types and actual
probe endpoint assertions were updated. Raw duration semantics are unchanged.

Twelve generated software sessions cover two source origins, two ASS tracks and
starts before/during/after a 1–3 second cue. An original 1,240-byte font renders
red bars with a deliberately empty center; a fontless control must not match.
Decoded RGB verifies font geometry, styling, position, selection and cue clearing.
A gated audio tone verifies the corresponding audible/silent intervals after
seeking. The saved font regenerates byte-identically with fontTools 4.60.2; no
system font is copied/installed and no generator dependency is needed by the
server or test runner. This is one static ASS/font/style slice, not universal
SSA/font/language/effect/VFR/delayed-track/discontinuous-timestamp acceptance.

The Svelte client offers text tracks as browser text or burn-in, with an ASS/SSA
styling-preservation label. The browser fixture includes a real embedded text
track; its workflow selects manual direct mode, then burn-in, and verifies a
transcode request with the selected subtitle plus decoded media readiness.
This browser scenario is not claimed as a complete ASS visual device matrix.

Final local `make verify-local` exited zero: npm ci/check/build; Rust format and
Clippy including all features; 25 API tests plus socket shutdown; three Python
regressions; generated-contract consistency; benchmark crate check/format; six
explicit CPU media/fault tests; twelve full Chromium/Firefox/WebKit scenarios
(38.8 seconds, no failures/skips/retries); cached ARM64 Nginx TLS/range/CSRF/backup/
restore/shutdown drill against the local macOS binary. Reports are
`validation-browser-styled.json` and `validation-nginx-styled.json`.

Independent read-only review found no scoped blocking findings and highlighted
nonzero origins and broader timestamp cases. The origin counterexample was
implemented and fixed; the other limits remain explicit in `PLAYBACK.md`.
Linux images/Linux Chromium, real devices, deployment, full performance and
broader parity remain open. Hosted Actions remain disabled; no publication was
retried while approval is pending.

`validation-n100-styled.json` is terminal with all eight checks passing: environment/
driver identity, format, Clippy, integration, software media and separate physical
VAAPI SDR/HDR. Its source hash matches the checkout, including the saved font
fixture. `validation-n100-styled-driver-rejection.json` separately records a
passing system-driver rejection. The isolated full driver is used only for the
positive physical tests; no system driver or service was changed. These GPU
checks do not claim hardware subtitle rendering or production stream capacity.

## Expanded bitmap corpus and keyframe seek regression (2026-11-10)

The current native generated PGS/DVD/DVB/XSUB test exercises 70 application
playback sessions inside one ignored API test. Frequent source keyframes first
reproduced a lost active cue after seeking; native controls also exposed XSUB
stale-overlay behavior and divergent MPEG-TS input origins. Indexed Matroska/AVI
now prerolls subtitles independently; MPEG-TS retains sequential decode-and-trim.
Native alpha/timing controls, decoded output pixels/audio, cue clearing, two
tracks, single/adaptive outputs and session cleanup pass. PQ black-base covers
PGS/DVD/DVB; XSUB is SDR/opaque DXSB-style only. Extended alpha, real-language
coverage and long-file/SMB seek I/O/latency remain unaccepted.

`make verify-local` exited zero with npm ci/check/build, workspace fmt/Clippy/tests,
all-features Clippy, generated-type consistency and benchmark-crate checks;
25 ordinary API tests and the socket shutdown test; six explicitly ignored CPU
media/failure tests; five Python regressions; 12 browser scenarios across
Chromium/Firefox/WebKit (38.7 seconds); and cached real Nginx TLS/range/CSRF/queue/
backup/restore/shutdown acceptance. Browser and Nginx results are retained in
`validation-browser-bitmap-expanded.json` and
`validation-nginx-bitmap-expanded.json`. Software is distinct from GPU acceptance.

`validation-n100-bitmap-expanded.json` is terminal with eight successful SSH
checks: environment, isolated driver override, formatting, Clippy, integration,
software media, physical SDR and physical HDR. Its source hash matches the
current crates snapshot. The separate installed-driver negative guard also
passes in `validation-n100-bitmap-expanded-driver-rejection.json`; no system
driver was changed. These results do not certify production concurrency, LAN
first-frame latency, SMB seeking, native clients or full Jellyfin parity.

The diagnostic subprocess runner additionally has timeout and output-limit
regressions verifying killed children are reaped. See `BENCHMARKS.md` for the
bounded synthetic seek profile and its limitations. Hosted Actions remain
manual-only; these checks used local hardware and SSH, not Actions minutes.

## Audio channel negotiation (2026-11-11)

Automatic direct playback now checks the selected audio stream's channel count.
The generated AAC 5.1 regression exercises six sessions, including mono and
stereo downmix, alternate audio, seeked conversion and explicit six-channel
direct selection. Decoded tones verify routing, center and surround
contributions, track isolation and absence of clipping. This does not certify
surround passthrough or physical device decoding.

Local verification passed: 27 ordinary API tests, socket shutdown, seven
explicit CPU media and failure tests, 12 browser scenarios and disposable
Nginx acceptance. The Python suite passed all seven tests after independent
review corrected the OpenAPI 3.1 integer/null declaration and type generator.
Generated types were regenerated and checked for byte consistency.
See `validation-audio-channels-local.json`, `validation-browser-audio-channels.json`
and `validation-nginx-audio-channels.json`.

All eight checks in `validation-n100-audio-channels.json` passed over SSH and
its source hash matches the Rust checkout. CPU media and physical VAAPI SDR/HDR
are separate checks. This run did not repeat the installed-driver negative
test, production benchmarks, multi-architecture builds or real-device acceptance.
No hosted Actions minutes were used.

## Automatic fallback capability checks (2026-11-11)

A generated H.264/AAC fixture verifies that an incompatible automatic
fallback returns HTTP 422 without allocating a session. The regression checks
clients that omit H.264 or AAC support and clients that explicitly reject all
H.264 pixel formats. Existing successful direct and conversion cases still
pass. Independent review confirmed the distinction between remuxed source
formats and encoded output, and the scope of the AAC check.

`make verify-local` passed: frontend checks/build, Rust formatting/Clippy,
27 ordinary API tests plus socket shutdown, seven explicit CPU media/failure
tests, seven Python tests, type consistency, benchmark-crate checks,
12 Chromium/Firefox/WebKit scenarios and disposable real Nginx acceptance.
Browser and proxy evidence is in `validation-browser-fallback.json` and
`validation-nginx-fallback.json`. No hosted Actions ran.

All eight source-matched checks in `validation-n100-fallback.json` passed
over SSH, including separate CPU media and physical VAAPI SDR/HDR runs.
Installed-driver rejection, production benchmarks, multi-architecture images
and real-device acceptance were not rerun for this increment.

## Embedded artwork and video stream selection (2026-11-11)

Generated MP4 tests confirm audio with attached artwork alone returns 422
without creating a video session. A mixed MP4 remuxes the 320×180 H.264 movie,
with the cover excluded. MP4 may expose cover art after the movie, so a separate
probe-metadata regression checks artwork and thumbnails before the movie and
asserts the absolute video mapping. Independent review found no blockers and
confirmed that the mixed MP4 does not independently exercise cover-first HDR
enrichment or bitmap mapping.

Local `make verify-local` passed: frontend build/check, formatting and Clippy,
28 ordinary API tests and socket shutdown, eight explicit CPU media/failure
tests, seven Python tests, generated types and benchmark-crate checks, 12
browser scenarios and disposable Nginx acceptance. The browser and proxy
artifacts are `validation-browser-artwork.json` and
`validation-nginx-artwork.json`. No hosted Actions ran.

All eight source-matched SSH checks passed on N100; see
`validation-n100-artwork.json`. The report separates software media from
physical VAAPI SDR/HDR. The installed-driver negative test, production
benchmarks, multi-architecture images and real-device checks were not rerun.

## Process-cold browse and search diagnostic (2026-11-11)

The benchmark harness now times and validates the first authenticated query
after a clean restart. A local smoke run completed six disposable restarts;
six first queries and 12 follow-up requests passed. Follow-up independent
review confirmed comparable pre-load query counts, child-liveness checks and
preservation of a failed first query in an incomplete report.

N100 release build and benchmark completed over SSH with source and harness
hashes verified: 20 first queries and 2,000 follow-up requests, zero errors.
See `BENCHMARKS.md` for measurements and limits. Rust source was unchanged
from the eight-check N100 artwork acceptance. Full `make verify-local`
passed again, including 28 API tests plus socket shutdown, eight explicit CPU
media/failure tests, seven Python tests, frontend checks, generated types,
12 browser scenarios and disposable Nginx. No GitHub Actions ran.

## Timed N100 saturation diagnostic (2026-11-11)

Timed load now retains the authenticated page/result checks, bounds request
count and drains outstanding work. Six local timed smoke trials completed
without errors; a separate cap smoke verified six cap hits and exit status 1
with no HTTP errors. Independent review found no blockers. Full
`make verify-local` passed, including frontend, Rust, Python, contract,
CPU media, 12 browser scenarios and disposable Nginx. No Actions ran.

The N100 timed matrix ran over SSH with the same source and release binary as
the process-cold run. All 20 trials completed with no cap hits; the expected
nonzero exit records 374,886 overload responses at 100 clients. At 50 clients
all 338,360 requests succeeded across the 100k browse/search trials. See
`BENCHMARKS.md` for latency, resource and scope limits. Rust code is unchanged
from the eight-check N100 artwork acceptance; the timed run did not rerun
physical GPU tests or certify LAN, SMB, mixed load or the pinned baseline.

## Browser decoded-frame diagnostic over LAN (2026-11-11)

The initial synthetic browser page failed to fetch and produced no timing
samples. Independent review also identified administrator token exposure as
a blocker. The accepted harness uses a real N100 page, revokes the bootstrap
admin session on loopback and verifies that the fixture viewer receives 403
on an admin route before binding to the LAN. Follow-up review found no
remaining blockers.

The accepted run verified five decoded red startup frames and five blue
seek frames, actual HTTP 206 fixture responses from the expected direct peer,
and a clean N100 shutdown. SSH controlled the worker; it did not carry the
browser media. The artifact's source and release binary match prior N100
acceptance and its script hashes match the harness. No worker temp directories
remained. See `BENCHMARKS.md` for timing and the buffered-seek/local-storage
limitations. Rust code and the prior physical GPU evidence are unchanged.
Full local verification passed again, including frontend, Rust, Python,
CPU media, generated types, 12 browser scenarios and disposable Nginx.
No GitHub Actions ran.

## Unbuffered LAN seek diagnostic (2026-11-11)

The LAN harness now has a bounded padded fixture and a far seek. All five
unbuffered trials fetched a new same-peer HTTP 206 whose returned range spans
the FFprobe-identified target keyframe. The recorded response start precedes
the decoded blue frame callback in each trial. Follow-up independent review
confirmed the timing and scope; this measures local-storage LAN seeking.
All five default short-fixture regressions also passed and both disposable
N100 servers shut down cleanly. The Rust source and binary are unchanged;
GPU, SMB and sustained streaming were not rerun. See `BENCHMARKS.md`.

`make verify-local` passed again: frontend/Rust checks, API and socket tests,
explicit CPU media/failure tests, seven Python tests, type consistency,
benchmark-crate checks, 12 browser scenarios and disposable Nginx.
No hosted Actions ran.

## Concurrent browser playback over LAN (2026-11-11)

N100 SSH-controlled tests passed five two-player cohorts each for direct,
remux and CPU transcode, with byte-identical generated local-storage media.
All 30 player windows verified decoded output and progress; minimum overlap
was 19.90 seconds and there were no browser waiting events or gaps over
250 ms. Core and FFmpeg resource samples are separate. Independent review
confirmed the results and scope. The HLS runs used two live FFmpeg workers
at sampled peaks; the playback windows do not imply continuous encoding.
See `BENCHMARKS.md` and the three sustained-run artifacts.

Both prior LAN seek variants passed five regression trials with the updated
worker. Full `make verify-local` passed: frontend, Rust, API/socket,
explicit CPU media/failure tests, Python, generated types, benchmark-crate
checks, 12 browser scenarios and disposable Nginx. Rust source and N100
binary are unchanged. Physical GPU, long soak, mixed scanning, SMB and
Jellyfin-relative acceptance remain separate. No hosted Actions ran.

## Mixed scan and playback over LAN (2026-11-11)

Review caught that the proposed two-second schedule was below the server's
60-second minimum. The preliminary run was stopped; its results were not used.
The corrected harness aligns cohorts with supported scheduled ticks, brackets
actual scan completions over SSH and verifies the API window falls inside
both decoded playback windows. It keeps admin authentication on loopback.

Five scan and five idle N100 cohorts completed with identical fixture and
release binary. All 2,000 authenticated API requests passed their page
checks, and all 20 player windows decoded with at least 19.92 seconds of
overlap. There was one observed completion per scan cohort, none per idle
cohort, and both workers shut down cleanly. Waiting events and repeated-run
variation remain in the artifacts; see `BENCHMARKS.md`. Independent review
confirmed the counts and limits. The test covers paced LAN load and an
unchanged-file rescan on local storage; no SMB, cold, saturation or
Jellyfin comparison is claimed.

Buffered and unbuffered SSH regressions each passed five trials. Full
`make verify-local` passed, including frontend, Rust, CPU media, Python,
generated types, 12 browser scenarios and disposable Nginx. Rust source
and physical GPU evidence are unchanged. No GitHub Actions ran.

## Native N100 Nginx and snapshot rollback (2026-11-11)

The N100 has no Docker/Podman/nerdctl runtime and user namespace creation
failed. Docker Desktop's separate VM remains at 16 GiB used, zero free.
No unrelated Docker objects were deleted. No household media mount was
used or altered. Current multi-architecture image, in-container GPU,
production TLS/mount and retained-binary rollback acceptance remain open.
See `ROLLOUT.md` for reproducible commands and prerequisites.

An unprivileged Nginx 1.24.0 Ubuntu package was downloaded and extracted
in the N100 test workspace over SSH; its package hash matched the APT index.
The native drill binds Nginx and Rust to loopback and renders the repository's
Nginx locations with temporary TLS and ports. It passed trusted TLS cookies,
CSRF, range bytes, proxy-origin 413/429, live WAL backup and session revocation.
After editing the restored queue, a second restore rolled it back to the
saved cursor. All three Rust processes and the native Nginx master exited
cleanly and the proxy listener closed. This is data rollback with the same
binary and a read-only fixture file, not a binary downgrade or mount test.

`validation-nginx-n100-native.json` retains package, binary, source, config
and harness identities. The cached Docker Desktop proxy passed the updated
drill with the Rust backend also restricted to loopback; see
`validation-nginx-cached-loopback.json`. The Linux cached Docker host-network
branch was not run. Independent review found no remaining blockers for the
tested scopes. Full `make verify-local` passed, including 12 browser scenarios,
CPU media, Rust/frontend checks, Python and generated types. Rust source
and physical GPU evidence are unchanged. No hosted Actions ran.

## Music direct playback preview (2026-11-11)

A generated six-format API test verifies music-only extension scanning,
episode-like track names staying out of TV series, bounded tag display,
grant revocation, correct byte ranges and no conversion allocation.
Container and audio-stream custom tags are excluded from the audio-only
probe response. Review caught raw stream tags, and the generated test caught the legacy
library-kind constraint; the final code clears the raw audio-only tags and records
music classification in an additive table with a transactional create.

Full local verification passed: 28 API tests plus socket shutdown, nine
explicit CPU media/failure tests, seven Python tests, frontend/Rust checks,
type consistency, benchmark-crate checks, 15 browser scenarios and cached
Nginx. Chromium, Firefox and WebKit each exercised actual MP3 playback,
embedded tag display and automatic music queue advancement. The six-format
API test does not certify every codec in each browser. A separate live
backup/restore smoke preserved music classification, the track queue and
password login; the old session was rejected. See
`validation-browser-music.json` and `validation-nginx-music.json`.

All eight source-matched N100 checks passed over SSH, including separate
software media and physical VAAPI SDR/HDR checks; see
`validation-n100-music.json`. Installed-driver rejection, current container
images, production benchmarks and native devices were not rerun. Music
conversion, album/artist grouping and lyrics remain open. No hosted Actions ran.

## Local music lyrics (2026-11-11)

The music endpoint reads local LRC/TXT and returns bounded timed or plain
lines. The API regression covers repeated timestamps and ordering, UTF-8 BOM,
plain-text fallback, sidecar symlinks, a replaced library-root symlink,
oversized input/expanded text, line limits and revoked grants. Review found
that timed-out filesystem work could outlive its permit and that a replaced
root could redirect a canonicalized read. The final worker holds its lease
until it exits and traverses the registered path with no-follow directory
handles. Follow-up review found no remaining blockers in this slice.

Full local verification passed: 29 API tests plus socket shutdown, nine
explicit CPU media/failure tests, seven Python tests, frontend/Rust checks,
type consistency, benchmark-crate checks, 15 browser scenarios and cached
Nginx. All three browser engines exercised click-to-seek lyrics and clearing
the previous lyrics on queue advance. See `validation-browser-lyrics.json`
and `validation-nginx-lyrics.json`. LRC offsets, embedded/enhanced lyrics,
external providers and real-device checks remain open.

All eight final-source N100 checks passed over SSH, including separate
software media and physical VAAPI SDR/HDR checks. See
`validation-n100-lyrics.json`. The installed-driver negative guard,
production benchmarks, container images and real devices were not rerun.
No hosted Actions ran.

## Registered library root replacement (2026-11-11)

The shared resolver now compares the resolved library root with the
registered path rather than trusting a new target. Scanning makes the
same check and does not follow a root symlink. The regression replaces
the registered directory with a link to an outside tree, verifies denial
on file, probe, artwork, playback and subtitles, and verifies a saved
queue hides the entry without losing it. Scanning marks the library
offline without importing the outside item. Restoring the directory
recovers the original item and queue entry.

Independent review confirmed this scope. Pathname opens can still race
a concurrent replacement after validation; the guarantee here concerns
a root that is already redirected when checked. Legacy noncanonical
paths fail closed and retain their records; see `ROLLOUT.md`.

Full local verification passed: 30 API tests plus socket shutdown, nine
explicit CPU media/failure tests, seven Python tests, frontend/Rust checks,
type consistency, benchmark-crate checks, 15 browser scenarios and cached
Nginx. No GitHub Actions ran.

All eight source-matched N100 checks passed over SSH, including separate
software media and physical VAAPI SDR/HDR. See
`validation-n100-library-root.json`, `validation-browser-library-root.json`
and `validation-nginx-library-root.json`. Installed-driver rejection,
production benchmarks, current containers and real devices were not rerun.

## Offline legacy library path repair (2026-11-11)

The repair command works on a fresh restore of a verified v2 snapshot.
Three Python regressions use the real schema and verify preserved file/item
IDs, grants, progress, queues, credentials and music classification, plus
session revocation, source snapshot preservation, rejected symlink/size
mismatches and refusal to overwrite a destination. Independent review
found no blocker for the documented offline, trusted-directory scope.
The command verifies paths and sizes, not content identity.

All three regressions passed over SSH on N100. A disposable restored Rust
runtime also accepted the repaired paths: login worked, the old token was
rejected, rescan preserved the original item ID and progress, the queue
resolved the item, byte ranges returned the expected content, and shutdown
was clean. No household data or media were used. See
`validation-n100-path-repair.json` for source and tool identity.

Full local verification passed with ten Python tests, 30 ordinary API
tests plus socket shutdown, nine explicit CPU media/failure tests,
frontend/Rust checks, type consistency, benchmark-crate checks, 15 browser
scenarios and cached Nginx. The Rust source is unchanged from the eight-check
N100 root validation. GPU and production deployment were not rerun, and no
hosted Actions ran.

## Global LRC timing offsets (2026-11-11)

The parser applies the last valid global signed offset to each timed line.
Positive values delay lines, following the convention used by
[Rockbox](https://github.com/Rockbox/rockbox/blob/master/apps/plugins/lrcplayer.c).
*Superseded 13 November 2026:* after review, the sign now follows the LRC
format convention used by lyric editors, where a positive offset shows
lines sooner. The unit and browser tests were updated; the evidence files
below record the earlier direction.
The unit regression covers a tag after cues, both signs, zero clamping,
invalid offsets and unchanged plain text. Review identified a browser
test that could pass through normal playback after an incorrect seek.
The revised check pauses the player, selects an offset lyric and verifies
the corrected time before resuming. All three browser engines passed it.

Full local verification passed, including 15 browser scenarios, the
parser unit test, 30 API tests plus socket shutdown, nine explicit CPU
media/failure tests, ten Python tests, frontend/Rust checks, generated
types, benchmark-crate checks and cached Nginx. See
`validation-browser-lyrics-offset.json`. No GitHub Actions ran.

All eight source-matched N100 checks passed over SSH, including the parser
test, software media and separate physical VAAPI SDR/HDR. See
`validation-n100-lyrics-offset.json`. Production benchmarks, current images,
installed-driver rejection and real-device checks were not rerun.

## Embedded music lyrics (2026-11-11)

The generated music fixture verifies embedded timed text in MP3, FLAC,
Vorbis and Opus, local sidecar precedence, empty fallback for unsupported
M4A/WAV and no lyric text in ordinary probe responses. The lyrics probe
consumes the already-open source descriptor through stdin and holds the
inspection permit through process cleanup. Independent review found no
blockers in this scope. See `PLAYBACK.md` for demuxer, timeout and output
limits.

Full local verification passed: parser unit test, 30 API tests plus
socket shutdown, nine explicit CPU media/failure tests, ten Python tests,
frontend/Rust checks, type consistency, benchmark-crate checks, 15 browser
scenarios and cached Nginx. The browser scenarios exercise the existing
music/sidecar UI, while the embedded format coverage comes from the API
fixture. See `validation-browser-embedded-lyrics.json`. No Actions ran.

All eight source-matched N100 checks passed over SSH, with generated software
media and physical VAAPI SDR/HDR recorded separately. See
`validation-n100-embedded-lyrics.json`. Installed-driver rejection, current
container builds, real devices and production benchmarks were not rerun.

## Local album covers (2026-11-11)

Music artwork checks conventional cover and folder image names in the
track directory. Review identified that a symlink to a same-directory
non-image could pass containment and receive an active media type. The
final route requires the canonical image path to match the expected path
and sets an explicit JPEG, PNG or WebP content type. The regression covers
same-directory HTML and outside-directory symlinks, local cover precedence,
preserved video fallback and grant revocation. Follow-up review found no
blockers. This does not certify arbitrary image bytes or eliminate all
concurrent pathname-open races.

Full final-source local verification passed: parser unit test, 31 API
tests plus socket shutdown, nine explicit CPU media/failure tests, ten
Python tests, frontend/Rust checks, type consistency, benchmark-crate
checks, 15 browser scenarios and cached Nginx. Chromium, Firefox and
WebKit each decoded a generated PNG through the authenticated artwork
endpoint. See `validation-browser-music-cover.json`. No hosted Actions ran.

All eight final-source N100 checks passed over SSH, with software media
and physical VAAPI SDR/HDR measured separately. The earlier run is not
used for this claim. See `validation-n100-music-cover.json`. Installed-driver
rejection, production benchmarks, current images and real devices were not
rerun.

## Embedded music covers (2026-11-11)

Generated MP3 and FLAC tracks with attached 640×320 images verify opt-in
fallback to a 512×256 PNG, image MIME, unchanged default browsing and no
extraction for other tested formats. The ordinary music probe, lyrics,
range and grant tests still pass. Chromium, Firefox and WebKit each decode
an embedded cover in the music player after queue advancement. Independent
review found no blocking findings. See `PLAYBACK.md` for bounds and scope.

Full local verification passed: parser unit test, 31 API tests plus socket
shutdown, nine explicit CPU media/failure tests, ten Python tests,
frontend/Rust checks, generated types, benchmark-crate checks, 15 browser
scenarios and cached Nginx. See `validation-browser-embedded-cover.json`.
No hosted Actions ran.

All eight source-matched N100 checks passed over SSH, including the
generated MP3/FLAC software cases and separate physical VAAPI SDR/HDR
checks. See `validation-n100-embedded-cover.json`. Installed-driver rejection,
production benchmarks, current images and real devices were not rerun.

## Indexed music album browsing (2026-11-11)

Generated music fixtures verify album-artist grouping, embedded display
titles, numeric track ordering, query bounds and immediate grant revocation.
A disguised playlist is admitted as a filename by the scanner but yields
no indexed album. Independent review caught unrestricted automatic probing;
the final scanner uses an anchored file, a pipe-only protocol, the expected
demuxer and a held inspection permit. It bounds probe admission per scan and
does not rewrite manual item metadata. Follow-up review found no blockers.

Full local verification passed: parser unit test, 31 API tests plus socket
shutdown, nine explicit CPU media/failure tests, ten Python tests,
frontend/Rust checks, type consistency, benchmark-crate checks, 15 browser
scenarios and cached Nginx. Chromium, Firefox and WebKit each opened a scanned
album and showed its tracks. See `validation-browser-music-albums.json`.
Large-library indexing cost, seek-dependent M4A layouts and standalone
artist browsing remain open. No GitHub Actions ran.

The initial N100 album snapshot passed the music case but failed the existing
styled-subtitle media case with an intermittent 502. Its report is retained
as `validation-n100-music-albums-initial.json`. A playlist could be published
between the request's failed filesystem lookup and its observation of
encoder completion. The handler now samples completion before checking
the file, so publication during the lookup cannot produce that false
missing-output result. Review confirmed the ordering fix; the original
failure is consistent with this race, but its cause was not proven.

Final full local verification and all eight source-matched N100 checks
passed. The N100 software run includes both the music case and the
styled-subtitle case that failed initially. Physical VAAPI SDR/HDR were
verified separately. See `validation-n100-music-albums.json`.
Installed-driver rejection, production benchmarks, current container
images and real devices were not rerun.

## Indexed music artist browsing (2026-11-11)

The generated music regression checks artist grouping, all-track listing and
empty artist and track results after revocation. The browser music workflow
opens an artist, displays its album, opens all tracks and returns to the artist
directory. Independent review found stale rows during navigation. The client
now clears the previous results before fetching the next view.

Local verification passed the frontend checks and build, Rust format and
Clippy, parser unit test, 31 API tests, socket shutdown, nine explicit CPU
media/failure tests, ten Python tests, contract generation and benchmark
crate checks, and the disposable cached-image Nginx drill. After rebuilding
the final frontend, all 15 browser scenarios passed across Chromium,
Firefox and Playwright WebKit. See `validation-browser-music-artists.json`.
Hosted Actions were not used. Artist artwork, contributor-level grouping and
large-library performance were outside this validation.

The final Rust source also passed all eight checks in the isolated N100 SSH
matrix, including the CPU-only media suite and separate physical VAAPI SDR
and HDR graph checks with the process-local driver override. See
`validation-n100-music-artists.json`. This run did not benchmark production
performance or rerun the installed-driver rejection, image or device suites.

A local Docker Desktop ARM64 build at `93a6022` stopped at Docker Hub
metadata resolution for `node:22-bookworm-slim` with `DeadlineExceeded`.
A direct pull of that ARM64 base also stalled and was stopped. The build
never reached compilation or image smoke testing. The N100 test account
has free disk space but no container runtime. Current image acceptance
requires access to the base images from a native builder with sufficient
storage. No Docker images, volumes or caches were pruned.

The music regression now also scans an albumless MP3. It verifies that the
artist directory counts the track without increasing its album count, that
omitting the album filter returns the track, and that an explicit empty
album retains the previous HTTP 200 empty-list response. Full local
verification passed again, including 15 browser scenarios and the Nginx
drill. All eight source-matched SSH checks passed on N100, with CPU
media and physical VAAPI SDR/HDR recorded separately in
`validation-n100-albumless.json`. This was a compatibility check, with no
new container, device or production performance acceptance.

## AAC HLS music fallback

The generated music regression requests fallback for a FLAC file, follows
the authenticated master and variant playlists, decodes the MPEG-TS segment
and verifies mono AAC, non-silent samples and the expected shortened output
after a 250 ms seek. Session deletion removes the stream. Chromium forces
fallback through the web player, verifies media time advances and checks
the session URL returns 404 after closing. Firefox and Playwright WebKit
cover the direct music path in the same workflow.

Final local verification passed the frontend checks and build, OpenAPI type
consistency, Rust formatting and Clippy, the parser unit test, 31 API tests,
socket shutdown, nine explicit CPU media/failure tests, ten Python tests,
benchmark crate checks, 15 browser scenarios and the disposable Nginx drill.
See `validation-browser-music-aac.json`. Independent review confirmed the
shared stream guards and verified the added playlist/browser coverage and
lazy HLS loading. No hosted Actions ran.

All eight source-matched N100 checks passed over SSH, including the CPU
AAC regression and separate physical VAAPI SDR and HDR graph checks with
the process-local driver override. See `validation-n100-music-aac.json`.
Music fallback itself uses CPU AAC encoding. Image, device and production
performance acceptance were not part of this run.

### Current ARM64 image retry at `1f4c629`

The Docker Hub metadata lookup succeeded. The local native ARM64 builder
then failed with `no space left on device` while ingesting the Rust base
image into Docker Desktop's internal containerd store, before Rust compilation.
A disposable Dockerfile using the smaller Rust slim base reproduced the
same failure. Neither attempt produced an image to smoke-test. The normal
Dockerfile is unchanged. No unrelated Docker data was pruned.

The SSH preflight found about 281 GiB free on the x86-64 N100 root
filesystem. It found no container CLI in PATH or socket at the Docker or
containerd default locations. Increase Docker Desktop's available image storage or provide a
native ARM64 builder with sufficient space. Native amd64 acceptance also
requires a usable builder, for example a provisioned runtime on the N100.
The build and smoke commands are in `ROLLOUT.md`.

## Audio sample-rate capability ceiling

The optional ceiling gates automatic direct play and selects an AAC output
rate. Regression coverage includes the inclusive request boundaries, values
just outside them, unknown and above-ceiling source rates, and 8 kHz output
arguments. The generated FLAC case offers direct FLAC support with a 25 kHz
ceiling, then follows HLS playlists and decodes 24 kHz mono AAC after a seek.

Final local verification passed frontend checks and build, contract
generation, Rust format and Clippy, one parser unit test, 31 API tests,
socket shutdown, nine explicit CPU media/failure tests, ten Python tests,
benchmark crate checks, 15 browser scenarios and the disposable Nginx drill.
Independent review confirmed compatibility and the added boundary coverage.
The initial N100 software run exposed a fixture requesting stereo while
asserting mono PCM length. The final fixture requests and verifies mono.

The corrected fixture passed all eight source-matched SSH checks on N100.
The CPU media suite and the physical VAAPI SDR/HDR checks are distinct.
See `validation-n100-audio-rate.json`. No new image, real-device or
production performance results were collected, and no Actions ran.

## Transcode quota filesystem failure

Quota monitoring tolerates a segment that disappears during FFmpeg's
temporary-file rename. A filesystem failure on the session directory
takes the same cancellation and reap path as a storage or idle limit.
The fault regression moves the isolated transcode directory while its
simulated encoder is alive, then checks the encoder PID is gone when
the stream has been removed. The source fixture remains unchanged.

Local verification passed frontend checks and build, generated contract
consistency, Rust format and Clippy, the parser unit test, 31 API tests,
socket shutdown, nine explicit CPU media and fault tests, ten Python
tests, benchmark crate checks, 15 browser scenarios and the disposable
Nginx drill. The final fault regression was rerun after making the PID
and stream-removal checks race-safe. Independent review confirmed the
cleanup and test fixes.

The final committed Rust source passed all eight N100 SSH checks. The
CPU media and fault suite included the hardened quota regression.
Physical VAAPI SDR and HDR passed separately with the isolated driver
override. See `validation-n100-quota.json`. The separate low-priority
Jellyfin fixture scan was active during these functional checks. This
run collected no performance measurements.

## Single-library browse pagination

The profiled query selects ordered file rows before reading metadata
and user progress. The regression verifies absent and newly granted access,
per-user progress, duplicate files crossing the page boundary, and
identical results with the original multi-library path. Independent
review confirmed those semantics. Local verification passed frontend
checks/build, contract generation, Rust format/Clippy, parser unit,
31 API and socket shutdown tests, nine explicit CPU media/fault tests,
ten Python tests, benchmark crate checks, 15 browser scenarios, and
the disposable Nginx drill. No Actions ran.

All eight source-matched N100 checks passed over SSH. CPU media and
physical VAAPI SDR/HDR were verified separately. See
`validation-n100-scoped-browse.json`. The matched 100k timing run
started after the functional tests and release build finished.

## Covering library browse order

The additive SQLite projection backfills existing file rows and updates
with file inserts, reassignment, deletion and title changes. Scoped
unfiltered browse pages the projection before loading user progress
and item details, with current grants checked in the same transaction.
The schema version remains 2. The regression covers a legacy database
backfill, backup restore, duplicate file rows, reassignment, title
changes, deletion and current grants. Independent review found no
remaining correctness issue.

Local verification passed frontend checks and build, Rust formatting
and Clippy, the parser unit, 31 API and socket shutdown tests, nine CPU
media/fault tests, ten Python tests, benchmark crate checks, contract
generation, 15 browser scenarios and the disposable Nginx drill. The
final scoped restore assertion and Clippy were rerun locally.

All eight source-matched N100 checks passed over SSH, including the
backup restore assertion, CPU media/fault suite, and separate physical
VAAPI SDR/HDR checks. See `validation-n100-covering.json`. On a disposable
copy of the existing 100k v2 database, the candidate backfilled 100,000
matching file rows, retained schema version 2, passed SQLite quick-check,
and exited zero.

## Retained-binary Nginx snapshot rollback

Over SSH, native Nginx on the N100 proxied the retained page-first release,
the covering-index candidate, and then the retained release again. The
candidate opened a fresh restore of the retained release's live snapshot.
After the candidate's queue edit, another fresh restore recovered the
saved queue cursor under the retained binary. Credentials, session
revocation, range media, proxy limits, and graceful exits passed.
`validation-nginx-n100-retained.json` records both source and binary
identities, the Nginx build and the harness hash. Independent review
confirmed the sequence and the disposable snapshot scope. The exercise
does not cover a live production cutover or a production mount.

The initial full local run had one Playwright WebKit queue scenario
timeout. Its trace showed a click during player startup and no list
write request. The unchanged full rerun passed all 15 browser scenarios,
the default same-binary cached-Nginx drill, frontend and Rust checks,
31 API tests, nine explicit CPU media and fault tests, ten Python tests,
and generated contract and benchmark crate checks. No Actions ran.

## Queue add captures the clicked title — 2026-11-12

`addToList` now captures the selected title and target list before awaiting
the list GET, and clears the previous notice when a new add starts. Switching
titles during the request can no longer add the newly opened title, and a
rejected write no longer leaves an earlier success notice beside its error.
The browser regression delays the first list GET, switches titles, and polls
persisted queue order. A second step returns a mocked 409 for the list PUT and
requires the error alert, no success notice and unchanged persisted entries.
Server-side stale-revision rejection remains covered by the API tests.

The updated scenario passed three repeats in each of Chromium, Firefox and
Playwright WebKit on macOS. A rerun of those repeats is archived in
`validation-browser-queue-repeats.json`. The revert checks are recorded only in
this text. With only the capture fix reverted, it failed in
Chromium on persisted order. With only the notice clear removed, it failed in
Chromium on the leftover success notice. Two independent read-only reviews
found no blocking issue. The first review's stale-notice finding and its two
test-robustness nits were fixed. A display-only title change during an admin
metadata edit was left as cosmetic.

The first full local run failed one API backup test because cached test
binaries embedded the checkout's pre-rename path through `CARGO_MANIFEST_DIR`.
Rebuilding the workspace crate fixed it, with no source change. The final
`make verify-local` then exited zero on the reviewed revision. It covered
frontend check and build, Rust format and Clippy, 31 API tests, nine explicit
CPU media and fault tests, ten Python tests, generated contract and benchmark
crate checks, 15 browser cases (five scenarios in each of three engines),
and the cached-Nginx drill. See `validation-browser-queue-capture.json`. No Actions ran. Linux browser engines
remain unrun because the N100 has no Node or Playwright, and installing them
would need system packages.

All eight N100 checks passed over SSH with the isolated full-driver override.
They included CPU media, and separate physical VAAPI SDR (mean SSIM 0.9738)
and HDR checks. The Rust source hash matches `validation-n100-covering.json`,
because this increment changes only web files. See
`validation-n100-queue-capture.json`.

## Long-file seek timeline and A/V sync — 2026-11-12

A generated corpus encodes the source frame number as sixteen bars. Audio
beeps at each source second with a tone that steps every minute. It found two
seek defects. Remux used stream copy from FFmpeg's input seek, so video began
at an earlier keyframe, up to one GOP before the requested start. The server
still reported the requested start, which the client used as its timeline
offset. Displayed and saved positions and client WebVTT cues were therefore
wrong by up to a GOP, after a silent lead-in. MPEG-TS has no seek index, so
transcodes started at the next keyframe. A 37.3 s request began at 40.0 s, and
600.6 s began at 610.0 s.

Remux now keeps source timestamps with `-copyts` and zero mux delay. The
session response reports where the first published segment begins. A bounded
segment probe measures it, and the value is accepted only between 0 and the
request plus 0.1 s. Otherwise it falls back to the request. The client offsets
its timeline by the reported start and then seeks past any lead-in to the
requested position. For MPEG-TS only, remux and transcode first seek onto the
preceding keyframe. A packet-header lookup finds it: one packet, then 2 s and
8 s windows, with a 3 s deadline. Transcodes then trim the remaining gap after
decoding. MP4 and Matroska transcodes keep the original accurate seek. If a
client disconnects while the start waits for the first segment, the session is
cancelled and FFmpeg is reaped.

The independent review found a blocking flaw in the first design. Predicting
FFmpeg's seek failed for Matroska with B-frames, where FFmpeg's DTS heuristic
lands a GOP early. It also found an extra per-variant filter cost on every
transcode seek. The rework above replaced both. Follow-up reviews found the
orphaned-session window and wrong measurements from wrapped or shifted
timestamps. Both were fixed with regression tests, and the final review found
no blocking issue.

Coverage:

- `real_long_file_seeks_keep_source_timeline_and_av_sync` uses 10-minute
  23.976 fps `-bf 3` MP4, Matroska and MPEG-TS files, plus a 180 s MP4 with a
  45 s GOP. Remux and transcode seek to 37.3, 301.7, 580.4 and 134.0 s. It
  checks that the first frame matches the reported start, that later frames
  match the start plus stream time, and that each beep aligns within two
  frames. Decoding uses closed playlist snapshots and timestamp selection,
  because FFmpeg output seeking skews audio when audio starts after video.
  The test fails on the previous source: a request for 37.3 was reported as
  37.3, but the stream began at frame 720.
- `abandoned_remux_start_cancels_the_session` fails with the guard
  neutralised.
- A unit test covers keyframe parsing, arguments and the measurement clamp.
- A browser scenario reports a start 2 s earlier than requested. It checks
  the lead-in skip and saved progress. With the previous client it fails by
  2.02 s.

The final `make verify-local` passed. It covered frontend check and build,
Rust format and Clippy, 32 API tests, ten explicit CPU media and fault tests,
ten Python tests, contract and benchmark checks, 18 browser cases (six
scenarios in each of three engines) and the cached-Nginx drill. See
`validation-browser-keyframe-seek.json`. An earlier full run failed
one browser case because of a test race: selecting remux and clicking Apply
each send a playback request. The test now acts only on the seek request, and
then passed two full suites and the final run. All eight source-matched N100
checks passed over SSH, including both new media tests and physical VAAPI SDR
and HDR. See `validation-n100-keyframe-seek.json`.

Seek-start cost on the N100 (Ubuntu FFmpeg 6.1.1, 1-minute load average about
4.6 from unrelated host services, n=20 per row, warm cache):

- the MPEG-TS keyframe lookup has a median of 112–171 ms, with p95 up to 205 ms;
- the remux segment-start probe has a median of about 62 ms, with p95 68 ms;
- the first remux segment took a median of 127–203 ms to appear. Clients
  already had to wait for it before playback, so this cost moved into the
  response rather than being added.

These are diagnostics, not LAN first-frame acceptance.

Known limits:

- If the first segment does not appear within 20 s, remux reports the
  requested start.
- Video-only MPEG-TS with a missed keyframe lookup can start up to a GOP late,
  or show a video lead-in.
- Open-GOP sources are untested.
- VAAPI with the MPEG-TS output trim is unrun.
- Real media, SMB/NAS seek I/O, Safari/iOS native HLS and LAN seek latency
  remain unverified.

No Actions ran.

## Surround codecs and legacy containers — 2026-11-12

Two generated corpora extend the video acceptance slice.

**Surround routing.** Each source channel carries its own tone:
AC-3 5.1, E-AC-3 5.1(side), DTS 5.1 and TrueHD 5.1, and FLAC, PCM s24, Opus
and AAC 7.1, all in Matroska. Each plays through automatic remux for an
AAC-only stereo browser, and DTS also for a mono browser. Decoded output keeps
left channels left and right channels right, places centre equally in both,
and drops the LFE. Mono keeps every non-LFE tone. This adds coverage only: it
also passes on the previous source. A deliberately inverted expectation fails,
which shows that the assertions run.

**Legacy containers.** The corpus covers:

- MPEG-1 and MPEG-2 program streams;
- MPEG-2 with AC-3 in MPEG-TS;
- WMV2/WMA in ASF;
- Sorenson FLV with MP3, and H.264/AAC FLV (remux);
- Theora/Vorbis in Ogg;
- SVT-AV1/Opus in Matroska;
- HEVC (`hvc1`) in MP4.

Each case plays in automatic mode for an H.264/AAC browser at 0 s, 4.3 s
(mid-GOP) and 5.02 s (just after a keyframe). The MPEG-2 fixtures use a 2.5 s
GOP. Checks cover the first frame against the reported start, frames and beep
alignment after the start, and audio/video segment starts within 0.1 s.

The corpus found two defects:

- MPEG-2 in a program stream (format `mpeg`) started at the next GOP after a
  seek, as MPEG-TS did. A 4.3 s request began at 4.5 s. The keyframe lookup
  now covers `mpegts`, `mpeg` and `mpegvideo`.
- The server always passed an input `-ss`. At 0 it failed on FLV without a
  keyframe index, and the demuxer then dropped about 1.7 s of leading audio.
  Starts at 0 now omit the input seek. FFmpeg rebases timestamps the same way,
  and hardware options are placed before `-i` when there is no seek. The
  review compared first-segment timestamps and packet counts with and without
  `-ss 0` for B-frame MP4, Matroska, MPEG-TS and open-GOP Matroska, and found
  them identical.

One rounded-up millisecond value now drives the input seek and every subtitle
offset. The legacy test fails on the previous source at the MPEG-2 program
stream seek. Unit coverage asserts that a start at 0 has no `-ss` and that
`-hwaccel` precedes `-i`.

Independent review found nothing blocking. Its rounding nit and its request
for more seek phases were applied.

Known limits:

- ASF, Ogg, FLV and AVI keep FFmpeg's seek; non-zero seeks measured accurate.
- The raw `mpegvideo` lookup is best effort.
- DVD VOB cells with PTS discontinuities, and program-stream bitmap burn-in
  after a seek, are untested.
- About 0.7% of millisecond start values round 1 ms late.
- Surround passthrough to capable clients and real-media audio remain open.

The first full local run stopped at a Clippy type-complexity error in the new
test, which a type alias fixed. The final `make verify-local` passed. It
covered frontend check and build, Rust format and Clippy, 32 API tests, 12
explicit CPU media and fault tests, ten Python tests, contract and benchmark
checks, 18 browser cases and the cached-Nginx drill. See
`validation-browser-media-corpus.json`. The N100 SSH matrix is in
`validation-n100-media-corpus.json`. No Actions ran.

## DVD VOB bitmap subtitles — 2026-11-12

The bitmap subtitle matrix now includes a DVD-style MPEG program stream: MPEG-2
video, AC-3 audio and `dvd_subtitle`, muxed as VOB. Burn-in used a second
program-stream input for the subtitle. That composited the first DVD cue from
the start of the stream: the cue pixel read 254 at 0.25 s, when the cue starts
at 1.0 s. The independent review traced the cause to the unmapped second
input, which supplies no blank sub2video heartbeat before the first cue.
Decoding that input's video corrected it, and Matroska PGS and DVD tracks were
unaffected.

Bitmap burn-in from MPEG program streams now uses the single-input sequential
path that MPEG-TS already used. It composes from the file start and trims the
output to the requested start. That path ignores a keyframe, so `start()` no
longer runs the keyframe lookup for it. The VOB row covers cue selection,
clearing, a 2.3 s seek across an active cue, and single and adaptive scaling.
It fails on the previous source, where the cue was visible at 0.25 s.

The final `make verify-local` passed. It covered frontend check and build,
Rust format and Clippy, 32 API tests, 12 explicit CPU media and fault tests,
ten Python tests, contract and benchmark checks, 18 browser cases and the
cached-Nginx drill. See `validation-browser-dvd-subtitles.json`. All eight
source-matched N100 checks passed with Ubuntu FFmpeg 6.1.1. See
`validation-n100-dvd-subtitles.json`.

Seek cost is the known limit. Sequential burn-in decodes, overlays and scales
every frame before the start. On the N100, decoding 5 minutes of 720x480
MPEG-2 took 3.4 s with 2 threads and 58 MB RSS. A closer approximation
decoded, scaled to 1280x720 and encoded 4 s of x264 after an output seek to
280 s. It took 11.8–12.0 s over n=3 runs with 151 MB RSS, at a 1-minute load
average of about 2. That is about 23x real time, which extrapolates to roughly
65 s for a 25-minute seek and 2.6 minutes at 60 minutes. These figures are
extrapolations, not measured long-file runs. MPEG-TS bitmap burn-in already
had the same cost. A bounded pre-roll would need proof of correctness: the
review showed that a naive input seek on a program stream leaves cue and video
timelines inconsistent.

Other limits:

- A VOB whose first subpicture falls after FFmpeg's default probe window
  lists no subtitle track.
- Cells with PTS discontinuities are untested.
- The fixture covers only one early cue.

No Actions ran.

## Current Linux images — 2026-11-12

Linux arm64 and amd64 images were built locally with Docker Buildx from
tree `acf25de812ea52aa54715b1a82ee78609b7ef1e9` of PR head commit `f51d0ad`,
made after the history rewrite. The rewrite changed no file contents. With the user's
authorisation, only Docker's build cache was pruned to make space, before
each build. No images or volumes were removed.

| Image | How it was built and run | Image ID | Size |
| --- | --- | --- | --- |
| arm64 | native build | `sha256:14a9dde3…` | 196 MB |
| amd64 | built under emulation on the arm64 Mac | `sha256:0ba34aa9…` | 218 MB |

Both passed every `scripts/test_container.py` check:

- authenticated setup and login;
- unauthorised media denial;
- a read-only mount scan;
- range bytes;
- viewer grants;
- queue revision conflicts;
- media writes denied with the fixture unchanged;
- SIGTERM exit zero without OOM.

See `validation-image-arm64-current.json` and
`validation-image-amd64-current.json`.

Those runs predate a fix to the write check. Its fixture was not writable by
the container user, so file permissions alone could deny the write. On
15 November 2026 the fixed check (world-writable fixture, and a required
"Read-only file system" error, from commit `a4b615a`) passed on the same arm64
image, `sha256:14a9dde3…`, and failed with the read-only flag removed. That
run was not recorded as a new report, so `validation-image-arm64-current.json`
still describes the earlier run. The amd64 image was not rerun.

The amd64 container also ran under emulation, not on native x86 hardware. GPU
devices, browser playback and stream capacity are outside this smoke. The
N100 still has no container runtime for the test account, so the images were
not run there. The Docker Desktop disk had 160 MB free after the amd64 build.
Further builds need more disk or another authorised build-cache prune.

## amd64 image binary on native x86 (N100) — 2026-11-13

The N100 is x86_64, but it cannot run the amd64 image as a container:

- the test account has no container runtime or Docker socket;
- Ubuntu 24.04's `kernel.apparmor_restrict_unprivileged_userns=1` denies
  rootless user namespaces.

Instead, `/usr/local/bin/ovl` was copied out of `ovl:acceptance-amd64`
(SHA-256 `24127c78…`) and run natively on the N100 over SSH with
`scripts/test_native_binary.py`. That script mirrors the container smoke's
checks without a container. All eight checks passed on native x86_64:

- authenticated setup and login;
- unauthorised media denial;
- a read-only fixture scan;
- range bytes;
- viewer grants;
- queue revision conflicts;
- fixture mode bits read-only and content unchanged. The server runs as the
  fixture's owner without a read-only mount, so this is weaker than the
  container's mount-level denial;
- SIGTERM exit zero.

See `validation-n100-native-image-binary.json`.

This shows that the server binary from the locally built amd64 image runs
on real x86 hardware, against the host's Ubuntu 24.04 userland and libc. It is
not a released artifact, and the image's runtime environment was not
validated: container isolation, its bundled FFmpeg and VA drivers, and
GPU-in-container are not covered. Those need root or an admin-installed
runtime on an x86 host. After the run, the script gained SIGHUP and SIGINT
cleanup, began stopping the server before removing its data, and got a more
precise label for the fixture check. Its checks are unchanged. The
workspace was removed after the run.

Real HDR10, HLG and Dolby Vision acceptance is unavailable, because the user
has no HDR content. HDR evidence remains synthetic: the PQ/HLG software path
and the N100 VAAPI HDR10 checks.

## Unowned remux workspace and idle-reaped test sessions — 2026-11-16

`playback::start` awaited `create_dir_all` while holding the stream admission
lock, before the session existed. A client that disconnected during that await
left an empty `transcodes/<id>` that nothing owned until the next startup sweep.
This was the likely cause of the intermittent
`abandoned_remux_start_cancels_the_session` failure on the N100. The mkdir is
now synchronous, so no await separates creating the workspace from handing it
to the session task.

- New ignored test `dropped_start_never_leaves_an_unowned_workspace`. It polls
  a start request by hand and drops it after 1, 2, … polls until a start
  completes. It also drops the request as soon as the handler is parked
  holding the admission lock. After each drop it checks that no session
  remains and that `transcodes/` is empty.
- On macOS arm64, with only the fix reverted, the test failed all five runs,
  each with an unowned workspace:
  - the first version failed 3 of 3 runs, at 17–18 polls;
  - the final version failed at 17 polls idle and at 15 polls with every core
    busy.

  With the fix, it passed idle and under the same load.
- The legacy-corpus DELETE 404 was test timing. The tests' 5 s `stream_idle`
  reaped a finished session while the test probed its files on disk. The nine
  tests that inspect session output on disk without touching it over HTTP now
  use a 600 s idle period (`setup_retained`). Other tests keep 5 s reaping.
- On macOS arm64, before the review fixes, 20 runs each of
  `abandoned_remux_start_cancels_the_session` and the new test, and 3 runs of
  the legacy corpus, all passed.
- `make verify-local` passed on macOS arm64:
  - 42 API tests;
  - 15 of 15 ignored CPU media tests;
  - 39 Python tests;
  - 60 of 60 browser cases in Chromium, Firefox and WebKit;
  - the Nginx/TLS drill.
- All eight N100 SSH checks passed (`validation-n100-remux-start-leak.json`,
  source `29c8a975…`). That includes `software-media` with 15 of 15 ignored
  tests. This single run does not prove the intermittent failure is gone; it
  did not reproduce.
- Start latency on macOS arm64, release build, 3 alternating runs of 120 remux
  starts at concurrency 2: p50 was 18.0–18.4 ms with the fix and 18.1–18.5 ms
  without it, with overlapping ranges. There is no measurable change. The N100
  was not measured.

Remaining gaps:
- The synchronous mkdir runs on a runtime worker under the lock, as the
  free-space check already did. A hung remote data directory therefore stalls
  a worker rather than a blocking-pool thread.
- A failed workspace removal at session end was ignored, and an abandoned
  TMDB artwork download could leave `artwork/poster-<token>`. Both were fixed
  on 17 November 2026; see "Unowned workspaces and artwork downloads".

## Confined text-subtitle extraction — 2026-11-17

Text burn-in no longer gives libass a handle to library media. libass's
`subtitles` filter opens its file without FFmpeg's input whitelists. Someone
with library write access could have rewritten the file in place after the
confined probe, so that the filter would open other paths or URLs.

A confined FFmpeg now copies the selected track and the source's attachments
into the session's `subtitle.mkv`. It reads the library only through a local
file and the single-file demuxers. libass reads only that server-written
file, through an anchored, symlink-refusing handle.

### Tests
- **Unit tests:**
  - every library handle in a text-burn-in encode follows a confined `-i`;
  - no `subtitles=` filename names library media;
  - the extraction arguments are confined: copy versus ASS conversion,
    attachments, `-fs`, and the relative output name.

  On the old code the new unit test does not compile, and the extended
  binding test fails.
- **New ignored media tests:**
  - MP4 `mov_text` is converted to ASS and burned in at starts of 0 and 1.5 s,
    checking caption pixels inside and outside the cue. It needs a system sans
    font, because MP4 carries no font attachment.
  - Fail-closed quota stop: no conversion starts. Either stopping path, FFmpeg's
    `-fs` or the 1 s workspace sampler, records the reason. On macOS arm64 it
    passed 3 of 3 runs idle and 3 of 3 with every core busy.
- **Existing styled-ASS test:** it covers embedded-font discrimination, two
  tracks, 0 and 5 s source origins, seeks and timed audio. It caught a track
  index bug during development: the extracted file holds one track, so the
  filter uses `si=0`.
- **FFmpeg-boundary test (`tests/subtitle_confinement.rs`):** an FFmpeg
  wrapper placed first on `PATH` records what each call receives. It can also
  fail or stall a chosen call, or rewrite the library file in place. Because it
  replaces `PATH`, this binary holds a single test. It needs `python3` and
  `mkfifo`. It runs five scenarios in order:
  1. **Inode check:** the inode behind every `subtitles=filename=/dev/fd/N`
     handle is the session's `subtitle.mkv`, never the library media. This is
     the regression guard for the former residual. On `main`'s `playback.rs`
     it fails with "libass was handed library media".
  2. **Attachment retry:** when the wrapper refuses extractions that map
     attachments, one retry without them succeeds, and burn-in runs from a
     font-less `subtitle.mkv`. With the retry disabled, the test fails.
  3. **Persistent failure:** when every extraction fails, the session tries
     exactly twice, then fails closed with "subtitle extraction failed".
     No conversion runs.
  4. **In-place rewrite:** just before FFmpeg reads the library file, after
     the server's checks, the wrapper rewrites it in place (same inode) into
     an HLS playlist naming a local FIFO, `secret.ts`. Any process opening the
     FIFO to read would block, and the session would never finish. The confined
     extraction refuses the playlist, nothing opens the FIFO, and the session
     fails closed after one retry, with no conversion. With the extraction's
     input restrictions removed, the test fails: the session stalls on the
     FIFO. This shows the confined extraction refusing such a file. It does not
     reproduce the old timing window inside a single FFmpeg process.
  5. **Cancellation:** stopping a session while its extraction is stalled kills
     and reaps that process (`kill(pid, 0)` returns ESRCH), starts no retry, and
     removes the session and its directory.

  Two cases stay uncovered:
  - The order of the cancellation and retry branches cannot be observed. A
    retry against an already cancelled token does start FFmpeg, but the process
    is killed before the wrapper can log it. That order is defensive only.
  - A 504 at the 6 h process deadline is not exercised. Neither is a real
    source whose attachments the muxer rejects, because FFmpeg will not write
    one; the wrapper stands in for it.

### Verification on the final code
- `make verify-local` passed on macOS arm64 with FFmpeg 6.0:
  - 6 unit tests;
  - 43 API tests;
  - 19 of 19 ignored CPU tests: 17 in `api.rs`, the HDR fallback test and the
    FFmpeg-boundary test;
  - 39 Python tests;
  - 60 of 60 browser cases;
  - the Nginx/TLS drill.
- All eight N100 SSH checks passed with Ubuntu FFmpeg 6.1.1. The
  `software-media` check ran the same 19 ignored tests. See
  `validation-n100-confined-subtitles.json`, source `d303898f…`.
- An independent adversarial review found nothing blocking. Its findings were
  fixed:
  - a vacuous test branch;
  - the unanchored open;
  - `-fs` exit handling;
  - SSA copying;
  - attachment failures;
  - the deadline;
  - test labels.

  Two follow-up reviews found nothing remaining. One optional nit was left: the
  retry could be narrowed to FFmpeg's non-zero exit only.
- A separate review of the FFmpeg-boundary test led to four changes:
  - scenario 4 now uses a FIFO;
  - its doc text no longer claimed to reproduce the old race;
  - scenario 5 (cancellation) was added;
  - result claims were made only after the runs above.

  A follow-up review found nothing blocking. Its wording correction is
  included. Left unchanged: reading `errno` in the same expression as `kill`,
  and creating the FIFO with `libc::mkfifo`.
- CodeRabbit's review of the PR raised one valid point: opening the extracted
  file had no time bound. It is now bounded like `media::open_media`: tracked,
  5 s, 504. That open can no longer hold the session indefinitely. A stop is
  still not bounded overall: the session removes its workspace before
  reporting that it is done, and that removal can also stall on the data
  filesystem. An independent review of the fix found nothing blocking.
- CodeRabbit then noted that a call stuck in the kernel keeps its tracked
  thread, so shutdown still waits for it. The same is true of `open_media`, and
  no user-space code can cancel such a call. Both opens now share
  `media::bounded_blocking`. Its unit tests use a closure blocked on a channel
  and check four things:
  - the wait ends with a 504 within the bound;
  - the abandoned thread is still tracked, so `wait()` does not finish until
    it is released;
  - results and I/O errors pass through;
  - a panic becomes a 500.

  With the bound removed, the test fails in 5 s instead of hanging. A review
  found nothing blocking.
- Shutdown and workspace cleanup still wait on a filesystem call stuck in the
  kernel. Only mount timeouts bound them.
- The results above are for source `d303898f…`. The final commit after them
  changes only code comments and these notes; Rust format, Clippy and the unit
  tests were rerun on it.

### Time to the first published segment
Each figure is the median and range of five alternating rounds, measured from
the playback request until the first segment is published. The runs used text
burn-in on generated 720p 8 Mbit/s Matroska files with an ASS cue every 10 s
and an embedded font, so both versions read the whole file. All runs used a
warm cache.

| Host | File | Start | Before | After |
| --- | --- | --- | --- | --- |
| macOS arm64 | 2 min, 130 MB | 0 s | 425 (419–441) ms | 427 (425–428) ms |
| macOS arm64 | 2 min | 60 s | 418 (404–427) ms | 411 (410–417) ms |
| macOS arm64 | 30 min, 1.95 GB | 0 s | 589 (575–594) ms | 559 (556–562) ms |
| macOS arm64 | 30 min | 900 s | 575 (569–717) ms | 538 (536–550) ms |
| N100 | 2 min | 0 s | 1406 (1389–1455) ms | 1364 (1340–1415) ms |
| N100 | 2 min | 60 s | 1408 (1403–1438) ms | 1381 (1363–1470) ms |
| N100 | 30 min | 0 s | 2374 (2362–2385) ms | 1681 (1654–1805) ms |
| N100 | 30 min | 900 s | 2334 (2318–2354) ms | 1648 (1629–1790) ms |

How to read these results:
- The 2-minute ranges overlap, so those differences are inconclusive.
- On the 30-minute file the new code was faster on both hosts, and the ranges
  do not overlap. The cause was not profiled.
- **Load:** the N100 load average was 3.5 at the start and 2.8 at the end, so its
  figures may be noisy.
- **Code version:** the timings predate the review fixes. Those fixes change
  only failure paths and the extracted-file open.
- **Not measured:** cold cache, SMB/NAS, adaptive ladders (the old code had
  each rendition's filter read the whole file), CPU time and Jellyfin.

No speed claim beyond these measurements is made.

## Unowned workspaces and artwork downloads — 2026-11-17

Two leaks left server-owned files that nothing removed.

- **Failed session cleanup:** a failed workspace removal at session end was
  ignored, and the session was already unregistered. The workspace stayed
  until the next restart. That restart's sweep then failed on it too, and its
  `?` stopped the server from starting.
- **Interrupted artwork save:** a TMDB artwork save cut off between writing
  `artwork/poster-<token>` and renaming it left the temporary file behind.
  Nothing swept `artwork/`.

### Changes
- **Failed removals are logged:** a session-end removal failure is now logged.
- **`App::sweep_orphans` runs every minute,** as its own tracked task that
  ends at shutdown. It removes:
  - workspaces with server-generated names that no live session registers;
  - `poster-<token>` downloads at least 10 minutes old.

  Safety:
  - A session creates and registers its workspace under the streams lock with
    no await in between, and removes it before unregistering. So the sweep
    cannot take a live session's workspace.
  - Only 64-hex names are touched, whatever the listing supplies.
  - Symlinks are not followed. A `transcodes/` or `artwork/` replaced by a
    symlink is skipped. That is a check before use, not race-free, but
    changing it needs write access to the 0700 data directory.
- **Startup runs the same removal and logs failures instead of refusing to
  start.** It removes every abandoned download, whatever its timestamp.
  Maintenance leaves a download with a future timestamp (the clock stepped
  back) for the next startup.
- **One sweep at a time:** a busy flag stays set until every blocking job of
  a sweep has ended, including one abandoned at the 60 s bound. While a data
  directory stays stalled, later sweeps are skipped with a warning each minute
  instead of stranding another thread. If the directory never recovers,
  sweeping stops until it does.
- **Uninterruptible artwork saves:** `media::save_artwork` writes and renames
  in a tracked task, so a disconnecting client cannot stop it. It removes its
  temporary file and logs the I/O error on any failure.

### Tests
Six new API tests:
- the sweep's scope: a live session's workspace, foreign names, symlinks and
  their targets, fresh downloads and saved artwork all survive;
- an unremovable workspace is retried, does not block startup, and is removed
  once it becomes removable. A future-dated download survives maintenance and
  is removed at startup;
- artwork saves finish or leave nothing behind: a failed rename onto a
  directory, and a save whose caller is dropped after its first poll;
- a sweep is skipped while the flag is set;
- a listing stalled past the bound keeps the flag set until it returns;
- a listing naming paths outside `transcodes/` removes nothing.

Each of these mutations is caught:
- ignoring live sessions;
- removing the download-age check;
- keeping failed temporary files;
- an inline untracked save;
- startup aborting on a failed removal;
- removing the busy check;
- applying the age check at startup;
- dropping the flag held by stalled work (two variants);
- removing the name filter.

During development, one mutation run used a fixture that named `..` and `/`.
It aborted at the first, root-owned entry of `/` and removed nothing outside
the test's temporary directory. The fixture now names only a decoy inside that
directory.

### Verification
- `make verify-local` passed on macOS arm64:
  - 6 unit tests;
  - 49 API tests;
  - 19 of 19 ignored CPU tests;
  - 39 Python tests;
  - 60 of 60 browser cases;
  - the Nginx/TLS drill.
- All eight N100 SSH checks passed: 6 unit tests, 49 API tests and 19 of 19
  ignored CPU tests. The new tests ran on Linux as a non-root user. See
  `validation-n100-unowned-files.json`, source `3121f0af…`. The results
  above are from the code with the CodeRabbit fixes below.
- An independent adversarial review raised these findings, all fixed:
  - stranded threads and a held maintenance loop on a stalled directory;
  - an unlogged artwork error;
  - future timestamps;
  - an undocumented ordering contract;
  - symlinked parent directories;
  - test hygiene.

  Two follow-up reviews found nothing blocking. They led to the stalled-work
  test and the name filter.
- CodeRabbit's review of the PR raised three minor points, all fixed:
  - **Inspection errors are logged:** `read_dir`, entry and metadata errors for
    `transcodes/` and `artwork/` are now logged instead of silently skipping
    leftovers. A missing directory stays silent.
  - **The metadata slot lasts as long as the save:** the request's metadata
    permit moves into the tracked save, so an abandoned request still counts
    against the limit of two until its save ends. New matches meanwhile get
    "metadata queue full". The artwork test checks the permit is held after
    the caller goes and released when the save ends. Releasing it early makes
    the test fail.
  - **Save failures are logged in the save:** the failure is logged inside the
    tracked save, so it is not lost when the caller has gone.

  A review of these fixes found nothing blocking. It left two cosmetic
  points, resolved on 2026-12-19:
  - an unreadable `transcodes/` could log twice per minute. Removal now
    re-checks the directory only when the listing named workspaces, so each
    location is logged once per sweep;
  - `Swept.failed` counted failed removals only. A new `Swept.uninspected`
    counts locations and entries that could not be inspected, and startup and
    maintenance log it. `Swept.failed` still counts failed removals.

  `uninspectable_cleanup_locations_are_counted_once_per_sweep` makes
  `transcodes/` and `artwork/` unreadable and expects two uninspected and no
  removals. It then puts a file where `transcodes/` belongs and expects one
  uninspected, with the stale download still removed. Re-checking without
  the guard makes the second case count two, and the test fails.

## Initial native media-load session expiry — 2026-11-22

A failed first direct-video, music or native-HLS load could leave an expired
account signed in. Native media elements do not expose HTTP status, and before
metadata loads no progress request runs to reveal the 401.

Both media elements now request `/api/v1/me` on a playback error. Only a 401
ends the account; codec, media, network and non-401 API failures retain the
ordinary playback error. The check is single-flight, aborts after ten seconds,
and is aborted on player cleanup/account reset. Existing account-generation
checks reject stale responses. Successful playback adds no authentication
request, and the check does not read media again. No public API types changed.

Four new scenarios run across Chromium, Firefox and Playwright WebKit:

- initial video failure after server logout;
- initial music failure after server logout;
- native-HLS fallback failure after server logout, with all MSE aliases
  disabled and the element's playlist URL asserted;
- duplicate-error coalescing, ten-second abort/re-admission, non-401 retention
  and cancellation on close.

The expiry scenarios assert no progress write was needed to detect the expiry.
The native-HLS response is deliberately synthetic and allocates no transcoder;
it tests authentication recovery, not native-HLS codec/device acceptance.

Verification:

- Full `make verify-local` passed after the test corrections: npm ci/check/build,
  Rust format and Clippy (all targets and all features), 6 unit tests, 49 API
  tests, socket shutdown, 39 Python regressions, generated-type consistency,
  benchmark crate checks, 19 explicit ignored CPU tests, all 72 browser cases
  and the cached-image Nginx/TLS backup/restore drill.
- All eight isolated N100 SSH checks passed, including the 19 CPU tests and
  separate physical VAAPI SDR and HDR10 tests with the isolated full driver.
  The separate known-broken installed-driver rejection also passed with
  process overrides cleared. Rust/scripts source hash remains `3121f0af…`;
  these backend checks do not
  execute the changed frontend.
- Evidence: `validation-media-expiry-local.json`,
  `validation-browser-media-expiry.json`, `validation-nginx-media-expiry.json`
  and `validation-n100-media-expiry.json`. The browser/local reports pin the
  frontend/test source hash and record engine/tool versions.
- The first full attempt had 66 browser passes and six failures. Three were
  new watched-label-dependent selectors; three were original TV-only tests
  encountering the music library registered by the new scenario. Exact-title
  selectors and placing new scenarios after the original workflows fixed the
  fixture interference. No old test was skipped or weakened. The subsequent
  full 72-case run passed.
- Independent adversarial review required a native-HLS MSE-alias/src assertion
  and explicit response-settlement polling. Both were fixed; follow-up review
  found no blocking code/test issue.

Linux browser checks remain unrun because the N100 lacks Node/Playwright.
Physical mobile/TV, other GPUs/HDR formats, new container-image builds,
production cutover and performance benchmarks were not certified by this
increment. On 22 November, `docker run --rm --pull=never busybox:latest df -h /`
reported a 15.6 GiB filesystem at 100% with zero available space. Fresh image
builds were therefore not attempted; more dedicated Docker storage or an
authorized builder is required. No images, volumes or build caches were deleted.
Existing image reports remain tied to their recorded snapshots.

## Unanswered playback creation

The frontend aborts playback creation after 120 seconds and reports a retryable
error if the request still belongs to the current player. A browser regression
holds the POST before it reaches the server, advances the clock and verifies
that retrying the same video decodes media. Full local verification passed with
72 browser cases, 39 Python tests, 19 CPU media tests and the Nginx drill.
Independent review found no blocking issue in the POST change. An unanswered
probe remains open. Music can retry by reopening the track. When a session
commits but its response is lost, the server idle reaper still handles cleanup.
Rust and SSH harness sources match the preceding N100 evidence.

## Media probe deadline and playback retry

The frontend aborts media inspection after 30 seconds and cancels an active
inspection when the player closes or changes title. Retry playback repeats
inspection if needed or resumes preparation at the position previously
requested. In Chromium, Firefox and Playwright WebKit, regressions verify video
probe and creation timeout recovery, plus retrying the same music track after
a creation timeout and advancing its queue. Full local verification passed,
including all 72 browser cases and the Nginx drill. Independent review found
no blocking issue after the test assertions were strengthened. Rust and SSH
harness sources match the prior N100 evidence.

## Queue selection during playback preparation

A manual queue selection waits for cursor confirmation before replacing the
current player. The cursor write and confirming read share a ten-second
deadline. A delayed list summary refresh has its own deadline. Manual intent
takes precedence over automatic advancement in the client, while completion
progress is still saved. An automatic cursor write already sent to the server
can still win a revision race. The existing revision check reports the conflict.
If a manual selection fails at the end of a title, the user can resume the queue.

The focused browser regression passed in Chromium, Firefox and Playwright WebKit.
It covers a rejected cursor and an unanswered cursor while an earlier playback
POST is held. The earlier title must decode after the POST is released. The
first full run had 69 passes and three failures when the test intercepted the
playback request with an expiring route. Keeping that route registered until
playback recovered resolved the harness issue. Rust and the N100 SSH harness
sources match the prior backend evidence.

Final frontend type checking and build passed. The full browser rerun passed
all 72 cases, followed by the Nginx drill. Rust, Python, generated types,
benchmark crate, and CPU media checks had passed before the initial browser
failure and their inputs were unchanged for the rerun. Independent review
found no blocking issue after the ordering and test fixes.

## Overlapping registered library roots

Startup logs overlapping library IDs from the stored path components, with
no media filesystem calls. This covers nested roots and equivalent component
spellings such as a trailing slash. Sibling prefixes are independent.
Malformed rows produce an ID-only warning and do not stop the diagnostic.
The regression uses offline registrations and asserts the database is intact.

Local verification passed, including the final Rust suite, Clippy, Python,
explicit CPU media tests, all 72 browser cases and the Nginx drill. Independent
review caught startup failure on malformed legacy paths. The fix and regression
passed follow-up review. The N100 SSH preflight and a separate connectivity
retry both returned no route to host. Nothing was staged and this change's
Linux and physical VAAPI validation remains pending.

## Unclaimed HLS sessions

The server starts a 30-second deadline when an HLS creation response is ready.
An authorized first playlist or segment request ends the deadline. An unclaimed
session is cancelled and its workspace removed before its slot is released.
The regression fills both slots, confirms a 401 cannot claim the unused session,
and advances the clock with a 600-second ordinary idle period. It checks that
the unused workspace disappears, the claimed session stays registered and
another creation succeeds. The short fixture exercises slot and workspace
recovery rather than measuring cancellation of a still-running encoder.

Full local verification passed, including one additional CPU media test,
all 72 browser cases and the Nginx drill. Independent review found no blocking
issues. SSH still returned no route to host before staging, so this backend
change awaits the N100 matrix.

## Cold hardware detection cancellation

The software fault harness starts a fresh server and holds the first QSV
encoder smoke test. Playback DELETE must finish within three seconds, before
the detector's eight-second subprocess deadline, and leave the server running.
The test checks that the probe PID no longer exists and the playback workspace
is gone. The disposable source remains byte-identical. The simulated probe
does not validate a physical QSV encode.

The full local suite passed, including all 72 browser cases and the Nginx
drill. After review narrowed the fault wrapper and made PID sampling robust,
the final fault test, formatting and Clippy checks passed again. N100 SSH
still returned no route to host. No files were staged for that run.

## Scheduled progress ordering retention

The API regression writes progress from two clients, ages one ordering row
past one day, then advances the Tokio scheduler through the real background
maintenance tick. It verifies the old row is deleted, the saved position
survives, and an older write from the current client is still rejected.
The wall-clock age is seeded separately from the scheduler clock.

Full local verification passed with 72 browser cases and the Nginx drill.
Independent review found no blocking issue.

SSH connectivity returned. All eight checks passed on backend source
`f2c37672…`, including the legacy root diagnostic, unclaimed HLS cleanup,
cold detection cancellation and maintenance pruning regressions. The N100
results cover standard Rust tests, 20 explicit CPU media tests, and separate
physical VAAPI SDR and HDR tests with the isolated driver. See
`validation-n100-progress-retention.json`. This run did not measure progress
write latency during a scan.

The documented standalone `hdr_driver_rejection` test also passed on the N100
with both driver overrides cleared. It verifies that the installed driver is
rejected when its decoded HDR probe returns black.

## Subtitle request lifetime

The web player cancels the previous subtitle request on teardown and bounds
the fetch and body read to 30 seconds. It also disables the existing text
track, removes its source, and revokes the blob URL. Account and player
generation checks prevent obsolete results from changing the player.

The browser regression verifies a loaded track clears, a held request times
out while playback controls recover, and old success and error bodies cannot
affect the next title even if a body reader resolves after abort. The existing
current-request 401 regression still applies. The delayed-body cases switch
titles within the same account. Independent review found no blocking issues.

The first local run passed the non-browser checks but used an earlier frontend
bundle for the new track-cleanup assertion. After rebuilding, all three
focused engine checks and all 72 cases in a full browser rerun passed.
The Nginx drill passed on the final bundle. The Rust source and SSH harness
match the existing N100 evidence.

## Sign-in and startup retry regressions

A held sign-in request verifies that submitting the form again reaches the
handler without sending a second request. The chained startup test verifies
that a failed status check can be retried, then a library-load error preserves
the signed-in session and can be retried independently.

The first run passed the non-browser suites but failed three assertions because
the alert included the Retry button text. After correcting the message match,
all 72 browser cases and the Nginx drill passed. Independent review found no
blocking issues. The Rust source remains covered by the latest N100 run.

## Login and password reset race

The API regression pauses an old-password login at its database lookup. A
FIFO database marker confirms the lookup ran before a password reset commits.
Resuming the login must return 401. The test also verifies the previous
session is revoked and a login with the replacement password is accepted.
Independent review found no blocking issue.

Full local verification passed, including 72 browser cases and Nginx. All
eight N100 SSH checks passed at source `bf7c8f62…`, including the
new regression, CPU media and separate physical VAAPI SDR and HDR checks.
See `validation-n100-login-reset.json`.

## Obsolete 401 after an account switch

The browser account-switch scenario holds an old administrator request until
an ungranted viewer is signed in, then returns a 401. It verifies the viewer
stays signed in, the authenticated identity is not an administrator, and the
obsolete response does not surface an alert.

The first run passed non-browser checks but hit the fixture login rate limit
in three unrelated browser cases after the new test added a login. Moving the
assertion to the existing account switch kept the original sign-in count.
All 72 browser cases and the Nginx drill passed on rerun. Independent review
found no blocking issue. The backend is unchanged from the latest N100 run.

## Progress-write diagnostic during scanning

The new harness regression and full local verification passed, including 40
Python tests, 72 browser cases and the Nginx drill. An independent review
verified sample classification and report scope. Three SSH trials completed
on the N100 with a source-identified release binary. See BENCHMARKS.md for
the results and their local disk, single-writer limits.

## Opt-in AC-3 and E-AC-3 HLS surround copy

With a matching MPEG-TS HLS capability, video remux preserves six-channel
48 kHz AC-3 or E-AC-3 without audio conversion. The generated test compares
decoded PCM checksums between the source and the single HLS segment, checks
the advertised codec and channel count, and verifies rejection without
stream allocation for incompatible channel or rate ceilings and malformed
codec declarations. Existing stereo and mono downmix checks still run.

Full local verification passed, including all 72 browser cases and Nginx.
All eight SSH checks on the N100 passed, including this CPU media regression
and the separate physical VAAPI video checks. See
`validation-n100-surround-copy.json`. Independent review found no blocking
issues. Multi-segment A/V timing, seeking and real-device surround output
are unverified.

## Multi-segment surround copy and seeks

The generated A/V corpus now includes 85-second, six-channel 48 kHz AC-3
Matroska and E-AC-3 MPEG-TS sources. Both use B-frame H.264 with frame numbers
encoded into the picture and one beep per second. The authenticated HLS
sessions start at zero and at a requested 57.3 seconds. The test requires
multiple segments, checks the copied codec and channel count, and checks
decoded picture position and the expected next audio beep on the shared
timeline. The seek probes include the frequency transition at source second 60.

The first fixture assertion assumed the first picture shared the earliest
stream timestamp. E-AC-3 audio in the seeked TS starts earlier, so the test
now accounts for that measured lead and checks later pictures and beeps
against the common origin. The assertions cover sampled positions in these
fixtures. Physical client output and broader source layouts remain open.

Local format, Clippy, standard Rust, Python, CPU media and other build
checks passed. An unchanged WebKit cleanup scenario failed once with an
unexpected alert. All 72 browser cases and Nginx passed on rerun.
Independent review found no blocking issue. On the N100 the initial matrix
passed seven checks and failed Clippy's fixture type-complexity lint. After
naming the existing tuple type, N100 format, Clippy and the focused CPU
media case passed on the final source. Both source identities and outcomes
are recorded in `validation-n100-surround-seek.json`.

## Source audio layout negotiation

The probe exposes the FFprobe channel layout. An optional exact allowlist
controls source audio eligibility for automatic direct playback and HLS
passthrough in addition to the channel and sample-rate ceilings. The API
regression distinguishes same-count layouts and covers unknown, omitted and
empty layouts. Generated AC-3/E-AC-3 cases verify copy with a correct layout,
rejection without AAC capability, and decoded stereo AAC with a mismatched
source layout when the client can play AAC.

Full local verification passed, including all 72 browser cases, generated
types and Nginx. All eight N100 SSH checks passed, including CPU media and
separate physical VAAPI video tests. Independent review found no blocking
issue. See `validation-n100-audio-layout.json`. Audio codec profiles, physical
client decoding and output remain separate acceptance items.

## Source audio profile negotiation

Clients may declare exact source profiles per codec. Tests cover matches,
unknown profiles, empty restrictions, missing codec keys and malformed
reports. The generated 7.1 AAC-LC fixture uses the same container and channel
capabilities in both requests. Allowing LC selects direct playback. Allowing
only HE-AAC for the source yields decoded stereo AAC-LC fallback because the
client separately reports AAC conversion support.

Full local verification passed, including all 72 browser cases, generated
types and Nginx. All eight N100 SSH checks passed, including the CPU media
suite and separate physical VAAPI video tests. Independent review found no
blocking issue. See `validation-n100-audio-profile.json`. Profile coverage for
other source codecs and physical client outputs remains open.

## Source video profiles and levels

Automatic source copy checks the optional exact profile and raw level lists
per codec. The generated H.264 corpus verifies direct playback with a matching
level and decoded transcode fallback when only the level is rejected.
Full local verification passed, including 72 browser cases and Nginx.
All eight N100 SSH checks passed on the matching backend source. See
`validation-n100-video-profile.json`. Independent review found no blocking
issues. Generated encoder profile and level restrictions remain open.

## Initial HLS transport negotiation

At this stage the server only produced MPEG-TS. Generated video fixtures
verified that fMP4-only and empty declarations rejected automatic HLS before
stream allocation, and that fMP4-only still permitted eligible direct playback.
Manual remux was also rejected. The music fixture verified that an explicit
transport declaration overrode the legacy marker and produced decodable
MPEG-TS AAC when the client reported support.

Full local verification passed, including 72 browser cases and Nginx. All
eight N100 SSH checks passed on the final backend source, including CPU media
and separate physical VAAPI checks. Independent review found no blocking
issue. See `validation-n100-hls-transport.json`. Other segment formats and
physical device acceptance remain open.

## Generated H.264 Constrained Baseline

The generated SDR corpus requests software Constrained Baseline, checks
the actual encoded profile and decodes the output for picture checks. A
separate HDR fixture enables simulated VAAPI availability and verifies that
the opt-in uses CPU encoding and produces BT.709 Constrained Baseline.
There is no generated level limit or physical client certification in
these cases.

Full local verification passed, including 72 browser cases and Nginx. All
eight N100 SSH checks passed on the matching source, including CPU media and
separate physical VAAPI tests for the existing hardware paths. Independent
review found no blocking issues. See `validation-n100-h264-output-profile.json`.

## H.264 Level 3.1 generated video

The adaptive regression starts with a two-second 1440×810, 60 fps source.
With Level 3.1 requested, the two renditions decode at 1280×720 and 852×480,
each with 60 frames at 30 fps. FFprobe reports Constrained Baseline and level
31. The initial output-rate flag produced 62 frames. The final version uses
an explicit cadence filter and verifies duration through decoded frame count.
Dimension tests cover both orientations and extreme dimensions.

Full local verification and all eight source-matched N100 SSH checks passed.
These include 72 browser cases and Nginx locally, and separate physical VAAPI
tests for existing hardware paths. Independent review found no blocking issues.
See `validation-n100-h264-level31.json`. The new mode uses the software encoder.
Its seek/subtitle timing, additional levels and device acceptance remain open.

## Level 3.1 subtitle seeks

The generated ASS and PGS fixtures now seek to 1.53 seconds with the
Level 3.1 transcode option. Both assert the reported start and encoded
level. Decoded samples verify that the selected track's cue appears and
later clears, while the other track stays absent. ASS checks audio power
at the same sample times for zero and five-second source timestamp origins.
PGS checks initial decoded audio, two adaptive renditions, and SDR and
HDR-to-SDR paths. The original fixtures still run with the default encoder
settings.

Full local verification passed, including 72 browser cases and Nginx.
All eight N100 SSH checks passed on the matching source, with separate
CPU media and physical VAAPI checks. Independent review found no blocking
issues. See `validation-n100-level31-subtitles.json`. These are sampled
generated-media checks. Other seek phases, subtitle formats and physical
device acceptance remain open.

## Fragmented MP4 HLS software transcodes

The generated Matroska fixture selects MPEG-TS remux with MPEG-TS support and
selects software H.264/AAC conversion with only fMP4 support. It verifies the
version 7 master and initialization URI, then compares the first decoded
picture with the source and checks decoded audio length and signal level. The music fixture decodes AAC from both transports
and checks mono conversion, the negotiated sample-rate ceiling and audio
duration after a nonzero start.

Both fixture types check authenticated byte ranges and MP4 MIME types for
initialization and media files. The music fixture also denies both assets to
an authenticated nonowner and to the owner after a library grant is revoked.
A revoked owner can still trigger stream cleanup, as verified by an empty
stream registry after the DELETE returns 404.

Full local verification passed, including generated contract consistency,
40 Python tests, 72 desktop browser regressions and the disposable Nginx drill.
All eight source-matched N100 SSH checks passed. The generated fMP4 tests ran
on CPU. The separate physical VAAPI SDR/HDR tests used existing hardware
paths. See `validation-n100-fmp4.json`.
Independent review and follow-up found no remaining blocking issue.

At this stage fMP4 adaptive switching, broader seeks, browser decoding,
physical client playback, remux and hardware conversion were still open.


## Fragmented MP4 HLS seek samples

The generated seek matrix repeats the first nonzero start for four video
fixtures with only fMP4 support. It covers 37.3 s starts in ten-minute
MP4, Matroska and MPEG-TS inputs and a 134 s start in an MP4 with a 45 s GOP.
The test claims the session through HTTP, checks initialization and media
ranges, and decodes a closed snapshot alongside its initialization file and
fragments. The checks verify the reported start, decoded frame numbers,
beep timing against the expected source second, and the expected tone.
The MPEG-TS remux and transcode cases remain in the matrix.

Full local verification passed, including 40 Python tests, 72 browser
regressions and disposable Nginx. All eight source-matched N100 SSH checks
passed, including CPU media and separate existing VAAPI paths. Independent
review confirmed the fixes to snapshot URI resolution and audio assertions.
See `validation-n100-fmp4-seek.json`.

This covers sampled CPU seeks across published fragments. Adaptive switches,
real-media seeks and LAN seek latency remain open.


## Desktop browser playback of generated fragmented MP4 video

The Playwright workflow requests fMP4 during an explicit transcode, then uses
the regular player to open the stream and seek to 6 s. It observes successful
initialization and media responses with the MP4 MIME type for each session,
decoded frames at the expected width, and playback time advancing on the
replacement media source. The focused test passed in local Chromium, Firefox
and Playwright WebKit. The full local run passed 75 browser cases, including
this workflow in all three engines, plus 40 Python tests, CPU media and the
disposable Nginx drill. Independent review verified the fixture selection and
the replacement-source assertions.

The test overrides the capability report. The default browser transport
selection is unchanged. Adaptive switching, fMP4 music playback, Linux
browsers and real devices remain open. The N100 SSH test account has no
Node/npm, Chromium, Firefox or cached Playwright engines. The existing
N100 acceptance report still matches the backend and script source digest.


## Desktop browser playback of generated fragmented MP4 music

The music workflow preserves its direct audio, queue and Chromium MPEG-TS
coverage. Its fMP4 case explicitly requests the transport, verifies authenticated
initialization and segment responses with the audio/mp4 media type, and checks
that the audio playback clock advances. A lyric jump from the LRC fixture
requests a new stream at 1 s. The case verifies the new session and media source,
confirms that playback resumes and checks that closing the player removes the
replacement session. The focused test passed in local Chromium, Firefox and
Playwright WebKit. The full local run passed all 75 browser cases, 40 Python
tests, the generated CPU media suite and disposable Nginx. Independent
review confirmed the session and source checks and MPEG-TS coverage.

The workflow overrides negotiation in the test. Adaptive switching and physical
client playback remain open. The backend source is unchanged from the recorded
N100 seek acceptance.


## Controlled browser switches between fMP4 renditions

The Playwright test transcodes one generated 720p movie into fMP4 at 720p and
480p. It uses hls.js level selection to request 720p, switch to 480p and return
to 720p. Both renditions serve their own MP4 initialization and media assets.
The video element reports each requested height and plays further frames after
each change. One playback creation and an unchanged media source verify that
the switches occur within one session. Closing the player removes that session.

The focused workflow passed in local Chromium, Firefox and Playwright WebKit.
The full local run passed 78 browser cases, 40 Python tests, CPU media and
disposable Nginx. Independent review confirmed the controlled selection and
same-session assertions. It steers hls.js explicitly. Bandwidth-driven adaptation and stall budgets,
native HLS and physical-device switching remain open. The backend and scripts
match the existing N100 fMP4 seek evidence.

## Fragmented MP4 HLS H.264 remux

An fMP4-only capability report now permits automatic or explicit H.264
video copy. The generated Matroska test checks exact decoded first-frame
RGB equality and decodable AAC. Explicit fMP4 remux of VP9 is rejected
before session allocation. Direct WebM playback remains available.

The seek matrix samples H.264 fMP4 remux from MP4, Matroska and MPEG-TS,
including a 45 s GOP. It checks the reported source start, decoded frames
and audio timing across fragments. The AC-3 and E-AC-3 cases request
surround passthrough and verify that fMP4 produces stereo AAC instead.
Their existing MPEG-TS cases still verify six-channel passthrough.

For nonzero remux starts, FFprobe reads a closed, server-generated playlist
containing the initialization asset and first published fragment. Readiness
waits up to 20 s, and the probe retains its 5 s deadline and output cap.
The probe uses session cancellation. The existing measured-start fallback
still applies if the measurement is unavailable or implausible.

Full local verification passed, including 78 browser regressions, 40 Python
tests, CPU media and disposable Nginx. All eight source-matched N100 SSH
checks passed. The fMP4 remux cases ran in the CPU media suite. Physical
VAAPI SDR/HDR ran separately on existing hardware paths. Independent review
confirmed the session cancellation and negotiation/fixture fixes. See
`validation-n100-fmp4-remux.json`.

Browser remux evidence appears below. Broader real media, physical client
playback and hardware fMP4 transcodes remain open.

## Desktop fMP4 remux with a copied-video lead-in — 2026-12-18

A generated 2 s GOP fixture seeks to 5 s. Remux reports the earlier source
start, and the browser regression requires an actual seek event on the
replacement source at the reported lead-in. It checks decoded frames, a
moving playback clock and progress saved in source time.

Firefox and WebKit stalled on the original fMP4 seek. The server now retains
audio pre-roll (`-noaccurate_seek`, fMP4 remux with a nonzero seek only),
probes the original first fragment for its source start, then subtracts the
common leading empty edit from the generated init file before returning the
session. Track-relative offsets are preserved. An oversized, unrecognized or
late init is served unchanged with a warning rather than refused. WebKit
still stalled intermittently with hls.js during repeated experiments, so the
web client uses native HLS for remux on Apple WebKit when available. This
applies to every remux there, including the default MPEG-TS transport.
Chromium also advertised native HLS here but stalled during acceptance, so
it keeps hls.js.

Coverage added: parser unit tests (both edit-list versions, three tracks,
tracks already at zero, size 0/1 and oversized boxes, trailing bytes,
unknown versions, bounded/degrading file handling); an `encoding_args`
check that `-noaccurate_seek` appears only for nonzero fMP4 remux; and in
`real_long_file_seeks_keep_source_timeline_and_av_sync` an assertion that
the served init has no common delay but keeps a nonzero relative A/V delay.
With normalization disabled that assertion fails (delays `[30030, 29909]`).

The first full browser run after the native switch failed the WebKit case
"a 401 to an HLS playlist or a subtitle request also ends the session":
native HLS hides the playlist 401. A media error now checks `/me` and then
re-reads the playlist once. A new case presents an unfinished EVENT
playlist (no ENDLIST, 40 s fixture) and requires a start near 0; WebKit
took the native path and did not start at the live edge here, so the
initial-position correction is defensive and not reproduced in this engine.

Local macOS evidence (Apple Silicon, Playwright Chromium via installed
Chrome, Firefox and WebKit, static FFmpeg 6.0 / FFprobe 4.4 on PATH): the
fMP4 transcode/remux cases passed 3 repeats in all three engines, the
expiry cases 3 repeats, and the unfinished-playlist case 4 repeats. The
final source passed web check/build, format, Clippy (default and all
features), 14 unit and 52 normal API tests plus shutdown, all ignored CPU
media tests (19 API, HDR fallback, subtitle confinement), contract
regeneration with no diff, the benchmark crate check/format, and the full
browser suite twice through (168 of 168 cases,
`--repeat-each=2`). A Python check recorded here at first ran each script
directly and read the wrong exit status, so it was not evidence; the
repository command `python3 -m unittest discover -s scripts -p 'test_*.py'`
was run on 2026-12-19 and passed 40 tests. Independent read-only review
found no blocking issue;
its important findings (native live-edge start, documenting the MPEG-TS
scope) and minor findings were addressed and confirmed in follow-up. WebKit remux
cases take about 6 s against 1–2 s in other engines; this was not profiled.

The N100 SSH rerun was first blocked on 2026-12-18 ("No route to host").
The cause was macOS Local Network permission for the agent's host app, not
the N100. After that was granted, the 2026-12-19 run on the committed source
passed format, Clippy, 14 unit, 52 normal API and the shutdown test, all 21
ignored CPU media tests (including the fMP4 remux seek matrix with the new
served-init assertion), and physical VAAPI SDR and HDR. See
`validation-n100-fmp4-browser-remux.json`. That run's CPU media tests use
generated local fixtures, not SMB or real media, so slow-storage init timing
remains unmeasured. Safari, iOS and physical clients were not tested.

## Native HLS remux startup hold — 2026-12-19

WebKit fMP4 remux cases took about 6 s each in the full browser suite
(test durations, which include setup, a seek and replacement sessions)
against 1–2 s in other engines. A scratch Playwright harness (not in the suite) timed the
click-to-playing interval for remux from 0 and for a seek to 31 s on a
generated 60 s, 2 s GOP, 640x360 H.264/AAC file over loopback on the local
Apple Silicon Mac, with static FFmpeg 6.0 and a debug server binary. Each
cell is the median of 5 runs, in milliseconds.

Playlist logs showed the cause. The session returns once its first segment
exists, so native HLS received an EVENT playlist with 1–2 segments and no
ENDLIST, and waited one 4 s target duration before reloading. hls.js starts
on the first segment. Only native requests carried `X-Playback-Session-Id`.
The server now holds such variant playlist requests until three segments or
ENDLIST, for at most one 4 s target duration. Independent review found that
a first 3 s cap could delay an encoder producing three segments in 3–4 s
by about 3 s (hold expiry plus a full reload). The cap now equals the
target duration, so an expired hold returns when the unheld reload would
have, and the API test covers a third segment arriving at 3.5 s. The table
below was measured with the 3 s cap; every held request there was released
by its third segment well before 3 s. A 5-run WebKit native re-measure with
the final 4 s cap gave medians of 262 (MPEG-TS start), 775 (MPEG-TS seek),
531 (fMP4 start) and 1025 ms (fMP4 seek), all 20 runs reaching the target.

On the final source the full local inventory passed: web check/build,
format, Clippy (default and all features), 15 unit and 53 normal API tests
plus shutdown, all ignored CPU media tests, 40 Python unittest cases,
contract regeneration with no diff, the benchmark crate check/format and
all 84 browser cases. Independent read-only review found one important
issue (the 3 s cap, fixed as above) and minor documentation issues, all
addressed; its follow-up review found nothing blocking or important.

The N100 SSH run on the committed source passed format, Clippy, 15 unit,
53 normal API (including the wall-clock-bounded hold test) and the
shutdown test, all 21 ignored CPU media tests and physical VAAPI SDR/HDR.
See `validation-n100-native-hold.json`. It does not measure native client
startup on the N100. Slower-than-real-time encodes on
native clients (N100 transcodes, SMB remux, iOS) remain unmeasured.

| Engine / player / transport | Start 0 before | Start 0 after | Seek before | Seek after |
|---|---|---|---|---|
| WebKit native MPEG-TS | 4191 | 267 | 4738 | 765 |
| WebKit native fMP4 | 4278 | 508 | 4839 | 1054 |
| WebKit hls.js MPEG-TS | 996 | 1011 | 714 (4/5 ok) | 716 (1/5 ok) |
| WebKit hls.js fMP4 | 4254 | 4256 | 820 | 817 |
| Firefox hls.js MPEG-TS | 595 | 608 | 528 | 534 |
| Firefox hls.js fMP4 | 4265 | 4263 | 4604 | 4594 |
| Chromium hls.js MPEG-TS | 590 | 588 | 509 | 523 |
| Chromium hls.js fMP4 | 261 | 258 | 578 | 581 |

hls.js requests were not held (playlists served in about 3 ms in both
runs). The WebKit hls.js MPEG-TS seek stall is the earlier intermittent
hls.js failure, with the same signature in both runs: no progress until a
reload at about 4.1 s. Its rate varied (1/5 before, 4/5 after). Production
WebKit remux no longer uses that path, but desktop WebKit transcodes still
use hls.js with MPEG-TS by default, so the stall remains an open issue for
them. hls.js fMP4 in Firefox and WebKit still
takes about 4.2–4.6 s after reaching `canplay` in about 250 ms; this is
undiagnosed and separate from the hold.

`native_hls_playlist_is_held_until_it_can_start` covers the hold: no hold
without the header or for the master playlist, release on three segments,
on ENDLIST, a slow third segment at 3.5 s, the one-target-duration bound,
completion, and a prompt 404 when the session stops mid-hold. With the hold disabled it fails. These are local
loopback measurements with a generated file; N100, SMB, real media and
Safari or iOS startup are not measured.

## hls.js fMP4 startup: explicit play and a short playlist hold — 2026-12-19

The same scratch harness and fixture measured hls.js fMP4 remux, which took
about 4.3 s in Firefox and WebKit after reaching `canplay` in about 250 ms.
Per-event timelines showed two causes. First, the `autoplay` attribute waits
for `HAVE_ENOUGH_DATA`; after a seek, Firefox held one buffered fragment at
`HAVE_FUTURE_DATA`, paused, until hls.js reloaded the playlist a target
duration (4 s) later. Second, the first playlist listed one fragment, and
hls.js does not reload sooner, so playback that did start ran out of buffer
and fired `waiting` until that reload (about 1 s in a Chromium seek).

Commit `1c35622` calls `play()` once at
`canplay` for each playback start. Its browser case, an hls.js fMP4 remux
seek that must advance within 3.5 s, failed 3/3 in Firefox and 1/3 in
WebKit without the fix and passed 9/9 with it, before the hold below. With
the hold, the server listed two fragments and Firefox passed without the
fix, so the case now trims the first playlist after the seek to one
unfinished fragment. Without the fix it then failed 3/3 in Firefox (Chromium
passes either way); with it, Chromium and Firefox passed 10/10. It is skipped
on WebKit, where forced hls.js intermittently played without advancing
(1 of 6) even with the fix: the known hls.js stall, not this change. In the harness, Firefox seek
went from 4630 to 640 ms and WebKit start from 4264 to 278 ms (medians of 5).

The server then holds variant playlists for clients without
`X-Playback-Session-Id` until two segments or ENDLIST, for at most 1 s.
Both columns below include the `play()` fix; each cell is the median
click-to-target time in ms, then total stall time across 5 runs.

| Engine / transport / phase | Without hold | With hold |
|---|---|---|
| Chromium fMP4 start | 258, 7890 ms in 4 runs | 386, none |
| Chromium fMP4 seek | 626, 4947 ms in 5 runs | 720, none |
| Firefox fMP4 start | 270, 7784 ms in 4 runs | 390, none |
| Firefox fMP4 seek | 650, 4871 ms in 5 runs | 722, none |
| WebKit fMP4 start | 276, 6550 ms in 4 runs | 386, none |
| WebKit fMP4 seek | 781 (2/5 ok), 1402 ms in 2 runs | 917 (3/5 ok), none |
| MPEG-TS, all engines | unchanged within 20 ms, no stalls | same |

The hold trades about 100–130 ms of fMP4 startup for removing the stalls.
The WebKit seek row is inconclusive: its medians cover only the 2 and 3 of 5
runs that reached the target.
WebKit hls.js seeks that never reach the target (no `waiting` events) are
the separate intermittent hls.js stall noted earlier and remain open for
desktop WebKit transcodes. `variant_playlists_are_held_until_clients_can_start`
covers both client types, including a finished one-segment playlist, a
completed encode and a playlist first published after the 1 s bound (served
at once with one segment); with the MSE threshold set back to one segment it
fails. Independent review found no blocking issue. It flagged that the
browser case no longer guarded the fix with the hold (fixed as above) and
that the docs overstated the hold for slow encoders (now qualified).

It also found that `play()` at `canplay` overrode a pause made before
`canplay`, and that listeners from starts that never reached `canplay`
accumulated. A per-start AbortController now cancels the start on `pause`,
on the next start and in `stopPlayer()`. The new browser case "a pause
before playback can start is kept" delays the first fragment, plays and
pauses before any data arrives, and requires the element to stay paused at
the start: with the App.svelte of `1c35622` it failed in all three engines
(2 runs each, `paused: false`); with the fix it passed 3/3 in each. The
follow-up review found nothing blocking; its minor point (the trim could
consume a late reload of the pre-seek session) is fixed by trimming only
the new session's playlist. Local loopback with a generated file only; slow encoders, N100, SMB
and real media are unmeasured.

The N100 SSH run on `32eda24` (all three commits above) passed format,
Clippy, 15 unit, 53 normal API (including the wall-clock-bounded
`variant_playlists_are_held_until_clients_can_start`) and the shutdown test,
all 21 ignored CPU media tests and physical VAAPI SDR/HDR. See
`validation-n100-hls-start.json` (home path and hostname redacted). It runs
no browser and does not measure hls.js startup or stalls on the N100.


## Filesystem watching with add/update-only reconciliation — 2026-12-19

Library roots are watched (`OVL_WATCH`, on by default; quiet period
`OVL_WATCH_DELAY`, 5 s). Changed paths go, after the quiet period, to the
existing scanner restricted to that subtree. The scanner adds and updates and
never removes, so watching adds no deletion path. A removed file keeps its
record, and a removal event is ignored. A replaced or returning root is
re-watched and fully scanned, which keeps the existing empty-mount rule: no
media in a library with records marks it offline and changes nothing.
Interval scans remain the fallback.

Bounds:
- Linux requests only create, delete, move and close-after-write events.
  macOS FSEvents uses data-modify instead, because it has no close event.
- Symlinks are not followed.
- The 4,096-event queue is drained while a reconcile runs, in its own tracked
  task.
- A queue overflow, in the server or the kernel, schedules full scans.
- More than 256 pending paths in one library become one full scan.
- One scan budget is shared by all paths of a reconcile.
- Root checks and watch placement are bounded blocking calls with an
  in-flight guard.
- Failed watches back off exponentially, from 60 s up to one hour.
- Benchmark launchers set `OVL_WATCH=false`, so their recorded semantics do
  not change.

Tests in `crates/server/tests/watch.rs`, plus unit tests in `watch.rs`:
- a created file, a moved-in directory and a grown file are reconciled
  without a scan request;
- a removed file keeps its record;
- a symlinked file is not indexed;
- a replaced empty root keeps its records, is marked offline, is re-watched
  and then indexes new media;
- a missing root keeps its records and is unwatched;
- with watching off, nothing is reconciled;
- one full reconcile of 1,500 directories, each holding an NFO, schedules no
  second one;
- a directory symlink out of the root produces no reconcile.

Shutdown completes within its bound in each test.

| Run | Source | Result |
|---|---|---|
| macOS (FSEvents), repeated runs | `b32862f`, `8293576`, `c82a047` | watch tests pass |
| N100 (inotify), full validator | `b32862f` | all checks pass; first 3 watch tests pass |
| N100 (inotify), full validator | `8293576` | all checks pass, including 5 watch tests; `docs/validation-n100-watch.json` |
| N100 (inotify), watch tests | `c82a047` plus the symlink test fix | 5 pass |

The mutation runs were on the N100, under inotify, against `c82a047` with the
revised symlink test:

| Mask | Loop while reconciling | Symlinks | Full-reconcile test | Symlink test |
|---|---|---|---|---|
| notify default (opens included) | blocking | followed | **fails**: a full scan scheduled another | **fails** |
| notify default | draining | followed | passes | **fails** |
| reduced | blocking | not followed | passes | passes |
| reduced | draining | not followed | passes | passes |

So each of the two B1 fixes alone prevents the self-scheduling loop, and the
test catches it when both are removed. The first version of the symlink test
created the link after the watch was placed. It passed with symlinks followed,
so it now creates the link first.

Independent review of `b32862f` found one blocking issue and six important
ones:
- **B1, blocking:** the default mask reported every open, so a full scan's
  own walk overflowed the queue and scheduled another, indefinitely.
- **I1:** kernel overflow without a path was dropped.
- **I2:** symlinks were followed.
- **I3:** root probes were unbounded.
- **I4:** failed watches were retried every minute, and walk errors caused
  full scans.
- **I5:** the budgets applied per path.
- **I6:** docs claimed N100 evidence before any was recorded.

All were fixed in `8293576`, along with two minor findings: skipped interval
scans are retried, and files that vanish mid-walk are skipped. The follow-up
review found nothing blocking. Its points were addressed in `c82a047` and the
test fix:
- stalled root checks now warn;
- running out of kernel watches marks the library for a re-watch;
- a reconcile stops at an exhausted budget;
- the busy flag is released by a guard;
- the regression test is large enough to overflow the queue on Linux;
- the symlink test now places the link before the watch.

Not verified:
- SMB/NFS mounts, which may not report remote changes;
- mounts nested inside a root, which are not re-watched;
- trees large enough to exhaust kernel watches;
- watch placement slower than 60 s, which counts as failed;
- metadata-only changes such as `touch -m`, which are not requested;
- production-scale event volumes.

Cleanup reporting: the residual recorded above under the leftover-cleanup
review is resolved in `3000210`. The review found no issues in it.

## Official ratings and parental limits — 2026-12-19

Items can carry an official rating label, from an NFO `<mpaa>` tag or set by
an administrator in the metadata form (`OfficialRating`). Labels map to a
minimum viewer age. They cover US MPA and TV guidelines, the UK BBFC, German
FSK, Australian M and MA15+, and bare ages from 0 to 21. `Rated `, `Rated:`,
country prefixes (before or after `Rated`), hyphens, spaces, a trailing `+`
and case are accepted, and of `US:R / GB:18` the first label is used.

A label that is present but unrecognised is stored with no age. It is hidden
from every viewer with a limit, whatever their unrated setting, because it is
never assumed safe. A title with no label at all follows the viewer's "hide
unrated" setting. Labels with control characters are refused (400); from an
NFO they are treated as unusable (below). An MPA reason ("Rated R for
violence") is read by its rating. A label over 32 characters is stored
truncated, with its age read from the full text.

A manual rating is never replaced by an NFO's. The NFO's label is kept beside
it, so clearing the manual rating applies the NFO's at once, and the
response reports the resulting rating and its source. The metadata form
shows only a manual rating as the field's value. When the NFO supplies the
rating it is shown as the placeholder; under a manual rating the NFO's label
is not shown. The form sends the rating only when the field changed. A title-only
edit therefore no longer turns an NFO rating into a manual one.

An NFO with no `<mpaa>`, an empty one, or no NFO at all removes the NFO's
rating. An NFO that cannot be used never fails open. That covers an
unreadable or non-UTF-8 file, a symlink, an oversized file, an empty or
truncated file (elements left open), broken XML, an unresolvable entity and a
label with control characters. Such an NFO keeps an item's existing rating.
An item with no rating yet is stored as `Unrecognised` with no age, which
hides it from every limited viewer until a usable NFO or a manual rating
replaces it.

A rating that a constraint refuses is logged and skipped, never a reason to
stop the scan. Other database errors still fail the scan, as before. The
first of several `<mpaa>` elements is used, and a repeat no longer breaks
the title and plot import of a new item. A changed `.nfo` makes the
filesystem watcher rescan the media files beside it, so rating edits apply
without waiting for the next interval scan. Each `.nfo` change queues its
fourteen candidate media paths (seven extensions, lower and upper case), so
about eighteen NFO edits in one quiet period reach the 256-path limit and
fall back to a full scan, which stays bounded. Mixed-case extensions such as
`.Mkv` wait for the next scan. Scans never rewrite a known
item's title or plot. Databases created by the first ratings build gain the
NFO label columns at startup.

An administrator sets a viewer's limit with `PUT /users/{id}/parental`. It is
a maximum age, optionally hiding unrated titles, or either one alone. A limit
on an administrator is refused, because administrators see everything.

The limit is loaded with the session on every request, and one SQL predicate
applies it:
- to item lists, the library fast path, search, continue watching and series;
- to music albums, artists and tracks;
- through `locate_item`, which list entries and every item endpoint also go
  through: file, probe, artwork, subtitles, lyrics, progress, telemetry,
  playback start, and the segment re-check of an existing session.

Both tables are additive `ovl_` tables, so the v2 schema and backups are
unchanged. `scripts/backup.py` copies them with the rest of the database.
Rollback caveat: an older binary run against this data ignores
`ovl_parental`, so limited viewers become unrestricted until this version is
restored. The stored limits survive, so verify them after any rollback
rather than assuming they were enforced.

A segment re-check that finds the item hidden (a parental limit or a revoked
grant) cancels the session, so FFmpeg stops and the slot is freed rather than
running until the idle limit. A direct-play `/file` response already in
progress keeps streaming until the client stops. Later range requests are
refused.

Tests:
- `parental_limits_apply_to_every_item_endpoint_and_existing_sessions` uses
  an R-rated, a TV-G and an unrated title, synthetic music tags and a
  pre-existing playback session.
  - Before the limit it takes baselines: file, probe, artwork, lyrics and the
    segment do not answer "media unavailable"; telemetry and progress
    succeed; continue watching lists the title; music lists are non-empty.
  - Under a limit of 13 the R-rated title disappears from every list,
    continue watching included. Each item endpoint answers 404 "media
    unavailable", and telemetry, progress, playback start, subtitles and
    list creation answer 404. The existing session's next segment is refused
    and the session is cancelled.
  - Blocking unrated titles also hides the unlabelled title. A label the
    server does not recognise is hidden even when unrated titles are shown.
    Clearing the limit restores the lists. The administrator is unaffected.
  - Bad ages, a limit on an administrator, a viewer setting their own limit,
    an unknown account, and overlong or control-character labels are
    refused.
- `nfo_ratings_follow_the_nfo_but_never_replace_a_manual_rating` covers:
  import; NFO changes; a manual override held across scans; clearing it,
  which applies the NFO's at once; a title-only edit keeping the NFO source;
  broken XML, a NUL label and a symlinked NFO keeping the last rating; a
  repeated `<mpaa>`; removal; and unknown labels.
- Unit tests cover label parsing (`ratings::tests`), NFO rating extraction
  (`scan::tests`) and the `.nfo`-to-directory watch mapping.
- Browser test "a parental limit set in the UI hides a title rated above it":
  an administrator rates a title and limits a viewer through the UI, and the
  viewer, in a separate browser context, sees only the other title and gets
  404 for the rated one. The full local suite (92 passed, 1 skipped, in
  Chromium, Firefox and Playwright WebKit) passed against a server and UI
  rebuilt from `07f7ae4`. Earlier runs during this work used a stale
  `bin/ovl` or `web/dist`, so they are not counted.

The first run of the API test found a real defect. On the library fast path,
an unqualified `item_id` in the rating subquery bound to the subquery's own
column, so the limit matched every item. The column is now qualified, and the
predicate's documentation requires it.

Query cost: `examples/profile_queries` with 100,000 synthetic items, an
unrestricted viewer, and the in-memory production SQL, comparing `8293576`
with this change. Each figure is the median of 7 runs, with two profile runs
each:

| Query | Before (ms) | After (ms) |
|---|---|---|
| browse, offset 900 | 0.16–0.17 | 0.18–0.19 |
| search "Movie" | 0.31–0.32 | 0.33–0.34 |
| exact title | 0.05 | 0.06 |
| no matches | 0.05–0.06 | 0.07 |

Results are identical, and the plans keep the same index paths with added
primary-key lookups into `ovl_item_ratings`. The cost comes mostly from
returning `official_rating`. For unrestricted viewers the predicate
short-circuits on a bound parameter. This is an in-memory microprofile, not
HTTP or N100 acceptance. The scanner now also does one indexed rating upsert
or delete per scanned file; scan benchmarks were not rerun.

Restricted-viewer worst case: `profile_queries -- 100000 --restricted` rates
nine items in ten R and runs as a viewer limited to 13. Production SQL,
medians of 7 runs, Apple M4, release build, same session:

| Query | Administrator (ms) | Restricted (ms) |
|---|---|---|
| browse, offset 900 | 0.19 | 1.51 |
| search "Movie" | 0.33 | 2.88 |
| exact title | 0.06 | 0.06 |
| no matches | 0.06 | 0.07 |

A page for a limited viewer scans past the hidden titles with a primary-key
lookup each, so its cost grows with the hidden share and the offset. At this
size and offset it stays within a few milliseconds. Deep offsets in a mostly
hidden library cost more, and that was not measured on the N100.

Platform runs:
- N100, over SSH, on `07f7ae4`: environment, format, clippy, integration,
  software-media and physical SDR/HDR (VAAPI driver override) all exited 0.
  The record is in `docs/validation-n100-parental.json`, redacted. Earlier
  N100 runs on `caa8268` and `b67c373` also passed and are superseded.
- Local, on `710d04c` (Apple M4): fmt, clippy and the workspace tests pass.
  The 21 ignored CPU media tests pass with `OVL_ACCELERATOR=cpu`, and the
  Python script tests pass. `710d04c` changed only the column migration, the
  watcher's extension case and the missing-NFO check after the N100 run, and
  was not rerun there.

Reviews: an independent read-only review of `caa8268` found one blocking
issue (a NUL label stopping scans) and several fail-open paths. Two
follow-up reviews then found truncated NFOs and new items with unusable
labels failing open, and four minor issues. All were fixed in `b67c373`,
`07f7ae4` and `710d04c`; the last review reported nothing blocking or
important.

Not covered:
- per-user star ratings, favorites and preferences;
- time-based schedules;
- rating systems beyond those listed, and country-specific label clashes;
  for example a bare `M` is read as Australian M (15);
- series-level ratings, since each episode is rated separately;
- TMDB certifications.

## Live TV: M3U tuners, XMLTV guide and live HLS — 2026-12-19

Administrators add tuners (`POST /livetv/tuners`). Each has an M3U playlist
and an optional XMLTV guide, given as an `http(s)` URL or an absolute local
path. Local paths are canonicalized, refused inside the data directory and
read as bounded regular files. The file type is checked before opening, and
the open is non-blocking, so a FIFO cannot hang a refresh. Downloads follow
at most five redirects. Every load is bounded to 32 MiB and 60 seconds, and
parsing runs on a blocking thread.

A tuner is reloaded when its last load is over 12 hours old. Tuners are
checked 30 s after startup and then hourly, so restarts do not postpone a
refresh. A reload can also be requested (`/refresh`). Only one refresh runs
at a time; an administrator's refresh during another answers 429. An
unreachable source does not remove a new tuner: it is kept with the error
recorded. Only a load or parse that errors out (a timeout, 504, or a failed
worker, 502) removes a tuner while it is being added.

A source that fails to load keeps the last good channels or programmes and
reports the error on the tuner. So does a source that answers 200 with no
channels or programmes for a tuner that had some, such as a sign-in or
expiry page, and a guide that is malformed or truncated, as long as the
kept copy still has current programmes. A guide with no current copy keeps
the programmes parsed before the error, such as a stray `&`, and records the
error. A kept copy still loses programmes that ended more than six hours
ago, so a feed that is always malformed falls back to its partial result
instead of emptying for good (tested). FFmpeg failure output keeps its last
8 KiB from a line start, so no address is cut from its scheme.

Parsing:
- Only `http(s)` channel addresses are kept. A `file://` entry, or any other
  scheme, is dropped.
- Channels are capped at 5,000 across all tuners, and a tuner over the cap
  reports it. Programmes are capped at 200,000. Programmes more than six
  hours past are dropped.
- A programme needs a `start`. A missing `stop` ends at the channel's next
  programme, or one hour after it starts. CDATA text and markup inside titles
  and descriptions are kept.
- XMLTV entities resolve only the predefined and numeric references, so no
  external entity is ever loaded.
- A channel keeps its ID across refreshes. Its identity is its `tvg-id`, or
  else its name, with an occurrence number for repeats. Reordering a
  playlist, adding channels, or a provider rotating tokens in addresses
  therefore keeps channel IDs and open sessions. A refresh changes a
  session's address only for its next start. A channel whose `tvg-id`
  changes (or, without one, whose name changes) gets a new ID, and its open
  sessions end. Channels sharing a `tvg-id` are told apart by order, so
  reordering them swaps their IDs.

Access:
- Administrators always have Live TV. Viewers need a grant
  (`PUT /users/{id}/livetv`).
- Viewers who hide unrated titles are refused, because channels carry no
  ratings.
- Channel lists never include stream addresses.
- The guide endpoint returns one channel's programmes in a window of at most
  48 hours, capped at 5,000 rows.

Playback (`POST /livetv/channels/{id}/playback`):
- A session goes through the same admission as library playback: the stream
  limit, the storage reservation, the per-session workspace quota, the 30 s
  claim window and idle cleanup.
- FFmpeg may open only `http,https,tcp,tls,crypto` and a fixed list of
  demuxers, so a stream address cannot read local files.
- Reads time out after 15 seconds (`rw_timeout`, also passed to HLS segment
  opens). Plain HTTP inputs reconnect, with each retry's delay capped at
  5 s. FFmpeg does not pass the reconnect options to HLS segment opens.
- FFmpeg failure output is logged with every network address replaced by
  `<url>`, because IPTV addresses often carry account credentials.
- The output is a rolling six-segment MPEG-TS HLS window with
  `delete_segments`, so the workspace stays bounded however long a session
  runs.
- Two modes: `transcode` (the default: H.264 veryfast up to 720p, with
  deinterlacing of interlaced frames) and `remux` (video copied).
- Every segment request re-checks access. When access is removed or the
  channel disappears, the request answers 404 and the session is cancelled.
- A session lasts at most 6 hours, the conversion timeout.

Tests:
- `tuners_channels_guide_and_access_follow_the_rules` (`tests/livetv.rs`):
  - administrator-only management, plus rejection of a relative path, an
    `ftp:` playlist, a `file:` guide and unknown fields;
  - a source inside the data directory reporting a load error;
  - the dropped `file://` channel and the expired programme;
  - now-playing, and that no stream address appears in the channel list;
  - grants, the unrated refusal, guide windows and their bounds;
  - channel ID stability, and the last good copy kept when the playlist
    disappears;
  - bad playback modes, administrator grants refused, and cascade removal.
- The same test reorders the playlist with rotated tokens and a new channel,
  and checks that the IDs are kept. It serves HTML in place of the playlist
  and guide, then a truncated guide, and checks that the last copy is kept.
  It refuses guide windows that would overflow.
- `a_live_channel_plays_and_access_removal_ends_the_session` (ignored; needs
  FFmpeg):
  - serves a generated 48 s H.264/AAC MPEG-TS over a local HTTP listener;
  - plays it in both modes and checks for MPEG-TS segments;
  - checks the rolling window: twelve segments are produced, at most six are
    listed, and at most eight segment files exist at once;
  - the one-slot stream limit refuses a second session (429);
  - another account cannot use the session;
  - removing access answers 404 and cancels the session;
  - the slot and workspace are freed.
- `a_live_hls_source_cannot_open_local_files` (ignored) serves an HLS
  playlist whose segment is `file://` to a valid local MPEG-TS. Nothing is
  published. Allowing `file` in the protocol list makes the test fail,
  because the segments are then published.
- `playback::live_tests` checks the FFmpeg protocol allow-list and arguments.
  Unit tests cover XMLTV stop inference, CDATA, markup, truncation and junk,
  and the redaction of addresses from logs.
- Browser test "an administrator adds a tuner and watches a live channel with
  its guide": an administrator adds a tuner from local M3U and XMLTV files
  through the UI. The channel card shows the programme on air; opening it
  shows the guide, and video time advances. Stopping removes the player.
  Chromium, Firefox and Playwright WebKit pass, against a server and UI
  built from this change.

Database cost: the reviewer measured, on an Apple M4 with Python's SQLite
(not the N100), that replacing 200,000 programmes in one transaction took
0.44–0.45 s over two runs, and that the now-playing query for 5,000 channels
took 15–17 ms. A refresh of a guide that large holds the single database
thread for that long, delaying other requests. Batching is not implemented.

Verification of the Live TV and favourites changes:
- Locally (Apple M4, macOS): fmt, clippy, workspace tests and the web check
  pass on every commit through fd60351. The ignored generated-media tests
  (`OVL_ACCELERATOR=cpu`, 23 tests) pass on 03b7fa8 and 4e6d090.
- The full Playwright suite on 4e6d090 builds: 98 passed and 1 skipped
  (Chromium as Chrome, Firefox and Playwright WebKit). On 03b7fa8 two
  cleanup tests failed in every engine. The cause was the new favourites test
  saving a playback mode to the shared test account, which later tests
  inherited. Sign-in in the tests now resets preferences.
- N100 over SSH on 4e6d090: environment, driver override, format, clippy,
  integration, software media, physical SDR and physical HDR all pass. The
  record is in `docs/validation-n100-livetv.json`, redacted. Later commits
  change only error handling, the web player and tests, and were not rerun
  there.
- Independent adversarial reviews: Live TV over four rounds, and
  favourites over four rounds. Neither found a blocking issue. Every
  important and minor finding was fixed, with tests where possible, except
  where noted in each section.

Not covered or not implemented:
- real IPTV sources, HDHomeRun or other tuners, and long sessions;
- remux needs H.264 video (the UI says so), and FFmpeg uses the first video
  stream, which for an HLS source is its first variant;
- N100 live-transcode capacity;
- hardware-accelerated live transcoding;
- channel logos (the content policy blocks remote images, and loading them
  directly would expose viewers' addresses to the logo host);
- multi-audio selection;
- DVR;
- EPG search;
- the rest of the HLS/DASH input matrix beyond MPEG-TS over HTTP.

Viewers' requests never choose an address. Administrators configure them, so
the server will fetch any `http(s)` address an administrator enters,
including LAN hosts. This is intended for local IPTV gateways, and is
documented here as an administrator-trust boundary.

## Favourites, star ratings and preferences — 2026-12-19

Each account can mark items as favourites and give them 1–5 stars
(`PUT /items/{id}/user-data`). It is a partial update: an absent field is
unchanged, and a null `Stars` clears the rating. When both are cleared the
row is removed. Reads and writes go through `locate_item`, so an item hidden
by a revoked grant or a parental limit answers 404. `GET /items?favorites=true`
adds one `EXISTS` filter to the general item query. The filter's parameter
comes after the search argument, so the cached-search parameter swap is
unaffected. The library fast path and the title-index plan are not used for
favourites. Grants and parental limits apply as on every list.

`/me/preferences` stores one JSON object per account, at most 8 KiB, which
the server does not interpret. A non-object is refused (400) and a larger one
gets 413, including a body that only grows past 8 KiB when stored (`1E2`
kept as `100.0`). The web player reads it once per sign-in, keeps other keys
when it saves its playback mode and adaptive choice, and saves nothing if
the read failed. It resets to the defaults on sign-out.

In the player, the favourite and rating controls stay disabled until the
item's values have loaded and while a change is being saved. After a failed
change they show the server's values again. "Favourites only" is offered in
the library view, the only one it filters. `"Favorite": null` is refused.

Both tables (`ovl_user_items`, `ovl_preferences`) are additive and cascade
on account and item deletion. `user_version` stays 2.

Tests:
- `favourites_and_stars_are_per_account_and_follow_current_access`:
  - defaults and partial updates;
  - validation of stars outside 1–5, wrong types and unknown fields;
  - the favourites list, combined with search and the library filter;
  - per-account isolation;
  - a parental limit hiding a favourite and its data;
  - a revoked grant hiding everything;
  - row removal when both values are cleared.
- `preferences_are_a_bounded_object_per_account`: the default, round trips,
  refusal of non-objects, the 8 KiB bound with the earlier value kept,
  per-account isolation, and authentication.
- Browser test "favourites, my rating and playback preferences follow the
  account": favourite, rating and mode set through the UI; the Favourites
  only filter; values restored after a reload. It passes in Chromium,
  Firefox and Playwright WebKit against a server and UI built from this
  change.

Not measured on the N100: the cost of the favourites filter in large
libraries. It is a per-row primary-key `EXISTS` on the general path, so with
fewer favourites than a page it walks the whole title index. The reviewer
measured 6.7–7.0 ms on 100,000 synthetic items with 21 favourites (Python's
SQLite 3.54 on an M-series Mac, three runs). A page that starts from
`ovl_user_items` is not implemented. Shared and smart collections
are not implemented.

## Shared and smart collections — 2026-12-19

An owner can share a collection or playlist with every account (`Shared` on
the list write; queues cannot be shared). Other accounts see it in
`GET /lists` with `mine: false`, and can read it. Only the owner can change
it, delete it or move its cursor; anyone else gets 404, as for a list that
does not exist. Reading a shared list filters its entries by the reader's
grants, parental limit and current media availability, exactly as for the
owner's own lists, so sharing never widens access. For anyone but the owner,
`entry_count` counts only the entries shown, so a reader cannot tell how many
titles are hidden from them. Every list shows its owner's account name, so
readers can see who shared it; sharing therefore reveals that name, which is
also the sign-in name, to every account. The UI says so next to the Share
button, and OWNER-ACTIONS asks whether a separate display name is wanted. `GET /lists` returns up to 100 of the reader's own lists and the
100 most recently changed lists shared by others, so one account sharing
many lists can push older shares out of that window.

A share left on a queue, or filters left on a playlist or queue, count as
absent. An older build, which does not know these tables, could leave them
by changing a list's kind; such a queue is not shown to other readers
(tested). Writes replace the whole list, so a write that leaves out
`Shared` or `Rule` stops sharing or makes an ordinary collection; the web
UI always sends both.

A smart collection is a collection with a `Rule` and no saved titles. The
rule holds the library list's filters: search text, library, series, season,
favourites and continue playing. Only the owner sees the rule; other readers
get `null`, because it can name a library or a search they have no access
to. The UI saves the search last applied, not text still being typed. It is stored as JSON (at most 4 KiB) and
run through the same query as `GET /items`, for whoever opens the list. So a
shared smart collection shows each reader their own favourites and progress,
under their own grants and parental limit, up to 200 titles. Each title then
passes the same per-item check (grants, parental limit, symlinks, mounted
media) as stored lists. A rule naming a library its owner cannot read is
refused when saved (404). The server has no way to delete a library, so a
stored library ID cannot come to mean a different library. A title with
files in several granted libraries can appear once per file, as on
`GET /items`. The web UI saves the current library filters as a
smart collection, and lets the owner share or stop sharing a list. Shared
and smart lists cannot be edited by hand in the UI, and are not offered as
"Add to list" targets.

Both tables (`ovl_list_shares`, `ovl_smart_lists`) are additive and cascade
with their list. `user_version` stays 2.

Tests:
- `shared_and_smart_collections_follow_each_readers_access`:
  - a shared static collection shows a limited reader only the title within
    their grant and parental limit, with an `entry_count` of 1, and the
    owner all three;
  - another reader gets no rule;
  - a share left on a queue is ignored;
  - another account's write, delete and cursor change get 404;
  - unsharing hides the list from the list and from reads;
  - invalid rules, rules with titles, rules on playlists, unknown fields,
    over-long queries and shared queues are refused;
  - a rule naming a library the owner cannot read is refused;
  - a shared favourites rule shows each reader their own favourites;
  - a library-wide rule hides titles above the reader's parental limit;
  - turning a smart collection into an ordinary one drops its rule;
  - revoking the reader's grant empties what they see.
- `a_smart_collection_can_follow_one_season_including_specials`: a series
  rule with season 0, 1 or 2 shows only that season's episodes, the rule
  round-trips with season 0, and a negative season is refused.
- Browser test "a smart collection saved from library filters is shared with
  another account": it saves a library filter as a smart collection, shares
  it, and checks that a second account in its own browser context sees it as
  shared, read-only, with its titles. It passes in Chromium, Firefox and
  Playwright WebKit.

Verification on 6a11cd3 (the review fixes):
- Locally (Apple M4, macOS): fmt, clippy, workspace tests and the web check
  pass. The full Playwright suite passes: 101 passed and 1 skipped
  (Chromium as Chrome, Firefox and Playwright WebKit). The ignored
  generated-media tests (`OVL_ACCELERATOR=cpu`, 23 tests) pass.
- N100 over SSH: environment, driver override, format, clippy, integration,
  software media, physical SDR and physical HDR all pass. The record is in
  `docs/validation-n100-collections.json`, redacted. The later season, search
  and accessibility fixes (913bd0f, 7b311ad) were checked locally only.
- Independent adversarial review over three rounds. The first found two
  important leaks (hidden-title counts and the rule shown to readers), fixed
  in 6a11cd3 with tests. No finding remains open.

Not implemented: sharing with chosen accounts or groups, sorting or rating
rules, and more than 200 titles in a smart collection. Not measured: the
cost of opening a smart collection beyond that of the equivalent
`GET /items` page plus up to 200 per-item checks.

## Administrator activity: sessions, playback history and scheduled work — 2026-12-19

`GET /admin/activity` (administrators only; others get 403) returns:
- **sessions:** every session the server runs (remux, transcode and Live
  TV), with its account, title (a channel for Live TV), mode, start, last
  request, encoder state and accelerator. Direct play sends the file as it
  is and has no server session, so it is not listed; the UI says so;
- **history:** the 100 most recent plays;
- **totals:** plays per account over the last 30 days, reused for up to 60
  seconds;
- **tasks:** the library scan (running, interval, and when the last full
  scan finished; watched reconciles are not counted), the Live TV refresh
  (interval and each tuner's last refresh and error) and the per-minute
  expiry and cleanup.

A play is a title an account started, by any mode including direct play.
Starting the same title again within 10 minutes of the play's latest restart,
as a seek or a track change does in remux and transcode, is the same play,
so a long film with regular seeks stays one play (tested). The start time is
taken when playback starts, and the window applies either side of it, so
starts recorded slightly out of order still merge. Each play adds one row
to `ovl_playback_history`: account, item or channel ID, a title snapshot,
mode, whether it is live, and the start time. Plays are recorded by a
tracked background task: playback start never waits for the database, so a
request dropped during start cannot leave a registered session behind (the
review found this in the first version, where start awaited the record). A
recording failure is logged and never affects playback. History is
best-effort under load: recording shares the database queue (64 waiting
calls), so when it is full a play is dropped and logged rather than delaying
other requests. The per-minute
maintenance removes rows older than 90 days and all but the newest 100,000.
Only administrators can read the history; accounts cannot see their own.
Titles stay in the history after an account loses access to them. The table
is additive and its rows go with their account. `user_version` stays 2.

`DELETE /admin/sessions/{id}` stops any session, cancels its FFmpeg process
and answers once the process has been reaped. If cleanup takes over 30
seconds it answers 504; the stop has still been requested. An unknown
session gets 404. The stop is logged with the administrator's ID.

The web UI has an Activity section for administrators, without the library
filters. It reloads every 15 seconds and ignores responses that a newer load
has replaced. It stops polling when left, or after a 403 when the account is
no longer an administrator. A failed refresh keeps the last answer and says
so in the view, without touching the page's own error message. Each session has a "Stop <title> for <account>"
button, disabled while its stop is in progress.

Cost, measured on an Apple M4 with Python's SQLite 3.54, not the server's
bundled SQLite, and not on the N100:
- the two retention deletes at the 100,000-row cap with nothing to remove:
  median 0.39 ms (0.36–0.41 ms over 20 runs). The row cap walks the primary
  key with an `OFFSET`, so its cost grows with the cap;
- the reviewer measured the totals query over 100,000 rows across 30 days
  and 50 accounts: median 20.8 ms (19.8–22.6 ms over 20 runs). It holds the
  single database thread for that long, so it is cached for 60 seconds.
  The N100 is likely several times slower;
- the repeat check on each start, over 100,000 rows: the reviewer measured
  a full table scan at a median of 2.41 ms (1.88–4.14 ms over 30 runs)
  without an index on `(user_id, last_seen)`, and 0.004 ms with it. The
  index is in place. The check runs off the request path, on the database
  thread.

Tests:
- `administrators_see_and_stop_sessions_and_history_is_bounded`:
  - non-administrators get 403 for the dashboard and the stop, and
    unauthenticated requests 401, with the session left running;
  - a restart within 10 minutes is merged, an earlier start is a new play,
    and each account's plays are separate;
  - four restarts 500 s apart are one play;
  - a play 31 days old is in the history but not the totals, and totals are
    ordered by plays, then name;
  - recording returns at once while the database thread is held, and the
    play lands once it is released;
  - the session, the history, the totals and the task list are reported,
    including the last scan's finish time;
  - the stop removes the session after its task has reaped it, and a second
    stop gets 404;
  - retention removes a row older than 90 days and keeps exactly the newest
    100,000 of 100,011 rows (the same newest and oldest IDs).
- `a_live_channel_plays_and_access_removal_ends_the_session` (ignored; needs
  FFmpeg) checks that a real live session appears with its channel name and
  mode, and in the history.
- Browser test "an administrator sees what is playing and stops it from
  Activity": a remux session started through the API is shown with its
  history entry, and stopping it from the page ends it (its playlist then
  answers 404). It passes in Chromium, Firefox and Playwright WebKit.

Verification:
- Locally (Apple M4, macOS) on 4e1a418: fmt, clippy, workspace tests and the
  web check pass. The full Playwright suite passes: 104 passed and 1 skipped
  (Chromium as Chrome, Firefox and Playwright WebKit). The ignored
  generated-media tests (`OVL_ACCELERATOR=cpu`, 23 tests) pass.
- On 2ce473d one run had two browser failures. The Activity test failed in
  every engine because it looked for the episode's current title while the
  play kept its earlier one; the test now matches the series, episode and
  account. The favourites test failed once in WebKit with no error shown:
  the click on "Add to favourites" left the button unchanged. Review found
  no path in that test that re-opens the player, so the guard added in
  4e1a418 (a read cannot undo a later save) is hardening, not a shown cause.
  The trace was not kept, and the failure did not recur in the next full
  run. It is recorded here as unexplained.
- N100 over SSH on 4e1a418: environment, driver override, format, clippy,
  integration, software media, physical SDR and physical HDR all pass. The
  record is in `docs/validation-n100-activity.json`, redacted. 2606748 only
  changes the web player and a browser test; the full Playwright suite on
  its build passes as well (104 passed, 1 skipped, three engines).
- Independent adversarial review over four rounds. The first found a
  blocking regression (a dropped start request could strand a registered
  session); later rounds found play counting and a full-table scan per
  start. All are fixed with tests or measurements, and none remain open.
- Databases created by the unpushed 9e78535 or 2ce473d builds lack
  `last_seen` and cannot record plays; recreate them. The pushed branch
  never had the table.

Not tested: that the maintenance loop calls the retention (it runs inside
the existing per-minute database call). Not implemented: notifications and
history for each account to see its own. Schedules and the CSV export are in
the next section.

## Administrator schedules and play-history export — 2026-12-20

`PUT /admin/schedules/{name}` (administrators only) sets the interval of
`library-scan` (60 seconds, the same floor as `OVL_SCAN_INTERVAL`, to 30
days or the configured default if longer) or `live-tv-refresh` (1 hour to 30
days; tuners are checked hourly, so a stale guide can wait up to an hour
more). The body must name `interval_seconds`; null returns to the default
(`OVL_SCAN_INTERVAL`, 6 hours if unset, or 12 hours). Malformed JSON, a
missing or unknown field and an out-of-range interval all get 400 with an
error body, as elsewhere in the API. Each task reports whether it is
overridden, which stays true for an override equal to the default.

Overrides are kept in the additive `ovl_schedules` table and read once at
startup through a read-only connection with a 5-second busy timeout. A row
for an unknown task or out of range is ignored and logged, and an unreadable
table leaves the defaults and is logged. Task names are checked by the
server, not the table, so later tasks need no new table. A change is stored
and then applied on the database thread, so concurrent changes take effect
in the order they were stored, and it wakes both schedulers. The next
interval scan is due one interval after the last interval scan (or startup):
shortening the interval past that point starts the scan immediately. A scan
still running when one is due is retried each minute, as before. The
maintenance task stays every minute and is not configurable. Each change is
logged with the administrator's ID. `user_version` stays 2. Backups copy the
table with the rest of the database, and a restored server reads it at
startup (by construction; not separately tested).

`GET /admin/activity/history.csv` (administrators only) streams the
retained play history, most recently recorded first: `started_utc` (RFC
3339; empty if out of range), account, title, mode and live (yes or no),
with CRLF line endings and no byte-order mark. Account names and titles are
cut to 500 characters, and new plays store titles at that length, so each
5,000-row chunk stays bounded whatever an item's metadata holds. Text fields
are quoted with quotes doubled, and a field starting with `=`, `+`, `-`, `@`,
tab or carriage return gets a leading apostrophe so spreadsheets read it as
text. Full-width or space-prefixed formula characters are not altered. Each
chunk is read and formatted in one database call, so neither the database
thread nor the request executor holds the whole history. At most about two
chunks are in server memory (the one being sent and the next); the worst
case is roughly 20 MB per chunk with 500 four-byte characters in both text
fields, and the database thread's time per chunk is not measured. A busy
database queue gets one retry after 200 ms. A second failure, or the server
stopping, aborts the body with an error rather than ending it, so a client
never mistakes a cut-off export for a complete one (both tested). One export
runs at a time, until its body ends or the client disconnects; another gets
429. A client that stops reading keeps the slot, and can hold graceful
shutdown open, until its connection fails, as with media responses. The
browser builds the downloaded file in memory, up to the retained history's
size.
Rows recorded or pruned during an export are left out, never repeated. The
Activity view fetches the file and saves it, or shows the error if the
request fails.

The Activity view shows each configurable interval in minutes, exactly
(90 seconds shows as 1.5), with the browser's own range check, a "Save"
button named for its task and, when overridden, a button to return to the
default.

Tests:
- `administrators_set_schedules_that_apply_at_once_and_survive_a_restart`:
  - viewers get 403 and anonymous requests 401;
  - 400 for out-of-range intervals (59 s, 30 days + 1 s, Live TV under an
    hour), a negative value, an unknown field, an empty object, a string
    body and malformed JSON; 404 for maintenance and unknown names;
  - with an hour-long interval no scan runs in the first (paused-clock)
    minute; setting 60 seconds then starts the overdue scan within 5 seconds.
    Without the change signal the next wake-up would be a minute away;
  - overrides survive a restart; the default follows the restarted server's
    configuration; clearing an override restores it and removes its row; an
    override equal to the default reports as overridden;
  - at startup, a too-short stored interval and an unknown task are ignored,
    and a 40-day configured default raises the maximum to 40 days.
- `a_shorter_refresh_interval_refreshes_stale_tuners_at_once` (Live TV): a
  tuner loaded three hours ago is left alone under the 12-hour default and
  refreshed within 5 seconds of setting an hourly interval, without waiting
  for the hourly check.
- `administrators_export_play_history_as_csv`: 403/401; a header-only file
  with no plays; 12,003 rows across three database reads, newest first, with
  exact timestamps; formula prefixes on an account name and a title, a
  doubled quote and a comma; a 2,000-character title cut to 500; the content
  type and attachment name; 429 while an unread response holds the slot, and
  200 once it is dropped.
- `an_export_cut_short_fails_instead_of_ending_cleanly`: after the header,
  stopping the server and shutting the database each make reading the rest
  of the body fail.
- Browser test "an administrator changes a schedule and downloads the play
  history" (Chromium as Chrome, Firefox, Playwright WebKit): saves 90
  minutes for the Live TV refresh, checks the browser refuses 30, returns to
  the default and downloads the CSV with its header.

Not done: schedules by time of day or per library, notifications (owner
decision 6), and report formats other than play-history CSV.

Verification:
- Locally (Apple M4, macOS): on 9e889ee, fmt, clippy and workspace tests
  pass. On 71276f4 (9e889ee only changes the export's shutdown ending, its
  test and docs), the web check and build, the full Playwright suite (107
  passed, 1 skipped; Chromium as Chrome, Firefox, Playwright WebKit), the
  ignored generated-media tests (`OVL_ACCELERATOR=cpu`, 23 tests) and the
  Python suite (40 tests) pass.
- On da07380 one full browser run failed "player cleanup that never answers
  does not block the next title or signing out" once in WebKit: the test ran
  its fake clock through the 10-second progress-save timeout while a real
  save was still in flight, so the app correctly showed its save-timeout
  alert. The test now waits for progress saves first (940a5ad); 15 repeated
  runs across three engines pass.
- N100 over SSH on 9e889ee: environment, driver override, format, clippy,
  integration, software media, physical SDR and physical HDR all pass. The
  record is in `docs/validation-n100-schedules.json`, redacted.
- Independent adversarial review over two rounds. The first found unbounded
  export memory and a loose request body (both fixed); the second found that
  a shutdown ended an export cleanly, so a browser could save a cut-off file
  as complete (fixed and tested). No findings remain open.

## Signed-in devices — 2026-12-20

Each sign-in now records, in the additive `ovl_session_info` table, a random
32-character public ID (never the token or its hash), the sign-in time and
the browser's User-Agent cut to 200 characters. The row is written in the
same transaction as the session. It has no foreign key: the first version
had one, and the restore script, whose Python SQLite connection leaves keys
unenforced, deleted the sessions, left the details behind and then failed
its own foreign-key check. Every read joins on a live session instead, so
details of an ended session are never shown or usable, and the per-minute
maintenance deletes them. The restore script clears the table with the
sessions. Older binaries ignore the table. `user_version` stays 2. No last-used time is
kept: it would need a database write on authenticated requests, which was
not measured and is left out.

- `GET /me/sessions`: the caller's live sign-ins, newest first, at most 200,
  marking the one making the request (by Bearer token or cookie, as
  authentication resolves it); sessions from before this change have no
  details and are only counted (`earlier`), and recorded sign-ins beyond the
  200 listed are counted as `unlisted`. These queries filter `sessions` by
  account without an index, so each scans the live sessions (bounded by
  sign-ins within a day); not measured.
- `DELETE /me/sessions/{id}`: signs out one of the caller's own sessions; it
  ends at once. Another account's ID gets 404.
- `POST /me/sessions/sign-out-others`: removes every other session of the
  caller's, including earlier ones, and keeps the requesting one.
- `DELETE /users/{id}/sessions` (administrators): signs an account out
  everywhere, logged with the administrator's ID; 404 for an unknown account.
  Used on your own account it ends the request's own session too.

The web UI has a "Signed-in devices" panel for every account, and "Sign
<account> out everywhere" in the administrator's account editor, with no
confirmation step; used on your own account, the page signs out at once.
The restore script finds the table through `sqlite_master`, so it works with
SQLite older than 3.33. The device
label is whatever the browser reports, and the UI says so.

Tests:
- `accounts_see_and_sign_out_their_own_sessions`: two sign-ins with
  different User-Agents (one cut from 300 to 200 characters), an earlier
  session counted but not listed, an expired session hidden; public IDs are
  32 characters and unrelated to the tokens and their hashes; another
  account's list does not show them and its delete gets 404 without
  effect; signing out one session makes its token fail with 401 at once;
  signing out the others keeps the caller's; administrator sign-out ends the
  account's sessions, viewers get 403 and unknown accounts 404; details of
  a logged-out session and of sessions deleted with keys off are not
  listed, and maintenance removes them.
- `session_listing_edges_and_signing_yourself_out_everywhere`: a sign-in
  without a User-Agent has an empty label; cookie authentication marks the
  current session; 207 recorded sign-ins list 200 and count 7 as unlisted;
  an administrator signing themselves out everywhere removes all 207, and
  the request's own token then gets 401.
- `live_backup_restore_preserves_lists_and_revokes_sessions` now also checks
  that a restored database has no sign-in details, and the Python restore
  tests pass.
- Browser test "an account sees its signed-in devices and signs the others
  out" (Chromium as Chrome, Firefox, Playwright WebKit): a second browser
  context signs in with its own User-Agent, appears in the panel, and is
  signed out by "Sign out all other sessions" while this device stays.

Not done: last-used times, network addresses, naming devices, and playback
device management or remote control.

Verification:
- Locally (Apple M4, macOS) on 8c74b02: fmt, clippy, workspace tests, the
  web check and build, the Python suite (40 tests) and the full Playwright
  suite (110 passed, 1 skipped; Chromium as Chrome, Firefox, Playwright
  WebKit) pass. On 62b69bb the ignored generated-media tests
  (`OVL_ACCELERATOR=cpu`, 23 tests) pass; 8c74b02 changes no media code.
- N100 over SSH on 8c74b02: environment, driver override, format, clippy,
  integration, software media, physical SDR and physical HDR all pass. The
  record is in `docs/validation-n100-sessions.json`, redacted.
- Independent adversarial review over two rounds, with no blocking
  findings. Fixed: the restore script's table lookup for SQLite before 3.33,
  the uncounted sign-ins beyond the listing cap, signing yourself out
  everywhere leaving the page signed in, and the status line's
  announcements; missing edge tests were added. Accepted and documented:
  unindexed session lookups (unmeasured), no confirmation step, and counts
  read outside one transaction (one response can be off by one during a
  concurrent sign-in). No browser test covers signing yourself out
  everywhere; the API test does.

## Live TV channel logos — 2026-12-20

The page's content policy allows images only from this server, so a
playlist's `tvg-logo` addresses could not be shown, and showing them
directly would have each browser contact the playlist's image hosts.
`GET /livetv/channels/{id}/logo` serves the logo instead, for accounts that
may watch Live TV (others get 403). The server:
- fetches only `http(s)` logos; a logo naming a local path is never read
  (404), as is a channel without one;
- uses one HTTP client, named by its User-Agent (`OpenVideoLibrary/<version>`;
  common image hosts refuse requests without one, and playlist and guide
  fetches now send it too), with no Referer;
- allows 10 seconds and 3 redirects per fetch, and 4 fetches at once (a
  request waits up to 10 seconds for a slot, then gets 503). A fetch ends
  with its request: if the client goes away, the slot is freed and nothing
  is cached, so a slow host is asked again next time;
- reads at most 512 KiB and serves only PNG, JPEG, GIF or WebP, recognised
  by their signatures and served with that type; SVG and anything else are
  refused (502), so a logo cannot carry script;
- keeps logos in memory for 24 hours and failures for 10 minutes, within
  16 MiB and 2,000 entries, evicting the oldest first. The budget counts
  each image and its address, and images are stored without spare buffer
  capacity. A request that waited
  for a slot reuses an answer cached meanwhile, but simultaneous requests
  for the same uncached logo can each fetch it (up to the four slots).

Logo addresses come from playlists an administrator added, so the server
fetches whatever addresses those playlists name, including private ones
and wherever their redirects lead, as it already does for their streams.
Any account allowed Live TV can make it fetch every logo the playlists name,
by viewing the channels; the slots and failure cache bound how often. Responses keep the API's
`Cache-Control: no-store`, so browsers ask again on each view and the server
cache answers. The channel list shows the logo beside the channel number, or the number
alone when there is none or it fails; each reload of the list tries failed
logos again.

Tests:
- `channel_logos_are_fetched_checked_and_cached_by_the_server`: 401 and 403
  before Live TV access; a PNG served with its type three times from one
  fetch; SVG, a 512 KiB + 1 byte image and a 500 answer refused with 502,
  the failure fetched only once; an image of exactly 512 KiB accepted; the
  fetch names the server in its User-Agent; no logo, a local file and an
  unknown channel get 404; a cached logo gets 403 once the viewer has a
  parental block on unrated titles or loses Live TV access; a deleted
  tuner's channel gets 404.
- `logo_types_are_recognised_by_signature` and the cache unit test (byte
  and entry budgets, oldest-first eviction, replacement without double
  counting).
- The Live TV browser test now gives its channel a logo from a local HTTP
  source and checks the card shows the decoded 1×1 image (Chromium as
  Chrome, Firefox, Playwright WebKit).

Not tested: a saturated slot pool (503), the 10-second fetch limit and the
redirect limit. Not done: hardware live transcoding, tuner discovery and
DVR.

Verification:
- Locally (Apple M4, macOS) on 7d6d95d: fmt, clippy, workspace tests, the
  web check and build and the full Playwright suite (110 passed, 1 skipped;
  Chromium as Chrome, Firefox, Playwright WebKit) pass; the Live TV browser
  test checks the logo and number stay inside the card at a 420-pixel-wide
  window. On 2af1c2d the ignored generated-media tests
  (`OVL_ACCELERATOR=cpu`, 23 tests) pass; later commits change no media code.
- N100 over SSH on 2af1c2d and again on 7d6d95d: environment, driver
  override, format, clippy, integration, software media, physical SDR and
  physical HDR all pass. The 7d6d95d record is in
  `docs/validation-n100-logos.json`, redacted.
- Independent adversarial review over two rounds, with no blocking
  findings. Fixed: logo, playlist and guide fetches sent no User-Agent, so
  common image hosts would refuse them; cached images could hold up to twice
  their size in spare capacity, and addresses were not counted; a failed
  logo stayed hidden until the page was reopened; the channel number
  disappeared behind a logo; a new client per fetch and a Referer on
  redirects; the layout of small cards; a client that cannot be built is
  now logged. No findings remain open.

## Film versions and extras — 2026-12-20

`GET /api/v1/items/{id}/related` lists a film's versions and extras, found
from its folder in a movie library in the way Jellyfin names them. Nothing is
merged: every version and extra stays an ordinary item with its own progress,
favourites, access and rating checks, and the scanner is unchanged.

- Versions: in a film's folder `Name (Year)/`, the file named exactly as the
  folder and files named `Name (Year) - Label`. Names are compared exactly
  (case included). The list is empty unless the caller can see at least two;
  the plain one comes first, then labels in order.
- Extras: files directly inside the folder's `Trailers`, `Extras`,
  `Behind The Scenes`, `Deleted Scenes`, `Featurettes`, `Interviews`,
  `Scenes`, `Shorts`, `Samples`, `Clips` or `Other` subfolders (any case).
  Deeper files and other subfolders are not extras. Also, files directly in
  the folder named with an extra's ending after something else (any case):
  - `-`, `.`, `_` or a space and `trailer` or `sample`;
  - `-` and `scene`, `clip`, `interview`, `behindthescenes`, `deleted`,
    `deletedscene`, `featurette`, `short`, `other` or `extra`;
  - or named exactly `trailer` or `sample`.

  These rules are recalled from Jellyfin's naming options, not checked
  against its source. Such a file is listed under the folder it stands for
  (Trailers, Behind The Scenes and so on). A file that is a version by name
  stays one: the folder's own name (a folder `Pre-Clip/` with
  `Pre-Clip.mkv`), or `Name (Year) - Label` whatever the label ends in
  (`- Trailer`, `- Theatrical-Short`). Jellyfin would treat some of these
  differently.
- Only a film that is itself a version of its folder has a family; an extra, a
  stray file, a loose file in a flat folder, a file directly in the library's
  own folder and any item in a TV library get empty lists.
- The lookup is a range on the path index over the folder's files at most one
  folder deep, under the caller's library access and rating limit, returning
  at most 2,000 rows. Deeper files are excluded in the query, so they cannot
  use up the cap, but they are still read: the work grows with every file
  under that one film folder, not with the library. A single folder with more
  than 2,000 versions and extras would be cut short in path order. An item the caller cannot see is 404, as
  elsewhere.
- Measured on an Apple M4 with 200,000 files in one library, two per film
  folder (21 runs of the
  prepared query, warm cache, a temporary test not kept in the tree): median
  0.002 ms with the path range, 10.8 ms (10.7 to 11.4) for the first version,
  whose `f.library_id=?` term made SQLite read every file of the library by
  the library index. The test
  `film_families_skip_other_libraries_deep_files_and_the_library_root`
  asserts the query plan is a path range with no temporary sort.
- The player shows a Version picker, which opens the chosen version and keeps
  a playing queue, and an Extras list; an extra offers a way back to its
  film. Responses for an earlier item or another account are ignored.

Tests:
- `related::tests::versions_and_extras_follow_the_folder` covers the naming
  rules, including empty labels, a missing separator, other case, nested and
  unknown subfolders.
- `versions_and_extras_come_from_a_films_folder_under_each_readers_access`
  (crates/server/tests/api.rs) builds a folder with two versions, two extras,
  a stray file, a nested file, a similar folder name, a loose file and a TV
  library. It checks both versions see the same family, the non-films get
  empty lists, a viewer without the library gets 404, and a rating limit
  hiding one version leaves no choice, keeps the extras and makes the hidden
  version 404.
- `film_families_skip_other_libraries_deep_files_and_the_library_root` checks a
  file of another library under the same path is excluded, more than 2,000
  deeper files sorting first do not hide the versions, a file named after the
  library's own folder has no family, a rating limit hides an extra, and the
  query plan. Removing the path-range form, the depth filter or the root check
  each makes it fail.
- The browser test "a film offers its other versions and its extras" scans a
  real folder, switches version from the picker and opens the trailer.

Extras named by suffix were added afterwards (above). They are covered by the
`related::tests` unit test and by
`film_families_skip_other_libraries_deep_files_and_the_library_root`: listed
first by path, under Trailers, still listed for a limited viewer, and with no
family of their own.

Review: no blocking findings. Fixed:
- Important: a film whose folder name ends in an extra's ending
  (`Pre-Clip`) lost its own main file to the extras, and labelled versions
  such as `- Theatrical-Short` did too. Names that are versions are now
  checked first.
- Important: `.` and `_` were accepted for every kind. They are now limited
  to the recalled Jellyfin rule above.
- Minor: a non-ASCII name and these conflicts are tested.

Recorded, not fixed: a file with no extension, such as `Film (2020).trailer`,
reads its last dotted part as the extension.

The follow-up review found no blocking or important findings. Recorded:
- Folder names are matched case-sensitively. A folder `Pre-clip/` holding
  `Pre-Clip.mkv` lists that file as an extra of nothing. Before, it had no
  family either.
- A space-joined name such as `Free Sample.mkv` in a film's folder is a
  Samples extra, by the recalled rule.

Verification of extras named by their ending:
- Locally (Apple M4, macOS) on f171608, all passed:
  - fmt, clippy and the workspace tests;
  - the Python regressions (40) and the ignored generated-media tests (26);
  - the web check and build;
  - Playwright: 119 passed, 1 skipped.
- N100 over SSH on f171608: all eight checks pass. The redacted record is in
  `docs/validation-n100-extras.json`.
- 5de9459 changed documentation only.

Not done: versions of TV episodes, progress shared across versions, edition
metadata from NFO and a choice of default version.

Verification:
- Locally (Apple M4, macOS) on cd40b5b: fmt, clippy, workspace tests, Python
  regressions (40), the ignored generated-media tests (`OVL_ACCELERATOR=cpu`,
  23 passed), the web check and build, and the full Playwright suite (113
  passed, 1 skipped; Chromium as Chrome, Firefox, Playwright WebKit). a3e79c6
  changes only this section's wording.
- N100 over SSH on 50a4e0b and again on a3e79c6: environment, driver
  override, format, clippy, integration, software media, physical SDR and
  physical HDR all pass. The a3e79c6 record is in
  `docs/validation-n100-versions.json`, redacted.
- Independent adversarial review over two rounds, with no blocking findings.
  Fixed: the lookup read every file of the library through the library index
  (now a path range, with a query-plan assertion and the measurement above);
  a file directly in the library's folder was taken for a film folder; deep
  files could use up the 2,000-row cap; a late answer could apply to another
  item or account; switching version ended a playing queue; the picker
  flickered and an extra had no way back. The follow-up's two wording points
  (what the lookup reads, and the measured folder size) are corrected. No
  findings remain open.

## Live TV recordings (DVR) — 2026-12-20

Recordings of Live TV channels, scheduled from a channel's guide (a Record
button per programme) or for the next hour, and listed with cancel, stop and
delete. They are written only when an administrator configures a recording
folder (`OVL_RECORDINGS`); without one, recording is off and nothing is
written.

- Folder: checked before each schedule and each recording. It must exist, be
  a folder, be separate from the data folder (neither inside the other) and
  not lie inside a library's folder; a library that would contain it is
  refused when added. It may itself be a library's folder, so recordings can
  be browsed and played: that is the one library folder the server writes
  to, and only because an administrator made it both (the exception to
  read-only media, stated in README). Files being recorded carry a
  `.partial` suffix, which the scanner ignores, and are renamed when done.
- Unmounted folders: each recording notes the folder it was written into
  (its resolved path), and a marker file (`.ovl-recordings`) is written when
  a recording first starts there. Once recordings exist in that folder, a
  folder without the marker (an unmounted share's mount point, say) is
  unavailable: nothing is recorded into it, and deletion and retention leave
  those records alone. To bring back a folder whose marker was lost (copied
  without hidden files, say), an administrator creates an empty
  `.ovl-recordings` file in it. Records from a folder used before can still
  be deleted, record only, as their files are not reachable; a new folder is
  not held to an old one's marker. The marker cannot help while the folder
  holds no recordings (on first use, or after the last is deleted or
  expired): a share unmounted when a recording then starts is recorded into
  the bare mount point. Filesystem checks of the folder time out after 10 seconds and
  count as unavailable. A library is checked against the recording folder
  when added only if the folder resolves at the time; recording itself
  refuses a folder inside a library whenever it starts.
- Files: MPEG-TS stream copies of one video and one audio track (as live
  playback takes them, so an HLS master playlist is not fetched in every
  variant), named from the title (at most 150 bytes of it), start and ID with
  only letters, digits and a few plain characters. The server creates each
  file itself (create-new) and hands FFmpeg the open file as `pipe:3`, so
  FFmpeg never opens a path in the folder. The FFmpeg input is the Live TV
  one: network protocols and stream formats only. Deleting or expiring a
  recording removes only a regular file directly in the folder; a link or
  other entry is left in place.
- Bounds: at most 12 hours each, at most 30 days ahead, at most 100 waiting
  and 1,000 in all per account, at most `OVL_MAX_RECORDINGS` (2, at most 16)
  at any moment, counted over the whole requested time when scheduling (back
  to back is no overlap). A recording due while all slots are busy waits for
  one to end, and fails only if its own end passes first; as a running
  recording may run up to 30 seconds past its end, the next can start that
  much late. Each running
  recording checks free space against `OVL_MIN_FREE_BYTES` every 5 seconds
  and its owner's Live TV access every 30 seconds, and stops when either
  fails, keeping what was recorded. FFmpeg ends a recording at its length (in
  stream time); one still running 30 seconds after its end is ended by the
  clock. Cancellation and shutdown kill and reap FFmpeg, and shutdown waits
  for it. A server killed outright (SIGKILL) leaves FFmpeg running until its
  length, as for every FFmpeg the server starts; recovery then continues the
  recording alongside it.
- Permissions: every endpoint requires Live TV access as it stands. Accounts
  see and change their own recordings; administrators see and change all.
  Another account's recording is not found. Overlap is counted across all
  accounts, so one account can fill the slots for the times it books; the
  scheduling refusal says only how many are booked.
- Recovery and retention: a recording cut short by a restart becomes
  interrupted, its partial file renamed and kept (or removed when empty),
  and continues in a new recording if its end is more than a minute ahead. A
  scheduled recording whose end passed before it could start fails. A
  recording whose owner is deleted while it runs has its file removed with
  its record. With `OVL_RECORDING_KEEP`, finished recordings older than that
  are deleted hourly with their files, oldest first, up to 1,000 a pass; one
  whose file cannot be removed is skipped.
- Status: a recording that reaches its length is completed; one stopped on
  request is completed with "stopped early". One whose FFmpeg ends before the
  scheduled end fails with "the stream ended early" if it ran less than half
  of its length, and is otherwise completed with a note (a source sent
  faster than real time ends early too). A source sent at more than twice
  real time is therefore reported as ended early even when it recorded its
  full length; the file is kept either way. Errors fail it with the reason,
  keeping any file. A recording's file is noted before it is created, so a
  crash between the two leaves nothing untracked; a recording that could not
  be settled keeps its partial name.

Tests:
- `dvr::tests` covers overlap counting and file names, including long names
  in other scripts.
- `recordings_are_scheduled_within_their_limits_and_permissions`
  (crates/server/tests/livetv.rs): off without a folder; a folder inside a
  library refused, and a library containing it refused when added; the data
  folder inside the recording folder and the reverse refused; a folder
  reached through a link resolved (scheduling alone writes nothing there),
  and the folder itself accepted as a library; Live TV required; bad bodies, times,
  lengths, titles, channels and Seconds; the overlap limit including back to
  back and a freed slot; default and trimmed titles; own and administrator
  lists; another account's recording not found for stop and delete;
  cancelling twice; the 100 and 1,000 limits; losing Live TV.
- `recordings_recover_after_a_restart_and_old_ones_are_removed_safely`:
  interrupted with its size and a continuation, an ended one not continued, a
  partial file renamed and an empty one removed, a missed one failed, a
  channel whose address is a local file refused when its recording starts,
  retention deleting an old file and leaving a link's target and the link
  alone, and deleting a finished recording's file.
- `a_recording_folder_without_its_marker_is_left_alone`: with recordings in
  that folder and no marker, scheduling and deleting answer 503, retention
  keeps the record, nothing is written, and a record from a previous folder
  is still deleted (record only).
- `a_new_recording_folder_is_not_held_to_an_old_ones_marker`: records from
  another folder do not block scheduling into a fresh one.
- `a_recording_copies_the_channel_and_stops_on_request` (ignored, FFmpeg,
  one slot): a short recording completes as an MPEG-TS file of the reported
  size with no partial file left; two back-to-back recordings both complete;
  running recordings cannot be deleted; stopping one keeps its file; a
  viewer losing Live TV mid-recording ends it; shutdown mid-recording
  finishes within 30 seconds and leaves it for recovery.
- Browser: "an administrator records a programme from the guide and manages
  recordings" records a guide programme from a paced local stream to
  completion, deletes it, stops a next-hour recording while it records
  (keeping it), and cancels and deletes a later one. The browser's request
  helper now accepts empty 204 answers, which it treated as failures.

Not done: series and keyword rules, start and end padding, per-recording
retention, transcoding recordings, fair shares of slots between accounts,
and acceptance against a real IPTV source or tuner (owner action). The
free-space stop during a recording has no test (only the check before it
starts).

Verification:
- Locally (Apple M4, macOS) on 2f0470c: fmt, clippy, workspace tests, Python
  regressions (40), the ignored generated-media tests (`OVL_ACCELERATOR=cpu`,
  24 passed, including the FFmpeg recording test), the web check and build,
  and the full Playwright suite (116 passed, 1 skipped; Chromium as Chrome,
  Firefox, Playwright WebKit). The earlier 28a7a89 run also passed in full.
- N100 over SSH on 8d726fa and again on 2f0470c: environment, driver
  override, format, clippy, integration, software media, physical SDR and
  physical HDR all pass. The 2f0470c record is in
  `docs/validation-n100-dvr.json`, redacted. The N100 checks do not include
  the ignored FFmpeg recording test.
- Independent adversarial review over three rounds, with no blocking
  findings. Fixed from the first: Stop answered 202 with no body, which the
  web UI showed as an error; a recording due while every slot was busy
  failed instead of waiting; the end was judged by the clock while FFmpeg
  ended by stream time; every HLS variant was recorded; long names in other
  scripts exceeded file-name limits; a library added later could contain the
  folder; files being recorded were visible to the scanner; an unmounted
  share would be recorded into; plus a per-account total, a stop race,
  retries when saving a result, orphaned files of deleted owners, empty
  partial files after a restart, time-bounded filesystem checks, retention
  stuck on failing files, a fallback title, clock-free next-hour recordings,
  unique button names and ordered list reads. From the second: the marker
  check covered every folder, locking out a new folder or a lost marker
  (records now note their folder); concurrent marker creation; the marker
  written at scheduling; partial names kept when unsettled; a file noted
  before it is created; streams that died early marked completed. From the
  third: a table from the earlier commits gained its column on upgrade
  (tested), and the marker and fast-source limits are stated above. No
  findings remain open; the documented limits are the remaining trade-offs.

## Discovery filters — 2026-12-20

The library list (`GET /api/v1/items`) and smart collections take three more
filters:
- `watched=true|false`: the reader's own watched state.
- `stars=1..5`: titles the reader rated at least that many stars.
- `sort=added`: the newest additions first. Items keep their id across scans,
  so a higher id was added later; title order stays the default.
Other values are refused (400), in the query and in a smart collection's
rule. Each filter runs inside the same query as the existing grant and
parental checks, so it cannot show a title the reader could not otherwise
see. The web library view offers them as Watched, Stars and Sort choices, and
"Save as smart collection" keeps them.

Genres and years were added afterwards (next section). Not done: people
and studios, and automated matching.

Tests:
- `discovery_filters_watched_state_stars_and_newest_first` (API): each filter
  alone and combined with library, search and paging; another account's
  watched state and stars do not count; bad values refused; a parental limit
  still hides a title under every filter; a smart collection keeps and runs
  the filters for its reader, and refuses bad ones.
- `shared_and_smart_collections_follow_each_readers_access`: updated, as
  `Sort` is now a rule field. An unknown field and a bad sort are still
  refused.
- Playwright "library filters find unwatched, starred and newest titles and
  save them" (Chromium as Chrome, Firefox, Playwright WebKit): the view
  matches the server's answer for each choice, and the saved smart
  collection keeps `{"Stars":3,"Sort":"added"}`.

Query profile (`cargo run --locked --release --example profile_queries --
100000 --discovery`, with and without `--restricted`, and with `--sparse` or
`--near`; Apple M4, macOS 27.2.1, in-memory bundled SQLite; 100,000 items in
one library; another account has progress on every title. Dense: a third
watched and one in five starred by the reader. Ten matches: ten watched and
ten starred (five stars). 1,999 matches: just under the census bound.
Offset 900, limit 100; seven executions per query, three runs. Not HTTP,
N100 or OS-cold acceptance. Median execution range across the three runs,
in milliseconds:

| Reader | Data | Filters | Median range (ms) |
| --- | --- | --- | --- |
| administrator | dense | `sort=added` | 0.28–0.30 |
| administrator | dense | `library=1&sort=added` | 0.26–0.27 |
| administrator | dense | `watched=false` | 0.48–0.49 |
| administrator | dense | `library=1&watched=false` | 0.39–0.40 |
| administrator | dense | `watched=true` | 0.90–0.91 |
| administrator | dense | `library=1&watched=true` | 0.69–0.70 |
| administrator | dense | `q=Movie&watched=true` | 1.33–1.36 |
| administrator | dense | `sort=added&watched=true` | 0.83–0.84 |
| administrator | dense | `stars=4` | 1.95–2.02 |
| administrator | dense | `library=1&stars=4` | 1.74–1.81 |
| administrator | dense | `sort=added&stars=4` | 1.85–1.91 |
| administrator | dense | `q=Movie&stars=4` | 3.70–3.85 |
| administrator | ten matches | `sort=added` | 0.23–0.24 |
| administrator | ten matches | `library=1&sort=added` | 0.21–0.21 |
| administrator | ten matches | `watched=false` | 0.26–0.26 |
| administrator | ten matches | `library=1&watched=false` | 0.21–0.22 |
| administrator | ten matches | `watched=true` | 0.05–0.06 |
| administrator | ten matches | `library=1&watched=true` | 0.06–0.06 |
| administrator | ten matches | `q=Movie&watched=true` | 33.43–34.67 |
| administrator | ten matches | `sort=added&watched=true` | 0.05–0.05 |
| administrator | ten matches | `stars=4` | 0.05–0.06 |
| administrator | ten matches | `library=1&stars=4` | 0.05–0.06 |
| administrator | ten matches | `sort=added&stars=4` | 0.04–0.05 |
| administrator | ten matches | `q=Movie&stars=4` | 19.36–20.25 |
| administrator | 1,999 matches | `sort=added` | 0.25–0.26 |
| administrator | 1,999 matches | `library=1&sort=added` | 0.23–0.24 |
| administrator | 1,999 matches | `watched=false` | 0.28–0.28 |
| administrator | 1,999 matches | `library=1&watched=false` | 0.24–0.24 |
| administrator | 1,999 matches | `watched=true` | 1.57–1.58 |
| administrator | 1,999 matches | `library=1&watched=true` | 1.51–1.56 |
| administrator | 1,999 matches | `q=Movie&watched=true` | 17.93–18.09 |
| administrator | 1,999 matches | `sort=added&watched=true` | 0.69–0.70 |
| administrator | 1,999 matches | `stars=4` | 1.46–1.48 |
| administrator | 1,999 matches | `library=1&stars=4` | 1.43–1.45 |
| administrator | 1,999 matches | `sort=added&stars=4` | 0.57–0.57 |
| administrator | 1,999 matches | `q=Movie&stars=4` | 11.99–12.13 |
| viewer, nine in ten hidden | dense | `sort=added` | 1.53–1.55 |
| viewer, nine in ten hidden | dense | `library=1&sort=added` | 2.60–2.65 |
| viewer, nine in ten hidden | dense | `watched=false` | 2.52–2.57 |
| viewer, nine in ten hidden | dense | `library=1&watched=false` | 2.27–2.31 |
| viewer, nine in ten hidden | dense | `watched=true` | 4.84–4.98 |
| viewer, nine in ten hidden | dense | `library=1&watched=true` | 4.44–4.46 |
| viewer, nine in ten hidden | dense | `q=Movie&watched=true` | 9.15–9.29 |
| viewer, nine in ten hidden | dense | `sort=added&watched=true` | 4.58–4.61 |
| viewer, nine in ten hidden | dense | `stars=4` | 4.18–4.35 |
| viewer, nine in ten hidden | dense | `library=1&stars=4` | 3.48–3.63 |
| viewer, nine in ten hidden | dense | `sort=added&stars=4` | 3.91–4.04 |
| viewer, nine in ten hidden | dense | `q=Movie&stars=4` | 7.78–7.91 |
| viewer, nine in ten hidden | ten matches | `sort=added` | 1.47–1.53 |
| viewer, nine in ten hidden | ten matches | `library=1&sort=added` | 2.56–2.64 |
| viewer, nine in ten hidden | ten matches | `watched=false` | 1.59–1.64 |
| viewer, nine in ten hidden | ten matches | `library=1&watched=false` | 1.42–1.50 |
| viewer, nine in ten hidden | ten matches | `watched=true` | 0.05–0.06 |
| viewer, nine in ten hidden | ten matches | `library=1&watched=true` | 0.06–0.06 |
| viewer, nine in ten hidden | ten matches | `q=Movie&watched=true` | 29.09–29.82 |
| viewer, nine in ten hidden | ten matches | `sort=added&watched=true` | 0.04–0.05 |
| viewer, nine in ten hidden | ten matches | `stars=4` | 0.05–0.06 |
| viewer, nine in ten hidden | ten matches | `library=1&stars=4` | 0.05–0.06 |
| viewer, nine in ten hidden | ten matches | `sort=added&stars=4` | 0.04–0.04 |
| viewer, nine in ten hidden | ten matches | `q=Movie&stars=4` | 20.05–20.42 |
| viewer, nine in ten hidden | 1,999 matches | `sort=added` | 1.49–1.51 |
| viewer, nine in ten hidden | 1,999 matches | `library=1&sort=added` | 2.58–2.59 |
| viewer, nine in ten hidden | 1,999 matches | `watched=false` | 1.62–1.64 |
| viewer, nine in ten hidden | 1,999 matches | `library=1&watched=false` | 1.49–1.49 |
| viewer, nine in ten hidden | 1,999 matches | `watched=true` | 1.49–1.53 |
| viewer, nine in ten hidden | 1,999 matches | `library=1&watched=true` | 1.34–1.38 |
| viewer, nine in ten hidden | 1,999 matches | `q=Movie&watched=true` | 29.37–30.15 |
| viewer, nine in ten hidden | 1,999 matches | `sort=added&watched=true` | 0.71–0.72 |
| viewer, nine in ten hidden | 1,999 matches | `stars=4` | 1.46–1.52 |
| viewer, nine in ten hidden | 1,999 matches | `library=1&stars=4` | 1.32–1.53 |
| viewer, nine in ten hidden | 1,999 matches | `sort=added&stars=4` | 0.66–0.68 |
| viewer, nine in ten hidden | 1,999 matches | `q=Movie&stars=4` | 24.76–25.72 |

Plans:
- Newest first within one library first sorted the whole library in a
  temporary B-tree (51 ms); ordering by the media file's item id lets the
  `(library_id, item_id)` index give the order (0.25 ms).
- Watched state and stars are checked on each row while the library index,
  title index or search plan gives the order. An independent review found
  that a library combined with Unwatched or Stars had fallen back to a sort
  of the whole library (7.6 ms on 50,000 titles in its measurement); the
  library index now applies to them too.
- Without a search, when the reader has fewer than 2,000 watched or starred
  titles (a census that stops at that count; it reads the reader's own
  progress rows until then, as the index has no watched column), the query
  starts from those rows and sorts them: ten matches went from 5–16 ms to
  0.05 ms, and 1,999 take about 1.5 ms. Other accounts' rows are not read.
- With a search, the search's own plans are kept and each row is checked.
  A first version also started from the reader's rows with a search, but
  the follow-up review measured the per-row search at about 1.3 ms a row:
  2.5 s just under the bound. That was removed. The slowest measured case
  is now a broad search over 100,000 titles with ten matches (about 34 ms,
  reading every title), with no step at the bound. Unwatched with nearly
  everything watched also reads every title.
- The default profile's queries are unchanged (0.06–0.33 ms).

Notes:
- "Added" is per file path: a file renamed or moved is found as a new
  title, which counts as newest and starts with no watched state or stars
  (as before this change).
- Smart collections saved with these filters store `Watched`, `Stars` or
  `Sort` in their rule. A build from before this change refuses unknown
  rule fields, so after a downgrade, or a restore of a newer backup onto an
  older build, such a collection cannot be read (500) until it is saved
  again without them. Older rules read as before.
- `sort=added` takes precedence over the series and continue orders in the
  API; the web client leaves it out while a series is open, so episodes
  stay in order.
- Tests added after the review:
  `discovery_filters_answer_alike_for_few_and_many_matches_and_follow_grants`
  checks both plans (2,100 more titles pass the census bound) give the
  same titles, with two libraries, searches, newest first and grant
  removal. A mutation breaking the row-by-row watched check fails it.

## Genre and year filters — 2026-12-20

The scan reads a title's year and genres from its sidecar NFO, read through
the existing anchored, size-bounded open. Only direct children of the root
element count, so an `<actor>`'s or a set's nested elements do not:
- Year: `<year>`, else the year of `<premiered>`, else the last "(YYYY)" in
  the video's file name (not for music). It must be 1800 to 2200, otherwise
  there is none.
- Genres: each `<genre>`, also split at `/`, `|` and `;`, with whitespace
  collapsed. Duplicates are dropped ignoring ASCII case (as the stored
  column compares them). Each genre is at most 64 characters, with no
  control characters or the invisible formatting characters listed in
  `scan::hidden`. A value holding markup is
  dropped. A title keeps at most 20.
- An NFO that cannot be read or parsed (for example not UTF-8, a symlink,
  over 1 MiB, or cut short) keeps what is stored, like the rating. A title
  with no stored year still gets its file name's year. A title with no NFO has no genres
  and keeps only its file name's year (none for music).
- They are written only when they change: genres are compared as exact sets.
  The write happens in the same transaction as the file's other updates.
  They are stored in the additive `ovl_item_details` and `ovl_item_genres`
  tables, which cascade with the item; `user_version` stays 2. An existing
  library gets them at its next scan.
- Episodes rarely carry `<genre>`, because Kodi puts it in `tvshow.nfo`. An
  episode whose own NFO names no genres takes those of the nearest
  `tvshow.nfo`. It looks in the episode's folder and up to two parents (a
  season folder, the series folder), never above the library root.
  - Each folder is read once a scan, through the same anchored, bounded open.
  - An unreadable or broken `tvshow.nfo` keeps the stored genres, while the
    episode's own year still applies. A removed one clears the inherited
    genres.
  - A `tvshow.nfo` caught mid-rewrite (deleted, then written) clears them
    until the next scan, as for an episode's own NFO.
  - A `tvshow.nfo` with no genres stops the search rather than falling
    through to a parent. One in the library root serves any episode up to
    two folders below it.
  - The watcher rescans the folder of a created or edited `tvshow.nfo`. It
    ignores removals, as for every file, so a removed one applies at the
    next full scan. Only the exact lowercase name counts, as the scan reads
    it.
  - Editing a `tvshow.nfo` in the library root rescans the whole library
    within the watcher's budget. As with any scan that starts from the root,
    a file removed during that walk fails it, and the watcher backs off and
    retries. Records are kept.
  - `episodes_take_their_series_genres_from_tvshow_nfo` (API) covers:
    - a season folder;
    - an episode's own genres winning;
    - a `tvshow.nfo` above the root being ignored;
    - broken and removed files;
    - a symlinked `tvshow.nfo` (refused by the anchored open) keeping the
      genres while a changed and then removed episode year still applies.
      Before the review that year stayed frozen, and the test fails on that
      code.
    - With inheritance turned off, the test fails.
  - `a_changed_tvshow_nfo_gives_its_episodes_genres` (watch) covers a
    written `tvshow.nfo` reaching an existing episode with no scan request.
    It times out with the old mapping.
  - Review: no blocking findings. Fixed:
    - Important: the frozen episode year.
    - Important: the watcher not applying `tvshow.nfo`.
    - Minor: test gaps.
  - Follow-up review: no blocking or important findings. Fixed: the watcher
    matched any case of the name. Recorded: the root case above.
  - Recorded, not fixed: no check that the `tvshow.nfo` belongs to the
    episode's series; one path allocated per folder level for every episode,
    even when cached; extra file checks
    outside the scan's visit budget (bounded by the folders walked; NAS cost
    not measured).
  - Verification:
    - Locally (Apple M4, macOS) on df6f6e2, everything passed: fmt, clippy,
      the workspace tests, the Python regressions (40), the ignored
      generated-media tests (26), the web check and build, and Playwright
      (119 passed, 1 skipped).
    - Later commits: cfd579d (exact-name watcher match) reran only the
      watcher unit and integration tests. c0f819c changed only a test.
    - N100 over SSH on df6f6e2: integration failed. One watcher test,
      `a_directory_symlink_out_of_the_root_is_not_watched`, read its
      reconcile-count baseline before the count for its own marker file
      rose. It then took that rise for a change outside the root; its check
      that the outside file was not indexed passed. The test now waits for
      the count to settle (c0f819c).
    - N100 on c0f819c: all eight checks pass. The redacted record is in
      `docs/validation-n100-tvshow.json`.

`GET /api/v1/items` and smart collection rules take `genre` and
`year_from`/`year_to` (`Genre`, `YearFrom`, `YearTo` in a rule):
- `genre` is matched ignoring ASCII case, with surrounding spaces ignored.
- Out-of-range years, a start after the end, or a genre over 64 characters
  are refused (400).
- A title with no year is left out by a year range.
- Items carry `year`.

`GET /api/v1/genres` lists each genre that at least one title the caller may
see has:
- library grants and parental limits apply, optionally in one library;
- each name is in that title's spelling, so a hidden title's spelling never
  shows;
- at most 500 names, from at most 20,000 in the index;
- no counts: counting read every genre row of every title, 58–110 ms at three
  genres a title and 350–660 ms at twenty, as the review found.

The web library view adds a Genre choice (for the chosen library; a chosen
genre the new library lacks is dropped) and From/To year boxes, and shows the year on film cards. "Save as smart collection"
keeps them. Rolling back to an earlier build makes a smart collection saved
with these fields unreadable (500 for that list only), as for `Sort`.

Query plans follow the earlier filters. A filter is checked on each row, so
the library and title plans stay. When a genre or a year range has under
2,000 titles (a census stopping at the bound) and there is no search, the
query starts from that genre's or range's rows instead. The genre list walks
the genre index one name at a time. For each name it looks for the first
visible title. Walking names costs a read of every row of each name the
reader cannot see; reading the reachable titles' genres costs a read of
each of their rows. So a reader who may open at most half the files (two
counts over covering indexes, about 1 ms at 100,000 files) is answered from
those titles, and others walk the names. The bound depends on two things:
how evenly genres are spread across titles, and how many titles a parental
limit hides.
- With similar genres per title and few titles hidden by a parental limit,
  either plan reads at most about half of all genre rows.
- The choice counts files, not genre rows. So if titles outside the reach
  carry many more genres than those inside, the name walk reads more than
  half.
- The parental limit is not in the counts. A reader who can reach most
  libraries, with a limit that hides most titles, is walked by name and can
  read up to every genre row.

Before this choice, walking names cost 98–1,070 ms for a small library or a
reader granted only one. Reading titles for the whole of 100,000 titles cost
90 ms at three genres a title and 620 ms at twenty. So half the server is
roughly 45–310 ms. The parental case can approach 90–620 ms or more, since
the walk also checks each visible name twice. These worst cases are
extrapolated from the measured ends, not measured.

Measured with the in-memory profiler
(`cargo run --locked --release --example profile_queries -- 100000
--discovery`, plus `--restricted`, `--sparse`, `--near`, `--many-genres`, or
`--many-genres --restricted`). Setup:
- Apple M4, macOS; 100,000 titles; offset 900; seven runs each.
- Every title has a year and three genres from 305 names (twenty with
  `--many-genres`).
- "Rare" has 10 titles (1,999 with `--near`).
- "Elsewhere" has 3,000 titles, all in a second library, with the same
  pool genres. A fourth account may open only that library.
- `--restricted` hides nine titles in ten from the reader.

This is SQL only, not HTTP and not the N100.

| Query | Median, ms (range across modes) |
| --- | --- |
| A common genre (a quarter of titles), alone or in one library | 0.7–1.1; 2.9–4.8 restricted |
| A common genre with a broad search | 1.5–1.7; 7.0–7.7 restricted |
| A rare genre (10 titles), alone, in one library or newest first | 0.05–0.07 |
| A rare genre near the bound (1,999 titles) | 0.6–1.6 |
| A rare genre with a broad search | 14–34 |
| A genre past the bound with no titles in the library or year range asked for | 14–19 |
| A year range of eleven years | 1.3–1.5; 7.3–8.2 restricted |
| One year (833 titles) | 0.9–1.4 |
| One year with a broad search | 24–25 |
| The genre list, all libraries or the large one | 1.4–1.8; 8.7–9.2 restricted at twenty genres a title; 39–63 restricted at three |
| The genre list, the small library or the reader granted only it | 2.0–2.3; 12.3–13.1 at twenty genres a title |

When the reader can reach most files, each genre they cannot see costs a
full read of that genre's rows. In the restricted profile, nine titles in
ten are hidden by the parental limit and most genres have no visible title,
which gives 63 ms at three genres a title. The slowest filters are a sparse filter with a search
that matches every title (up to about 34 ms). This is the same shape and
bound as the stars-with-search case above. The profiler times the production
SQL (`api::item_query`, `api::GENRES_SQL`) and records each plan.

Tests:
- `nfo_years_and_genres_are_bounded_and_fail_closed` and
  `file_names_give_a_year_in_brackets` (unit) cover:
  - the year order and implausible years;
  - nested elements and markup inside a value;
  - invisible formatting characters;
  - splitting, and ASCII-only de-duplication;
  - the length, count and control-character limits;
  - broken, truncated and unknown-entity NFOs keeping what is stored, with
    the file name's year.
- `genres_and_years_come_from_nfos_and_file_names_and_follow_access` (API)
  covers:
  - two libraries, one not granted;
  - genre case, nested genres ignored, years from `<year>`, `<premiered>` and
    the file name, combined filters and `year` on rows;
  - 400s, and a genre of only spaces being no filter;
  - the genre list for a reader and an administrator, and per library;
  - a parental limit, blocked unrated titles and an unknown label, each
    applied alike to the list and the filter, with a hidden title's spelling
    not shown;
  - a smart collection's rule, and bad rules refused;
  - rescans that change, keep (broken NFO) and clear (NFO removed);
  - a new title with a non-UTF-8 NFO getting its file name's year;
  - genres differing only outside ASCII case being kept.
  - An unchanged rescan writes no genre rows, counted by a temporary
    trigger. Comparing sorted lists, as before the review, wrote six rows
    and fails it.
- `both_genre_list_plans_name_the_same_visible_genres` (API) covers:
  - 5,000 files in a granted library, plus an ungranted one, to force the
    name walk;
  - for six reader, grant and parental cases, the chosen plan and both
    plans name the same genres;
  - the visible spelling is shown, never the hidden one;
  - the plan chosen in each case is asserted.
  - Removing the parental check from the name walk fails it.
- `a_music_nfo_removed_clears_its_genres` (API): a music NFO removed clears
  its genres and year, and no year is taken from a music file's name.
- `discovery_filters_answer_alike_for_few_and_many_matches_and_follow_grants`
  (API) also checks genre and year filters: alone, in a library, with a
  search and newest first, both under and past the census bound. Replacing
  the many-match genre clause with no check fails it ("few: genre=Noir&
  q=Films").
- Playwright (Chromium as Chrome, Firefox, WebKit), "library filters find
  unwatched, starred and newest titles and save them", adds:
  - a fixture NFO giving the second episode a genre and year;
  - the Genre choice, and the year boxes narrowing the view to that episode;
  - a from-after-to range showing the server's error;
  - the saved rule.

Independent review: no blocking findings. Disposition:
- Fixed:
  - Important: the genre list was slower than profiled (one genre per title
    had been profiled). It no longer counts, and the profile now uses three
    or twenty genres per title.
  - Important: genres differing only outside ASCII case were rewritten on
    every scan.
  - Minor: stale music genres after an NFO was removed.
  - Minor: no file-name year for a new title whose NFO cannot be read.
  - Minor: markup and invisible characters in names.
  - Minor: whitespace-only genres.
  - Minor: the web genre list not following the chosen library.
  - Minor: the untested parental paths and worst cases.
- Follow-up review: no blocking findings. Fixed:
  - Important: small libraries and readers with few grants still walked
    every name; they are now answered from their titles (above).
  - Minor: a chosen genre that the new list lacks is dropped.
  - Minor: more invisible characters are refused.
  - Minor: a rule's genre is counted after trimming.
  - Minor: the bound is 20,000 names exactly.
  - Minor: an existing title with no stored year gets its file name's year.
  - Recorded, not fixed: for a visible name, the name walk runs its check
    twice.
- Third follow-up: no blocking findings. Fixed:
  - Important: a reach of 5,000 files or more, with most genres elsewhere,
    still walked names. The plan now follows the reader's share of all
    files, and the worst case above is stated.
  - Minor: the web view compares genres ignoring ASCII case only, as the
    server does.
  - Recorded, not fixed: the two plans may show different visible spellings
    of a name.
- Fourth follow-up: no blocking findings. The plan choice and counts were
  verified. Two important findings were about the docs: the "at most half"
  bound ignored the parental limit and uneven genres per title. They are
  restated above, with the parental worst case marked as extrapolated, not
  measured.
- Recorded: case is folded for ASCII only; the list picks any visible
  title's spelling; `tvshow.nfo` was not read (since added, above); a list saved with these fields
  is unreadable after a rollback; the genre list is not refreshed after a
  scan until the page reloads or the library changes; a fractional year in a
  year box is refused (400).

Verification of the genre and year filters:
- Locally (Apple M4, macOS) on 6099a42: fmt, clippy, workspace tests,
  Python regressions (40), the ignored generated-media tests
  (`OVL_ACCELERATOR=cpu`, 26 passed), the web check and build, and the full
  Playwright suite (119 passed, 1 skipped; Chromium as Chrome, Firefox,
  Playwright WebKit).
- The run on cc353e5 failed one test in all three browsers: the film
  versions test, which named the card without the year the card now shows.
  Its expectation was updated in 6099a42.
- N100 over SSH on 6099a42 (and on cc353e5): environment, driver override,
  format, clippy, integration, software media, physical SDR and physical
  HDR all pass. The redacted record is in
  `docs/validation-n100-genres.json`.
- 6a81692 changed only documentation and a code comment after those runs.
- Not run: HTTP or N100 measurement of the genre queries, and the
  extrapolated worst cases above.

## Daily schedule times — 2026-12-20

The library scan and the Live TV guide refresh can run daily at a time of
day instead of by their interval: `PUT /api/v1/admin/schedules/{name}` takes
`daily_at` ("HH:MM", or null to return to the interval) beside
`interval_seconds`; either may be left out, but not both. Both are applied
in one transaction, or neither. The time is in the server's local time zone,
read through SQLite (the system zone, or `TZ`; container images run on UTC
unless it is set). Activity reports each task's `daily_at`, its `next_run`
and the server's `utc_offset_seconds`; the web Activity view sets and clears
the time and shows it with the zone. Times are stored in a new additive
table, `ovl_schedule_times`; a build without it runs every task by its
interval.

Behaviour:
- Library scan: on every pass of its loop (at least each minute, through
  the maintenance tick, and when woken at the daily time) the latest daily
  slot is worked out from the wall clock; a slot that has passed since the
  last one run runs at once, so a late wake (a busy minute, a resumed
  suspend) still runs it, and a clock stepping back repeats nothing. Several
  missed slots run once. Slots that passed before the server started or the
  time was set are not run late: a server that is off at the daily time
  scans at the next one (or by the watcher). Which slot last ran is kept in
  memory only, so a clock stepping back across a restart can run a slot
  again. A scan already running when
  the time comes is retried each minute, as for intervals. While a daily
  time is set the interval scan does not run; clearing it returns to the
  interval, which runs at once if overdue. Wall-clock changes apply within a
  minute; a change of the system time zone may need a restart, as the C
  library may keep the zone it read.
- Live TV refresh: tuners not loaded since the latest daily time are
  refreshed, checked hourly and woken at the next daily time. Unlike the
  scan, this catches up after downtime, as each tuner records when it was
  loaded.
- A time a clock change skips or repeats (daylight saving) runs once, at
  about that time. The independent review checked SQLite's mapping by hand:
  Europe/London 2026-03-29 01:00 and 01:30 map an hour early, America/New
  York 2026-03-08 02:00 and 02:30 an hour late, America/Santiago 2026-09-06
  00:00 and 00:30 to 01:00 and 01:30, Australia/Lord_Howe 2026-10-04 02:00
  to 01:30: each a single run. No test pins these dates.
- The container image now installs `tzdata`, so `TZ` names a zone there
  (without zone data, glibc treats an unknown `TZ` as UTC). The image was
  not rebuilt here; see the platform image checks.

Tests:
- `schedule::tests::daily_slots_fall_at_the_local_time_around_now`: for
  several times and dates, the latest and next slots fall on either side of
  now, at that local time, about a day apart. Run with the default zone and
  with `TZ=Europe/London`, `TZ=America/St_Johns` (half-hour offset) and
  `TZ=Pacific/Chatham` (45-minute offset): all pass.
  `times_of_day_are_strict`: HH:MM only, 00:00 to 23:59.
  `each_passed_daily_slot_runs_once`: not run late when set or started
  after a slot; a slot noticed late runs once; a clock stepping back
  repeats nothing; several missed slots run once; a new time, or a return
  to the interval, starts afresh.
- `administrators_set_a_daily_time_that_survives_a_restart`: administrators
  only; malformed times, extra fields, an empty body and a bad interval
  beside a good time refused, storing nothing; setting keeps the interval;
  `next_run` is at the local time and within a day; kept across a restart;
  cleared alone or together with the interval.
- `a_daily_refresh_time_refreshes_tuners_not_loaded_since_it`: a tuner
  loaded after the latest slot is left (though a one-hour interval would
  refresh it), and one loaded before it is refreshed when the change wakes
  the check. The load times are set from the slot the server computes, so
  the test holds across clock changes (also run with
  `TZ=America/New_York` and `TZ=Australia/Lord_Howe`).
- Review: the first version kept only the next slot, so a minute tick that
  woke just after the slot (about one start in 60, every day), a busy
  database, or a resumed suspend could skip the day's scan with no log. The
  loop now runs any slot passed since the last one run, with an info log.
- Ignored, real clock (`a_daily_scan_time_starts_the_scan_at_that_minute`):
  with the daily time set to the next minute, no scan runs before it and the
  scan runs within that minute (passed locally in 61 s).
- The existing interval tests pass unchanged; Playwright "an administrator
  changes a schedule and downloads the play history" sets and clears a daily
  time in the Activity view (Chromium as Chrome, Firefox, Playwright WebKit).

Not done: schedules per library, and weekly or other calendars.

## M4A lyrics and M4A/Ogg embedded covers — 2026-12-20

Embedded lyrics now include M4A (`©lyr`, which FFprobe reports as
`lyrics`), and embedded covers include M4A cover atoms and Ogg (Vorbis or
Opus) `METADATA_BLOCK_PICTURE` comments, beside MP3 and FLAC. The music tag,
lyrics and cover probes now read the opened file as an inherited handle
(`/dev/fd/3`) with a file-only protocol whitelist, as the video probes do,
instead of on stdin, and allow only the demuxer for the file's extension
(lyrics did allow all four until the review). The inspection permit
is still held until the child has exited. Reading through stdin also worked
for MP4 files with their index at the end (FFmpeg read through the audio):
the extended test's M4A tag check passes on the previous code too, so no
earlier tag failure is claimed; the handle lets FFmpeg seek instead.

Test: `real_music_library_tags_playback_and_current_grants` (ignored,
generated media, `OVL_ACCELERATOR=cpu`) now gives the M4A fixture an
attached cover and the Ogg and Opus fixtures a `METADATA_BLOCK_PICTURE`
cover, checks the M4A fixture has its index after the audio, checks its
stored tags, and expects embedded lyrics from M4A and a 512×256 PNG cover
from every format but WAV (still 404). Against the previous `media.rs` and
`lyrics.rs` it fails (M4A lyrics empty); with the change it passes.

Independent review: no blocking or important findings. Fixed: the lyrics
probe allowed all four demuxers whatever the extension. Recorded, not
fixed: a cover is the first video stream, so an M4A or Ogg file with a real
video track ahead of its cover gives a frame of that video (bounded as any
cover); preferring the attached picture needs FFmpeg's `disp:` stream
specifier, which the FFmpeg versions in use here are not known to support.
A follow-up review noted that a mislabelled file (FLAC named `.mp3`), which
the lyrics probe used to read, now failed with 422; content the extension's
demuxer refuses now shows no lyrics instead
(`mislabelled_music_has_no_embedded_lyrics_rather_than_an_error`, ignored
generated media; it fails on the previous code with 422).
FFmpeg children have no memory limit: a crafted MP4 index can make the
demuxer allocate up to its size, one probe at a time, as video probes
already could. The mov demuxer's `enable_drefs` and `use_absolute_path` are
off by default, so MP4 external references are not followed. No test
covers malformed or oversized covers in the new formats, or content that
does not match its extension.

Not done: embedded WAV lyrics and artwork, artist images, enhanced (word)
lyric timing, and real-device audio acceptance.

Verification of the discovery filters, daily schedule times and music
format sections above:
- Locally (Apple M4, macOS) on e8c86d0: fmt, clippy, workspace tests,
  Python regressions (40), the ignored generated-media tests
  (`OVL_ACCELERATOR=cpu`, 25 passed, including the real-clock daily scan
  test), the web check and build, and the full Playwright suite (119
  passed, 1 skipped; Chromium as Chrome, Firefox, Playwright WebKit).
- N100 over SSH on e8c86d0: environment, driver override, format, clippy,
  integration, software media, physical SDR and physical HDR all pass;
  redacted record in `docs/validation-n100-discovery.json`.
- 6b64f94 (no lyrics for refused content) changed only the lyrics error
  path after those runs; its new test, the generated-media music tests,
  library unit tests, fmt and clippy were rerun locally and pass. The full
  suites and N100 were not rerun for it.
- Independent adversarial reviews, each with follow-ups: discovery (two
  rounds of fixes: library plans and the census, then the search cliff),
  schedules (the skipped daily scan, catch-up policy, zone data), music
  (lyrics demuxer, refused content). No blocking or important findings
  remain open; recorded gaps are listed in each section.
- Not run: container image rebuild with `tzdata`, HTTP or N100 measurement
  of the discovery queries, real-device audio.

## Music artist images — 2026-12-20

`GET /api/v1/music/artists/image?library=&artist=` serves an image from the
artist's own folder, as Jellyfin reads one for music:
- The folders come from the artist's tracks that the caller may play, read
  with the same grant and parental checks as the track list: at most 50
  tracks, in path order.
- For each track, its folder's parent and then its folder are used, when
  named as the artist (ignoring case) and inside the library's folder. The
  library's own folder is never used, so a flat library has no artist
  images. A compilation folder not named as its artist is not used. At most
  4 folders are tried.
- `artist.jpg`, `artist.png`, `artist.webp` are tried in every folder before
  `folder.jpg`, `folder.png`, `folder.webp`. So in a self-titled
  `Artist/Artist/` album, the artist's own image or folder wins over the
  album's cover.
- A path that resolves elsewhere (a symbolic link) is skipped. The file is
  then opened through the anchored, no-follow open used for artwork. The
  20 MiB limit is checked before that open, not on the opened handle.
- The whole lookup runs as one tracked blocking task, limited to 5 seconds
  like the media open, so a hung mount answers 504. At most 8 lookups run at
  once, and each keeps its slot until its blocking task ends. So a hung mount
  holds at most 8 blocking threads for artist images, and further requests
  wait up to 5 seconds and then get 504. This was not tested against a hung
  mount.
- Folder names are compared with `to_lowercase` and no Unicode
  normalisation. So an NFD folder (`Björk` from macOS) does not match an NFC
  tag, and `AC/DC` saved as `AC_DC` never matches. Both simply have no
  image.
- An artist with no track the caller may play is 404, whatever is on disk.
- The web artists view shows the image on each artist card and drops it when
  there is none.

Tests:
- `artist_images_come_from_the_artists_own_folder_under_access` (API) covers:
  - `Artist/Album/track` with `artist.jpg` preferred over `folder.jpg`;
  - tracks directly in the artist's folder using its `folder.jpg`;
  - a compilation folder, a symlinked image, the library's own folder and an
    unknown artist, each 404;
  - 400 for bad parameters;
  - a reader without the library (404), then with it (200);
  - a parental limit hiding a rated artist's image.
  - a self-titled album serving the artist's folder;
  - a linked artist folder, stale tags and a non-music library, each 404.
- Unit test `artist_folders_are_named_inside_the_root_parent_first_and_capped`
  covers the order, the root and outside paths, and the cap of 4 when one
  track adds two folders.
- Playwright (Chromium as Chrome, Firefox, WebKit), "music library tags and
  decoded audio queue playback", checks that an artist whose tracks sit in the
  library's own folder shows no broken image. No browser test shows a real
  artist image.

The artist lookup has a new index, `ovl_music_tags_artist(artist,file_id)`.
It is built at the first start after upgrading. Measured on an Apple M4 with
SQLite 3.54, on a synthetic table of 100,000 tracks over 2,000 artists (20
runs averaged, three repeats each):

| Plan | Time per lookup |
| --- | --- |
| Before: scan of `media_files` | 30.4–30.9 ms |
| After: search on the new index | 0.04–0.05 ms |

The new index is chosen with or without `ANALYZE` statistics. Without them,
a temporary sort of at most the artist's rows is added. This was not measured
on the N100, and the cost of building the index on a large existing library
was not measured.

Review: no blocking findings. Fixed:
- Important: the file checks ran with no time limit on the shared blocking
  pool, up to 60 per card. The lookup is now bounded, as above.
- Important: no index for the per-card lookup. The index above was added.
- Minor: the folder cap could reach 5. Now it is a real cap of 4.
- Minor: a self-titled album served the album's cover. The parent is now
  tried first, and names before folders.
- Minor: the web cards removed the image element. The list is now keyed by
  library and artist, and failed images are remembered per artist.
- Minor: OpenAPI did not list 206/304, the non-music 404 or the new 504.
  These were added, and the size check above is described accurately.
- Minor: test gaps, now covered above.

The follow-up review found no blocking or important findings. Fixed:
- The web view's set of artists with no image is cleared on each reload of
  the artists view and on sign-out, so a one-off error does not hide an image
  for good.
- The non-music library case now has a fresh tagged track of its own, in a
  folder that would otherwise give an image.
- The lookups are capped at 8 at once, as above.

Recorded, not fixed: Unicode and replaced-character folder names. A track
tagged as another word in an artist's tree (`Band/Live/` tagged `Live`)
serves that folder's cover. It only exposes a folder the caller can already
play from.

Verification of artist images:
- Locally (Apple M4, macOS) on ba95d4f and again on fdd0982, all passed:
  - fmt, clippy and the workspace tests;
  - the Python regressions (40) and the ignored generated-media tests (26);
  - the web check and build;
  - Playwright: 119 passed, 1 skipped.
- N100 over SSH: all eight checks pass on ba95d4f and on fdd0982. The
  redacted record for fdd0982 is in `docs/validation-n100-artist-images.json`.

## Enhanced LRC lyrics — 2026-12-20

Enhanced LRC puts a `<mm:ss.xx>` stamp before each word. These stamps are no
longer shown as text. Each lyric line now carries the word timings in an
optional `words` list, whose texts joined are the line's text:
- Text before a line's first word stamp belongs to the first word.
- A stamp followed by nothing or only spaces (marking where a word ends,
  as many tools write it) adds no word. Its spaces go to the word before.
- At most 1024 word stamps are read from one line, one at a time.
- A line with word stamps but no line stamp takes its time from the first
  word.
- A line repeated at several line stamps keeps its text but no word timings,
  which belong to only one of them.
- The global `[offset:]` moves word times as it moves lines.
- The 512-character text cap counts across words. Word text counts towards
  the existing expanded-size limit.
- Untimed (plain text) lyrics keep any angle brackets as written.

The web player underlines the words already sung in the current line.

Tests:
- Unit `enhanced_lrc_words_are_timed_and_left_out_of_the_text` covers:
  - words, the lead-in text and the end stamp;
  - a line of words only, and a repeated line;
  - the offset, plain-text input and the 512-character cap;
  - a line of stamps alone;
  - stamps at each word's end (`Hello<00:01.40> <00:01.50>world`, read as
    "Hello world");
  - the 1024-stamp limit.
- Playwright (Chromium as Chrome, Firefox, WebKit), "music library tags and
  decoded audio queue playback": after seeking to 1 s, an enhanced line reads
  "Word by word" with no stamp shown, and only "Word" is marked as sung.

Review: no blocking findings. Fixed:
- Important: with a stamp at each word's end, the spaces between words were
  dropped ("Helloworld"). These spaces now stay with the word before, and
  this case is tested.
- Minor: every word stamp of a line was collected before the 512-character
  cap applied. Stamps are now read lazily, at most 1024 per line.
- Follow-up, important: the first version of that limit let the last word
  run to the end of the line, showing the stamps after it. Now the 1025th
  stamp ends the last word and the rest of the line is cut. Tests cover
  stamps with nothing between them and the 1024/1025 edge.

Recorded, not fixed:
- In `.lrc` files and embedded tags, a line with `<m:ss>` text and no line
  stamp now becomes a timed line, by design.
- No API test checks the JSON shape over HTTP. The unit test and the
  generated types cover it.
- The browser test does not check the underline style.

Verification of enhanced LRC lyrics:
- Locally (Apple M4, macOS) on ec175e0, all passed:
  - fmt, clippy and the workspace tests;
  - the Python regressions (40) and the ignored generated-media tests (26);
  - the web check and build;
  - Playwright: 119 passed, 1 skipped.
- N100 over SSH on ec175e0: all eight checks pass. The redacted record is in
  `docs/validation-n100-lyrics.json`.
- Runs on b2bcfed were stopped before they finished, once the follow-up
  review found the stamp-limit fault. They are not counted.

## Studios — 2026-12-21

The scan reads `<studio>` elements directly under an NFO's root, as it reads
`<genre>`:
- Names are split at ` / ` (spaced), `|` or `;`, but not at a bare slash,
  since names such as `AC/DC Films` hold one.
- Spaces are collapsed. At most 64 characters each and 20 per title, with no
  hidden characters and no repeats (ignoring ASCII case).
- An element with markup inside, or below the root's children, is ignored.
  Broken XML keeps what is stored.
- A removed NFO clears the title's studios.

They are kept in `ovl_item_studios`, which has the same shape and index as
`ovl_item_genres`. The table is additive, so older builds ignore it.

Episodes:
- An episode whose NFO names no studio takes its series' `tvshow.nfo`
  studios, as with genres. Each list is taken on its own: an episode with
  its own genre still takes the series' studio, and the other way round.
- Under an unreadable `tvshow.nfo`, each list the episode would take keeps
  what is stored. The episode's own lists, and its year, still apply. (The
  internal `Details::Year` case became `Set` with kept lists.)

The API:
- `GET /api/v1/items?studio=` filters by studio, matched ignoring ASCII
  case, with the same checks and bounded plans as `genre`.
- `GET /api/v1/studios?library=` lists studios with the same two plans as
  `/genres`. The SQL is the genre SQL with the table and column renamed.
- Smart collections keep `Studio`.

The web library view has a Studio choice, shown when any studio exists. It
is loaded with the genres for the chosen library, and a studio the new list
lacks is dropped.

Notes:
- Music NFOs' `<studio>` elements are read too, since the NFO reading does
  not depend on the library kind.
- A smart collection saved with `Studio` cannot be read by an older build,
  because rules refuse unknown fields. The same was already true of `Genre`.
- Each scanned file now has one more indexed read of its stored studios.
  An episode with its own genres but no studio now also reads the series'
  `tvshow.nfo`, which is cached per folder. Neither cost was measured.

Performance: the studio plans were not timed separately. They are the
measured genre plans, with the same text over a table and index of the same
shape, so their cost follows the genre figures above for the same number of
rows.

Tests:
- Unit `nfo_studios_split_only_at_spaced_slashes_and_are_bounded`.
- API `studios_come_from_nfos_follow_access_and_series` covers:
  - the filter ignoring case, and a split name;
  - episodes taking their series' studio and genre each on its own;
  - the list for all libraries and for one;
  - 400 for overlong names, control characters and a bad library;
  - a reader limited to one library and to age 13, who sees neither the
    other library's studio nor the hidden title through the filter;
  - a smart collection rule, and refusing an overlong one;
  - an unreadable `tvshow.nfo` keeping the studio while the episode's own
    genre change applies;
  - a removed NFO clearing studios.
- The existing genre, watcher and API tests all pass with the change.
- Playwright (Chromium as Chrome, Firefox, WebKit), "library filters find
  unwatched, starred and newest titles and save them", adds the fixture's
  studio to the filter and to the saved smart collection's rule and name.

Review: no blocking findings. Fixed:
- Important: the studio filter's branches for a common studio (over 2000
  titles) and with a library were never run. The few/many test now runs the
  studio filter in both states, alone, with a library, with a search and
  with a genre.
- Important: nothing showed that a parental limit hides a studio from the
  list, or which spelling is shown. The two-plan test now gives every title
  a studio as well as a genre. The studio list must match the genre list,
  plan and spelling for each reader, and both studio SQL texts are run
  directly.
- Minor: the derived SQL is checked to hold no "genre". The plan comment is
  back on `genre_names`.
- Minor: the web view loads genres and studios each on its own, so one
  failing does not stop the other or the rest of the page.
- Minor: a removed `tvshow.nfo` clearing inherited studios is now tested.
- Minor: the notes above on music NFOs, older builds and scan cost.

The follow-up review found no blocking or important findings. Fixed:
- A list that fails to load no longer clears its filter. It keeps what was
  shown, and the failure is reported.
- A stale account's error no longer wipes an error already on screen.

Verification of studios:
- Locally (Apple M4, macOS) on 84c7a23, all passed:
  - fmt, clippy and the workspace tests;
  - the Python regressions (40) and the ignored generated-media tests (26);
  - the web check and build;
  - Playwright: 119 passed, 1 skipped.
- After the web-only follow-up fixes, the web check, the web build and the
  full Playwright suite passed again: 119 passed, 1 skipped.
- N100 over SSH on 84c7a23: all eight checks pass. The redacted record is in
  `docs/validation-n100-studios.json`. The follow-up changed only the web
  client, which the N100 checks do not cover.

## Cast and crew — 2026-12-21

The scan reads a title's people from its NFO, directly under the root:
- `<actor>` gives its first `<name>` and `<role>`, as plain text. Other
  children such as `<thumb>` and `<order>` are ignored.
- `<director>` gives directors and `<credits>` gives writers. They are split
  at ` / `, `|` or `;`.
- Spaces are collapsed. A name is at most 128 characters, with no hidden
  characters. An overlong or hidden role is dropped, but the person is kept.
- At most 50 people per title, in the NFO's order. A person repeated with
  the same kind (ignoring ASCII case) is kept once.
- Markup inside a name drops that actor. Broken XML keeps what is stored,
  and a removed NFO clears.

They are kept in `ovl_item_people` (position, kind, name, role), with an
index by name. The table is additive. A rescan rewrites a title's people only
when the ordered list changes. Episodes do not take their series' people.

The API:
- `GET /api/v1/items/{id}/people` returns the list. It answers 404 unless
  the caller may see the title, under the library grant and parental limit.
- `GET /api/v1/items?person=` filters by a person of any kind, ignoring
  ASCII case, with the same bounded plans as the genre and studio filters.
- Smart collections keep `Person`.

The web title view lists Cast & crew. Each name opens the library filtered by
that person, with a button to clear the filter.

Not done: person pages, person images and a list of all people.

Performance: the person filter uses the same plans as the genre filter,
over its own name index. Neither the filter nor the per-file comparison
during a scan was timed.

Tests:
- Unit `nfo_cast_and_crew_keep_order_and_are_bounded` covers:
  - order, kinds and repeats;
  - nesting, markup and hidden names;
  - the 128-character limits and the cap of 50;
  - broken XML.
- API `cast_and_crew_come_from_nfos_under_access` covers:
  - the list for a title, and an empty or unknown title;
  - the filter alone and with a library;
  - 400s for bad names;
  - a reader limited to one library and age 13, who gets 404 for hidden
    titles' people and sees only the visible title in the filter;
  - smart collection rules;
  - a rescan's new order, broken XML, and a removed NFO.
- The few/many test runs the person filter past the census bound, alone,
  with a library, with a search and with a studio.
- Playwright (Chromium as Chrome, Firefox, WebKit), "a title lists its cast
  and filters the library by a person", opens the episode, shows its actor
  and role, follows the name to the filtered library and clears the filter.

Review: no blocking or important findings. Fixed:
- Following a name gives up if another title was opened meanwhile. It also
  clears the other narrowing filters, so it shows all of that person's
  titles the reader may see.
- Tested: an unchanged rescan writes no people, and a change of case alone
  or of a role alone is kept.
- PARITY and the to-do list agree on TV episode versions.
- Follow-up minor: the no-rewrite check now has a positive control. The
  same counter must rise when the people do change.

Recorded, not fixed:
- No watcher test for people. It is the same code path as genres, which has
  one.
- The census counts a person's rows, not their titles, so the general plan
  is picked a little earlier. Results are unchanged.
- The OpenAPI length applies to the raw value, while the server trims it
  first, as with genres and studios.

Verification of cast and crew:
- Locally (Apple M4, macOS) on ac95117, all passed:
  - fmt, clippy and the workspace tests;
  - the Python regressions (40) and the ignored generated-media tests (26);
  - the web check and build;
  - Playwright: 122 passed, 1 skipped.
- N100 over SSH on ac95117: all eight checks pass. The redacted record is in
  `docs/validation-n100-people.json`.
- 3b5ef41 then added only the positive control to the API test. That test
  passed locally.

## Per-library scans — 2026-12-21

An administrator can leave a library out of scheduled scans, the interval
or daily scan, and scan one library on its own:
- `PUT /api/v1/libraries/{id}/schedule` with `{"Scheduled": false}` keeps
  the library out of scheduled scans. A library with no setting stays in.
- Scanning every library (`POST /api/v1/scan`) still covers it, and the
  watcher still reconciles changes in it.
- The watcher leaves some work to scheduled scans: changes past one scan's
  budget, a change it could not reconcile, a root it could not watch, and
  changes from before a root was first watched. In each case it marks the
  library as owed a scan (`App::scan_owed`). The next scheduled scan then
  covers the library even if it is out of scheduled scans, once, and any
  scan of the library clears the mark. With watching on, every library is
  therefore scanned by the first scheduled scan after a start.
- `POST /api/v1/libraries/{id}/scan` scans that library alone. It answers
  404 for an unknown library, and 409 while any scan runs: scans still run
  one at a time.
- `GET /api/v1/libraries` reports `scheduled` for each library.

The setting is kept in the additive `ovl_library_settings` table. Older
builds ignore it and scan every library.

The web Manage libraries panel lists each library with an "In scheduled
scans" checkbox and its own Scan button. If saving the checkbox fails, it
returns to the stored value.

A library's own interval or time of day is not done. A library can only be
in or out of the shared schedule.

Tests:
- API `libraries_can_leave_scheduled_scans_and_be_scanned_alone` covers:
  - the default and the stored setting;
  - a scheduled scan skipping the library;
  - scanning it alone, which leaves another library's new file for later;
  - a scan of every library still covering it, and putting it back in the
    schedule;
  - 404 for unknown libraries;
  - 400 for bad bodies;
  - 403 for readers;
  - 409 while a scan runs.
- Watch test `interval_scans_skip_unscheduled_libraries_unless_owed_a_scan`
  runs the real interval loop with a one-second interval. It covers:
  - one library scanned twice and the unscheduled one left;
  - a mark making the next scan cover it once and clearing the mark;
  - the library left alone again afterwards.
- Playwright (Chromium as Chrome, Firefox, WebKit), "an administrator takes
  a library out of scheduled scans and scans it alone": unticks the box,
  scans the library alone (202 and a notice), checks the box stays unticked
  after a reload, and ticks it again.

Review: no blocking findings. Fixed:
- Important: the watcher's fallback depends on scheduled scans, which skip
  an unscheduled library. That library could stay stale after a failed
  watch or a large change. It is now marked as owed a scan, as described
  above, and its messages say "scheduled scans".
- Important: a one-library scan was reported as the library scan task's
  last run. That time now comes only from scans of every library and
  scheduled scans. The finish log gives the scope and how many libraries
  were scanned.
- Minor: the checkbox is disabled while its change is saved.
- Minor: the real interval loop is now tested.

Recorded, not fixed:
- The skipped set is read just before the scan permit is taken, so a change
  made at that moment applies from the next scan.
- No browser test of the checkbox returning after a failed save.
- `scheduled` is a new required field in the library list, which matters
  only to clients that check responses strictly.

The follow-up review found one new important finding, and it is fixed:
- A scheduled scan cleared a library's owed mark before scanning it, so a
  scan that failed part of the way lost the work. Now a scan that does not
  finish puts the mark back. A library whose folder is gone is retried on
  each scheduled scan until it is back, and its records stay.

Minor fixes:
- The `last_scan` documentation is back on its field.
- With watching off or unavailable, the message now says that scheduled
  scans continue and that libraries out of them are scanned only when asked.
  Nothing is marked in that case.

Tests:
- The interval-loop test now moves the unscheduled library's folder away:
  the mark stays, the records stay, and the library is scanned once its
  folder is back.
- The API test shows that a one-library scan, and a scan of every library,
  clear the marks of the libraries they cover.

A trade-off, recorded: with watching on, the first scheduled scan after
every start covers every library, including those out of scheduled scans.
Changes made while the server was down are otherwise not seen. An
administrator who left a large or sleeping library out of the schedule
still gets that one scan per start.

Still not tested: the watcher itself marking a library, on first sight,
past its budget, on a failed change, or for a root it cannot watch. The
watcher's existing tests cover those paths, but not the mark.

Evidence for 66ff20a, before these follow-up fixes:
- Local: the workspace, Python (40), ignored generated-media (26 passed,
  OVL_ACCELERATOR=cpu), web check, build, fmt and clippy all passed.
  Playwright: 125 passed, 1 skipped.
- N100: all 8 checks passed.

Second follow-up review (75ca082): no blocking findings.
- A failed scan of any scope already keeps an owed library's mark. The
  code comment now says so.
- Fixed an existing bug the review found: a scan stopped by shutdown marked
  its library offline until the next scan. A cancelled scan now leaves the
  stored state alone. The unit test
  `a_scan_stopped_by_shutdown_leaves_the_library_online` fails without the
  fix, and checks that a root that is really gone is still recorded as
  offline.
- Minor: a doubled doc comment was removed, and the watcher's own full
  reconcile is noted as not clearing a mark (at worst one extra scan).

Third follow-up (8e3f6b7): no blocking findings. Fixed:
- A database or worker error in a scan cancels the walk, which then
  reported "scan cancelled". That hid the real error in the log and made
  it look like a shutdown. The scan now returns the consumer's own error
  first.
- "Stopped by shutdown" is now tested by the server's cancellation itself,
  not by the 499 status.
- The unit test now covers a gone root (recorded offline), its return
  (online again), and a scan stopped by shutdown with the root gone (state
  left alone).

Fourth follow-up (4b5fcde): no blocking findings. Fixed: returning the
consumer's error first skipped charging a finished walk's visits to the
shared budget. A watcher reconcile whose commits kept failing could then
visit past the budget, though the deadline still bounded it. The visits are
now charged before the error is returned.

Recorded, not fixed: no test drives a failing consumer to check that charge.

Final evidence, bc0f075 (all fixes above):
- Local: the workspace, Python (40), ignored generated-media (26 passed,
  OVL_ACCELERATOR=cpu), web check, build, fmt and clippy all passed.
  Playwright: 125 passed, 1 skipped.
- N100 over SSH: all 8 checks passed (environment, driver-override,
  format, clippy, integration, software-media, physical-sdr, physical-hdr).
  Recorded in `docs/validation-n100-schedules.json`.

## Person images — 2026-12-21

`GET /api/v1/items/{id}/people/{position}/image` serves the image of one of
a title's cast and crew (the position in `/items/{id}/people`). It is
looked for only in a `.actors` folder beside the title's file, named as
the person with spaces as underscores, as `.jpg`, `.png` or `.webp`. This
is Kodi's layout as recalled, not checked against its documentation.

Bounds and checks:
- It runs the title's own access and rating checks first, the same as its
  artwork, so a title a reader cannot see has no images for them (404).
- No symlink is followed: the image or the `.actors` folder being a link
  gives 404.
- A name that is hidden (leading dot), contains a slash, a backslash or a
  control character has no file name, so it cannot leave the folder.
- Images of 20 MiB or more are not served.
- Eight lookups at most at once, each a bounded blocking task with the
  media open's 5 s limit (504 past it), served by the existing artwork
  path.

The web Cast & crew list shows a round image beside each name that has
one. A failed image is hidden and not fetched again while the title stays
open.

Not done: person pages, images from a series folder for its episodes, from
providers or a person's other titles.

Tests:
- Unit `person_image_names_use_underscores_and_stay_in_the_folder`.
- API `person_images_come_from_the_titles_actors_folder_under_access`
  covers:
  - an image by position, and one in another library;
  - 404 for no image, a symlinked image, a name with a slash (which would
    otherwise reach a real file), a position past the list, a symlinked
    `.actors` folder and an unknown title;
  - a reader with one library and an age-13 limit seeing only the visible
    title's image.
- Playwright (Chromium as Chrome, Firefox, WebKit), "a title lists its cast
  and filters the library by a person": the fixture actor's
  `.actors/Fixture_Actor.png` loads beside the name, at its 32-pixel width.

Review: no blocking or important findings. Fixed:
- The OpenAPI path now lists 206, 304, 400 and 500, as the artist image
  path does.
- The API test pins the stored cast (so position 3 really is "AC/DC") and
  checks the `image/jpeg` content type.

Recorded, not fixed:
- Names are matched byte for byte. A name stored in one Unicode
  normalisation (NFC) and a file in the other (NFD, common from macOS), or a
  different letter case on a case-sensitive filesystem, gives 404. This
  fails closed.
- The title check before the bounded lookup (`item_with_kind`, shared with
  artwork) has no time limit of its own. A title with up to 50 people can
  send that many requests on a stalled mount, capped in practice by the
  browser's connections per host.
- Nothing caches a missing image across openings of a title. The images
  load only when the Cast & crew list is opened, and the cost is not
  measured.
- The scanner walks `.actors` folders: each image costs one visit of the
  scan budget, but none is indexed.

Follow-up review of the fixes: no blocking or important findings. Two
cosmetic points are recorded, not fixed:
- The new response codes are not in numeric order in the OpenAPI file.
- 400 is documented as a JSON `Error`, but axum's rejection of a
  non-integer path segment is plain text. The artwork and artist image
  paths make the same claim; that is an existing inaccuracy.

Runs on 72755c7:
- Local: the workspace, Python (40), ignored generated-media (26 passed,
  OVL_ACCELERATOR=cpu), web check, build, fmt and clippy all passed.
  Playwright: 125 passed, 1 skipped.
- N100: 7 of 8 checks passed. Integration failed (exit 101) in the watch
  test `interval_scans_skip_unscheduled_libraries_unless_owed_a_scan`, at
  "a failed scan dropped the mark".
  - This was a race in the test, not in the server. The interval loop
    scans every second, and a scan lifts a library's mark while it scans
    that library, putting it back if the scan fails. The test looked
    during that window, which the slower host hit.
  - The same test had passed on the N100 for bc0f075.
  - The test now waits for a moment with no scan running and the mark
    present. A dropped mark would never come back, so the test still
    fails if a failed scan loses the mark. It passed 5 runs in a row
    locally.
  - The N100 rerun is below.
- Review of the test fix: no blocking findings. It confirmed the wait
  fails if a failed scan loses the mark. Also taken from it: the two
  "B was not scanned" checks now wait for the scan to finish first, so a
  wrong scan of B in that pass is caught rather than missed (passed 3 runs
  locally).
- N100 rerun on 0742e75 (both test changes): all 8 checks passed, including
  integration. Recorded in `docs/validation-n100-people-images.json`.
  The local suites ran on 72755c7. The later commits change only the watch
  test, which passed 3 runs locally.

## Lists shared with chosen accounts — 2026-12-21

A shared list can be limited to named accounts, up to 50: `SharedWith` on
`POST`/`PUT /api/v1/lists`. Only those accounts and the owner can list or
open it; other accounts and administrators get 404, as for a list that is
not shared. Each reader still sees only the titles it may watch.

How it is stored and written:
- The readers go in the additive `ovl_list_readers` table. A list limited
  this way has no row in `ovl_list_shares`, so an older build keeps it
  private rather than showing it to every account. The API test checks
  that row is absent.
- An empty `SharedWith` shares with every account.
- Leaving `SharedWith` out keeps who the list is shared with, so older
  clients that save the whole list (to reorder it, say) do not widen it.
  A limited list is marked in `ovl_list_limited`, so it stays limited even
  once every named account is gone.
- A share-with-everyone row wins over named readers. An older build can
  leave both, by sharing a limited list (which it shows as private) with
  everyone. The owner is then shown it as shared with every account.
- Names must match exactly, as at sign-in (case-sensitive), so any
  existing account can be named, spaces included.
- A list whose named readers are all gone shows as private. A save that
  names no readers keeps it that way. To share it again, name accounts or
  send an empty `SharedWith` (the web toggle does).
- Unsharing clears the readers. Removing an account removes it from every
  list (foreign key cascade).
- Refused (400), changing nothing: an unknown account, the owner, a
  duplicate, an empty name, more than 50 names, names without `Shared`,
  and a queue.
- Who a list is limited to (`shared_with`) is shown to its owner only.
  Readers see an empty list there, so they do not learn who else may read
  it.

Disclosure, recorded: the "unknown account" answer tells a list owner
whether an account name exists. Shared lists already show their owners'
names to readers, so this is a small widening, but it is one.

The web list panel has a "Share only with" field (names separated by
commas) for the owner's lists. It shows who the list is shared with.
Clearing the field shares the list with every account. Account names that
contain a comma, or start or end with a space (the field trims each name),
cannot be entered there; the API accepts them.

Not done: sharing with groups.

Tests:
- API `lists_can_be_shared_with_chosen_accounts_only` covers:
  - who can list and open the list (admins included);
  - `shared_with` for the owner and for readers;
  - no share-with-everyone row;
  - a save without names keeping them;
  - every refused case, and that a refused save leaves the revision and
    readers unchanged;
  - sharing with everyone, a change of reader, unsharing;
  - a deleted account dropping out.
- Playwright (Chromium as Chrome, Firefox, WebKit), "a list shared with one
  account is hidden from the others":
  - share with one account from the panel, and check from both accounts;
  - the field kept after a reload;
  - clearing it shares with every account;
  - an unknown account is refused and nothing changes.

Review: no blocking findings. Fixed:
- Important: when a list's only named reader was deleted, a save that
  named no readers, with `Shared` true (a stale page's reorder), opened the
  list to every account. The `ovl_list_limited` marker now keeps it
  limited. The API test deletes the sole reader, saves that way, and checks
  that a third account cannot see the list. That test fails with the old
  check, which was confirmed by reverting it.
- Important: "Stop sharing" then "Share with everyone" left the page
  naming the old reader, and refilled the field with it. The toggle now
  sends an empty `SharedWith` and clears the names. This sequence is added
  to the browser test.
- The mixed state an older build can leave is now shown as shared with
  everyone, and a later save keeps it that way (API test inserts both).
- The notice now orders names as the hint does.
- Added API tests:
  - a limited list made a queue is refused;
  - a smart collection limited to one account keeps its filters from that
    reader and is hidden from others.

Recorded, not fixed: the account-name disclosure is listed as a decision in
OWNER-ACTIONS.

Follow-up review: no blocking findings. Fixed:
- A list with named readers but no `ovl_list_limited` marker could still be
  widened, as an earlier, never-deployed build of this change wrote them.
  The check now treats named readers as limiting too (API test).
- A stricter name check that would have refused existing accounts with
  spaces in their names was dropped. Exact matching stands, and the API
  test names such an account.

Evidence, d83dfba (all fixes above; df3492b after it changes only this
file):
- Local: the workspace, Python (40), ignored generated-media (26 passed,
  OVL_ACCELERATOR=cpu), web check, build, fmt and clippy all passed.
  Playwright: 128 passed, 1 skipped.
- N100 over SSH: all 8 checks passed (environment, driver-override,
  format, clippy, integration, software-media, physical-sdr, physical-hdr).
  Recorded in `docs/validation-n100-list-readers.json`.

## Person images from a series folder — 2026-12-21

An episode in `Series/Season 1/` takes its cast's images from the series'
`.actors`, where Kodi keeps a show's actor images (as recalled, not checked
against its documentation).

The lookup tries `.actors` in the title's own folder, then up to two
folders above it, nearest first. It never goes above the library root and
tries at most 3 folders × 3 extensions, within the same bounded blocking
task. Symlinked folders and images are still refused. A refused folder is
skipped, so a real `.actors` above it can serve the image instead.

Tests:
- Unit `actor_folders_climb_to_the_series_but_not_past_the_root`.
- The API person image test now puts its symlinked `.actors` in a library
  of its own, so no real folder above it answers. It adds a title two
  folders down (a film NFO in a movie library, which exercises the walk,
  not a TV scan) that gets the series' image rather than the library
  root's, even with a symlinked `.actors` in its own season folder.
  Images in a `.actors` just above the library roots are never served
  (Bo Kim stays 404, the linked library's title stays 404).

Review: no blocking or important findings. Its suggested tests are the
ones above, for the root cutoff and for skipping a refused folder.
Recorded, not fixed:
- A title up to three folders deep can now reach the library root's
  `.actors`. Matching is by name, so two people with the same name get the
  nearest image found. The reach stays inside the library the reader may
  open.
- Overlapping libraries are refused at creation. A legacy overlap (only
  logged) lets an outer library's title reach an inner library root's
  `.actors`, which is inside its own tree.

Runs on dcb3a7b:
- Local: the workspace, Python (40), ignored generated-media (26 passed,
  OVL_ACCELERATOR=cpu), web check, build, fmt and clippy all passed.
- N100: all 8 checks passed (`docs/validation-n100-actors-climb.json`).
- Playwright: 127 passed, 1 skipped, 1 failed. The failure was WebKit,
  "favourites, my rating and playback preferences follow the account":
  after the click on "Add to favourites" the button never changed.
  - The trace shows the click was made, about 3 ms after the button was
    found enabled and stable, but the page never sent its user-data
    request. The only requests were the test's own reset and cleanup.
  - The likely cause is a layout shift during the click. Playwright checks
    the target before mousedown, so a shift between mousedown and mouseup
    lands the click on an ancestor and is still reported as done. This was
    not proved from the trace's snapshots. Three shifts are possible at
    that moment:
    - the Audio and Subtitles menus filling with the media details;
    - the Apply button's label changing from "Preparing…";
    - the video taking its picture's height when it gets a source.
  - It is unrelated to this change (an image lookup and tests). The same
    test passed in every engine in the earlier full runs that day (local
    logs).
  - Fixed:
    - The video reserves a 16:9 box until it loads
      (`aspect-ratio: auto 16/9`), then takes the picture's own shape. 16:9
      media no longer moves the page, which also removes a real misclick
      for users. Other shapes still resize the box once, as before.
    - A fixed 16:9 box (7396c08) was dropped after review: it shrank
      portrait clips and boxed other shapes in bars.
    - The test waits for the media details and for preparation to finish
      before clicking.
  - A first version (6e95224) waited only for the media details. It passed
    15 runs (5 in each engine) of that version. The failure was rare, so
    those runs do not prove either version fixes it.
- Playwright on 6e95224 (the first version of the wait): 128 passed,
  1 skipped.
- Playwright on 7396c08 (fixed 16:9 box, both waits): 128 passed,
  1 skipped.
- Playwright on 6178c8a: 128 passed, 1 skipped.
- The claim that 16:9 media no longer moves the page is now measured, not
  only reasoned. New Playwright test "a 16:9 video does not move the page
  when its picture arrives" (Chromium as Chrome, Firefox, WebKit):
  - It uses an 800×1000 window, so the 70vh cap does not hide a change of
    shape. In the default 1280×720 window even the browser's 2:1 default
    box is capped at the same height.
  - It holds the playback request and checks the box is 16:9 before the
    video has a source. It then lets the 640×360 fixture load and checks
    the height is unchanged.
  - Results: with `auto 16/9` all three engines pass. With no aspect ratio
    all three fail (232.5 px off in Chromium, 42.5 px in Firefox and
    WebKit). A first attempt asserted 16:9 in the capped window and failed
    for that reason, not because of the rule.
- Review of the measuring test: no blocking or important findings. Taken
  from it:
  - The check after loading is against the box's own width, so a
    scrollbar changing the width cannot fail it falsely.
  - The test closes the player at the end.
- A full Playwright run on 6b62438 is not counted. I started a single test
  while it was running, on the same port, and that run then had one
  Chromium failure ("music library tags and decoded audio queue playback").
- Final Playwright, alone, on 80fae7e: 131 passed, 1 skipped, the music test
  included.
- Server code is unchanged since dcb3a7b, whose local suites and N100
  checks are recorded above.

## Photo libraries (21 December)

- Adds a `photo` library kind. It is a v1 `libraries` row with kind `movie`,
  which older builds understand, marked in the new additive table
  `ovl_photo_libraries`. So an older build sees a film library.
- The scanner's music flag became a `Kind` (video, music, photo). Video and
  music scans behave as before.
- Photo scans:
  - index `jpg`, `jpeg`, `png`, `webp` and `gif`, in any case; SVG is not
    indexed;
  - title each picture by file name and read no NFO beside it;
  - skip any path with a hidden component (macOS `._` files, `.thumbnails`).
- A picture is its own artwork, served whole and typed by its extension.
  Artwork types now include WebP and GIF, and upper-case extensions.
  Starting playback of a picture is refused with 422.
- API test `photo_libraries_index_pictures_shown_as_their_own_artwork`
  checks:
  - the kind and the v1 row;
  - which files are indexed;
  - artwork types and bytes;
  - the 422;
  - a viewer with one library's grant seeing only its pictures (404 for
    another's artwork, and `/file` served for its own).
- Mutation checks:
  - without the hidden-path filter the test fails (" Hidden" is indexed);
  - without the 422 refusal it fails (503).
- Playwright test "an administrator adds a photo library and views a picture
  without playing it" passes in Chromium as Chrome, Firefox and WebKit. With
  the viewer's early return removed it fails in Chromium, because probe and
  playback requests are sent.
- Not done, and a performance limit:
  - Library cards load each picture whole as their background. There are no
    thumbnails, so a page of large photos costs their full size.
  - No EXIF dates or orientation, albums, slideshows, RAW or HEIC.
- The N100 run on b9216ad failed clippy, integration and software-media. The
  scan unit tests still passed the old music flag; the local build had not
  compiled them. Fixed in the follow-up commit.
- Independent review of b9216ad: no blocking findings. Disposition:
  - Pictures of 20 MiB or more had no artwork, so they showed nowhere (fixed).
    The viewer now loads `/file`, which has no size bound. The card stays
    blank for such a picture.
  - NAS system folders were indexed (fixed): Synology `@eaDir` thumbnails,
    `#recycle`, `#snapshot` and `@Recycle`, in any case. After the follow-up
    review, Windows and disk folders too: `$RECYCLE.BIN`,
    `System Volume Information` and `lost+found`.
  - A cached matched poster replaced the picture (fixed): the artwork cache
    is not read for photos.
  - The test now also covers:
    - upper-case `.JPG`, GIF and WebP artwork types and bytes;
    - the size bound (404 artwork, 206 `/file`);
    - the poster cache;
    - NAS folders;
    - a symlink to a hidden picture.
  - Mutation checks: without the NAS names, `Deleted` and
    `SYNOPHOTO_THUMB_XL` are indexed and the test fails. Without the cache
    skip, the test fails with the poster's bytes.
  - Review point 5 (a symlink getting around the hidden filter) does not
    apply. Scans never follow links (`follow_links(false)`, and only regular
    files are indexed), so a check on the link's target was dead code and was
    removed. The test pins that the link is not indexed.
- Recorded, not fixed:
  - Responses carry `Cache-Control: no-store`, so every grid view and the
    viewer download pictures again. The default all-libraries view mixes
    photos in with films. Thumbnails are the planned fix; letting the
    browser keep personal photos on disk was not chosen. Nothing measured.
  - An older build reads the library as films. It would index phone clips
    (`.mov`/`.mp4`) into it, which the new build shows as broken PHOTO cards,
    and mark a picture-only folder offline. Nothing is deleted.
  - Parental "block unrated" hides every picture, because pictures carry no
    rating.
  - The web viewer decides a picture by the loaded library list. An item
    opened before that list loads is probed, and refused with 422.
  - `/probe` and `/subtitles` still accept pictures, under the usual
    inspection bounds.
  - The viewer keeps "Mark watched" and the metadata form, and has no
    favourites toolbar. GIF cards animate together.
- Follow-up review of 9257632: no blocking or important findings. It
  confirmed that scans never follow links. Its minor point on Windows and
  disk system folders was taken (above).
- On 9257632:
  - N100: 8/8.
  - Local: fmt, clippy, workspace, Python (40), ignored generated-media
    (26), web check and build passed.
  - Local Playwright is not counted: 115 passed, then WebKit failed with
    "ENOENT uv_cwd" and missing trace files (its results folder vanished
    mid-run) and 18 did not run. Rerun below.
- On 380dca6:
  - N100: 8/8 (`docs/validation-n100-photos.json`).
  - Local: fmt, clippy and workspace tests passed. Python, ignored
    generated-media, web check and build passed on 9257632; since then only
    a scan list, one API test and docs changed.
  - Playwright r34, alone: 134 passed, 1 skipped.
- An earlier rerun (r32) did not run: the test server from the disrupted r31
  run was still holding the test port.
  - It ignored a stop signal and had to be force-stopped. Its data folder had
    been deleted under it.
  - Why it did not shut down is not known; not investigated further.

## Photo thumbnails (21 December)

- What a photo library's grid card loads:
  - before: the whole picture;
  - now: a JPEG thumbnail at most 320 pixels on its longer side.
- How a thumbnail is made:
  - FFmpeg makes it from the opened handle, with an input format allowlist
    by extension and one thread;
  - it is limited to 64 Mi pixels, a 256 MiB source and 20 seconds;
  - at most two are made at once, and a request waits up to 30 seconds for
    a slot (503 after that) instead of being refused.
- The cache:
  - each thumbnail is kept in `data/thumbnails/<item>/`, named by file
    modification time and size, so a changed picture gets a new one that
    replaces the old;
  - the cache is bounded at 512 MiB, removing the least recently written
    first, down to 90%;
  - nothing is kept when the data disk is below its free-space reserve.
- The viewer still loads the whole picture through `/file`. The artwork
  responses now document 404, 429, 503 and 504.
- Tests:
  - Ignored generated-media test
    `photo_thumbnails_are_small_cached_and_follow_the_picture` checks:
    - JPEG, PNG, GIF and WebP thumbnails in their own shape;
    - no enlargement, and 404 for a broken file;
    - the cache is used, and a changed picture replaces its thumbnail;
    - a matched poster does not replace it;
    - a burst of five new thumbnails all succeed.
  - Unit test `thumbnail_eviction_removes_the_oldest_until_under_the_bound`.
  - The plain API test now checks the whole pictures through `/file`, since
    the workspace suite has no FFmpeg.
- Mutation checks:
  - never using the cache fails the test;
  - keeping old versions fails it;
  - refusing rather than waiting when both slots are busy fails it.
  - Removing only the first cache read does not fail it, as expected: the
    read after the slot is taken still finds the file.
- Measured on an Apple M4 only, with one FFmpeg thread and generated JPEGs
  with heavy noise added to approach camera file sizes; 3 runs each, the
  runs within 0.01 s of each other:

  | Picture | Source | Thumbnail | Time | Peak memory |
  |---|---|---|---|---|
  | 6000×4000 | 20.5 MB | 4.3 KB | 0.24–0.25 s | 95–96 MiB |
  | 8000×6000 | 41.0 MB | 4.2 KB | 0.47–0.48 s | 170–171 MiB |

  - Clean test patterns, without noise, took 0.03–0.05 s, so real photos
    will vary with their content.
  - These are camera-like JPEGs, not the worst case. The memory bound is the
    64 Mi pixel cap, not the file size. An 8000×8000 16-bit RGBA PNG of only
    772 KB peaked at 510–515 MiB in one process (3 runs; 0.37–0.39 s; the
    reviewer saw 536 MB). So the bound is about 0.5 GiB per process and
    about 1 GiB with both slots.
  - Not measured on the N100, where it will be slower. Not measured either:
    a whole page of new pictures end to end, or the browser's decoding.
- Still open:
  - Responses stay `no-store`, so each grid view fetches the thumbnails
    again (about 4 KB each), served from the cache.
  - EXIF orientation is FFmpeg's to apply: the reviewer saw FFmpeg 6.0
    rotate an Orientation=6 JPEG. It is not tested here.
- Independent review of 298bf92/161abf5: no blocking findings.
  - IMPORTANT, fixed:
    - The memory claim was wrong (corrected above, and reproduced here).
    - The picture's file status was read on the async executor. It is now
      read in the bounded blocking open (`open_picture`).
    - Every new thumbnail read the whole cache folder. Thumbnails are now
      kept per item, so replacing one reads only its item's folder. Eviction
      and the first count walk the cache, rarely.
    - Two requests for the same new picture shared one temporary file, and
      a reader could get a truncated JPEG. Each write now has its own
      temporary file, and a kept thumbnail is served only if it runs from
      the JPEG start marker to the end marker.
  - MINOR, fixed:
    - A request waiting for a slot no longer holds the picture open. It
      opens the picture again after waiting, and uses the newer identity.
    - Eviction skips files removed meanwhile instead of stopping, leaves
      temporary files from the last minute alone, and removes emptied item
      folders.
    - OpenAPI documents the thumbnail timeout under 504, and adds 500.
    - The plain test again checks that `/artwork` answers 404 for a picture
      in a library the viewer cannot see.
  - New tests:
    - a truncated kept thumbnail is made again, not served; this fails
      without the end-marker check;
    - two concurrent requests for one new picture both succeed and leave
      one thumbnail and no temporary file. This does not reliably reproduce
      the old interleaving; the fix is by construction.
    - The eviction unit test now covers item folders, a fresh temporary
      file and emptied folders.
  - Recorded, not fixed:
    - Item ids can be reused, and thumbnails are not removed with their
      item. A new picture with a reused id is served the old thumbnail
      only if its nanosecond modification time and size match exactly. A
      removed library's thumbnails stay until evicted.
    - Failures are not cached: a broken or slow picture runs FFmpeg on
      each view, for up to 20 seconds and holding a slot.
    - At most two thumbnails at once is not asserted by a test.
    - Not tested: the 256 MiB source bound, the free-space skip, eviction
      through the API, and a client leaving mid-wait (code review found the
      wait dropped and the child killed and reaped).
- Follow-up review of 04c4515: no blocking or important findings. Its two
  minor points were taken:
  - an oversized picture is refused before waiting for a slot;
  - the artwork 500 description now reads "Internal error".
  The races it traced (eviction removing a folder a store just made, counter
  drift, a stale store replacing a newer version) lose at most one cached
  thumbnail, which is made again.
- On 04c4515, all local checks passed:
  - fmt, clippy and workspace tests;
  - Python (40);
  - ignored generated-media (27, the thumbnail test included);
  - web check and build;
  - Playwright: 134 passed, 1 skipped.
- N100 on 161abf5: 8/8.
- On 75dd98d (final):
  - N100: 8/8 (`docs/validation-n100-photo-thumbnails.json`).
  - Local: workspace tests and web check passed; clippy and fmt clean.
  - Both photo tests (plain, and ignored generated) passed.
  - Since 04c4515's full local run, only the early size check and an
    OpenAPI description changed.

## Music video libraries (21 December)

- Adds a `musicvideo` library kind: a v1 `libraries` row with kind `movie`,
  marked in the new additive table `ovl_musicvideo_libraries`. An older
  build indexes and plays the same videos as a film library.
- Scans index video files with no episode parsing. They read the NFO as
  for films, and take a "(YYYY)" year from the file name.
- NFO `<artist>` elements (split on `|`, `;` and ` / `) are kept in the new
  table `ovl_item_artists`, in the NFO's order. They are not added to
  `ovl_item_people`, whose kinds older databases fix by a CHECK constraint
  that SQLite cannot change in place.
  - The people endpoint lists cast and crew, then the artists, as kind
    `artist`, so each person's position (used for its image) is unchanged.
  - The person filter matches either table, in both its forms (few matches,
    and checked per row with a search).
  - `<artist>` is read from any NFO, so a film's NFO artist would also be
    listed.
- API test `music_video_libraries_read_artists_from_their_nfo` checks:
  - the kind and the v1 row;
  - that only videos are indexed, with the year from the file name;
  - people order;
  - artist filters in any case, with and without a search;
  - a viewer limited to one library;
  - artists following a changed NFO.
- Mutation check: without the artist check in the per-row filter, the test
  fails.
- Playwright test "a music video names its artist, who narrows the library,
  and plays" passes in Chromium as Chrome, Firefox and WebKit, alongside
  the photo and cast tests.
- Not done: `<album>` is not read; no artist pages or artist images.
- Independent review of 6e98462: no blocking findings. Disposition:
  - IMPORTANT, fixed: no test covered artists in the many-matches filter
    form (a library together with a person). The many-matches test now
    seeds an artist for the same titles and checks it in all four forms.
    Without the artist check in that form, it fails.
  - IMPORTANT, fixed: the OpenAPI descriptions of the person filter and of
    the people list now say that artists match and follow cast and crew.
  - MINOR, fixed:
    - Artists and cast and crew had one shared bound of 50, so many artists
      could push cast out. They now have 50 each. Unit test
      `artists_and_cast_each_keep_their_own_bound`.
    - The web asked for an image for each artist, which always 404s. It no
      longer asks. The browser test asserts that no image request is sent;
      checking that no image shows could not fail, since a failed image
      hides itself. With the guard removed, the test fails in Chromium.
  - Recorded:
    - The two-table filter adds an index probe per row. The reviewer's query
      plans use the covering name indexes in every form, but no before/after
      timing was taken.
    - Versions and extras are offered for film libraries only, so a music
      video library has none. An older build, reading it as films, offers
      them.
    - An older build never writes `ovl_item_artists`. NFO changes made
      while it runs leave artists stale until a newer build scans again, and
      its person filter does not match artists. Nothing is lost.
    - `<artist>` is read from every NFO except beside pictures: films,
      episodes and music tracks too.
    - "Cast & crew (n)" counts the artists.
- On 6e98462, all local checks passed:
  - fmt, clippy and workspace tests;
  - Python (40);
  - ignored generated-media (27);
  - web check and build;
  - Playwright: 137 passed, 1 skipped.
- N100: 8/8 on 6e98462 and on 09cd728
  (`docs/validation-n100-music-videos.json`).
- On 09cd728: workspace tests passed locally.
- On 2b80826 (browser test and docs only since 09cd728): Playwright, 137
  passed, 1 skipped.

## Person pages (21 December)

- `GET /people?name=` lists a person's credits in the titles the caller may
  see, checking library grant and parental limit per title:
  - cast, crew and artist credits, each with the title's row, kind and role;
  - most recent title first, with titles that have no year last;
  - at most 500, and 404 when none is visible.
  - The name is matched ignoring ASCII case. A name that is empty, over 128
    characters or has control characters is refused with 400.
- `GET /people/image?name=` serves the person's image from the `.actors`
  folders of the most recent visible title that has one, trying at most 20
  of their cast and crew titles.
  - The lookup is the one the title image endpoint uses, now shared as
    `find_person_image`.
  - The file is named as each title's NFO spells the name.
  - Two searches run at once, apart from title image lookups. A request
    waits up to 5 s for a slot (503), and the search then answers within
    5 s (504), so about 10 s plus the credits query at worst.
  - A search runs as a tracked task. It starts no title after its 5 s
    deadline or once shutdown begins, and keeps its slot until the check
    in flight ends. Shutdown waits for these tasks.
  - Retries against a hung disk leave a bounded number of stuck checks:
    one per slot (two), plus up to the eight shared `.actors` lookup
    permits. While those are held, title image lookups also answer 504.
- Web: narrowing the library to a person (the existing "Titles with" button)
  shows a person section above the cards: the image, the number of titles
  the reader can see, and the person's part on each card. It is cleared
  with the filter and on sign-out.
- API test `person_pages_list_visible_credits_and_an_image` checks:
  - order across years, and within a title;
  - artists, the 400s and the 404;
  - a viewer with two of three libraries and an age 13 limit seeing only
    their credits;
  - no page for someone credited only in a hidden library;
  - the image chosen per reader: the administrator gets the hidden
    library's, and the viewer never gets it.
- Mutation check: without the grant check on credits, the test fails.
- Playwright: the cast test now checks the person section, its image, the
  "as Detective" credit, and that clearing the filter removes them. It
  passes in Chromium as Chrome, Firefox and WebKit, as does the music
  video test.
- Not done: images from providers, biographies, a separate page address
  for a person, and an index of all people.
- Independent review of 0b53647: no blocking findings. Disposition:
  - IMPORTANT, fixed:
    - The image search had no overall deadline or admission bound: up to
      20 titles in sequence, each with its own 5 s waits, sharing the title
      image permits. It now has a 5 s overall deadline and its own two
      slots.
    - The image file was named from the requested name, so a lowercase
      request missed `Ann_Lee.jpg` on case-sensitive disks. It now uses the
      name as each title's NFO spells it. Test: a lowercase request. Using
      the requested name instead fails the test.
    - The page ran one query per credit, up to 500, on the database worker.
      The credits and their title rows are now one statement. That also
      removes the race in which a title removed between the two queries
      failed the whole page with a 500.
  - MINOR, fixed:
    - The web header showed the new name with the previous person's count
      and image until the new page arrived. The section now shows only a
      page for the current name.
    - The page is read again with each list, so it follows scans and
      access changes.
    - The count is of titles, not credit rows, and says "and perhaps more"
      at the 500 cap.
    - Each card's credit text is computed once per page, not filtered per
      card.
  - New tests:
    - titles with no year come last;
    - the image is chosen under a parental limit: the administrator gets
      the rated film's, the viewer the old film's. Without the rating
      check, the test fails.
  - Recorded, not fixed:
    - A name with only hidden credits answers 404 after scanning its rows,
      so its time reveals roughly how many there are, as with the existing
      person filter.
    - No test for: the overall deadline, the 500 cap, the search skipping
      an unavailable file, or the sign-out reset in the browser.
    - No timing on a large catalogue.
- On 0b53647, all local checks passed:
  - fmt, clippy and workspace tests;
  - Python (40);
  - ignored generated-media (27);
  - web check and build;
  - Playwright: 137 passed, 1 skipped.
- Follow-up review of 98aafa7: no blocking findings.
  - IMPORTANT, fixed: when the 5 s deadline fired, the dropped search
    released its slot while its file checks kept running untracked. A
    client retrying against a hung mount could pile up blocking threads.
    The search now runs as a tracked task holding its slot. This is not
    tested: it needs a hung mount.
  - MINOR, fixed: the documented worst case is now about 10 s, counting
    the wait for a slot. The web compares names without surrounding spaces,
    as the server trims them.
  - MINOR, recorded: a slow early title can use the whole 5 s and give 504
    even though a later title has an image. The web then shows no image.
  - No test covers the deadline or the 503.
- On 98aafa7, these local checks passed: fmt, clippy, workspace tests, web
  check and build, and Playwright (137 passed, 1 skipped). Python and the
  ignored suites were not rerun; they last passed on 0b53647, and this fix
  changes neither.
- Review of 5491f7f: no blocking findings.
  - IMPORTANT, fixed: a search that had been given up on kept going
    through its remaining titles, holding its slot for minutes on a slow
    disk and delaying shutdown. It now stops before each title once past
    its deadline or on shutdown.
  - MINOR, fixed: the wording about the number of stuck checks.
  - MINOR, no change needed: the library list's person filter is sent
    untrimmed, but the server trims it, as it does the page's name.
- Review of b6faafb: no blocking or important findings.
  - MINOR, fixed: a search cut off by its deadline answered 404, not the
    documented 504. It now answers 504, or 503 on shutdown.
  - Still untested: the deadline, the 503 and a hung disk.
- On b6faafb, all local checks passed (r44):
  - fmt, clippy and workspace tests;
  - Python;
  - ignored generated-media (27);
  - web check and build;
  - Playwright: 137 passed, 1 skipped.
- The N100 passed 8/8 on 98aafa7 (environment, driver override, format,
  clippy, integration, software media, physical SDR and HDR).

## Account groups and list sharing with groups (21 December)

- New tables, added on every start with `user_version` left at 2:
  - `ovl_groups`: names unique ignoring ASCII case, 1 to 64 characters;
  - `ovl_group_members`;
  - `ovl_list_groups`.
- A list shared only with groups has its `ovl_list_limited` row and no
  `ovl_list_shares` row, so an older build keeps it private.
- Endpoints:
  - `GET /groups`: an administrator sees every group and its members;
    anyone else sees only the names of the groups they are in.
  - `POST /groups`, `PUT /groups/{id}` and `DELETE /groups/{id}`:
    administrators only.
  - Limits: 100 groups and 500 members each. Unknown or repeated members
    are refused (400), and a name in use answers 409.
- Lists take `SharedWithGroups`, up to 20 names.
  - Each of `SharedWith` and `SharedWithGroups` replaces its own kind when
    given and is kept when left out. A client that knows nothing of groups
    therefore cannot open a group-limited list to everyone with
    `SharedWith: []`. With no account and no group left, the list is shared
    with every account.
  - Anyone but an administrator names only groups they belong to, or that
    the list is already shared with. Any other name is refused exactly like
    an unknown one.
  - Group rows hang from the list's `ovl_list_limited` mark by a cascading
    foreign key. An older build that stops sharing, or shares with
    everyone, deletes the mark and with it the group rows. A newer build
    then never shares the list with the group again.
  - Membership is read on every list read, so leaving a group ends access
    at once.
  - A removed group's lists stay limited to their other readers, and a
    later save that names nobody does not open them to every account.
  - Owners see `shared_with_groups`; other readers see it empty.
- API test `lists_can_be_shared_with_groups_kept_by_administrators` checks:
  - administrator-only writes, and every refusal (400s, 409s, 404s);
  - what each account sees from `GET /groups`;
  - members reading the list, and the administrator and non-members not
    reading it;
  - no share-with-everyone row;
  - saves that keep or replace who the list is shared with;
  - a group the owner is not in refused like an unknown one;
  - accounts and groups together;
  - leaving and rejoining;
  - removal keeping the list limited.
- Mutation checks: letting any account name any group, and dropping the
  group clause from list reads, each make the test fail.
- Playwright `a list shared with a group is read by its members only, while
  they are in it` checks, through the page:
  - an administrator creates a group;
  - the list is shared with it;
  - the setting is kept after a reload;
  - a member is swapped out and loses the list, the new member gains it;
  - the group is removed.
  - It passes in Chromium as Chrome, Firefox and WebKit, as does the
    chosen-accounts test.
- Not done:
  - groups for library access;
  - a picker listing account names for non-administrators;
  - nested groups.
- Account names stay visible to administrators only. A group member sees
  the group's name, not its other members. Item 5 of OWNER-ACTIONS (account
  name disclosure) still stands for sharing by account name.
- Independent review of 3bcb211: no access leak or blocking finding.
  - IMPORTANT, fixed:
    - An older build that stopped sharing left the group rows, so the next
      newer build shared the list with the group again. The rows now cascade
      from the limited mark that older builds delete. Test: the older
      build's three deletes, after which the group's members no longer read
      the list. Referencing the list instead of the mark fails the test.
    - "Either given replaces both" let a client sending `SharedWith: []`
      (an open tab with the older page, or an older API client) open a
      group-only list to every account. Each kind is now kept when left
      out. Replacing the groups too fails the test.
  - MINOR, fixed:
    - An owner removed from a group could not save the list while the group
      stayed in its sharing. Groups the list already has are now accepted.
    - The open list's sharing is read again after a group changes.
    - The new group's form is cleared on sign-out.
    - Invisible formatting characters are refused in group names.
    - Group ids are not reused (AUTOINCREMENT).
    - The test compares a group the owner is not in with an unknown one,
      response for response.
  - Recorded: the 100-group and 500-member limits are not tested.
- Follow-up review of 608fa6a: no blocking findings.
  - IMPORTANT, fixed: a database first opened by 3bcb211 keeps the first,
    uncascaded `ovl_list_groups` table, because `CREATE TABLE IF NOT EXISTS`
    changes nothing. The same applies to rows deleted with foreign keys off.
    On such a database, an older build's "Stop sharing" left group rows
    that the reads honoured.
    - Every read now counts a group row only while the list has its
      limited mark and no share-with-everyone row.
    - Writes that stop sharing, or share with everyone, delete group rows
      by hand as well.
    - Stale rows are dropped before the mark returns.
    - Test: the mark deleted with foreign keys off; the members no longer
      read the list, and limiting it to an account again does not restore
      the group. Removing the guard from the reads fails the test.
  - MINOR, fixed: a list an older build left with readers but no limited
    mark lost them when a save named only groups. Test: `SharedWithGroups:
    []` alone keeps the reader and shares with nobody else.
  - MINOR, recorded: a list with both a share-with-everyone and a limited
    row (an older build's mix) does not accept its groups from a
    non-member owner. That is conservative.
- Review of c5e3cde: no blocking findings.
  - One finding is important only for a database first opened by 3bcb211,
    which kept the uncascaded table. On such a database, an older build
    could stop sharing and then share with chosen accounts, which brings
    back the mark and with it the old group rows.
  - Recorded, not fixed, as no lasting database was opened by 3bcb211:
    - it was never pushed;
    - it never ran on the N100;
    - the API tests use temporary databases;
    - the Playwright server's data folder is a temporary directory removed
      after each run.
  - The same can happen if someone edits the database by hand with foreign
    keys off.
- On c5e3cde, all local checks passed (r47):
  - fmt, clippy and workspace tests;
  - Python;
  - ignored generated-media (27);
  - web check and build;
  - Playwright: 140 passed, 1 skipped.
- On a696903 (person pages, final), the N100 passed 8/8.

## Photo EXIF: year taken and orientation (21 December)

- Year taken:
  - A photo scan reads the first 128 KiB of each new or changed JPEG,
    opened without following symlinks, and takes the year from its EXIF
    `DateTimeOriginal`, else `DateTimeDigitized`, else `DateTime`.
  - The year is kept as the title's year, so the year filter and item rows
    show it. File names' "(YYYY)" are not read for pictures.
  - `ovl_photo_exif` records the file version (mtime and size) read and
    the year found, so an unchanged picture is never read again. A year
    that an older build's scan removed is put back from it.
  - A lasting failure (no permission, gone, or a symlink) marks the
    version read. Any other error stops EXIF reads for that scan, and the
    picture is read later.
- Bounds:
  - 4,096 reads per scan, within the existing 60 s metadata deadline;
  - each read is a tracked blocking task with a 5 s limit;
  - a read that times out stops EXIF reads for the rest of that scan, so a
    hung disk holds at most one blocked read per scan or watched
    reconcile batch. Shutdown waits for it, as with other blocking reads.
  - Pictures left unread are read by a later scan. A 100,000-picture
    library needs about 25 scans to read every year. Watched reconciles do
    not schedule a scan for reads left undone, as with music tag probes.
  - Each picture seen within the metadata deadline costs one more database
    query (whether its version was read). This is not measured.
- Parser (`exif.rs`): every offset is checked against the bytes read, at
  most 512 entries per directory, years 1800 to 2200 only. Unit tests:
  - both byte orders;
  - the order of preference;
  - unset, out-of-range and malformed dates;
  - every truncation and every single-byte change of a sample block (no
    panic).
- API test `photos_take_their_year_from_exif_once_per_version` checks:
  - years for an EXIF JPEG, a plain one, a broken block and a PNG named
    "(1999)";
  - the year filter;
  - a changed picture re-read;
  - an unchanged one (same size and modification time, new bytes) not
    re-read;
  - re-read once touched.
  - Mutation: reading every scan fails the test.
- Orientation: FFmpeg 6.0 here already turns a JPEG by its EXIF
  orientation when decoding through `jpeg_pipe`, so thumbnails needed no
  change. Browsers apply it to the full picture by default
  (`image-orientation: from-image`).
  - The ignored generated-media thumbnail test now includes a 1200x800
    JPEG marked orientation 6, and expects a 213x320 thumbnail. It passes
    locally. The N100's FFmpeg build is checked by its run.
- Not measured: the time EXIF reads add to a first scan of a large photo
  library on a NAS.
- Not done: full taken dates and sorting by them; EXIF from PNG, WebP or
  HEIC.
- Independent review of bcab586: no blocking findings.
  - IMPORTANT, fixed: an older build's scan deletes pictures' years, and
    the next newer scan treated them as read, so they never came back. The
    year read is now kept with the version and put back. Test: years
    deleted, rescanned, the stored year returns without a re-read. Not
    putting it back fails the test.
  - MINOR, fixed:
    - Transient read errors no longer mark a picture read.
    - The parser's offset arithmetic uses checked additions.
  - MINOR, recorded:
    - the slow catch-up and the extra query per picture (above);
    - the stuck-read bound applies per scan or reconcile batch;
    - a directory swapped for a symlink between the walk and the read could
      reveal a year, at most, from a file outside the library.
- On f76a79d (account groups, pushed), the N100 passed 8/8.
- Follow-up review of 8dc3087: no blocking or important findings.
  - MINOR, recorded: a database opened by bcab586 has `ovl_photo_exif`
    without the year column, and photo scans would fail on it. No lasting
    database ran bcab586: it was never pushed, it did not run on the N100,
    and tests use temporary databases.
- On 8dc3087, all local checks passed (r48):
  - fmt, clippy and workspace tests;
  - Python;
  - ignored generated-media (27, including the EXIF orientation thumbnail);
  - web check and build;
  - Playwright: 140 passed, 1 skipped.
