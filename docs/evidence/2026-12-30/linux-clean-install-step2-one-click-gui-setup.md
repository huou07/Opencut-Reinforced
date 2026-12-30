# Linux clean install, step 2 — one-click GUI setup: uv lookup, git-free VieNeu, in-dialog runtime install, catalog AI download, sandbox companion refusal, clearer messages

**Date:** 2026-12-30
**Host:** Debian 13 amd64 (bwrap blocked: `CapEff: 0`, no real `flatpak run`)
**Scope:** normalising the "clean Linux + one-click GUI setup" experience after
step 1 (`linux-clean-install-step1-flatpak-deb-parity.md`). Data compatibility
kept: `opencut-reinforced/`, `io.github.huou07.or_app/`, `~/.or/companions`,
`.orproj` v21/v22 untouched.

## 1. The `uv` lookup contradiction — resolved by reading the code

The audit's two notes disagreed: one said `or_web::tts::find_program` had the
`~/.local/bin` fallback, the other said it did not. **The code says it does**:

- `crates/or_web/src/tts.rs::find_program` checks `PATH`, then
  `$HOME/.local/bin` and `$HOME/.cargo/bin` — that is what `ensure_uv` calls to
  look for `uv` again after `curl … | sh` bootstrapped it, so the web host finds
  `uv` immediately with no restart. (The no-fallback function was
  `or_platform::host().find_program`, used for `espeak_program`, not `uv`.)
- Dart `HostPlatform.findExecutable` checks PATH then `userBinDirectories` =
  `$HOME/.local/bin`, and `LocalTtsServerManager._ensureUv` uses it before and
  after the bootstrap.

No code change was needed. Tests pin the rule:
`or_web::tts::tests::uv_bootstrapped_into_home_local_bin_is_found_without_restart`
and `a_program_on_path_wins_over_the_home_fallback` (pure `find_program_in`);
Dart `local_tts_server_manager_test.dart::uv bootstrapped into ~/.local/bin is
found without restarting`.

## 2. VieNeu TTS without `git`, one engine root

- **`git` optional.** `LocalTtsServerManager.install` (Dart) and
  `install_local_engine` (`or_web::tts`) use `git clone` when `git` exists;
  otherwise they download the repository's GitHub source archive
  (`https://github.com/<owner>/<repo>/archive/refs/heads/<ref>.tar.gz`) and
  unpack it with `tar --strip-components=1` into the engine folder — both `tar`
  and `curl` are in the GNOME runtime, and Dart uses its own `HttpClient` with
  the trusted GitHub host list. `ttsEngineArchiveUrl` /
  `repository_archive_url` derive the URL from `repository` + `repositoryRef`
  (`vieneu` → `main`).
- **One root.** Both sides keep `app_support_root/tts/<id>` (Linux:
  `$XDG_DATA_HOME/io.github.huou07.or_app/tts/<id>`). Dart's default changed from
  `HostPlatform.appDataDirectory/tts` to `getApplicationSupportDirectory()/tts`
  (`appDataDirectory` remains the speech-runtime/model root — unchanged).
  `_migrateLegacyEngine` (Dart) and `adopt_legacy_engine` (`or_web`) move an
  existing `opencut-reinforced/tts/<id>` folder into the canonical root once
  (rename, cross-filesystem copy-then-delete; a canonical folder is never
  overwritten; a failed move leaves the legacy copy).
- **Installed rule.** `pyproject.toml` + `.venv` (Dart `isInstalled` and Rust
  `engine_directory_installed`) instead of `.git`: a tarball install has no
  `.git` and a clone whose `uv sync` failed is not an installed engine.

## 3. One-click install straight from the dialog / panel

- **Caption dialog (`app_shell.dart`).** When the project is missing the speech
  runtime, `_generateCaptions` now opens `speech-runtime-install-dialog` with
  progress and `speech-runtime-install-confirm` ("Install speech runtime",
  `ResourceCenterService.installSpeechRuntimeForPanel`) instead of a dead-end
  sentence; on success it re-reads `transcriptionModels` and continues the
  caption flow without a restart. The speech-model picker shows the same install
  button (`speech-model-install-runtime`) and refreshes its catalog after it.
  `TranscriptionService` now resolves `whisper-cli`/`or-whisper-provider` on
  every `provider_available` question (`resolve_helper_path`, with an override
  still winning) so a runtime installed after the session host was created is
  recognised at once (test:
  `transcription::tests::a_speech_runtime_installed_after_construction_is_found_without_restart`).
