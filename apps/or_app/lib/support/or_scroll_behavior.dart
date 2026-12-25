import 'package:flutter/gestures.dart';
import 'package:flutter/material.dart';

/// Lets every pointer kind drag a scrollable, including a mouse on desktop and
/// web, while the platform's own [ScrollPhysics] supplies momentum and bounds.
class OrPanScrollBehavior extends MaterialScrollBehavior {
  const OrPanScrollBehavior();

  @override
  Set<PointerDeviceKind> get dragDevices => const {
    PointerDeviceKind.touch,
    PointerDeviceKind.mouse,
    PointerDeviceKind.trackpad,
    PointerDeviceKind.stylus,
    PointerDeviceKind.invertedStylus,
    PointerDeviceKind.unknown,
  };
}
