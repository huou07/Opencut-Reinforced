import 'dart:async';

import 'package:flutter/foundation.dart';
import 'package:flutter/material.dart';

import 'web_keyboard_inset.dart';
import 'web_viewport_metrics.dart';

/// Whether the hidden viewport strip was requested with `?debug_viewport=1`.
bool get webViewportDebugRequested =>
    kIsWeb && Uri.base.queryParameters['debug_viewport'] == '1';

/// Wraps the app and, only for `?debug_viewport=1`, paints a non-interactive
/// live strip of the exact viewport/inset numbers used by the Assistant sheet.
class WebViewportDebugOverlay extends StatefulWidget {
  const WebViewportDebugOverlay({super.key, required this.child});

  final Widget child;

  @override
  State<WebViewportDebugOverlay> createState() =>
      _WebViewportDebugOverlayState();
}

class _WebViewportDebugOverlayState extends State<WebViewportDebugOverlay> {
  Timer? _timer;
  WebViewportMetrics? _metrics;

  @override
  void initState() {
    super.initState();
    if (!webViewportDebugRequested) return;
    _sample();
    _timer = Timer.periodic(
      const Duration(milliseconds: 100),
      (_) => _sample(),
    );
    webKeyboardOverlayInset.addListener(_onInsetChanged);
  }

  @override
  void dispose() {
    _timer?.cancel();
    webKeyboardOverlayInset.removeListener(_onInsetChanged);
    super.dispose();
  }

  void _sample() {
    final next = readWebViewportMetrics();
    if (!mounted || next == _metrics) return;
    setState(() => _metrics = next);
  }

  void _onInsetChanged() {
    if (mounted) setState(() {});
  }

  String _format(double value) {
    if (!value.isFinite) return '0';
    if (value == value.roundToDouble()) return value.toStringAsFixed(0);
    return value.toStringAsFixed(1);
  }

  @override
  Widget build(BuildContext context) {
    if (!webViewportDebugRequested) return widget.child;
    final metrics = _metrics ?? readWebViewportMetrics();
    final media =
        MediaQuery.maybeOf(context) ??
        MediaQueryData.fromView(View.of(context));
    final flutterInset = media.viewInsets.bottom;
    final webInset = webKeyboardOverlayInset.value;
    final appliedBottom = effectiveKeyboardBottomInset(
      viewInsetsBottom: flutterInset,
      webOverlayInset: webInset,
    );
    final line =
        'innerH ${_format(metrics.innerHeight)}  '
        'clientH ${_format(metrics.clientHeight)}  '
        'vvH ${_format(metrics.visualViewportHeight)}  '
        'vvTop ${_format(metrics.visualViewportOffsetTop)}  '
        'flutterInset ${_format(flutterInset)}  '
        'webInset ${_format(webInset)}  '
        'appliedBottom ${_format(appliedBottom)}';
    return Stack(
      children: [
        widget.child,
        Positioned(
          left: 4,
          top: 4,
          child: IgnorePointer(
            child: ColoredBox(
              color: const Color(0xCC000000),
              child: Padding(
                padding: const EdgeInsets.symmetric(horizontal: 4, vertical: 2),
                child: Text(
                  line,
                  key: const ValueKey('web-viewport-debug'),
                  maxLines: 1,
                  style: const TextStyle(
                    color: Colors.white,
                    fontSize: 11,
                    fontFamily: 'monospace',
                  ),
                ),
              ),
            ),
          ),
        ),
      ],
    );
  }
}
