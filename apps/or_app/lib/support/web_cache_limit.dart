import 'web_cache_limit_base.dart';
import 'web_cache_limit_stub.dart'
    if (dart.library.js_interop) 'web_cache_limit_web.dart'
    as implementation;

export 'web_cache_limit_base.dart';

WebCacheLimit webCacheLimit() => implementation.webCacheLimit();
