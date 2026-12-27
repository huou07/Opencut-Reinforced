import 'package:web/web.dart' as web;

import 'web_cache_limit_base.dart';
import 'web_low_data.dart';

const String _cacheLimitKey = 'or.remoteCacheLimitMb';

class _BrowserWebCacheLimit extends WebCacheLimit {
  _BrowserWebCacheLimit() {
    try {
      final parsed = int.tryParse(
        web.window.localStorage.getItem(_cacheLimitKey) ?? '',
      );
      _explicit = parsed != null && kRemoteCacheLimitChoicesMb.contains(parsed)
          ? parsed
          : null;
    } catch (_) {
      _explicit = null;
    }
    webLowDataMode().addListener(_onLowDataChanged);
  }

  int? _explicit;

  void _onLowDataChanged() => notifyListeners();

  @override
  int? get explicitLimitMb => _explicit;

  @override
  int get limitMb => _explicit ?? (webLowDataMode().enabled ? 128 : 256);

  @override
  Future<void> setLimitMb(int? value) async {
    final normalized =
        value != null && kRemoteCacheLimitChoicesMb.contains(value)
        ? value
        : null;
    if (_explicit == normalized) return;
    _explicit = normalized;
    try {
      if (normalized == null) {
        web.window.localStorage.removeItem(_cacheLimitKey);
      } else {
        web.window.localStorage.setItem(_cacheLimitKey, '$normalized');
      }
    } catch (_) {
      // Storage can be disabled; this session still honours the choice.
    }
    notifyListeners();
  }
}

final WebCacheLimit _instance = _BrowserWebCacheLimit();

WebCacheLimit webCacheLimit() => _instance;
