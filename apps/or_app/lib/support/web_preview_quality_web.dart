import 'package:web/web.dart' as web;

import 'web_preview_quality_base.dart';

const String _presetKey = 'or.remotePreviewPreset';
const String _fpsKey = 'or.remotePreviewFps';

class _BrowserWebPreviewQuality extends WebPreviewQuality {
  _BrowserWebPreviewQuality() {
    RemotePreviewPreset? stored;
    try {
      stored = _parse(web.window.localStorage.getItem(_presetKey));
      if (stored == null &&
          web.window.localStorage.getItem('or.lowData') == '1') {
        stored = RemotePreviewPreset.p360;
      }
    } catch (_) {
      stored = null;
    }
    _preset = stored ?? RemotePreviewPreset.p720;
    try {
      _fps = _parseFps(web.window.localStorage.getItem(_fpsKey));
    } catch (_) {
      _fps = null;
    }
  }

  late RemotePreviewPreset _preset;
  int? _fps;

  static int? _parseFps(String? value) {
    final parsed = int.tryParse(value ?? '');
    if (parsed == null || parsed < 1 || parsed > 120) return null;
    return parsed;
  }

  static RemotePreviewPreset? _parse(String? value) => switch (value) {
    '144p' => RemotePreviewPreset.p144,
    '360p' => RemotePreviewPreset.p360,
    '720p' => RemotePreviewPreset.p720,
    '1080p' => RemotePreviewPreset.p1080,
    _ => null,
  };

  @override
  RemotePreviewPreset get preset => _preset;

  @override
  Future<void> setPreset(RemotePreviewPreset value) async {
    if (_preset == value) return;
    _preset = value;
    try {
      web.window.localStorage.setItem(_presetKey, value.wireName);
    } catch (_) {
      // Storage can be disabled; this session still honours the choice.
    }
    notifyListeners();
  }

  @override
  int? get fpsOverride => _fps;

  @override
  Future<void> setFpsOverride(int? value) async {
    final normalized = value == null
        ? null
        : (value < 1 ? 1 : (value > 120 ? 120 : value));
    if (_fps == normalized) return;
    _fps = normalized;
    try {
      if (normalized == null) {
        web.window.localStorage.removeItem(_fpsKey);
      } else {
        web.window.localStorage.setItem(_fpsKey, '$normalized');
      }
    } catch (_) {
      // Storage can be disabled; this session still honours the choice.
    }
    notifyListeners();
  }
}

final WebPreviewQuality _instance = _BrowserWebPreviewQuality();

WebPreviewQuality webPreviewQuality() => _instance;

bool? _webGlAvailable;

/// The picture updates at the selected frame rate through its own native DOM
/// layer; the editor UI follows the playback clock only four times a second on
/// a hardware WebGL canvas and twice a second on software CanvasKit, because
/// each full-editor repaint costs the browser's main thread far more than a
/// preview frame does.
Duration remotePreviewEditorUiInterval() {
  var available = _webGlAvailable;
  if (available == null) {
    try {
      final canvas =
          web.document.createElement('canvas') as web.HTMLCanvasElement;
      available =
          (canvas.getContext('webgl2') ?? canvas.getContext('webgl')) != null;
    } catch (_) {
      available = false;
    }
    _webGlAvailable = available;
  }
  return available
      ? const Duration(milliseconds: 250)
      : const Duration(milliseconds: 500);
}
