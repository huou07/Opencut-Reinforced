import 'web_preview_quality_base.dart';
import 'web_preview_quality_stub.dart'
    if (dart.library.js_interop) 'web_preview_quality_web.dart'
    as implementation;

export 'web_preview_quality_base.dart';

WebPreviewQuality webPreviewQuality() => implementation.webPreviewQuality();
