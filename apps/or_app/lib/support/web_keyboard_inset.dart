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

/// Resolves the one bottom inset a keyboard layout should apply.
///
/// Native uses Flutter's `viewInsets`; on the web the larger of `viewInsets`
/// and the visualViewport overlay delta wins, so a working `resizes-content`
/// (delta 0) and a browser that ignores it (viewInsets 0) never add up twice.
double effectiveKeyboardBottomInset({
  required double viewInsetsBottom,
  required double webOverlayInset,
  bool isWeb = kIsWeb,
}) => isWeb ? math.max(viewInsetsBottom, webOverlayInset) : viewInsetsBottom;
