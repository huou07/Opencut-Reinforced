import 'web_viewport_metrics_stub.dart'
    if (dart.library.js_interop) 'web_viewport_metrics_web.dart'
    as implementation;

export 'web_viewport_metrics_stub.dart'
    if (dart.library.js_interop) 'web_viewport_metrics_web.dart';

implementation.WebViewportMetrics readWebViewportMetrics() =>
    implementation.readWebViewportMetrics();
