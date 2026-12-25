import 'web_low_data_base.dart';

class _StubWebLowDataMode extends WebLowDataMode {
  bool _enabled = false;

  @override
  bool get enabled => _enabled;

  @override
  Future<void> setEnabled(bool value) async {
    _enabled = value;
    notifyListeners();
  }
}

final WebLowDataMode _instance = _StubWebLowDataMode();

WebLowDataMode webLowDataMode() => _instance;
