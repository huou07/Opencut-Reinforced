import 'package:flutter/material.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:or_app/project/project_gateway.dart';
import 'package:or_app/screens/editor_media_preview.dart';
import 'package:or_app/screens/editor_timeline_dialogs.dart';

void main() {
  test('project-owned audio shows its source name without the id prefix', () {
    expect(
      mediaDisplayName(
        'file:///project/media/c4cb96d8-324c-46cd-87f8-e23517b98abe_voice.wav',
      ),
      'voice.wav',
    );
    expect(
      mediaDisplayName('file:///project/media/voice.wav'),
      'voice.wav',
      reason: 'ordinary external media is unchanged',
    );
  });

  testWidgets('the title dialog writes the chosen background padding', (
    tester,
  ) async {
    TimelineTextClipEdit? result;
    await tester.pumpWidget(
      MaterialApp(
        home: Builder(
          builder: (context) => Scaffold(
            body: ElevatedButton(
              onPressed: () async {
                result = await showTimelineTextClipDialog(
                  context: context,
                  contentKind: ProjectTimelineClipContentKind.text,
                  text: 'Boxed',
                  duration: ProjectRationalTime(BigInt.one, 1),
                  formatting: ProjectTextFormatting.defaults,
                );
              },
              child: const Text('open'),
            ),
          ),
        ),
      ),
    );
    await tester.tap(find.text('open'));
    await tester.pumpAndSettle();
    final toggle = find.byKey(const ValueKey('timeline-text-background'));
    await tester.ensureVisible(toggle);
    await tester.tap(toggle);
    await tester.pumpAndSettle();
    final padding = find.byKey(
      const ValueKey('timeline-text-background-padding'),
    );
    await tester.ensureVisible(padding);
    await tester.pumpAndSettle();
    final slider = tester.widget<Slider>(padding);
    slider.onChanged!(15.5);
    await tester.pump();
    final save = find.byKey(const ValueKey('timeline-save-text'));
    await tester.ensureVisible(save);
    await tester.pumpAndSettle();
    await tester.tap(save);
    await tester.pumpAndSettle();
    expect(result, isNotNull);
    expect(result!.content.formatting.background, isNotNull);
    expect(result!.content.formatting.background!.paddingMilliPoints, 15500);
  });

  testWidgets('the speed dialog accepts an exact fractional rate', (
    tester,
  ) async {
    ProjectRationalRate? result;
    await tester.pumpWidget(
      MaterialApp(
        home: Builder(
          builder: (context) => Scaffold(
            body: ElevatedButton(
              onPressed: () async {
                result = await showPlaybackSpeedDialog(
                  context,
                  const ProjectRationalRate(1, 1),
                );
              },
              child: const Text('open'),
            ),
          ),
        ),
      ),
    );
    await tester.tap(find.text('open'));
    await tester.pumpAndSettle();
    await tester.enterText(
      find.byKey(const ValueKey('timeline-speed-exact')),
      '5/2',
    );
    await tester.pump();
    await tester.tap(find.byKey(const ValueKey('timeline-speed-save')));
    await tester.pumpAndSettle();
    expect(result?.canonical, '5/2');

    // The dialog now accepts the core's full 1/16..16 range too.
    await tester.tap(find.text('open'));
    await tester.pumpAndSettle();
    await tester.enterText(
      find.byKey(const ValueKey('timeline-speed-exact')),
      '0.0625',
    );
    await tester.pump();
    await tester.tap(find.byKey(const ValueKey('timeline-speed-save')));
    await tester.pumpAndSettle();
    expect(result?.canonical, '1/16');
  });
}
