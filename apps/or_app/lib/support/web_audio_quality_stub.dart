import 'web_audio_quality_base.dart';

class _StubWebAudioQuality extends WebAudioQuality {
  RemoteAudioQuality _quality = RemoteAudioQuality.standard;

  @override
  RemoteAudioQuality get quality => _quality;

  @override
  Future<void> setQuality(RemoteAudioQuality value) async {
    if (_quality == value) return;
    _quality = value;
    notifyListeners();
  }
}

final WebAudioQuality _instance = _StubWebAudioQuality();

WebAudioQuality webAudioQuality() => _instance;
