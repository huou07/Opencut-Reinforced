import 'package:flutter/material.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:or_app/design/or_theme.dart';
import 'package:or_app/library/creative_directions.dart';
import 'package:or_app/library/edit_styles.dart';
import 'package:or_app/library/project_templates.dart';
import 'package:or_app/library/sound_library.dart';
import 'package:or_app/library/text_presets.dart';
import 'package:or_app/library/shortcut_rows.dart';
import 'package:or_app/library/usage_guide.dart';
import 'package:or_app/motion/motion_starters.dart';
import 'package:or_app/project/project_gateway.dart';
import 'package:or_app/screens/library_screen.dart';
import 'package:or_app/support/host_platform.dart';

HostPlatform _host({required bool macOS}) => HostPlatform(
  isWindows: !macOS,
  isMacOS: macOS,
  isLinux: false,
  environment: const {},
  executablePath: '/or',
);

Future<void> _pump(
  WidgetTester tester, {
  bool projectOpen = false,
  bool canPickProjects = true,
  LibraryTab initialTab = LibraryTab.templates,
  HostPlatform? host,
  Key? key,
  ValueChanged<EditStyle>? onApplyEditStyle,
  VoidCallback? onReviewAgentPlan,
  ValueChanged<CreativeDirection>? onReadDirection,
  List<CreativeDirection> myDirections = const [],
  Future<List<AssetEntry>> Function(String text, String kind)? searchAssets,
}) async {
  // The library is a long page; a short test window would put the style and
  // direction cards outside the reachable area and the taps would silently
  // miss.
  tester.view.physicalSize = const Size(1600, 6000);
  tester.view.devicePixelRatio = 1;
  addTearDown(tester.view.reset);
  await tester.pumpWidget(
    MaterialApp(
      theme: OrTheme.dark,
      home: Scaffold(
        body: LibraryScreen(
          key: key,
          canPickProjects: canPickProjects,
          projectOpen: projectOpen,
          onUseTemplate: (_) {},
          onApplyEditStyle: onApplyEditStyle ?? (_) {},
          onReviewAgentPlan: onReviewAgentPlan ?? () {},
          onReadDirection: onReadDirection ?? (_) {},
          myDirections: myDirections,
          onAddTextPreset: (_) {},
          onAddSoundEffect: (_) {},
          onOpenEditor: () {},
          initialTab: initialTab,
          hostPlatform: host ?? _host(macOS: true),
          searchAssets: searchAssets,
        ),
      ),
    ),
  );
  await tester.pumpAndSettle();
}

/// The person's own library is a section of the assets tab, and it appears only
/// when this build can read it.
///
/// A build without the bridge must not draw an empty list: that would tell a person
/// who added a sound an hour ago that they never added anything.
Future<void> _pumpAssets(
  WidgetTester tester, {
  required Future<List<UserAssetEntry>> Function()? listUserAssets,
}) async {
  tester.view.physicalSize = const Size(1600, 6000);
  tester.view.devicePixelRatio = 1;
  addTearDown(tester.view.reset);
  await tester.pumpWidget(
    MaterialApp(
      theme: OrTheme.dark,
      home: Scaffold(
        body: LibraryScreen(
          canPickProjects: true,
          projectOpen: false,
          onUseTemplate: (_) {},
          onApplyEditStyle: (_) {},
          onReviewAgentPlan: () {},
          onReadDirection: (_) {},
          onAddTextPreset: (_) {},
          onAddSoundEffect: (_) {},
          onOpenEditor: () {},
          initialTab: LibraryTab.assets,
          hostPlatform: _host(macOS: true),
          listUserAssets: listUserAssets,
        ),
      ),
    ),
  );
  await tester.pumpAndSettle();
}

