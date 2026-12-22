import 'package:web/web.dart' as web;

import 'web_preview_quality_base.dart';

const String _presetKey = 'or.remotePreviewPreset';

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
  }

  late RemotePreviewPreset _preset;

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
}

final WebPreviewQuality _instance = _BrowserWebPreviewQuality();

WebPreviewQuality webPreviewQuality() => _instance;
