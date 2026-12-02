# Platforms — routing

Last reviewed: 2026-12-02

Scope: knowledge that is specific to one operating system — build and packaging
traps, GPU and media backends, profiling method, and the measurements that only
hold on that host. Commands for all three machines are in
[operations/local-lab.md](../operations/local-lab.md); the cross-platform contract
is in [architecture/platforms.md](../architecture/platforms.md).

Three release targets: macOS, Windows, Linux. Android is in the tree but is not a
release target. A task that concerns one OS must not require reading the other two. **One page
per OS**: the profiling method that used to be a second file is a section of the
page it belongs to, so a platform task opens exactly one document.

| Name and purpose | When to read | Filepath |
|---|---|---|
| macOS — toolchain, bundle and DMG packaging, Metal/VideoToolbox backend, audio permission, host traps, **and the profiling method with its readback costs and encoder ceiling** | The task runs on or targets macOS, or you are measuring macOS preview/export performance | `docs/platforms/macos.md` |
| Linux — Debian toolchain, `.deb`/Flatpak packaging, Vulkan/VAAPI backend, headless GPU session, **and the `perf` method, GPU engine attribution, VAAPI ladder and missing-audio-device findings** | The task runs on or targets Linux (Debian/Ubuntu amd64), or you are measuring Linux performance | `docs/platforms/linux.md` |
| Windows — MSVC/msys toolchain order, installer and portable zip, DX12/Media Foundation backend, **and session-0 throttling, ETW/priority evidence, DEFERRED zero-copy** | The task runs on or targets Windows x64, or you are measuring Windows performance | `docs/platforms/windows.md` |
| Platform targets and packaging — what each platform stores and ships | You need the cross-platform contract rather than one OS's detail | `docs/architecture/platforms.md` |
| Install — end-user install, permissions and uninstall per platform | You are explaining an install, a permission or an uninstall | `docs/reference/install.md` |

## Measured platform ceilings

One-line orientation; the numbers and their conditions live in each platform page and in
[reference/export-performance.md](../reference/export-performance.md).

| Workload | macOS (M5) | Linux (i5-13500T, UHD 770) | Windows (Core 5 120U) |
|---|---|---|---|
| Whole-project MKV (9 142 frames) | 152–155 fps | 66.6 fps | 44 fps |
| Whole-project WebM | 83.6 fps | 54.0 fps | 30.8 fps |
| Whole-project MP4 | 171–176 fps | 93.6 fps | 86.9 fps |
| Preview hold at 30 fps | 29.98 fps | 29.87 fps | 29.44 fps |
| Seek p50 | 27.1 ms | 60.5 ms | 129.1 ms |
