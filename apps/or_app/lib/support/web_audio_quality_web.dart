import 'package:web/web.dart' as web;

import 'web_audio_quality_base.dart';

const String _audioQualityKey = 'or.remoteAudioQuality';

class _BrowserWebAudioQuality extends WebAudioQuality {
  _BrowserWebAudioQuality() {
    try {
      _quality =
          _parse(web.window.localStorage.getItem(_audioQualityKey)) ??
          RemoteAudioQuality.standard;
    } catch (_) {
      _quality = RemoteAudioQuality.standard;
    }
  }

  RemoteAudioQuality _quality = RemoteAudioQuality.standard;

  static RemoteAudioQuality? _parse(String? value) => switch (value) {
    'low' => RemoteAudioQuality.low,
    'saver' => RemoteAudioQuality.saver,
    'standard' => RemoteAudioQuality.standard,
    'off' => RemoteAudioQuality.off,
    _ => null,
  };

  @override
  RemoteAudioQuality get quality => _quality;

  @override
  Future<void> setQuality(RemoteAudioQuality value) async {
    if (_quality == value) return;
    _quality = value;
    try {
      web.window.localStorage.setItem(_audioQualityKey, value.wireName);
    } catch (_) {
      // Storage can be disabled; this session still honours the choice.
    }
    notifyListeners();
  }
}

final WebAudioQuality _instance = _BrowserWebAudioQuality();

WebAudioQuality webAudioQuality() => _instance;
