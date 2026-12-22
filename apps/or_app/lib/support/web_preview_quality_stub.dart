import 'web_preview_quality_base.dart';

class _StubWebPreviewQuality extends WebPreviewQuality {
  RemotePreviewPreset _preset = RemotePreviewPreset.p720;
  int? _fps;

  @override
  RemotePreviewPreset get preset => _preset;

  @override
  Future<void> setPreset(RemotePreviewPreset value) async {
    if (_preset == value) return;
    _preset = value;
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
    notifyListeners();
  }
}

final WebPreviewQuality _instance = _StubWebPreviewQuality();

WebPreviewQuality webPreviewQuality() => _instance;

Duration remotePreviewEditorUiInterval() => const Duration(milliseconds: 250);
