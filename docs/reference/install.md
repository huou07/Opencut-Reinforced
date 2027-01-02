# Install, permissions and uninstall

Last reviewed: 2026-12-30

Scope: how to install a published Opencut Reinforced build on macOS, Windows,
Debian/Ubuntu and Flatpak, what each package needs from the machine, where it
writes, and how to remove it. What each build is verified to do is in
[docs/reference/quality.md](quality.md); package contents and signing are in
[docs/reference/release.md](release.md).

Every published release carries five assets and one `SHA256SUMS.txt`. Verify a
download before installing it:

```sh
sha256sum -c SHA256SUMS.txt        # Linux
shasum -a 256 -c SHA256SUMS.txt    # macOS
```

## macOS (Apple Silicon, macOS 13 or newer)

1. Open `Opencut-Reinforced-<version>-arm64.dmg`.
2. Drag **Opencut Reinforced** into **Applications**.
3. The build is ad-hoc signed, not notarized. On first launch, right-click the
   app and choose **Open**, or allow it once under **System Settings → Privacy &
   Security**. A plain double-click on a quarantined copy is refused by Gatekeeper.

The app bundle carries FFmpeg 8.1.3, the local Whisper speech runtime, the `or`
CLI and the agent workspace. The CLI is
`/Applications/Opencut Reinforced.app/Contents/MacOS/or`; add it to `PATH` if you
want `or` in a terminal. Uninstall by moving the app to the Trash.

Intel Macs are not a target: the published image is arm64 only.

## Windows (x64, Windows 10 or newer)

- **Installer:** run `Opencut-Reinforced-<version>-windows-x64-setup.exe`. It
  installs for the current user only, so it asks for no administrator rights, and
  it upgrades in place — a running copy is closed first and data is kept.
- **Portable:** unzip `Opencut-Reinforced-<version>-windows-x64.zip` anywhere and
  run `or_app.exe`. The same FFmpeg, speech runtime and `or` CLI sit beside it.

