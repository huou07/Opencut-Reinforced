import 'web_preview_quality_base.dart';

class _StubWebPreviewQuality extends WebPreviewQuality {
  RemotePreviewPreset _preset = RemotePreviewPreset.p720;

  @override
  RemotePreviewPreset get preset => _preset;

  @override
  Future<void> setPreset(RemotePreviewPreset value) async {
    if (_preset == value) return;
    _preset = value;
    notifyListeners();
  }
}

final WebPreviewQuality _instance = _StubWebPreviewQuality();

WebPreviewQuality webPreviewQuality() => _instance;
