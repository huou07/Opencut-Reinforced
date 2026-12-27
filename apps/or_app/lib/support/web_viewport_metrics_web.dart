import 'package:web/web.dart' as web;

/// Raw viewport geometry sampled for the hidden `?debug_viewport=1` strip.
class WebViewportMetrics {
  const WebViewportMetrics({
    required this.innerHeight,
    required this.clientHeight,
    required this.visualViewportHeight,
    required this.visualViewportOffsetTop,
  });

  final double innerHeight;
  final double clientHeight;
  final double visualViewportHeight;
  final double visualViewportOffsetTop;

  @override
  bool operator ==(Object other) =>
      other is WebViewportMetrics &&
      other.innerHeight == innerHeight &&
      other.clientHeight == clientHeight &&
      other.visualViewportHeight == visualViewportHeight &&
      other.visualViewportOffsetTop == visualViewportOffsetTop;

  @override
  int get hashCode => Object.hash(
    innerHeight,
    clientHeight,
    visualViewportHeight,
    visualViewportOffsetTop,
  );
}

WebViewportMetrics readWebViewportMetrics() {
  final docElement = web.document.documentElement;
  final viewport = web.window.visualViewport;
  return WebViewportMetrics(
    innerHeight: web.window.innerHeight.toDouble(),
    clientHeight: (docElement?.clientHeight ?? web.window.innerHeight)
        .toDouble(),
    visualViewportHeight: (viewport?.height ?? web.window.innerHeight)
        .toDouble(),
    visualViewportOffsetTop: (viewport?.offsetTop ?? 0).toDouble(),
  );
}
