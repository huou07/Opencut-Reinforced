/// Raw viewport geometry sampled for the hidden `?debug_viewport=1` strip.
class WebViewportMetrics {
  const WebViewportMetrics({
    this.innerHeight = 0,
    this.clientHeight = 0,
    this.visualViewportHeight = 0,
    this.visualViewportOffsetTop = 0,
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

WebViewportMetrics readWebViewportMetrics() => const WebViewportMetrics();
