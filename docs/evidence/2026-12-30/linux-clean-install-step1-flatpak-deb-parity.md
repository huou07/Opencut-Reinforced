# Linux clean install, step 1 — one payload for `.deb`/Flatpak, no JNI asset, atomic speech runtime, Flatpak paths/harness/update

**Date:** 2026-12-30
**Host:** Debian 13 amd64 (bwrap namespaces blocked: `CapEff: 0`, so no real
`flatpak run` here)
**Scope:** the normalisation proposed by the clean-machine Linux audit
(`docs/evidence/2026-12-30/clean-machine-deb-install-audit.md` and the Flatpak
audit notes). Behaviour of existing data untouched: same XDG data folders, same
`.orproj` v21/v22, recovery sidecars, `tabs.json`, `media/`, `~/.or/companions`.

## What changed

| Area | Change |
|---|---|
| One bundle for `.deb` + `.flatpak` | `scripts/package_linux_flatpak.sh` now requires the full release payload: `data/web/index.html`, `data/web/main.dart.js`, `or`, `whisper-cli`, `or-whisper-provider` (executables) beside the FFmpeg/app files and licences. `scripts/package_linux_deb.sh` enforces the same list when `OR_REQUIRE_RELEASE_PAYLOAD=1` (the release job sets it; the debug verification lane stays unblocked). `.github/workflows/desktop-release.yml` Linux job now builds+stages the Flutter web editor into the bundle, sets `OR_REQUIRE_RELEASE_PAYLOAD`, builds the Flatpak from the same bundle and uploads it; the publish job names it `Opencut-Reinforced-<version>-x86_64.flatpak`. |
| No `libdartjni.so` / `libjvm.so` | `apps/or_app/linux/CMakeLists.txt` (after `include(flutter/generated_plugins.cmake)`, because the generated file is rewritten by `flutter pub get`) marks the `jni` target `EXCLUDE_FROM_ALL`, filters its `$<TARGET_FILE:jni>` entry out of `PLUGIN_BUNDLED_LIBRARIES`, and skips any `dartjni` path in the install loop. Both packaging scripts remove `lib/libdartjni.so*` from the staged copy and fail if any ELF has `NEEDED libjvm.so`. `scripts/check_app_bundle.py --platform linux` refuses a bundle carrying `libdartjni.so` or any ELF needing `libjvm.so`. |
| Atomic speech-runtime install | Desktop (`apps/or_app/lib/updates/resource_center.dart`) and host web (`crates/or_app_bridge/src/api/web_surface/runtime_setup.rs`) copy/extract into a staging folder beside `speech-runtime/`, write the install record and check `whisper-cli`, then rename into place; the old runtime is moved aside and restored on failure, and a failed install leaves no `.speech-runtime-*` folder. |
| Flatpak project paths | Manifest grants `--filesystem=home`, `/media`, `/run/media` (replacing the three xdg dirs): a project is a folder (`media/` > 2 MiB, `imports/`, `.or-recovery`, temp+rename save) that the document portal's single-document mount cannot carry. Trade-off for a future Flathub submission: `--filesystem=home` needs justification. |
| Flatpak ACP harness | Not started in the sandbox. `or_platform::is_flatpak_sandbox()` (pure `flatpak_sandbox_evidence(FLATPAK_ID, /.flatpak-info)`) + Dart `HostPlatform.isFlatpakSandbox`; the desktop Assistant (`AssistantController.connect`), the settings dialog Detect, and the host assistant (`or_web::assistant::harness_sandbox_refusal`) refuse with `ASSISTANT_SANDBOX_HOST_REQUIRED` and say the `.deb` build is needed. Reason: the harness boots with the user's host credentials, host Node/runtime, and calls the `or` CLI over the host's local IPC descriptor; inside Flatpak `/tmp` is private and home is `~/.var/app/<id>`; `flatpak-spawn --host` would need `--talk-name=org.freedesktop.Flatpak` (sandbox escape) and a host-side `or` still could not reach the sandbox IPC socket. Same boundary as ADR 0009 for macOS App Sandbox. |
| Flatpak update check | `GithubRelease.assetFor(isLinux, isFlatpak)` ranks `.flatpak` first on a Flatpak host (and never hands a Flatpak host a `.deb`; an x86_64 name now counts as the x64 asset). `ResourceCenterService.updateAsset` passes `host.isFlatpakSandbox`; `UpdateInstaller.install` handles `.flatpak` with a `flatpak install --user <file>` hint. |

## Verification on this host

- `or_platform` unit tests (4): `flatpak_sandbox_evidence_requires_a_flatpak_variable_or_mount` passes.
- `or_web` assistant tests (9): `the_sandbox_refuses_to_start_a_host_harness_and_says_why`,
  `status_reports_whether_the_host_is_sandboxed` pass.
- `or_app_bridge` `runtime_setup` tests (6): install into missing folder, replace
  old runtime, broken archive / archive without whisper-cli / copy failure / tree
  without whisper-cli all leave the old runtime untouched and no staging folder.
- Flutter: `speech_runtime_install_test` (4: checksummed install+remove, tampered
  refused, archive-without-cli leaves old runtime, complete install replaces and
  drops stale files), `flatpak_sandbox_test` (6), `update_asset_test` (flatpak vs
  deb ranking), `update_installer_test` (flatpak hint), `resource_center_test`,
  `speech_runtime_removal_test`, `assistant_settings_dialog_test`,
  `project_error_message_test`, the assistant tests — all pass.
- `scripts/test_check_app_bundle.py` (9): Linux bundle with `libdartjni.so` refused,
  ELF with `NEEDED libjvm.so` refused, clean bundle accepted. `scripts/test_sanitize_bundle_paths.py` (5) passes.
- Packaging run on this host: `package_linux_flatpak.sh` against the release bundle
  (built with whisper + web) succeeded: bundle metadata `filesystems=home;/media;/run/media;`
  and on-tree `or_app`, `or`, `whisper-cli`, `or-whisper-provider`,
  `data/web/index.html`, `data/web/main.dart.js`, FFmpeg, no `libdartjni.so`/`libjvm`.
  A stripped bundle (no whisper/`data/web/main.dart.js`) fails with the three
  preconditions named. `OR_REQUIRE_RELEASE_PAYLOAD=1 package_linux_deb.sh` succeeds
  and the `.deb` carries no `libdartjni.so`.
- Not verified here: a real `flatpak run` (bwrap blocked), i.e. the sandboxed app's
  behaviour at runtime — filesystem grant, harness refusal path in the running
  window, update ranking inside Flatpak — only static checks + unit tests; needs a
  host/CI with `bwrap` namespaces (e.g. the install-smoke Flatpak lane).
