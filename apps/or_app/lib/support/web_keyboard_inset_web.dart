import 'dart:js_interop';

import 'package:flutter/foundation.dart';
import 'package:web/web.dart' as web;

/// Keyboard height the browser overlays on the layout viewport, in logical px.
final ValueNotifier<double> webKeyboardOverlayInset = ValueNotifier<double>(0);

bool _started = false;

void startWebKeyboardInsetService() {
  if (_started) return;
  _started = true;
  web.window.addEventListener(
    'or-keyboard-inset',
    ((web.Event event) {
      final detail = (event as web.CustomEvent).detail.dartify();
      if (detail is! num) return;
      final value = detail.toDouble();
      webKeyboardOverlayInset.value = value.isFinite && value > 0 ? value : 0;
    }).toJS,
  );
}
