import 'dart:async';

import 'package:flutter/material.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:or_app/core_gateway.dart';
import 'package:or_app/design/or_theme.dart';
import 'package:or_app/screens/settings_screen.dart';

/// A gateway that answers nothing: these lanes are about layout, and the
/// screens they mount read their diagnostics through a future that never has to
/// resolve for the placeholder rows to be drawn.
class _QuietGateway implements CoreGateway {
  /// Never completes, so each section stays on its own placeholder for the whole
  /// lane — which is the moment this lane is about.
  final _pending = Completer<Never>();

  @override
  Future<AppInfo> appInfo() => _pending.future;

  @override
  Future<HealthStatus> health() => _pending.future;

  @override
  Future<List<Capability>> capabilities() => _pending.future;

  @override
  dynamic noSuchMethod(Invocation invocation) => super.noSuchMethod(invocation);
}

Future<void> _mount(WidgetTester tester, String section) async {
  // Two placeholder rows put a spinner beside a bare `Text` in a `Row`, and
  // Flutter lays a non-flex child out with `maxWidth: infinity`. Measured
  // 2026-12-07 at 320 wide with a 200 % text setting: `Reading this
  // installation…` was drawn 2 270 px past a 254 px panel and `Loading Rust core
  // diagnostics…` 2 654 px past it, so both surfaces opened with a warning stripe
  // instead of the sentence that says what is happening.
  tester.view.devicePixelRatio = 1;
  tester.view.physicalSize = const Size(320, 640);
  addTearDown(tester.view.reset);
  tester.platformDispatcher.textScaleFactorTestValue = 2;
  addTearDown(tester.platformDispatcher.clearTextScaleFactorTestValue);
  // This screen reads live diagnostics through the real gateway, so a fake one
  // makes unrelated panels assert about their own missing data. The defect this
  // lane exists for is a LAYOUT stripe, so it records every error raised while the
  // tree is built and fails only on the ones that name an overflow.
  overflows.clear();
  final previous = FlutterError.onError;
  FlutterError.onError = (details) {
    final text = details.toString();
    final match = RegExp(r'overflowed by ([0-9.]+) pixels[^.]*')
        .firstMatch(text);
    if (match == null) return;
    final creator = text
        .split('\n')
        .firstWhere(
          (line) => line.contains('file:///home/huou07/Projects/OR/apps'),
          orElse: () => '',
        )
        .trim();
    overflows.add('${match.group(0)} @ $creator');
  };
  await tester.pumpWidget(
    MaterialApp(
      theme: OrTheme.dark,
      home: Scaffold(
        body: SettingsScreen(
          gateway: _QuietGateway(),
          project: null,
          initialSection: SettingsSection.values.firstWhere(
            (value) => value.name == section,
          ),
          onCopyDescriptor: () {},
          onOpenEditorPreview: () {},
        ),
      ),
    ),
  );
  await tester.pump(const Duration(milliseconds: 200));
  FlutterError.onError = previous;
  // The fake gateway makes the panels themselves complain; only the overflow
  // stripe is this lane's business, and `overflows` already holds those.
  tester.takeException();
}

/// Lets the screen's own five-second diagnostics timeout expire.
///
/// The screen reads diagnostics through a future, and a lane that ends while
/// that timer is pending fails on the pending timer rather than on layout. Called
/// AFTER the assertions: once it fires, the section draws its loaded state and
/// the placeholder this lane is about is gone.
Future<void> _drainDiagnosticsTimeout(WidgetTester tester) async {
  await tester.pump(const Duration(seconds: 6));
  tester.takeException();
}

/// Every overflow the last [_mount] produced, with the row that drew it.
final overflows = <String>[];

void main() {
  testWidgets('the resources placeholder fits a phone at 200 % text', (
    tester,
  ) async {
    await _mount(tester, 'resources');
    expect(overflows, isEmpty);
    expect(
      find.textContaining('Reading this installation', skipOffstage: false),
      findsOneWidget,
    );
    await _drainDiagnosticsTimeout(tester);
  });

  testWidgets('the diagnostics placeholder fits a phone at 200 % text', (
    tester,
  ) async {
    await _mount(tester, 'advanced');
    expect(overflows, isEmpty);
    expect(
      find.textContaining('Loading Rust core diagnostics', skipOffstage: false),
      findsOneWidget,
    );
    await _drainDiagnosticsTimeout(tester);
  });
}
