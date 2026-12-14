import 'package:flutter/material.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:or_app/project/project_gateway.dart';
import 'package:or_app/screens/editor_media_library.dart';

ProjectMediaItem _still(String id) => ProjectMediaItem(
  mediaId: id,
  sourceUri: Uri.file('/tmp/$id.tiff').toString(),
  formatNames: const ['image2'],
  duration: null,
  videoDetails: '16×16 tiff',
  audioDetails: null,
);

Widget _hosted(Widget child, {double width = 304}) => MaterialApp(
  home: Scaffold(
    backgroundColor: const Color(0xFF000000),
    body: Align(
      alignment: Alignment.topLeft,
      child: SizedBox(width: width, child: child),
    ),
  ),
);

void main() {
  testWidgets(
    'the add-to-timeline icon lies inside the card at library width',
    (tester) async {
      var added = 0;
      await tester.pumpWidget(
        _hosted(
          EditorMediaLibraryItem(
            item: _still('m1'),
            preview: null,
            onAddToTimeline: () => added++,
            onRelink: () {},
            onRemove: () {},
            onGenerateCaptions: () {},
            onCleanUpAudio: () {},
          ),
        ),
      );
      await tester.pump();

      final add = find.byKey(const ValueKey('media-add-timeline-m1'));
      expect(add, findsOneWidget);

      final card = tester.getRect(find.byKey(const ValueKey('media-item-m1')));
      final rect = tester.getRect(add);
      expect(rect.left, greaterThanOrEqualTo(card.left));
      expect(rect.right, lessThanOrEqualTo(card.right + 0.01));

      await tester.tap(add);
      await tester.pump();
      expect(added, 1);
      expect(tester.takeException(), isNull);
    },
  );

  testWidgets('the row and its actions are separate semantics nodes', (
    tester,
  ) async {
    await tester.pumpWidget(
      _hosted(
        EditorMediaLibraryItem(
          item: _still('m2'),
          preview: null,
          onAddToTimeline: () {},
          onRelink: () {},
          onRemove: () {},
          onGenerateCaptions: () {},
          onCleanUpAudio: () {},
        ),
      ),
    );
    await tester.pump();

    final handle = tester.ensureSemantics();
    // The tooltip is on the text, so the row's description and the buttons that
    // act on it are siblings; a merged row swallowed both the pointer and the
    // screen reader (measured on the served editor 2026-12-14).
    expect(find.byKey(const ValueKey('media-drag-handle-m2')), findsOneWidget);
    expect(find.byKey(const ValueKey('media-add-timeline-m2')), findsOneWidget);
    expect(find.byKey(const ValueKey('media-actions-m2')), findsOneWidget);
    handle.dispose();
  });

  testWidgets('the row actions carry an accessible name', (tester) async {
    final handle = tester.ensureSemantics();
    await tester.pumpWidget(
      _hosted(
        EditorMediaLibraryItem(
          item: _still('m3'),
          preview: null,
          onAddToTimeline: () {},
          onRelink: () {},
          onRemove: () {},
          onGenerateCaptions: () {},
          onCleanUpAudio: () {},
        ),
      ),
    );
    await tester.pump();
    // A browser exposes only what carries a label; the tooltip was the only
    // name before, so the served page showed the row and could not name its
    // buttons.
    expect(find.bySemanticsLabel('Add to Timeline'), findsOneWidget);
    expect(find.bySemanticsLabel('Media actions'), findsOneWidget);
    handle.dispose();
  });
}