- **AI Models (`ai_models_panel.dart`).** Models whose catalog `source` is a
  direct HTTPS file URL (`aiModelSourceIsDownloadable`;
  `is_direct_file_url` in `or_app_bridge::api::ai_models`) get a **Download**
  button (`ai-model-download-<id>`): desktop `RustProjectGateway.downloadAiModel`
  downloads with `HttpClient` (trusted GitHub hosts), verifies size + SHA-256,
  then calls the existing `installAiModel` (verify + atomic hard-link install);
  web `RemoteProjectGateway.downloadAiModel` → `POST /api/ai-models/download` →
  `download_ai_model` (curl + temp file + `install_ai_model`). The beat model's
  source is the CPJKU project page → `MODEL_NOT_DOWNLOADABLE` with a pointer to
  Install from file. Catalog JSON (`ai_models_json`) carries
  `downloadable: true/false`. `MATTING_MODEL_MISSING` / `BEAT_MODEL_MISSING`
  sentences now point at **Settings → Background removal & beat models**.
- **Voiceover / espeak-ng.** `flatpak/io.github.huou07.or_app.yml` gains an
  `espeak-ng` 1.51 module (pinned source tag sha256, `--disable-shared
  --with-pcaudiolib=no --with-sonic=no --without-klatt`, ≈19 MB installed; built
  and confirmed inside the bundle: `/files/bin/espeak-ng` and
  `share/espeak-ng-data/en_dict`). In a Flatpak sandbox the Dart
  `VoiceoverService` and Rust `espeak_unavailable_message` no longer say `sudo
  apt install espeak-ng`; they point at the local speech engine (VieNeu).

## 4. Companion tools in the sandbox

`CompanionSetup.sandboxRefusal` / `missing_sandbox_tool` (Dart) and
`or_tools::sandbox_setup_refusal` / `missing_sandbox_tool` (Rust, used by
`run_setup` and `run_external_tool_setup`) stop a setup command inside the
Flatpak before spawning a shell when it needs a tool the runtime lacks
(`npm`/`npx`/`node` → "Node.js (node/npm)", `pip`/`python3 -m pip` → "pip",
`git`, `apt`/`apt-get` → "apt", `clang`/`make`/…). The sentence names the tool
and says companion tools install on the host or with the `.deb` build while
editing/media/export/3D/Speech/AI keep working in the Flatpak. Outside a sandbox
the refusal does not fire. Tests: `companion_setup_test.dart` (Flatpak refusal +
`run` returns exit -1 without a shell) and
`or_tools::setup_tests::a_flatpak_setup_command_names_the_tool_the_sandbox_lacks`
+ `sandbox_setup_refusal_is_silent_outside_a_sandbox`.

## 5. Misleading messages

- **`/api/transcription/models` with no project**: `transcription_service` now
  returns `409 WEB_NO_PROJECT` ("No project is open on this host. Create or open
  one first.") instead of `503 TRANSCRIPTION_UNAVAILABLE`; only a project
  surface with no transcription control is `503`. Test:
  `crates/or_web/tests/server.rs::the_transcription_catalog_at_home_asks_for_a_project_not_a_runtime`.
  Dart `projectErrorMessage` maps `WEB_NO_PROJECT`.
- **Read-only app-tree warning**: `or_os_adapter_deb_x86::machine` only pushes
  the warning when `app_tree_read_only && !flatpak` (Flatpak's read-only `/app`
  is normal and the Settings "Sandbox" row already shows it). The existing
  Flatpak fixture now asserts no "read-only" warning; a new
  `a_non_sandbox_read_only_app_tree_still_warns` keeps the surprising case.

## Verification

- `flutter analyze`: No issues found. `flutter test`: **1793 pass** (new:
  caption-install dialog + inline model-picker install + continue to model
  chooser, AI model download + URL rule, companion sandbox refusal, Flatpak
  espeak message, TTS migrate/archive/installed rule, uv lookup).
- `scripts/check-crate.sh`: `or_platform`, `or_tools`, `or_os_adapter_deb_x86`,
  `or_web`, `or_app_bridge` all PASS (fmt/check/test). `scripts/check-repo.sh`:
  PASS.
- `package_linux_flatpak.sh` on the local release bundle builds a 64.9 MB bundle
  containing `bin/espeak-ng`, `share/espeak-ng-data/en_dict`, the Whisper
  runtime, `data/web` and the `or` CLI (checked in the OSTree tree).
- **Not run here:** real `flatpak run` (bwrap blocked). The sandboxed behaviour —
  filesystem access to `~/Documents`-outside projects, `/app/bin/espeak-ng`
  discovery on PATH, companion refusal in the live panel, the caption install
  button inside Flatpak, `WEB_NO_PROJECT` on the served page — is covered by unit
  tests + static checks only; needs a host/CI with `bwrap` namespaces.
