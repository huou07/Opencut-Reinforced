import 'dart:math' as math;

import 'package:flutter/foundation.dart';

import 'web_keyboard_inset_stub.dart'
    if (dart.library.js_interop) 'web_keyboard_inset_web.dart'
    as implementation;

/// The keyboard height the browser overlays on the layout viewport, in logical
/// pixels. Always zero on native platforms and when `resizes-content` works.
final ValueNotifier<double> webKeyboardOverlayInset =
    implementation.webKeyboardOverlayInset;

/// Starts the web `visualViewport` listener once; a no-op outside the browser.
void startWebKeyboardInsetService() =>
    implementation.startWebKeyboardInsetService();

/// Re-measures the browser keyboard geometry after a composer submit; a no-op
/// outside the browser.
void reconcileWebKeyboardGeometry() =>
    implementation.reconcileWebKeyboardGeometry();

/// Exact bottom of the layout viewport covered by the visual viewport.
///
/// This mirrors `computeHiddenBottom` in `web/index.html`: no estimated
/// threshold. Only the sub-4 px noise floor and pinch-zoom guard remain.
double computeWebHiddenBottom({
  required double layoutHeight,
  required double visualViewportOffsetTop,
  required double visualViewportHeight,
  required double visualViewportScale,
}) {
  if (visualViewportScale > 1.05) return 0;
  final visibleBottom = visualViewportOffsetTop + visualViewportHeight;
  final hiddenBottom = layoutHeight - visibleBottom;
  if (hiddenBottom < 4) return 0;
  return hiddenBottom;
}

double _nonNegative(double value) => value.isFinite && value > 0 ? value : 0;

/// Resolves the one bottom inset a keyboard layout should apply.
///
/// Native uses Flutter's `viewInsets`. On the web both sources describe the
/// same keyboard: Flutter Web reports `viewInsets` from the visualViewport, and
/// the page script computes the exact `hiddenBottom` geometry for the layout
/// viewport. Taking the max keeps whichever source sees the keyboard (for
/// example Gboard's suggestion row expanding after typing) without ever adding
/// the two together.
double effectiveKeyboardBottomInset({
  required double viewInsetsBottom,
  required double webOverlayInset,
  bool isWeb = kIsWeb,
}) {
  final flutterInset = _nonNegative(viewInsetsBottom);
  if (!isWeb) return flutterInset;
  return math.max(flutterInset, _nonNegative(webOverlayInset));
}
