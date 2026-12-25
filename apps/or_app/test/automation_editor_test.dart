import 'package:flutter/material.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:or_app/screens/automation_editor.dart';

/// The text form is what the engine stores, so it must round-trip.
void main() {
  test('a curve parses, sorts and formats back to the same text', () {
    final points = parseAutomationPoints('3:0,0:0,1.5:-6000');
    expect(
      points.length,
      3,
      reason: 'out-of-order text is sorted, not dropped',
    );
    expect(points[1].seconds, 1.5);
    expect(points[1].value, -6000);
    expect(formatAutomationPoints(points), '0:0,1.5:-6000,3:0');
  });

  test('malformed pairs are dropped rather than repaired', () {
    // Each of these is text the engine could never have written, so inventing a
    // point for it would put a shape in the file nobody drew.
    expect(parseAutomationPoints('junk'), isEmpty);
    expect(parseAutomationPoints('1:'), isEmpty);
    expect(parseAutomationPoints(':-5'), isEmpty);
    expect(parseAutomationPoints('1:2:3'), isEmpty);
    expect(parseAutomationPoints('-1:0'), isEmpty);
    expect(parseAutomationPoints(''), isEmpty);
    // Two points at one instant keep the first, which is what the engine's own
    // parser refuses.
    expect(parseAutomationPoints('1:10,1:20').single.value, 10);
  });

  testWidgets('the header wraps rather than drawing past the graph', (
    tester,
  ) async {
    // The header is a label, a count and `Clear` inside the control's FIXED
    // width — the graph's width, because a `Column` would stretch it to the
    // panel. A `Spacer` takes only what is left after the two bare texts and the
    // button, and at a 200 % text setting nothing is left: measured 2026-12-07 in
    // a 304 px panel, `A RenderFlex overflowed by 55 pixels on the right.`, which
    // drew `Clear` past the edge of the panel the curve lives in.
    tester.view.devicePixelRatio = 1;
    tester.view.physicalSize = const Size(304, 760);
    addTearDown(tester.view.reset);
    tester.platformDispatcher.textScaleFactorTestValue = 2;
    addTearDown(tester.platformDispatcher.clearTextScaleFactorTestValue);
    final state = _HostState(
      points: const [AutomationPoint(0, -6000), AutomationPoint(2, 0)],
    );
    await tester.pumpWidget(
      MaterialApp(
        theme: ThemeData.dark(),
        home: Scaffold(
          body: SingleChildScrollView(
            padding: const EdgeInsets.all(24),
            child: _Host(state: state),
          ),
        ),
      ),
    );
    await tester.pump();
    expect(tester.takeException(), isNull);
    for (final key in const [
      'automation-count-gain',
      'automation-clear-gain',
    ]) {
      expect(
        find.byKey(ValueKey(key), skipOffstage: false),
        findsOneWidget,
        reason: '$key must survive a phone at 200 % text',
      );
    }
  });

  testWidgets('a press adds a handle and a drag moves it', (tester) async {
    final state = _HostState(points: const []);
    await tester.pumpWidget(
      MaterialApp(
        home: Scaffold(body: _Host(state: state)),
      ),
    );
    final graph = find.byKey(const ValueKey('automation-graph-gain'));
    expect(graph, findsOneWidget);

    // A press on empty space creates the first handle; a drag then moves it. A
    // single gesture is one statement even though the parent rebuilds between
    // frames, which is why the editor keeps a working list per gesture.
    await tester.dragFrom(tester.getCenter(graph), const Offset(40, -20));
    await tester.pumpAndSettle();
    expect(
      state.points.length,
      1,
      reason: 'a press on empty space adds a handle',
    );
    expect(
      state.points.single.value,
      isNot(0),
      reason: 'the drag moved the handle the press created',
    );
  });

  testWidgets('clear empties the curve and the count says how many remain', (
    tester,
  ) async {
    final state = _HostState(
      points: [const AutomationPoint(0, 0), const AutomationPoint(2, -6000)],
    );
    await tester.pumpWidget(
      MaterialApp(
        home: Scaffold(body: _Host(state: state)),
      ),
    );
    expect(find.text('2 pts'), findsOneWidget);
    await tester.tap(find.byKey(const ValueKey('automation-clear-gain')));
    await tester.pumpAndSettle();
    expect(state.points, isEmpty);
    expect(find.text('flat'), findsOneWidget);
  });

  testWidgets('an empty curve says flat instead of drawing a claim', (
    tester,
  ) async {
    final state = _HostState(points: const []);
    await tester.pumpWidget(
      MaterialApp(
        home: Scaffold(body: _Host(state: state)),
      ),
    );
    expect(find.text('flat'), findsOneWidget);
    expect(find.byKey(const ValueKey('automation-clear-gain')), findsNothing);
  });
}

class _HostState {
  _HostState({required this.points});

  List<AutomationPoint> points;
}

class _Host extends StatefulWidget {
  const _Host({required this.state});

  final _HostState state;

  @override
  State<_Host> createState() => _HostStateImpl();
}

class _HostStateImpl extends State<_Host> {
  @override
  Widget build(BuildContext context) => AutomationEditor(
    fieldKey: 'gain',
    label: 'Gain automation (dB)',
    points: widget.state.points,
    clipSeconds: 4,
    minimum: -96000,
    maximum: 24000,
    onChanged: (next) => setState(() => widget.state.points = next),
  );
}
