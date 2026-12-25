import 'package:flutter/material.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:or_app/screens/sequence_contents_panel.dart';

void main() {
  testWidgets('a failed drill-in read still offers the way back', (
    tester,
  ) async {
    var closed = 0;
    await tester.pumpWidget(
      MaterialApp(
        home: Scaffold(
          body: SizedBox(
            width: 320,
            height: 400,
            child: SequenceContentsPanel(
              sequence: null,
              loading: false,
              error: 'That sequence could not be read.',
              onClose: () => closed++,
            ),
          ),
        ),
      ),
    );
    await tester.pump();

    expect(
      find.byKey(const ValueKey('sequence-contents-error')),
      findsOneWidget,
    );
    final close = find.byKey(const ValueKey('sequence-contents-close'));
    expect(close, findsOneWidget);

    await tester.tap(close);
    await tester.pump();
    expect(closed, 1);
  });
}