SmartScreen may warn about an unsigned publisher; the build is not
code-signed. Uninstall from **Settings → Apps → Opencut Reinforced** (or run the
portable build's own uninstaller, which removes only files it wrote).

The bundled encoder ladder is NVENC, then Media Foundation, then software. A
machine with no usable H.264 encoder fails an MP4 job with a sentence naming the
missing encoder and pointing at WebM or Matroska.

## Debian and Ubuntu (amd64)

```sh
sudo apt install ./Opencut-Reinforced-<version>-linux-x64.deb
```

The package installs to `/opt/opencut-reinforced`, adds a desktop entry and puts
the `or` CLI at `/opt/opencut-reinforced/or`. It depends on the usual GTK and
audio libraries; `apt` resolves them. The Linux package links an FFmpeg build
that includes x264 (GPL-2.0-or-later), so MP4 delivery encodes locally; the
licences ship under `/opt/opencut-reinforced/licenses`. Uninstall with
`sudo apt remove opencut-reinforced` — projects and media are yours and stay
where you put them.

The encoder ladder is NVENC, then VAAPI, then x264.

## Flatpak (x86_64)

```sh
flatpak install --user ./Opencut-Reinforced-<version>-x86_64.flatpak
flatpak run io.github.huou07.or_app
```

This is the **self-distributed** Flatpak that ships next to the `.deb` (not a
Flathub listing). It carries the same payload as the `.deb`: FFmpeg, the bundled
Whisper engine and adapter, the `or` CLI and the staged web editor
(`data/web`), so Web Remote, captions and export work out of the box.

The manifest grants: `--socket=wayland` with `--socket=fallback-x11`,
`--socket=pulseaudio` (the mixer is silent without it), `--share=ipc`,
`--device=dri` for the GPU, `--share=network` for the assistant provider and a
loopback TTS server, and `--filesystem=home`, `--filesystem=/media`,
`--filesystem=/run/media`. The home (and removable) filesystem is granted
because a project is a FOLDER: schema-22 projects keep media over 2 MiB in
`media/` beside the `.orproj`, imports go to `imports/`, autosave writes
`.or-recovery` beside the file and Save writes a temporary file in the same
folder before renaming it — none of which works through the file portal's
`/run/user/<uid>/doc/<id>/` mount. **Flathub trade-off:** `--filesystem=home`
(and `/media`, `/run/media`) needs a justification there; this manifest is for
the self-distributed bundle.

**The Assistant needs the `.deb` build in Flatpak.** The ACP harness is an
external host program that boots with the user's provider credentials, needs
the host's Node/runtime toolchain and edits the project through the host's
local IPC bridge (inside Flatpak `/tmp` is private and the home is
`~/.var/app/io.github.huou07.or_app`). The app detects the sandbox and shows
that message instead of starting a harness that could never edit the project —
the same boundary as ADR 0009 for macOS App Sandbox. Everything else (editing,
media, preview, 3D scenes, export, captions with a downloaded model, Web
Remote, local TTS) runs in the Flatpak.

Also in the Flatpak: **espeak-ng 1.51 is bundled** (a source module) so the
voiceover "Installed voices" channel works without apt. The speech runtime is
installed in one click from the caption dialog or Settings → Resources (atomic
staging + verify). VieNeu TTS installs without `git` (the GitHub source archive
via `curl` + `tar`, with `git` used when present). The matting AI models
(u2netp, isnet-general) download from the catalog link with size + SHA-256
verification; the beat model stays Install from file…. **Companion tools
(Node.js/glTF/Lottie, Blender, Manim, Rive) need host tools the sandbox does not
carry**: "Set up here" inside the Flatpak stops early and names the missing tool
(`Node.js`, `pip`, `apt`, …) and points at the host install or the `.deb` build;
those companions are not bundled and are not silently reachable from the
sandbox. (No `node` + `puppeteer`/Chromium is shipped inside the Flatpak: nested
sandboxing Chromium there is fragile.)

Updates: on a Flatpak install, Settings → Resources & updates ranks the
`.flatpak` asset first and explains the `flatpak install --user <file>` step
instead of the `.deb` package manager one.

**Runtime status: UNVERIFIED.** The package builds, installs and reports its
version and permissions, but the sandbox runtime has not been run on a host where
`bwrap` can create namespaces. On such a host `flatpak run` exits with
`bwrap: Can't mkdir parents for /proc: Permission denied` before the app starts;
that is a host restriction, not an application failure. Until a run is recorded,
treat the Flatpak build as untested rather than supported, and prefer the `.deb`
on Linux.

## Where the app writes

Projects are ordinary files wherever you save them. Per-user state:

| What | macOS | Windows | Linux |
|---|---|---|---|
| Speech runtime installed from Settings | `~/Library/Application Support/Opencut Reinforced/speech-runtime` | `%LOCALAPPDATA%\Opencut Reinforced\speech-runtime` | `$XDG_DATA_HOME/opencut-reinforced/speech-runtime` (or `~/.local/share/…`) |
| Optional AI models (matting, beats) | `…/Opencut Reinforced/Models` | `%LOCALAPPDATA%\Opencut Reinforced\Models` | `$XDG_DATA_HOME/opencut-reinforced/Models` |
| Local TTS engine (VieNeu) — one root for desktop and web | app support `io.github.huou07.or_app/tts/vieneu` | same | `$XDG_DATA_HOME/io.github.huou07.or_app/tts/vieneu` (old `opencut-reinforced/tts/vieneu` is moved here once) |
| Session IPC runtime directory | owner-only directory under the app data folder | same, protected DACL | same, `0700` directory |
| Settings, recent projects, workspace | app data folder above | app data folder above | app data folder above |

The IPC socket or named pipe is owner-only and local; it rejects remote clients.

**Speech runtime install is atomic** on both the desktop and the host web
surface: the engine is unpacked/copied into a staging folder beside
`speech-runtime`, verified (`whisper-cli` present), then renamed over the old
tree; a failed install restores the old runtime and leaves no staging folder.
**VieNeu TTS installs without `git`**: `git clone` is used when available,
otherwise the GitHub source archive via `curl`/`HttpClient` + `tar --strip-components=1`.
**AI matting models download in one click** from the catalog `source` URL
(size + SHA-256 verified, atomic install). **Beat This! small0 has no direct
download link**: upstream CPJKU publishes only PyTorch Lightning checkpoints
(`small0.ckpt`), not ONNX, and no public ONNX re-export matches OR's pinned
SHA-256 (`399dd34f…`, 10,318,025 B), so the catalog honestly reports
`downloadable: false` — the panel says why, offers **Open source page** and
**Install from file…** (size + SHA-256 are verified the same way).

**Voiceover system voices**: the Flatpak bundles espeak-ng 1.51; the `.deb`
declares `Recommends: espeak-ng` so a normal `apt install` pulls it in (the
local VieNeu engine is the other, key-free voice source).

**`libdartjni.so` is removed from the Linux payload.** The Android-only `jni`
FFI plugin (a transitive `path_provider_android` dependency) links `libjvm.so`
(a host JDK) and nothing on Linux loads it; the Linux CMake build excludes it
and both packaging scripts + `scripts/check_app_bundle.py --platform linux` fail
if a bundle still carries it or any ELF needing `libjvm.so`.

## Graphics and encoders

**Settings → Performance** reports the backend the machine actually uses —
Metal on macOS, Vulkan or OpenGL on Windows and Linux — plus the encoders the
package offers and the ones this machine opened. A machine whose Vulkan
enumeration is empty or broken falls back to OpenGL instead of crashing; a
machine with no usable GPU renders with the software backend and says so. Rates
per host are recorded in [export-performance.md](export-performance.md) and the
per-host encoder choices in [hardware-profiles.md](hardware-profiles.md).

## Companion tools

Settings → External tools lists FFmpeg, Node, SVGO, Inkscape, Blender, Audacity,
Remotion, Motion Canvas, a Lottie renderer and a glTF renderer, with the state of
each one and the install command for your platform.

- FFmpeg is bundled, so media import and export never need a system FFmpeg.
- The Lottie and glTF sidecars need Node.js and a Chromium browser; their setup
  command is `npm install` inside the project folder.
- Blender, Inkscape and Audacity are used when you send a job to them; OR does
  not install them.
- Results that come back from a tool carry a provenance record, so the origin
  stays readable in the Media Library and on the timeline.

## Troubleshooting

- **The app opens but export fails for MP4.** The machine has no H.264 encoder
  the package can use. Use WebM (VP9/Opus) or Matroska (FFV1/PCM); the error text
  names the encoder that was missing.
- **Export stops with "the system did not allow this app to write in …".** The
  folder you chose is withheld from the app. Export into a folder under your home
  folder (Movies is where the panel starts), or grant the app access to that
  folder in **System Settings → Privacy & Security → Files and Folders**. A
  rebuild can look like a new app to macOS, so the grant may be asked for again
  after an update.
- **Playback is silent in the Flatpak build.** The sandbox needs
  `--socket=pulseaudio`; the published manifest has it, a hand-built one may not.
- **A speech model download fails.** The model is an optional download from
  Settings → Resources & updates; it needs network access and writes to the
  speech runtime folder above.
- **A companion tool is listed as missing.** Follow the printed install command;
  project-scoped tools (Remotion, Motion Canvas, Lottie, glTF) install inside the
  project folder and are read while that project is open.
- **The assistant panel cannot connect.** It needs a harness on `PATH` or one
  linked in Settings → Assistant; the panel says which one it looked for.
- **A project refuses to open.** Projects are forward-compatible only; a file
  written by a newer schema opens read-only and says so. Recovery copies live
  beside the project.

## Uninstall

macOS: move the app to the Trash. Windows: **Settings → Apps**. Linux:
`sudo apt remove opencut-reinforced`. Flatpak:
`flatpak uninstall --user io.github.huou07.or_app`. None of them deletes your
projects or media.

## Known limitations

- macOS builds are ad-hoc signed and not notarized.
- The Windows build is unsigned, so SmartScreen warns once.
- The Flatpak sandbox runtime is unverified (see above).
- NVIDIA and AMD GPU paths are untested here; Intel and software paths are
  measured. Hardware encode/decode is probed per machine, never assumed.
- Android is a development target, not a published package.
