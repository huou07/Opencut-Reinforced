import 'web_media_cache_base.dart';
import 'web_media_cache_stub.dart'
    if (dart.library.js_interop) 'web_media_cache_web.dart'
    as implementation;

export 'web_media_cache_base.dart';

WebMediaCache webMediaCache() => implementation.webMediaCache();
