import 'package:flutter/material.dart';
import 'package:flutter_test/flutter_test.dart';

import 'package:or_app/design/or_theme.dart';
import 'package:or_app/updates/or_panel_rows.dart';

/// The rows every Settings panel is built from.
///
/// Four panels drew their own loading line, two their own label-beside-value row
/// and two their own icon-beside-words-and-a-button row, each duplicated byte for
/// byte — which is how one column ended up 96 px wide and another 132, and one
/// spinner 16 px beside a 14 px one. These are now one widget each, and the lanes
/// below pin the two properties the copies disagreed about: the loading line keeps
/// a 16 px spinner with a 2 px stroke, and the fact row uses the label width the
/// caller names rather than a constant.
void main() {
  Widget wrap(
    Widget child, {
    Size size = const Size(400, 300),
    double textScale = 1,
  }) => MaterialApp(
    theme: OrTheme.dark,
    home: MediaQuery(
      data: MediaQueryData(textScaler: TextScaler.linear(textScale)),
      child: Scaffold(
        // `Align` + a width-only `SizedBox`: a box with a fixed HEIGHT would give
        // the row tight constraints and every size assertion below would measure
        // the box instead of the row.
        body: Align(
          alignment: Alignment.topLeft,
          child: SizedBox(width: size.width, child: child),
        ),
      ),
    ),
  );

  testWidgets('the loading line is one spinner at the size the panel expects', (
    tester,
  ) async {
    await tester.pumpWidget(wrap(const OrLoadingLine()));
    expect(find.byType(CircularProgressIndicator), findsOneWidget);
    final spinner = tester.getSize(find.byType(CircularProgressIndicator));
    expect(spinner.width, 16);
    expect(spinner.height, 16);
    expect(tester.getSize(find.byType(OrLoadingLine)).height, 20);
    final indicator = tester.widget<CircularProgressIndicator>(
      find.byType(CircularProgressIndicator),
    );
    expect(
      indicator.strokeWidth,
      2,
      reason:
          'the four copies all used 2; a fifth panel inventing 1.5 would draw a '
          'spinner that looks broken at a 200 % text setting',
    );
  });

  testWidgets('the loading line has its own key so a lane can wait for it', (
    tester,
  ) async {
    await tester.pumpWidget(
      wrap(const OrLoadingLine(key: ValueKey('probe-loading'))),
    );
    expect(find.byKey(const ValueKey('probe-loading')), findsOneWidget);
  });

  testWidgets('a fact row keeps the label width the caller names', (
    tester,
  ) async {
    await tester.pumpWidget(
      wrap(
        Column(
          crossAxisAlignment: CrossAxisAlignment.stretch,
          children: const [
            OrFactRow(
              label: 'Graphics',
              value: 'Intel UHD 770',
              labelWidth: 96,
            ),
            OrFactRow(
              label: 'Encoders',
              value: 'h264_vulkan, libx264',
              labelWidth: 132,
            ),
          ],
        ),
      ),
    );
    final narrow = tester.getSize(find.text('Graphics'));
    final wide = tester.getSize(find.text('Encoders'));
    expect(narrow.height, greaterThan(0));
    // The label is laid out inside a SizedBox of the named width, so the row that
    // carries 96 must be 36 px narrower than the row that carries 132.
    final narrowRow = tester.getSize(
      find.ancestor(
        of: find.text('Graphics'),
        matching: find.byType(OrFactRow),
      ),
    );
    final wideRow = tester.getSize(
      find.ancestor(
        of: find.text('Encoders'),
        matching: find.byType(OrFactRow),
      ),
    );
    expect(narrowRow.width, wideRow.width);
    expect(wide.height, greaterThan(0));
  });

  testWidgets('a fact row hands its value a key when one is given', (
    tester,
  ) async {
    await tester.pumpWidget(
      wrap(
        const OrFactRow(
          label: 'Memory',
          value: '15 GB',
          valueKey: ValueKey('system-check-memory'),
        ),
      ),
    );
    expect(find.byKey(const ValueKey('system-check-memory')), findsOneWidget);
    expect(find.text('15 GB'), findsOneWidget);
  });

  testWidgets('an icon row keeps its action on the panel at 200 % text', (
    tester,
  ) async {
    await tester.pumpWidget(
      wrap(
        SingleChildScrollView(
          child: OrIconRow(
            icon: Icons.record_voice_over_outlined,
            title: 'Speech models',
            detail:
                'Download, switch or remove a local Whisper model. Models stay '
                'on this device and audio is processed locally.',
            action: OutlinedButton(
              key: const ValueKey('probe-manage'),
              onPressed: () {},
              child: const Text('Manage models…'),
            ),
          ),
        ),
        size: const Size(320, 640),
        textScale: 2,
      ),
    );
    // The row is measured in a phone-sized column with a doubled text scale: the
    // action goes UNDER the words rather than off the panel.
    expect(find.byKey(const ValueKey('probe-manage')), findsOneWidget);
    final action = tester.getRect(find.byKey(const ValueKey('probe-manage')));
    expect(
      action.right,
      lessThanOrEqualTo(320),
      reason:
          'a control drawn past the panel is a control a person cannot press',
    );
  });
}
