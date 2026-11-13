# 2026-11-14 — the Debian viewer that never showed a picture

Last reviewed: 2026-11-14

Scope: the Debian host (i5-13500T, Intel UHD 770, headless Weston), the real app
driven through `scripts/or_ui.py --target linux`, and the same journey on macOS
(M5) and Windows (Core 5 120U) as the comparison. Every gate was green while this
was broken: `cargo test --workspace` 995/0, `flutter analyze` clean, and the
journey itself reported PASS because it never asked whether the viewer had drawn
anything.

## What a person saw

The viewer panel read **`Viewer texture unavailable`** for the whole session —
before the first clip, after inserting one, after trimming, after saving and
after the export receipt. The transport was live (`00:00.000`, `00:00:00:00`, the
sequence rate), so the panel looked like a viewer that had lost its picture
rather than one that had never been wired. The exported file was correct, so the
failure was in presentation only — but it made the Debian build unusable for
editing, since nothing on the timeline could be seen before exporting it.

The same message is present in the older `/tmp/debian-split.png` from the
`animated-split` run, so this was not a regression introduced this pass; it had
been true of every Debian GUI run.

## Reproduction

```
ssh debian
export PATH=$HOME/or-build/flutter/bin:$HOME/.cargo/bin:$PATH
export LD_LIBRARY_PATH=$HOME/or-build/ffmpeg-8.1.3-install/lib:$LD_LIBRARY_PATH
export FFMPEG_INSTALL_PREFIX=$HOME/or-build/ffmpeg-8.1.3-install
export XDG_RUNTIME_DIR=/tmp/xdg-or-$(id -u)
export OR_UI_WAYLAND_DISPLAY=or-wayland
python3 scripts/or_ui.py --target linux --report-dir /tmp/ui-ev-x \
  run scripts/ui_scenarios/fresh-user-first-video.json
```

Then read `shot-inserted-19.png`: the viewer area is uniformly dark (mean
brightness 15.0 against 65.9 on Windows), and OCR finds
`Viewer texture unavailable` at `[428, 354]`.

## What was ruled out

- **The plugin is built and shipped** —
  `apps/or_app/build/linux/x64/debug/bundle/lib/libor_viewer_texture_plugin.so`
  exists.
- **The plugin is registered** — `apps/or_app/linux/flutter/generated_plugin_registrant.cc`
  calls `or_viewer_texture_plugin_register_with_registrar`.
- **The Rust side exports the C ABI** — `nm -D` on `libor_app_bridge.so` shows all
  eight `or_viewer_*` symbols, including `or_viewer_acquire_latest` and
  `or_viewer_release_frame`, which are the two `copy_pixels` resolves with `dlsym`.
- **It is not Xvfb versus Weston** — a run with `OR_UI_WAYLAND_DISPLAY` unset
  (Xvfb, software GL) shows the same placeholder.
- **It is not a missing GPU renderer in Weston** — the Debian Weston install has
  no `gl-renderer.so` at all, but a pixman compositor cannot stop a Flutter
  `FlPixelBufferTexture` from being *registered*, and the placeholder appears
  before any frame is copied.

## Root cause

The Linux plugin anchored its own state to the `FlPluginRegistrar`:

```cpp
g_object_set_data_full(G_OBJECT(registrar), "or-viewer-texture-state", state,
                       destroy_plugin);
```

The generated registrant holds that registrar in a `g_autoptr` and unrefs it as
soon as `fl_register_plugins` returns, so the destroy notify fired immediately —
about a millisecond after registration, on the same thread:

```
62010.168 register-entry 0
62010.168 registered 94850048770656
62010.168 destroy-plugin 0
```

`destroy_plugin` then cleared the method-channel handler and unregistered the
texture. Dart's `OrViewerTexture.textureId()` therefore got no answer at all
(measured: the call timed out after 5 s and `copy_pixels` was never entered), and
`packages/or_viewer_texture/lib/or_viewer_texture.dart` swallowed the resulting
`MissingPluginException` into `null`. `apps/or_app/lib/screens/editor_viewer_panel.dart`
renders `Viewer texture unavailable` for a null texture id with a session open,
which is exactly what the panel showed.

The macOS plugin never had this shape — it keeps its state in the plugin object
its registrar owns through `FlPluginRegistrarRegister`, and it answers a missing
texture with an explicit `TEXTURE_UNAVAILABLE` `FlutterError` — which is why the
same code path renders on macOS and Windows.

## Fix

`packages/or_viewer_texture/linux/or_viewer_texture_plugin.cc` now anchors the
state to the **engine's binary messenger** instead of the registrar. The messenger
is owned by the engine and outlives every registrar the registrant creates, and
it is the object the channel is built on, so its lifetime is the channel's
lifetime:

```cpp
auto* messenger = fl_plugin_registrar_get_messenger(registrar);
...
g_object_set_data_full(G_OBJECT(messenger), "or-viewer-texture-state", state,
                       destroy_plugin);
```

Nothing else changed: the registrar is still ref'd for `mark_texture_frame_available`
and `unregister_texture`, and `destroy_plugin` still drops the channel handler,
unregisters the texture and releases both objects.

## Regression test

The defect lives in a platform plugin's object lifetime, so a Dart widget test
cannot reach it. `scripts/ui_scenarios/fresh-user-first-video.json` grew two
steps immediately after the insert:

```json
{ "op": "wait_key", "key_regex": "^or-viewer-texture-[0-9]+$", "budget_ms": 20000 },
{ "op": "expect_absent", "selector": { "text": "Viewer texture unavailable" } }
```

`wait_key` matches the `ValueKey('or-viewer-texture-$textureId')` that only
exists when the panel has a real texture id, and `expect_absent` names the
placeholder so a future regression reports the thing the person would see.

**Proven red**: with the plugin file reverted to `e36ee5cd`, the Debian run fails
at step 18 —

```
18 wait_key timeout no widget keyed /^or-viewer-texture-[0-9]+$/ appeared within 20000ms
```

and passes at 44 steps with the fix in place.

## Verification across hosts

| Host | Journey | Viewer |
|---|---|---|
| Debian (headless Weston, UHD 770) | PASS, 44 steps | texture present; viewer mean brightness 66.0, centre `(0, 254, 0)` — the same green frame Windows shows |
| macOS M5 | PASS, 44 steps | texture present |
| Windows Core 5 120U | PASS, 44 steps at `3785d94b`; steps 18–19 (`wait_key` 6.0 ms, `expect_absent` 3.9 ms) both ok | centre `(0, 254, 0)` in the earlier shot |

The mean-brightness comparison is the objective check that a picture reached the
panel: 66.0 (fixed Debian) and 65.9 (Windows) against 15.0 (broken Debian) over
the same 300×250 sample of the viewer region.

## Limits

- No Debian run of the other journeys was re-taken with this fix; the fix is in
  the shared plugin, not in a per-journey path, so the reachable surface is every
  journey that shows the viewer.
- The plugin still answers a missing texture differently from macOS (no explicit
  error code). That is unchanged behaviour, and the journey now catches it.
