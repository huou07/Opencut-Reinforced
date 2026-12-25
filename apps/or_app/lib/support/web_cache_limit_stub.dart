import 'web_cache_limit_base.dart';

class _StubWebCacheLimit extends WebCacheLimit {
  int? _explicit;

  @override
  int? get explicitLimitMb => _explicit;

  @override
  int get limitMb => _explicit ?? 256;

  @override
  Future<void> setLimitMb(int? value) async {
    final normalized =
        value != null && kRemoteCacheLimitChoicesMb.contains(value)
        ? value
        : null;
    if (_explicit == normalized) return;
    _explicit = normalized;
    notifyListeners();
  }
}

final WebCacheLimit _instance = _StubWebCacheLimit();

WebCacheLimit webCacheLimit() => _instance;
