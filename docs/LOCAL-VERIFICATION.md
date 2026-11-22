# Local and N100 verification

Verification runs on the development machine and over SSH on the N100. The
GitHub `Verify Rust` workflow is disabled, and its file has no push/PR triggers.
Do not re-enable or dispatch hosted workflows without explicit user approval to
spend Actions minutes. Existing run logs and artifacts remain historical evidence.

## Full local verification job

Install Rust from `rust-toolchain.toml`, Node/npm, Python 3, FFmpeg/FFprobe and the
Playwright browser engines. Install browser engines once when needed:

```sh
npm ci --prefix web
cd web && npx playwright install chromium firefox webkit && cd ..
```

With those tools on PATH and an already-cached Nginx image available to Docker:

```sh
OVL_NGINX_IMAGE=nginx:stable make verify-local
```

`OVL_NGINX_IMAGE` can instead be the exact cached image ID. The command performs
web install/check/build, Rust format/Clippy/tests, Python regressions, generated
API-type consistency, the separate benchmark crate check/format, explicit CPU
media tests, browser workflows and the disposable Nginx/TLS backup/restore drill.
It neither pulls Docker images nor launches hosted workflows. It stops on a
failure; later checks are unrun, not passed. Generated types are compared with
their pre-run content, so valid uncommitted contract updates are supported.

FFmpeg/FFprobe must be on PATH. For a nondefault Playwright cache set
`PLAYWRIGHT_BROWSERS_PATH`; set `PLAYWRIGHT_CHROMIUM_CHANNEL=chrome` only when
using an installed Chrome instead of Playwright Chromium. On macOS, set
`PLAYWRIGHT_CHROMIUM_CHANNEL=chromium` to use the full bundled Chromium, because
the default headless shell fails there (see VALIDATION.md). Browser engines and
OSes are distinct acceptance environments. A macOS pass does not erase a Linux
browser failure.

## Physical N100 checks

Use the isolated SSH runner with the existing trusted host/key:

```sh
python3 scripts/validate_n100.py --host USER@HOST --key KEY --workspace /ABSOLUTE/WORKSPACE \
  --vaapi-driver-path /absolute/isolated/driver/dri --output RESULT.json
```

The optional driver override affects only the physical checks and does not
install or replace system drivers. It records source/driver identity and runs
Rust checks, CPU media, physical SDR and physical HDR separately. See `HDR.md`
for the full-driver requirement and the separate known-bad-driver rejection test.
This does not run performance acceptance or change shared services/mounts.

## Local Linux image acceptance

These are separate from `verify-local` and need sufficient Docker storage plus a
builder capable of the chosen architecture. Build/run each platform explicitly:

```sh
docker buildx build --platform linux/amd64 --load -t ovl:acceptance-amd64 .
python3 scripts/test_container.py --image ovl:acceptance-amd64 --output test-results/image-amd64.json
docker buildx build --platform linux/arm64 --load -t ovl:acceptance-arm64 .
python3 scripts/test_container.py --image ovl:acceptance-arm64 --output test-results/image-arm64.json
```

The recorded 12 November image builds passed arm64 native and amd64 emulated
smoke checks after an explicitly authorized build-cache prune. The amd64 image's
binary also passed a native N100 smoke. These apply only to the source identities
in [VALIDATION](VALIDATION.md#current-linux-images--2026-11-12), which also records
the later arm64 read-only test correction and the unrerun amd64 check. Later source
changes require fresh image acceptance. Check available dedicated Docker storage
before rebuilding; do not delete unrelated images, volumes or data. The N100 test
account still needs an authorized runtime for container and GPU-in-container runs.
On 22 November, a cached BusyBox `df -h /` check again reported zero free
space (15.6 GiB, 100% used). Fresh builds currently need dedicated storage
or another authorized builder; nothing was pruned for this continuation.
No automatic hosted replacement will be started.

## Historical browser failure

The hosted run at `9572feb` failed one Chromium queue workflow and did not reach
Nginx. Later player-lifecycle and queue-capture fixes have local multi-engine
regression evidence in [VALIDATION](VALIDATION.md). The latest recorded full
local run before this continuation passed 60 browser cases and Nginx on
17 November; see "Unowned workspaces and artwork downloads" there. This does
not retroactively pass the failed hosted run or certify Linux browsers and
physical mobile devices. Run the current local suite for each increment.
