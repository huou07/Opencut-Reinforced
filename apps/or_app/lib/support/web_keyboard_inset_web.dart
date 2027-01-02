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

@JS('__orReconcileKeyboard')
external JSAny? _reconcileKeyboardGeometry();

/// Re-measures the browser keyboard geometry after a composer submit.
///
/// Clearing the composer and dismissing the soft keyboard can leave Android
/// Chrome with the layout still lifted and no viewport resize delivered to
/// the page (the keyboard closes, but the geometry is not reconciled until it
/// is opened and closed again). This calls the page script's reconciliation:
/// it recomputes the inset, resets any page scroll, and always dispatches a
/// synthetic viewport resize so Flutter's web engine recomputes its cached
/// `physicalSize` / `viewInsets` from the settled viewport.
///
/// A no-op outside the browser and when the page script has not loaded.
void reconcileWebKeyboardGeometry() {
  try {
    _reconcileKeyboardGeometry();
  } catch (_) {
    // The page script may not have installed the hook (older cached shell).
  }
}
