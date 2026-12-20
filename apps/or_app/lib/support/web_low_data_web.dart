import 'package:web/web.dart' as web;

import 'web_low_data_base.dart';

const String _lowDataKey = 'or.lowData';

class _BrowserWebLowDataMode extends WebLowDataMode {
  _BrowserWebLowDataMode() {
    try {
      _enabled = web.window.localStorage.getItem(_lowDataKey) == '1';
    } catch (_) {
      _enabled = false;
    }
  }

  bool _enabled = false;

  @override
  bool get enabled => _enabled;

  @override
  Future<void> setEnabled(bool value) async {
    if (_enabled == value) return;
    _enabled = value;
    try {
      web.window.localStorage.setItem(_lowDataKey, value ? '1' : '0');
    } catch (_) {
      // Storage can be disabled; the session still honours the choice.
    }
    notifyListeners();
  }
}

final WebLowDataMode _instance = _BrowserWebLowDataMode();

WebLowDataMode webLowDataMode() => _instance;
