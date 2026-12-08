import 'package:flutter/material.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:or_app/design/or_theme.dart';
import 'package:or_app/shell/app_navigation.dart';

/// The bottom bar at the largest text setting the platform offers.
///
/// The bar was a fixed 60 px row and its four destinations were fixed 60 px
/// columns, which held at 200 % and failed at 300 %: measured 2026-12-08 on a
/// 320x440 window, `A RenderFlex overflowed by 11 pixels on the bottom` from
/// `app_navigation.dart:307` on every destination. A person who sets the largest
/// text size is exactly the person who cannot read a clipped label.
void main() {
  Future<List<Object>> mountAt(WidgetTester tester, double scale) async {
    final overflows = <Object>[];
    final previous = FlutterError.onError;
    FlutterError.onError = (details) {
      final text = details.exceptionAsString();
      if (text.contains('overflowed by')) overflows.add(text);
    };
    // Restored BEFORE the assertions run, not in a tear-down: the test binding
    // asserts `_pendingExceptionDetails != null` when a test that overrode
    // FlutterError.onError fails an expect, so a tear-down restore turns one
    // overflow into an unrelated assertion failure and hides the reason.
    addTearDown(() => FlutterError.onError = previous);
    try {
      tester.view.physicalSize = const Size(320, 440);
      tester.view.devicePixelRatio = 1.0;
      addTearDown(tester.view.resetPhysicalSize);
      addTearDown(tester.view.resetDevicePixelRatio);
      await tester.pumpWidget(
        MaterialApp(
          theme: OrTheme.dark,
          home: MediaQuery(
            data: MediaQueryData(textScaler: TextScaler.linear(scale)),
            child: Scaffold(
              body: const SizedBox.shrink(),
              bottomNavigationBar: CompactNavigation(
                selected: AppDestination.home,
                onSelected: (_) {},
              ),
            ),
          ),
        ),
      );
      await tester.pump();
    } finally {
      FlutterError.onError = previous;
    }
    return overflows;
  }

  testWidgets('the bar grows instead of drawing past its own edge', (
    tester,
  ) async {
    final overflows = await mountAt(tester, 3.0);
    expect(overflows, isEmpty);
    // Growing is the fix, not clipping: every destination must stay at least the
    // 44 px touch floor AND at least its old height, which is what makes this
    // different from hiding the label.
    for (final destination in AppDestinationPresentation.primary) {
      final size = tester.getSize(
        find.byKey(ValueKey('nav-${destination.name}')),
      );
      expect(
        size.height,
        greaterThanOrEqualTo(44.0),
        reason: '${destination.name} shrank below the touch floor',
      );
      expect(
        size.height,
        greaterThanOrEqualTo(60.0),
        reason: '${destination.name} is shorter than it was before',
      );
    }
  });

  testWidgets('the ordinary setting still draws a 60 px bar', (tester) async {
    final overflows = await mountAt(tester, 1.0);
    expect(overflows, isEmpty);
    // 60 px of row plus the 1 px top border on the container, and nothing more:
    // a floor that never tightens would push the shell up on every ordinary
    // window, so the value is pinned to the one it had before the fix.
    expect(
      tester.getSize(find.byKey(const ValueKey('compact-navigation'))).height,
      closeTo(61.0, 0.5),
      reason:
          'a floor that never tightens would push the shell up on every '
          'ordinary window',
    );
  });
}
