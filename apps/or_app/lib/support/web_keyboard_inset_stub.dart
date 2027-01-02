import 'package:flutter/foundation.dart';

final ValueNotifier<double> webKeyboardOverlayInset = ValueNotifier<double>(0);

void startWebKeyboardInsetService() {}

/// Re-measures the browser keyboard geometry after a composer submit; a no-op
/// outside the browser.
void reconcileWebKeyboardGeometry() {}