void main() {
  testWidgets(
    'the person\'s own library is its own section of the assets tab',
    (tester) async {
      await _pumpAssets(tester, listUserAssets: () async => const []);
      expect(find.byKey(const ValueKey('user-asset-library')), findsOneWidget);
      expect(find.byKey(const ValueKey('user-asset-empty')), findsOneWidget);
    },
  );

  testWidgets(
    'a build that cannot read the person\'s library draws no section',
    (tester) async {
      await _pumpAssets(tester, listUserAssets: null);
      expect(
        find.byKey(const ValueKey('user-asset-library')),
        findsNothing,
        reason:
            'an empty library would claim the person never added anything, which is '
            'a different statement from "this build cannot read it"',
      );
    },
  );

  testWidgets('the assistant plan entry is beside the styles, not hidden', (
    tester,
  ) async {
    var opened = 0;
    await _pump(tester, projectOpen: true, onReviewAgentPlan: () => opened++);
    expect(find.text('From an assistant'), findsOneWidget);
    await tester.tap(find.byKey(const ValueKey('library-agent-plan')));
    await tester.pumpAndSettle();
    expect(opened, 1);
  });

  testWidgets('the assistant plan entry names the missing project', (
    tester,
  ) async {
    await _pump(tester);
    expect(find.text('From an assistant'), findsOneWidget);
    final button = tester.widget<FilledButton>(
      find.byKey(const ValueKey('library-agent-plan')),
    );
    expect(button.onPressed, isNull);
    expect(
      find.byKey(const ValueKey('library-agent-plan-need-project')),
      findsOneWidget,
    );
  });

  testWidgets('the library keeps formats, edit styles and directions apart', (
    tester,
  ) async {
    await _pump(tester);

    expect(find.text('Project formats'), findsOneWidget);
    expect(find.text('Edit styles'), findsOneWidget);
    expect(find.text('Creative directions'), findsOneWidget);
    expect(
      find.textContaining('No media is added'),
      findsOneWidget,
      reason: 'a project format is a starter layout, not a style',
    );
  });

  testWidgets('a style only builds a cut when a project is open', (
    tester,
  ) async {
    EditStyle? applied;
    await _pump(
      tester,
      projectOpen: true,
      onApplyEditStyle: (style) => applied = style,
    );

    await tester.tap(
      find.byKey(const ValueKey('edit-style-use-personal-vlog')),
    );
    await tester.pumpAndSettle();

    expect(applied?.id, 'personal-vlog');
  });

  testWidgets('with no project the style card says what to do instead', (
    tester,
  ) async {
    await _pump(tester, projectOpen: false);

    final button = tester.widget<FilledButton>(
      find.byKey(const ValueKey('edit-style-use-personal-vlog')),
    );
    expect(button.onPressed, isNull);
    expect(
      find.byKey(const ValueKey('edit-style-need-project-personal-vlog')),
      findsOneWidget,
    );
  });

  testWidgets('a creative direction opens as a brief', (tester) async {
    CreativeDirection? read;
    await _pump(tester, onReadDirection: (direction) => read = direction);

    await tester.tap(
      find.byKey(const ValueKey('creative-direction-read-energetic-social')),
    );
    await tester.pumpAndSettle();

    expect(read?.id, 'energetic-social');
  });

  testWidgets('the guide tab says where every shortcut lives', (tester) async {
    await _pump(tester, initialTab: LibraryTab.guide);
    final hint = find.byKey(const ValueKey('library-shortcut-hint'));
    await tester.scrollUntilVisible(
      hint,
      200,
      scrollable: find.byType(Scrollable).last,
    );
    expect(hint, findsOneWidget);
    expect(find.textContaining('Press ? anywhere'), findsOneWidget);
  });

  testWidgets('the library opens on templates and lists every template', (
    tester,
  ) async {
    await _pump(tester);
    expect(find.text('Library'), findsWidgets);
    expect(find.byKey(const ValueKey('library-tabs')), findsOneWidget);
    for (final tab in LibraryTab.values) {
      expect(find.byKey(ValueKey('library-tab-${tab.name}')), findsOneWidget);
    }
    for (final template in projectTemplates) {
      // The card may be below the fold; scrolling to one key proves the list
      // really contains it rather than only its first screen.
      await tester.scrollUntilVisible(
        find.byKey(ValueKey('library-template-use-${template.id}')),
        200,
        scrollable: find.byType(Scrollable).first,
      );
      expect(
        find.byKey(ValueKey('library-template-use-${template.id}')),
        findsOneWidget,
      );
    }
  });

  testWidgets('a template that carries a composition names it', (tester) async {
    await _pump(tester);
    final titleCard = projectTemplates.firstWhere(
      (template) => template.id == 'title-card',
    );
    await tester.scrollUntilVisible(
      find.byKey(ValueKey('library-template-use-${titleCard.id}')),
      200,
      scrollable: find.byType(Scrollable).first,
    );
    expect(
      find.textContaining('Opens with Title card in the Motion panel'),
      findsOneWidget,
    );
  });

  test('every template composition names a bundled starter', () {
    final ids = {for (final starter in motionStarters) starter.id};
    for (final template in projectTemplates) {
      final id = template.motionStarterId;
      if (id == null) continue;
      expect(
        ids,
        contains(id),
        reason: '${template.id} names a missing starter',
      );
    }
  });

  testWidgets('a template with no project still shows its action', (
    tester,
  ) async {
    await _pump(tester, canPickProjects: false);
    expect(
      find.byKey(ValueKey('library-template-use-${projectTemplates.first.id}')),
      findsOneWidget,
    );
  });

  testWidgets('the text tab shows the exact formatting of every look', (
    tester,
  ) async {
    await _pump(tester, initialTab: LibraryTab.text);
    for (final preset in textPresets) {
      await tester.scrollUntilVisible(
        find.byKey(ValueKey('library-text-spec-${preset.id}')),
        200,
        scrollable: find.byType(Scrollable).first,
      );
      expect(
        find.byKey(ValueKey('library-text-add-${preset.id}')),
        findsOneWidget,
      );
    }
    // No project: the reason is attached to the control instead of the control
    // being silently inert.
    expect(find.byTooltip('Open a project to add a text clip.'), findsWidgets);
  });

  testWidgets('the text tab adds a clip when a project is open', (
    tester,
  ) async {
    var added = 0;
    tester.view.physicalSize = const Size(1600, 1400);
    tester.view.devicePixelRatio = 1;
    addTearDown(tester.view.reset);
    await tester.pumpWidget(
      MaterialApp(
        theme: OrTheme.dark,
        home: Scaffold(
          body: LibraryScreen(
            canPickProjects: true,
            projectOpen: true,
            onUseTemplate: (_) {},
            onApplyEditStyle: (_) {},
            onReviewAgentPlan: () {},
            onReadDirection: (_) {},
            onAddTextPreset: (_) => added++,
            onAddSoundEffect: (_) {},
            onOpenEditor: () {},
            initialTab: LibraryTab.text,
            hostPlatform: _host(macOS: true),
          ),
        ),
      ),
    );
    await tester.pumpAndSettle();
    final first = textPresets.first;
    final button = find.byKey(ValueKey('library-text-add-${first.id}'));
    await tester.ensureVisible(button);
    await tester.pumpAndSettle();
    await tester.tap(button);
    await tester.pumpAndSettle();
    expect(added, 1);
    expect(find.byTooltip('Open a project to add a text clip.'), findsNothing);
  });

  testWidgets('the sound tab offers every effect and the music entry point', (
    tester,
  ) async {
    await _pump(tester, initialTab: LibraryTab.sound);
    expect(
      find.byKey(const ValueKey('library-sound-open-music')),
      findsOneWidget,
    );
    for (final effect in soundEffects) {
      await tester.scrollUntilVisible(
        find.byKey(ValueKey('library-sound-add-${effect.id}')),
        200,
        scrollable: find.byType(Scrollable).first,
      );
      expect(find.byKey(ValueKey('library-sound-add-${effect.id}')), findsOne);
    }
  });

  testWidgets('the guide renders the shortcut modifier of the host', (
    tester,
  ) async {
    await _pump(tester, initialTab: LibraryTab.guide);
    expect(find.byKey(const ValueKey('library-guide-start')), findsOneWidget);
    // The guide draws the same rows the `?` sheet draws, so a command chord
    // reads exactly as the sheet spells it: "Cmd K", never a second spelling.
    expect(find.text('Cmd K'), findsWidgets);

    await _pump(
      tester,
      initialTab: LibraryTab.guide,
      host: _host(macOS: false),
      key: const ValueKey('windows-guide'),
    );
    expect(find.text('Cmd K'), findsNothing);
    expect(find.text('Ctrl K'), findsWidgets);
  });

  testWidgets('the guide draws the chords the sheet draws, and no others', (
    tester,
  ) async {
    // The guide used to keep its own 24-row copy of this table; the two copies
    // drifted and the guide told a first-time user the bracket keys zoom. There
    // is one list now, and this lane fails if a row of it stops being drawn.
    await _pump(tester, initialTab: LibraryTab.guide);
    final guide = find.byKey(const ValueKey('library-guide-shortcuts'));
    await tester.scrollUntilVisible(
      guide,
      300,
      scrollable: find.byType(Scrollable).first,
    );
    for (final group in orShortcutGroups) {
      await tester.scrollUntilVisible(
        find.byKey(ValueKey('library-shortcut-group-${group.title}')).first,
        300,
        scrollable: find.byType(Scrollable).first,
      );
      for (final row in group.rows) {
        expect(
          find.text(shortcutKeysForHost(row.keys, isMacOS: true)).hitTestable(),
          findsWidgets,
          reason:
              'the sheet lists "${row.keys}" (${row.action}) and the guide '
              'does not draw it',
        );
      }
    }
  });

  testWidgets('every guide section is reachable', (tester) async {
    await _pump(tester, initialTab: LibraryTab.guide);
    for (final section in usageGuide) {
      await tester.scrollUntilVisible(
        find.byKey(ValueKey('library-guide-${section.id}')),
        300,
        scrollable: find.byType(Scrollable).first,
      );
      expect(
        find.byKey(ValueKey('library-guide-${section.id}')),
        findsOneWidget,
      );
    }
  });

  testWidgets('the guide ends with the licence of every bundled asset', (
    tester,
  ) async {
    await _pump(tester, initialTab: LibraryTab.guide);
    await tester.scrollUntilVisible(
      find.byKey(const ValueKey('library-credits')),
      400,
      scrollable: find.byType(Scrollable).first,
    );
    await tester.pumpAndSettle();

    expect(find.byKey(const ValueKey('library-credits')), findsOneWidget);
    expect(
      tester
          .widget<Text>(
            find.byKey(const ValueKey('library-credit-licence-inter')),
          )
          .data,
      'SIL Open Font License 1.1',
    );
    // The catalogue half of the panel is READ: without a catalogue this build
    // says so rather than stating a licence it cannot check.
    expect(
      find.byKey(const ValueKey('library-credit-catalogue-unavailable')),
      findsOneWidget,
    );
  });

  testWidgets('the bundled sounds are credited from the catalogue it ships', (
    tester,
  ) async {
    await _pump(
      tester,
      initialTab: LibraryTab.guide,
      searchAssets: (_, _) async => const [
        AssetEntry(
          id: 'or-sfx-tick',
          label: 'Tick',
          kind: 'sound_effect',
          summary: 'A very short high blip.',
          tags: [],
          licence: 'MIT',
          commercialUse: true,
          needsCredit: true,
          attribution: 'Sound generated by Opencut Reinforced.',
          generated: true,
          sha256: '9d57e1a1cbd23656a6177b609c1c3431ab5974633c896de5463b0a091ef7cb8a',
          bytes: 5804,
        ),
      ],
    );
    await tester.scrollUntilVisible(
      find.byKey(const ValueKey('library-credit-licence-sound-effects')),
      400,
      scrollable: find.byType(Scrollable).first,
    );
    await tester.pumpAndSettle();
    expect(
      tester
          .widget<Text>(
            find.byKey(const ValueKey('library-credit-licence-sound-effects')),
          )
          .data,
      'MIT',
    );
  });

  /// The Text tab's cards state a whole sentence about themselves, and the
  /// panel header used to put that sentence on the same row as the preset's
  /// name. At a phone-sized window the row had 258 px for both: measured
  /// `A RenderFlex overflowed by 22 pixels on the right` (and 20 px on the
  /// next card) at 320x440 in the running app, which is a render exception a
  /// person sees as a striped bar, not as a missing badge.
  testWidgets('a panel badge survives a phone-sized window', (tester) async {
    tester.view.physicalSize = const Size(320, 900);
    tester.view.devicePixelRatio = 1;
    addTearDown(tester.view.reset);
    await tester.pumpWidget(
      MaterialApp(
        theme: OrTheme.dark,
        home: Scaffold(
          body: LibraryScreen(
            canPickProjects: false,
            projectOpen: false,
            onUseTemplate: (_) {},
            onApplyEditStyle: (_) {},
            onReviewAgentPlan: () {},
            onReadDirection: (_) {},
            myDirections: const [],
            onAddTextPreset: (_) {},
            onAddSoundEffect: (_) {},
            onOpenEditor: () {},
            initialTab: LibraryTab.text,
            hostPlatform: _host(macOS: true),
          ),
        ),
      ),
    );
    await tester.pumpAndSettle();
    expect(tester.takeException(), isNull);
    // The words are still there: the badge moved to its own line, it was not
    // dropped or clipped away.
    expect(
      find.text(textPresets.first.description, skipOffstage: false),
      findsOneWidget,
    );
  });

  testWidgets('the text and sound tabs say where their licences are', (
    tester,
  ) async {
    await _pump(tester, initialTab: LibraryTab.text);
    expect(
      tester
          .widget<Text>(find.byKey(const ValueKey('library-text-font-licence')))
          .data,
      contains('SIL Open Font License 1.1'),
    );

    // A new key so the screen state is created fresh; otherwise the previous
    // tab would survive and the sound tab would never build.
    await _pump(
      tester,
      initialTab: LibraryTab.sound,
      key: const ValueKey('library-sound-tab'),
    );
    expect(
      tester
          .widget<Text>(find.byKey(const ValueKey('library-sound-licence')))
          .data,
      contains('no third-party audio'),
    );
  });
}
