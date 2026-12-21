# What the owner needs to provide

Updated 19 December 2026. Everything here blocks a roadmap item in
[todo.md](../todo.md) that agents cannot finish alone. Core work continues
while these are pending. Each entry says what is needed, what it unblocks,
and the smallest action that would unblock it. Keep private details (hosts,
accounts, keys, paths) out of this public file.

## Decisions

1. **Review and merge the pushed branch.** Work is pushed to
   `fix/native-media-session-expiry`. No pull request has been opened,
   because none was requested. Open and merge one when you are ready.
2. **External integrations (todo §5).** Pick which, if any, to build:
   OpenSubtitles, intro/credit detection, Trakt-style scrobbling, LDAP/OIDC
   sign-in, DLNA, and further metadata providers. For each one chosen, agree
   to the provider's terms and supply any test account or API key. Without a
   choice, agents build only local, provider-free features.
3. **Native clients (todo §5).** Choose the platforms (iOS, Android, Android
   TV, tvOS) and the toolchain. Apple platforms also need a developer account
   and signing identity.
4. **Live TV and DVR (todo §5).** Name a legal test source: an M3U/IPTV URL
   or a tuner you are licensed to use, and an XMLTV guide. M3U/XMLTV Live TV
   and DVR recordings are built and tested against generated local
   fixtures; real-source acceptance and long sessions remain blocked on
   this. To record on a real host, choose a writable recording folder
   (`OVL_RECORDINGS`) separate from the data folder and from library folders
   (it may be its own library), and optionally `OVL_MAX_RECORDINGS` and
   `OVL_RECORDING_KEEP`. Recording stays off until you do; on the N100 it
   needs a folder outside the household media mounts.
5. **Names shown on shared lists.** A shared collection or playlist shows its
   owner's account name, which is also their sign-in name, to every account.
   The web UI warns before sharing. Decide whether that is acceptable for your
   household, or whether accounts should get a separate display name (not
   built). Nothing is blocked meanwhile.
   Related: sharing a list with chosen accounts takes their sign-in names,
   and an unknown name is refused. So any signed-in account can check
   whether a name exists, with no rate limit. Decide whether that is
   acceptable, or whether sharing should pick from a list of display names,
   or be rate-limited (neither built).
6. **Notifications and scheduled reports.** Choose a delivery channel, if
   any: email (an SMTP relay and sender address), webhooks (a URL you
   control), or push through a provider. Each sends data off the server, so
   none is enabled without your choice and credentials. The administrator
   Activity view and its history are built and need nothing from you.

7. **Books and comics.** Photo and music video libraries are built. Books
   and comics are not, because each needs a new third-party dependency,
   which I have not added without your choice:
   - comics (CBZ) need a zip and deflate reader crate, such as `zip`;
   - EPUB books need a zip reader too, and a browser reader library, or a
     sanitizing renderer. EPUB pages are HTML, and serving them from the
     server's own origin unsanitized would run their scripts as the
     signed-in user.
   - PDF alone needs no dependency, as the browser opens the file itself,
     but its viewer cannot be checked in the headless test browsers.
   Say which formats you want and which dependencies are acceptable.

## Hardware, hosts and storage

8. **A read-only fixture mount on the N100**, holding representative real
   media, including HDR10, HLG and Dolby Vision samples. This unblocks NAS,
   watching-on-SMB, real-media, visual HDR and LAN playback acceptance.
   Household media mounts must not be used instead.
9. **An isolated container runtime on the N100**, set up by an administrator
   (the test account has none, and rootless namespaces are blocked). This
   unblocks container and GPU-in-container acceptance.
10. **Docker storage or an authorized image builder.** The last cached check
   found no free space. This unblocks fresh image builds. Do not ask agents
   to delete unrelated images or volumes.
11. **A dedicated host where page caches may be dropped**, for OS-cold
   measurements. The shared N100 must not be used.
12. **A separate LAN client and physical devices**: iOS/Android phones, a TV
   device, and AMD or NVIDIA GPUs. These unblock real-device playback, audio
   output, physical-GPU and LAN first-frame acceptance.
13. **Node and Playwright on a Linux test host.** The N100 has neither. This
    unblocks Linux browser runs.
14. **A production-like host for cutover rehearsal**, with Nginx/TLS, to
    rehearse backup, restore and rollback.
15. **Paired Jellyfin comparisons** need no new Jellyfin setup: v12.4 is
    pinned and has a native N100 preflight (see BENCHMARKS.md). They wait on
    items 5 and 8, the fixture mount and the cold-cache host.

## Standing restrictions agents follow

- Hosted GitHub Actions stay disabled. Approval to spend Actions minutes is
  needed before any workflow is re-enabled or dispatched.
- The local-only `rust-migration` branch is never pushed.
