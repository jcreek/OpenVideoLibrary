# OpenVideoLibrary

An experimental Rust media server with a Svelte web client, built toward Jellyfin
capability parity with measured performance on an Intel N100 and SMB media.
**Rust preview, not release ready or full Jellyfin parity.** No Jellyfin speedup
or stream-capacity claim is established. See [status](docs/STATUS.md),
[parity matrix](docs/PARITY.md) and [architecture decision](docs/ADR-001-rust.md).
Remaining implementation and acceptance work is tracked in [todo.md](todo.md);
agent continuation details are in [the handoff](docs/HANDOFF.md).

## Build and run

Requires the pinned Rust toolchain, Node 22+, Python 3, a C compiler for bundled
SQLite, and FFmpeg/FFprobe on PATH. FFmpeg needs libx264/AAC for software playback,
libass for subtitle burn-in, and zscale/tonemap for HDR conversion.

```sh
make build
./bin/ovl
```

Open http://localhost:8096, create the administrator account, add movie/TV folders,
and scan. Media mounts are read-only. Application state defaults to `./data`;
never run two servers on the same directory. The frontend is served from
`web/dist`; set `OVL_WEB` when starting the binary from another working directory.

The native `/api/v1` contract remains in [OpenAPI](docs/openapi.json). Existing
Jellyfin apps and plugin binaries are not supported; we build our own clients.
The web UI includes browsing, series, accounts/grants, progress, metadata,
audio/subtitles, playback settings, personal collections/playlists and queues.

## Configuration

| Variable | Default | Purpose |
| --- | --- | --- |
| `OVL_DATA` | `./data` | Local SQLite/cache/transcode directory |
| `OVL_LISTEN` | `:8096` | Listen address |
| `OVL_WEB` | `web/dist` | Built Svelte assets |
| `OVL_MAX_STREAMS` | `2` | Maximum FFmpeg sessions, clamped to 64 |
| `OVL_SECURE_COOKIES` | `false` | Set true behind HTTPS |
| `OVL_ACCELERATOR` | `auto` | `auto`, `qsv`, `vaapi`, `nvenc`, `cpu` |
| `OVL_HDR_ACCELERATOR` | unset (CPU) | Opt-in `vaapi` for guarded HDR10; CPU override wins |
| `OVL_TRANSCODE_BYTES` | `4294967296` | Per-session workspace reservation/budget |
| `OVL_MIN_FREE_BYTES` | `1073741824` | Free-space reserve |
| `OVL_SCAN_INTERVAL` | `6h` | Default reconciliation interval, minimum one minute; an administrator can override it in Activity, or set a daily time instead (in the server's time zone; the image includes zone data, so set `TZ=Area/City` in a container, which otherwise runs on UTC) |
| `OVL_WATCH` | `true` | Set `false` to stop watching library roots for changes |
| `OVL_WATCH_DELAY` | `5s` | Quiet period before watched changes are reconciled (100 ms to 1 h) |
| `OVL_RECORDINGS` | unset | Writable folder for Live TV recordings (DVR); unset turns recording off. Must be separate from `OVL_DATA` and not inside a library's folder. It may itself be added as a library to browse recordings: the one library folder the server then writes to (files are `.partial` until done). A `.ovl-recordings` marker is written when recording first starts there; once recordings exist in that folder, it is treated as unavailable without it (an unmounted share). If the marker is lost, create an empty `.ovl-recordings` file in the folder |
| `OVL_MAX_RECORDINGS` | `2` | Recordings that may run at once, clamped to 16 |
| `OVL_RECORDING_KEEP` | unset | How long finished recordings are kept, such as `14d` (at least 1 h); unset keeps them until deleted |
| `OVL_TMDB_KEY` | unset | Optional explicit TMDB metadata matching |
| `RUST_LOG` | application/info | Structured application/HTTP logging; use `ovl_server=debug,tower_http=info` for DB queue timing |

Hardware availability is established by bounded runtime encoder smoke tests,
not capacity certification. SDR hardware attempts can retry software before HLS
publication. HDR uses software by default; opt-in VAAPI HDR10 requires explicit
color/frame metadata and a decoded-picture runtime probe. A synthetic N100 slice
passes with an isolated full Intel driver; the installed free driver outputs black
and is rejected. See [HDR acceptance and driver requirements](docs/HDR.md).
Subtitle burn-in remains software.

## Docker and Nginx

Copy `.env.example` to `.env` (gitignored) and set `OVL_MEDIA_DIR` to the
host media directory first; every Compose command needs it. `compose.yaml` mounts
it with `:ro`, which must stay.

```sh
cp .env.example .env   # then edit OVL_MEDIA_DIR
mkdir -p data
sudo chown 10001:10001 data
docker compose build
docker compose up -d
```

The supplied Compose configuration requires HTTPS cookies and is intended for the
existing TLS reverse proxy. Its `OVL_SECURE_COOKIES: "true"` is fixed, so a shell or
`.env` value does not change it. For isolated local HTTP development, add a Compose
override. `compose.http.yaml` is gitignored for this; do not use
`compose.override.yaml`, which Compose loads automatically:

```yaml
services:
  openvideolibrary:
    environment:
      OVL_SECURE_COOKIES: "false"
```

Then run `docker compose -f compose.yaml -f compose.http.yaml up -d`, and pass the
same `-f` pair to later commands such as `logs` and `down`. See
`docs/nginx.conf`. No image was published and the
native amd64/ARM64 image smoke checks pass for their recorded source snapshots.
Production-host deployment and GPU-in-container acceptance remain open.

## Development and validation

```sh
python3 scripts/generate-types.py
make test
# Actual generated-media software tests; distinct from GPU acceptance:
OVL_ACCELERATOR=cpu cargo test --locked --workspace -- --ignored
# Browser engines must be installed first:
cd web && npx playwright install chromium firefox webkit && cd ..
make browser
```

Hosted GitHub Actions are disabled by user direction. Use `make verify-local`
for the full local verification job; see [prerequisites and platform checks](docs/LOCAL-VERIFICATION.md).

The repository has no Go source or Go build jobs. Historical benchmark reports
retain their original candidate labels and are not Rust production validation.
Browser engines do not certify every real mobile/TV device. Current evidence and
unrun checks are in [validation](docs/VALIDATION.md).

## Backups and migration

```sh
python3 scripts/backup.py backup --data ./data --output /backups/ovl-snapshot
python3 scripts/backup.py restore --source /backups/ovl-snapshot --data ./restored-data
```

SQLite v1 migrates transactionally to v2; existing v2 data, bcrypt passwords,
hashed sessions, grants and progress are preserved. Personal lists use additive
v2-compatible tables. Live WAL snapshots include those tables and cached artwork,
exclude transcodes and revoke sessions on restore. Restore requires a fresh
folder. Back up before switching; see [rollback](docs/ROLLOUT.md).

## Performance

Follow [the benchmark protocol](docs/BENCHMARKS.md). Initial targets remain
browse/search p95 <150 ms and LAN direct first decoded frame <2 s on the reference
N100/SMB deployment. Report workload, errors and repeated-run uncertainty alongside
CPU/RSS; separate server and FFmpeg resource use. Do not infer streaming capacity
or a Jellyfin speedup from warm API microbenchmarks.

## License

GNU Affero General Public License v3.0. See LICENSE. FFmpeg, dependencies and GPU
drivers retain their own licenses. Metadata integrations are optional and require
provider attribution and terms compliance.
