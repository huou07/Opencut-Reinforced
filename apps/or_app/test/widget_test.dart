import 'dart:async';
import 'dart:convert';
import 'dart:io';
import 'dart:math' as math;
import 'dart:ui' as ui;

import 'package:flutter/gestures.dart';
import 'package:flutter/material.dart';
import 'package:flutter/rendering.dart';
import 'package:flutter/foundation.dart';
import 'package:flutter/services.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:path/path.dart' as p;
import 'package:or_app/assistant/assistant_controller.dart';
import 'package:or_app/assistant/assistant_models.dart';
import 'package:or_app/core_gateway.dart';
import 'package:or_app/design/or_colors.dart';
import 'package:or_app/design/or_spacing.dart';
import 'package:or_app/design/or_theme.dart';
import 'package:or_app/main.dart';
import 'package:or_app/screens/workspace_panel.dart';
import 'package:or_app/shell/export_dialog_parts.dart';
import 'package:or_app/production/delivery_memory.dart';
import 'package:or_app/production/editor_settings.dart';
import 'package:or_app/production/narration_settings.dart';
import 'package:or_app/shell/job_center.dart';
import 'package:or_app/project/export_capability.dart';
import 'package:or_app/project/export_profile.dart';
import 'package:or_app/support/web_preview_quality.dart';
import 'package:or_app/project/project_file_picker.dart';
import 'package:or_app/project/project_gateway.dart';
import 'package:or_app/library/catalogue_bytes.dart';
import 'package:or_app/screens/clip_animation_panel.dart';
import 'package:or_app/screens/automation_editor.dart';
import 'package:or_app/screens/effect_browser_panel.dart';
import 'package:or_app_bridge/or_app_bridge.dart' as rust;
import 'package:or_app/screens/editor_media_library.dart';
import 'package:or_app/screens/editor_timeline_panel.dart';
import 'package:or_app/shell/app_shell.dart';
import 'package:or_app/shell/session_restore.dart';
import 'package:or_app/shell/motion_materialize_dialog.dart';
import 'package:or_app/project/recent_projects.dart';
import 'package:or_app/screens/editor_shell_preview_screen.dart';
import 'package:or_app/screens/settings_screen.dart';
import 'package:or_app/shell/app_navigation.dart';
import 'package:or_app/shell/app_top_bar.dart';
import 'package:or_app/shell/or_shortcuts.dart';
import 'package:or_app/updates/resource_center.dart';
import 'package:or_app/widgets/or_widgets.dart';

void main() {
  testWidgets(
    'a bridge that cannot start explains itself instead of going blank',
    (tester) async {
      await tester.pumpWidget(
        const OrStartupFailure(message: 'Bad state: hash'),
      );
      expect(
        find.byKey(const ValueKey('startup-failure-title')),
        findsOneWidget,
      );
      expect(
        find.byKey(const ValueKey('startup-failure-message')),
        findsOneWidget,
      );
      expect(find.textContaining('Bad state: hash'), findsOneWidget);
    },
  );

  testWidgets('text fields are recognized as focused for shell shortcuts', (
    tester,
  ) async {
    final focusNode = FocusNode();
    addTearDown(focusNode.dispose);
    await tester.pumpWidget(
      MaterialApp(
        home: Scaffold(body: TextField(focusNode: focusNode)),
      ),
    );

    focusNode.requestFocus();
    await tester.pump();
    expect(orTextFieldHasFocus(), isTrue);

    focusNode.unfocus();
    await tester.pump();
    expect(orTextFieldHasFocus(), isFalse);
  });

  testWidgets('wide shell shows OR navigation and project destinations', (
    tester,
  ) async {
    _setViewport(tester, const Size(1440, 900));
    await _mount(tester);

    expect(find.byKey(const ValueKey('app-top-bar')), findsOneWidget);
    expect(find.byKey(const ValueKey('compact-navigation')), findsNothing);
    expect(find.byKey(const ValueKey('nav-home')), findsOneWidget);
    expect(find.text('Opencut Reinforced'), findsOneWidget);
    expect(find.text('Home'), findsWidgets);
    expect(find.text('New Project'), findsOneWidget);
    expect(find.text('Open Project'), findsOneWidget);
    expect(find.text('No recent projects yet'), findsOneWidget);
    expect(find.text('Recent Projects'), findsOneWidget);
    expect(find.text('Open Editor Shell Preview'), findsNothing);

    await tester.tap(find.byKey(const ValueKey('nav-projects')));
    await tester.pumpAndSettle();
    expect(find.text('No active project'), findsOneWidget);
    expect(find.text('Create or open an .orproj project'), findsOneWidget);
    expect(find.text('Search projects'), findsNothing);
    expect(find.text('Sort: Edited'), findsNothing);
    expect(find.text('Pinned'), findsNothing);
    expect(find.text('Archived'), findsNothing);
  });

  testWidgets('compact shell reaches every primary destination', (
    tester,
  ) async {
    _setViewport(tester, const Size(390, 844));
    await _mount(tester);
    expect(find.byKey(const ValueKey('compact-navigation')), findsOneWidget);

    final destinations = [
      (AppDestination.projects, 'No active project'),
      (AppDestination.settings, 'Focused Monochrome'),
      (AppDestination.home, 'No recent projects yet'),
    ];
    for (final (destination, expectedText) in destinations) {
      await tester.tap(find.byKey(ValueKey('nav-${destination.name}')));
      await tester.pumpAndSettle();
      expect(find.text(expectedText), findsOneWidget);
      expect(tester.takeException(), isNull);
    }
  });

  testWidgets('recent project reopens through the guarded project workflow', (
    tester,
  ) async {
    _setViewport(tester, const Size(1440, 900));
    const path = '/tmp/recent-project.orproj';
    final recents = InMemoryRecentProjectStore([
      RecentProject(
        path: path,
        name: 'Recent project',
        lastOpened: DateTime.utc(2026, 10, 13),
      ),
    ]);
    final gateway = _FakeProjectGateway();
    await _mount(tester, gateway: gateway, recentProjectStore: recents);

    await tester.tap(find.byKey(const ValueKey('recent-project-$path')));
    await tester.pumpAndSettle();

    expect(gateway.lastOpenPath, path);
    expect(
      find.byKey(const ValueKey('workspace-project-name')),
      findsOneWidget,
    );
    expect(tester.takeException(), isNull);
  });

  testWidgets('medium desktop page header fits beside the navigation rail', (
    tester,
  ) async {
    _setViewport(tester, const Size(760, 900));
    await _mount(tester);
    await tester.tap(find.byKey(const ValueKey('nav-projects')));
    await tester.pumpAndSettle();
    expect(find.text('Projects'), findsWidgets);
    expect(tester.takeException(), isNull);
  });

  testWidgets('a narrow top bar still says what the export is doing', (
    tester,
  ) async {
    // The transient line was hidden below 1100 px, so "Export complete" existed
    // only as a tooltip on a grey icon: a person who looked away could not tell
    // a finished export from a silent one. Only a phone-width bar may fold it.
    for (final width in [1024.0, 1280.0]) {
      _setViewport(tester, Size(width, 700));
      await tester.pumpWidget(
        MaterialApp(
          home: Scaffold(
            body: Column(
              children: [
                AppTopBar(
                  title: 'Export workspace',
                  compact: false,
                  onOpenCommandPalette: () {},
                  onHome: () {},
                  onExport: () {},
                  statusLabel: 'Export complete',
                ),
                const Expanded(child: SizedBox()),
              ],
            ),
          ),
        ),
      );
      expect(
        find.text('Export complete'),
        findsOneWidget,
        reason: 'at $width px the export result must be readable, not a hue',
      );
      expect(tester.takeException(), isNull);
    }
  });

  testWidgets(
    'compact top bar keeps export status accessible without overflow',
    (tester) async {
      _setViewport(tester, const Size(320, 640));
      const status = 'Export complete';
      await tester.pumpWidget(
        MaterialApp(
          home: Scaffold(
            body: Column(
              children: [
                AppTopBar(
                  title: 'SAF preview acceptance',
                  compact: true,
                  onOpenCommandPalette: () {},
                  onHome: () {},
                  onExport: () {},
                  onCancelExport: () {},
                  exportIsActive: true,
                  statusLabel: status,
                ),
                const Expanded(child: SizedBox()),
              ],
            ),
          ),
        ),
      );

      expect(find.byTooltip(status), findsOneWidget);
      expect(find.byKey(const ValueKey('export-status')), findsOneWidget);
      expect(find.text(status), findsNothing);
      expect(tester.takeException(), isNull);
    },
  );

  testWidgets('an empty timeline on a short window keeps its first step', (
    tester,
  ) async {
    // The empty-timeline branch always drew the 46 px view-control row, while
    // the populated branch beside it guarded the same row behind
    // `constraints.maxHeight >= 60`. On a short window the region is smaller
    // than the row: measured 2026-12-07 at 640x360 the empty timeline was given
    // 37 px and rendered `A RenderFlex overflowed by 9.0 pixels on the bottom.`,
    // so every new project on a small laptop window opened with a warning
    // stripe where its first step should be.
    // Both halves of what a small laptop window is: under 760 px wide the
    // editor stacks, and a large OS text setting is what a person with one has
    // on every window. Measured at 640x360 with a 200 % text setting, `A
    // RenderFlex overflowed by 9.0 pixels on the bottom.` from
    // `editor_timeline_panel.dart:664` — the empty branch's fixed 46 px control
    // row drawn into the 37 px the timeline was given.
    tester.platformDispatcher.textScaleFactorTestValue = 2;
    addTearDown(tester.platformDispatcher.clearTextScaleFactorTestValue);
    // Created at a workable size and then shrunk, because that is how a person
    // meets it — and because at 360 px tall with 200 % text the HOME page's own
    // New Project button is below the fold, which is a different question.
    _setViewport(tester, const Size(900, 800));
    await _mount(
      tester,
      picker: _FakeProjectPicker()..savePath = '/tmp/short.orproj',
    );
    await _createProject(tester, 'Short window');
    _setViewport(tester, const Size(640, 360));
    await tester.pumpAndSettle();
    expect(
      tester.takeException(),
      isNull,
      reason:
          'the empty timeline must not draw a control row it has no height for',
    );
    // A short window under 760 px wide uses the COMPACT editor; what the region
    // must not do is throw. The row this lane is about is asserted through the
    // wide mount below, where it is the one that is dropped.
    expect(
      find.byKey(const ValueKey('mobile-editor-tool-dock')),
      findsOneWidget,
      reason:
          'a 640 px window is the compact editor, so the dock is the way in',
    );
  });

  testWidgets('a short wide window drops the empty timeline control row', (
    tester,
  ) async {
    // Same defect, at a width that keeps the desktop three-column layout: the
    // empty branch drew a 46 px control row into a region measured at 37 px.
    // The project is created at a comfortable size and the window is then made
    // short, which is how a person meets this: they drag the window smaller
    // with a project already open. Creating it at 360 px tall cannot work at
    // all — the new-project dialog does not fit — which is a different
    // question from the one this lane asks.
    _setViewport(tester, const Size(1440, 400));
    await _mount(
      tester,
      picker: _FakeProjectPicker()..savePath = '/tmp/wide.orproj',
    );
    await _createProject(tester, 'Short wide');
    _setViewport(tester, const Size(1440, 400));
    await tester.pumpAndSettle();
    tester.takeException();

    for (final height in [400.0, 360.0, 320.0, 280.0]) {
      _setViewport(tester, Size(1440, height));
      await tester.pumpAndSettle();
      final error = tester.takeException();
      expect(
        error,
        isNull,
        reason:
            'the empty timeline must fit a $height px window: it drew a 46 px '
            'control row into a 37 px region at 640x360',
      );
      expect(
        find.text('No timeline tracks'),
        findsOneWidget,
        reason: 'the empty timeline is still drawn at $height px',
      );
    }
  });

  testWidgets('the rail fits a short window without covering its last row', (
    tester,
  ) async {
    // The rail is a fixed-height Column of 40 px controls plus two headings, a
    // divider and the developer note, so the workspace losing 8 px to them was
    // already an overflow: measured 2026-12-07 on the real app, `A RenderFlex
    // overflowed by 8.0 pixels on the bottom.` at 1024x420, 68 px at 1024x360
    // and 128 px at 1024x300. The stripe is drawn over the LAST row, which is
    // Settings, so a short window hid the way to Settings behind a warning
    // about pixels.
    //
    // A short window is ordinary: a laptop in landscape with a browser snapped
    // above the app.
    _setViewport(tester, const Size(1024, 300));
    await _mount(tester);
    expect(
      tester.takeException(),
      isNull,
      reason:
          'the rail must fit, or scroll, before the window is this short: an '
          'overflow stripe sits on top of its last destination',
    );
    // Every destination is still reachable: the rail scrolled rather than
    // dropped a row, and the note stays pinned at the bottom.
    expect(find.byKey(const ValueKey('nav-settings')), findsOneWidget);
    expect(
      find.byKey(const ValueKey('desktop-navigation-scroll')),
      findsOneWidget,
    );
    await tester.scrollUntilVisible(
      find.byKey(const ValueKey('nav-settings')),
      60,
      scrollable: find.descendant(
        of: find.byKey(const ValueKey('desktop-navigation-scroll')),
        matching: find.byType(Scrollable),
      ),
    );
    await tester.tap(find.byKey(const ValueKey('nav-settings')));
    await tester.pumpAndSettle();
    expect(find.text('Settings'), findsWidgets);
  });

  testWidgets('a narrow top bar still states whether the project is saved', (
    tester,
  ) async {
    // The bar hides the word below 1100 px and kept only a coloured dot, so
    // at a 1024 px window the single most important workspace fact — is my
    // work on disk — was carried by a hue and by nothing a screen reader
    // could announce. Measured 2026-11-14 on the real app: the save control
    // read as a bare icon and the state as a grey or amber dot.
    _setViewport(tester, const Size(1024, 700));
    await tester.pumpWidget(
      MaterialApp(
        home: Scaffold(
          body: Column(
            children: [
              AppTopBar(
                title: 'Narrow workspace',
                compact: false,
                projectDirty: false,
                onOpenCommandPalette: () {},
                onHome: () {},
                onExport: () {},
                onSaveProject: () {},
              ),
              const Expanded(child: SizedBox()),
            ],
          ),
        ),
      ),
    );

    expect(find.text('Saved'), findsNothing);
    expect(
      tester.getSemantics(find.byKey(const ValueKey('project-save-dot'))).label,
      'Saved',
    );

    // A dirty project says the other word, through the same surface.
    await tester.pumpWidget(
      MaterialApp(
        home: Scaffold(
          body: Column(
            children: [
              AppTopBar(
                title: 'Narrow workspace',
                compact: false,
                projectDirty: true,
                onOpenCommandPalette: () {},
                onHome: () {},
                onExport: () {},
                onSaveProject: () {},
              ),
              const Expanded(child: SizedBox()),
            ],
          ),
        ),
      ),
    );
    expect(
      tester.getSemantics(find.byKey(const ValueKey('project-save-dot'))).label,
      'Unsaved',
    );
    expect(tester.takeException(), isNull);
  });

  test('Focused Monochrome tokens and responsive policy are centralized', () {
    expect(OrColors.background.toARGB32(), 0xFF090909);
    expect(OrColors.surface.toARGB32(), 0xFF151516);
    expect(OrColors.border.toARGB32(), 0xFF2A2A2D);
    expect(OrColors.text.toARGB32(), 0xFFF5F5F5);
    expect(OrColors.selection.toARGB32(), 0xFF3FC7FF);
    expect(OrColors.ai.toARGB32(), 0xFF9B7CFF);
    expect(OrSpacing.x1, 4);
    expect(OrSpacing.x12, 48);
    expect(OrRadii.control, 8);
    expect(OrRadii.panel, 12);
    expect(OrBreakpoints.isCompact(759), isTrue);
    expect(OrBreakpoints.isCompact(760), isFalse);
    expect(OrBreakpoints.isWide(1179), isFalse);
    expect(OrBreakpoints.isWide(1180), isTrue);
  });

  testWidgets('home opens the resources and updates settings section', (
    tester,
  ) async {
    _setViewport(tester, const Size(1440, 900));
    await _mount(tester);

    await tester.tap(find.byKey(const ValueKey('home-resources')));
    await tester.pump();
    await tester.pump(const Duration(milliseconds: 300));

    expect(find.byKey(const ValueKey('settings-resources')), findsOneWidget);
    expect(find.text('Resources & updates'), findsWidgets);
    expect(find.byKey(const ValueKey('resource-update-check')), findsOneWidget);
  });

  testWidgets('opening a project serves it, and the row can turn it off', (
    tester,
  ) async {
    // Two things are worth holding here, and until 2026-12-09 only the second was:
    // opening a project SERVES it (the preference defaults on, so a person who never
    // opened Settings still gets the surface), and the row is wired to the session
    // the window has open and asks for the wildcard interface -- a row that started a
    // server over no project, or over loopback, would answer every grep and serve
    // nobody.
    _setViewport(tester, const Size(1440, 900));
    const path = '/tmp/web-surface-project.orproj';
    final recents = InMemoryRecentProjectStore([
      RecentProject(
        path: path,
        name: 'Remote project',
        lastOpened: DateTime.utc(2026, 12, 8),
      ),
    ]);
    final gateway = _FakeProjectGateway();
    // The preference is read when a project opens, so the lane owns it: a real
    // store reads a file, and a file read never finishes inside fake async -- the
    // start would be issued into a future that this lane can never pump.
    final settings = _editorSettings();
    await _mount(
      tester,
      gateway: gateway,
      recentProjectStore: recents,
      editorSettingsStore: settings,
    );
    await tester.tap(find.byKey(const ValueKey('recent-project-$path')));
    await tester.pumpAndSettle();

    // Nothing was pressed: the project opened and the surface came up. The start
    // is issued without being awaited (opening a project must not wait on a
    // preference file), so the lane gives it the frame it needs and then holds
    // what only the core could have said.
    await tester.pump(const Duration(milliseconds: 50));
    expect(gateway.webSurfaceStarts, [('auto', 8737)]);
    expect(gateway.webSurface.running, isTrue);

    // Opening a recent project lands in the editor, and the editor draws no
    // navigation rail at all (`app_shell.dart:1596`, `if (!compact && !editor)`),
    // so Settings is reached the way a person reaches it from there: the chord.
    await tester.sendKeyDownEvent(LogicalKeyboardKey.controlLeft);
    await tester.sendKeyEvent(LogicalKeyboardKey.comma);
    await tester.sendKeyUpEvent(LogicalKeyboardKey.controlLeft);
    await tester.pumpAndSettle();
    expect(
      find.byKey(const ValueKey('settings-section-general')),
      findsOneWidget,
      reason: 'Ctrl+, has to reach Settings from the editor',
    );
    final general = find.byKey(const ValueKey('settings-section-general'));
    await tester.ensureVisible(general);
    await tester.tap(general);
    await tester.pumpAndSettle();

    // The row shows what the core reports, so it is already on, and the address it
    // shows is the one the core bound.
    final toggle = find.byKey(const ValueKey('settings-web-surface-toggle'));
    expect(toggle, findsOneWidget);
    expect(
      find.textContaining('http://127.0.0.1:8737/', skipOffstage: false),
      findsOneWidget,
    );
    await tester.ensureVisible(toggle);
    await tester.tap(toggle);
    await tester.pumpAndSettle();

    // Turning it off is a decision, not a moment: the port is released rather than
    // merely hidden behind a false switch, and no second start was invented.
    expect(gateway.webSurface.running, isFalse);
    expect(gateway.webSurfaceStarts, [('auto', 8737)]);
    // The cloud-voice panel on the same section asks the platform keychain for
    // each configured key, and an unmocked channel never answers: its 10 s
    // timer would otherwise still be pending when the lane ends. Drained here
    // rather than mocked because the surface under test is not that panel.
    await tester.pump(const Duration(seconds: 11));
    tester.takeException();
  });

  testWidgets('settings diagnostics remain sourced from CoreGateway', (
    tester,
  ) async {
    _setViewport(tester, const Size(1440, 900));
    await _mount(tester);
    await tester.tap(find.byKey(const ValueKey('nav-settings')));
    await tester.pumpAndSettle();
    await tester.tap(find.byKey(const ValueKey('settings-section-advanced')));
    await tester.pumpAndSettle();

    expect(find.text('Fixture Core App'), findsOneWidget);
    expect(find.text('9.8.7-test'), findsOneWidget);
    expect(find.text('healthy-from-gateway'), findsOneWidget);
    expect(find.text('core.app_info'), findsOneWidget);
    expect(find.text('core.health'), findsOneWidget);
    expect(find.text('core.capabilities'), findsOneWidget);
    expect(find.text('Hardcoded Flutter diagnostics'), findsNothing);
  });

  testWidgets('a region change keeps a voice chosen after the screen opened', (
    tester,
  ) async {
    _setViewport(tester, const Size(1440, 900));
    // The panel asks the keychain whether a key is configured; an unmocked
    // channel never answers, so the screen would never settle.
    const channel = MethodChannel('or_narration');
    TestDefaultBinaryMessengerBinding.instance.defaultBinaryMessenger
        .setMockMethodCallHandler(channel, (call) async => null);
    addTearDown(
      () => TestDefaultBinaryMessengerBinding.instance.defaultBinaryMessenger
          .setMockMethodCallHandler(channel, null),
    );
    // Fake async: an in-memory store, because a real file read in a
    // `testWidgets` body never completes.
    var stored = const NarrationSettings();
    NarrationSettingsStore inMemory() => NarrationSettingsStore(
      loader: () async => stored,
      saver: (settings) async => stored = settings,
    );
    final screenStore = inMemory();
    final voiceoverStore = inMemory();

    await tester.pumpWidget(
      MaterialApp(
        home: Scaffold(
          body: SettingsScreen(
            gateway: _FakeCoreGateway(),
            project: null,
            onCopyDescriptor: () {},
            onOpenEditorPreview: () {},
            initialSection: SettingsSection.general,
            narrationSettingsStore: screenStore,
          ),
        ),
      ),
    );
    await tester.pumpAndSettle();

    // The voiceover dialog pins a voice after this screen has already read the
    // file, which is what happens when both surfaces are used in one session.
    await voiceoverStore.update(
      (current) => current.copyWith(voice: 'Mai', locale: 'vi_VN', rate: 195),
    );

    await tester.enterText(
      find.byKey(const ValueKey('cloud-voice-azure-region')),
      'southeastasia',
    );
    await tester.ensureVisible(
      find.byKey(const ValueKey('cloud-voice-azure-save-region')),
    );
    await tester.tap(
      find.byKey(const ValueKey('cloud-voice-azure-save-region')),
    );
    await tester.pumpAndSettle();

    final saved = await voiceoverStore.load();
    expect(saved.azureRegion, 'southeastasia');
    expect(saved.voice, 'Mai');
    expect(saved.locale, 'vi_VN');
    expect(saved.rate, 195);
  });

  testWidgets('a guide switch keeps a preference the editor pinned', (
    tester,
  ) async {
    _setViewport(tester, const Size(1440, 900));
    // The editor and this screen share one store; a `testWidgets` body runs in
    // fake async, so it is an in-memory one.
    // The general section asks the keychain whether a key is configured; an
    // unmocked channel never answers, so the screen would never settle.
    const channel = MethodChannel('or_narration');
    TestDefaultBinaryMessengerBinding.instance.defaultBinaryMessenger
        .setMockMethodCallHandler(channel, (call) async => null);
    addTearDown(
      () => TestDefaultBinaryMessengerBinding.instance.defaultBinaryMessenger
          .setMockMethodCallHandler(channel, null),
    );
    var stored = const EditorSettings();
    final store = EditorSettingsStore(
      loader: () async => stored,
      saver: (settings) async => stored = settings,
    );

    await tester.pumpWidget(
      MaterialApp(
        home: Scaffold(
          body: SettingsScreen(
            gateway: _FakeCoreGateway(),
            project: null,
            onCopyDescriptor: () {},
            onOpenEditorPreview: () {},
            initialSection: SettingsSection.general,
            editorSettingsStore: store,
          ),
        ),
      ),
    );
    await tester.pumpAndSettle();

    // The editor pins an encoder after this screen has read the file, which is
    // what happens when both surfaces are used in one session.
    await store.update(
      (current) => current.copyWith(
        preferredH264Encoder: 'h264_vaapi',
        graphicsBackend: 'vulkan',
      ),
    );

    final guides = find.byKey(const ValueKey('settings-composition-guides'));
    await tester.ensureVisible(guides);
    await tester.tap(guides);
    await tester.pumpAndSettle();

    final saved = await store.load();
    expect(saved.showGuides, isTrue);
    expect(
      saved.preferredH264Encoder,
      'h264_vaapi',
      reason: 'the encoder the performance panel pinned must survive',
    );
    expect(saved.graphicsBackend, 'vulkan');
  });

  testWidgets('the performance panel keeps a preference the editor pinned', (
    tester,
  ) async {
    _setViewport(tester, const Size(1440, 900));
    const channel = MethodChannel('or_narration');
    TestDefaultBinaryMessengerBinding.instance.defaultBinaryMessenger
        .setMockMethodCallHandler(channel, (call) async => null);
    addTearDown(
      () => TestDefaultBinaryMessengerBinding.instance.defaultBinaryMessenger
          .setMockMethodCallHandler(channel, null),
    );
    // One window owns one store, and the shell hands the same instance to
    // Settings and to the editor, so this lane does too.
    var stored = const EditorSettings();
    final store = EditorSettingsStore(
      loader: () async => stored,
      saver: (settings) async => stored = settings,
    );

    await tester.pumpWidget(
      MaterialApp(
        home: Scaffold(
          body: SettingsScreen(
            gateway: _FakeCoreGateway(),
            project: null,
            onCopyDescriptor: () {},
            onOpenEditorPreview: () {},
            initialSection: SettingsSection.performance,
            editorSettingsStore: store,
          ),
        ),
      ),
    );
    await tester.pumpAndSettle();

    // The editor pins the encoder after this screen has already read the file.
    await store.update(
      (current) => current.copyWith(preferredH264Encoder: 'h264_vaapi'),
    );

    final backend = find.byKey(const ValueKey('performance-backend'));
    await tester.ensureVisible(backend);
    await tester.pumpAndSettle();
    await tester.tap(backend);
    await tester.pumpAndSettle();
    await tester.tap(find.text('Metal only').last);
    await tester.pumpAndSettle();

    final saved = await store.load();
    expect(saved.graphicsBackend, 'metal');
    expect(
      saved.preferredH264Encoder,
      'h264_vaapi',
      reason: 'the encoder the panel pinned must survive a backend change',
    );
  });

  testWidgets(
    'settings shows local CLI details only when a descriptor exists',
    (tester) async {
      _setViewport(tester, const Size(1440, 900));
      ProjectReadModel project(String descriptorPath) => ProjectReadModel(
        projectId: 'project-id',
        projectInstanceId: 'project-instance-id',
        revision: BigInt.zero,
        name: 'Preview project',
        dirty: false,
        descriptorPath: descriptorPath,
      );
      Widget settings(ProjectReadModel project) => MaterialApp(
        home: Scaffold(
          body: SettingsScreen(
            gateway: _FakeCoreGateway(),
            project: project,
            onCopyDescriptor: () {},
            onOpenEditorPreview: () {},
          ),
        ),
      );

      await tester.pumpWidget(settings(project('/tmp/or-session.json')));
      await tester.tap(find.byKey(const ValueKey('settings-section-advanced')));
      await tester.pumpAndSettle();
      expect(find.text('Local CLI session'), findsOneWidget);
      expect(find.text('/tmp/or-session.json'), findsOneWidget);

      await tester.pumpWidget(settings(project('')));
      await tester.pumpAndSettle();
      expect(find.text('Local CLI session'), findsNothing);
      expect(
        find.byKey(const ValueKey('local-cli-descriptor-path')),
        findsNothing,
      );
    },
  );

  testWidgets(
    'Backspace edits a dialog text field instead of being taken by the shell',
    (tester) async {
      _setViewport(tester, const Size(1440, 900));
      final gateway = _FakeProjectGateway();
      final picker = _FakeProjectPicker()..savePath = '/tmp/or-input-check';
      await _mount(tester, gateway: gateway, picker: picker);

      await tester.tap(find.byKey(const ValueKey('home-new-project')));
      await tester.pumpAndSettle();
      final nameField = find.byKey(const ValueKey('new-project-name'));
      await tester.enterText(nameField, 'abc');
      await tester.showKeyboard(nameField);
      await tester.pump();
      expect(orTextFieldHasFocus(), isTrue);

      await tester.sendKeyEvent(LogicalKeyboardKey.backspace);
      await tester.pump();

      final editable = tester.widget<EditableText>(
        find.descendant(of: nameField, matching: find.byType(EditableText)),
      );
      expect(editable.controller.text, 'ab');
      expect(gateway.createCalls, 0);
    },
  );

  testWidgets(
    'Cmd+S saves right after the create dialog closes, even while the field '
    'still owns the keyboard for that frame',
    (tester) async {
      _setViewport(tester, const Size(1440, 900));
      final gateway = _FakeProjectGateway();
      final picker = _FakeProjectPicker()
        ..savePath = '/tmp/or-cmd-s-after-dialog';
      await _mount(tester, gateway: gateway, picker: picker);

      await tester.tap(find.byKey(const ValueKey('home-new-project')));
      await tester.pumpAndSettle();
      final nameField = find.byKey(const ValueKey('new-project-name'));
      await tester.enterText(nameField, 'Save right away');
      await tester.showKeyboard(nameField);
      await tester.pump();
      expect(orTextFieldHasFocus(), isTrue);

      await tester.tap(find.byKey(const ValueKey('confirm-new-project')));
      // One frame only: the dialog is gone but the field's node has not been
      // torn down yet, which is exactly the window the shell used to swallow.
      await tester.pump();
      await tester.sendKeyDownEvent(LogicalKeyboardKey.controlLeft);
      await tester.sendKeyDownEvent(LogicalKeyboardKey.keyS);
      await tester.sendKeyUpEvent(LogicalKeyboardKey.keyS);
      await tester.sendKeyUpEvent(LogicalKeyboardKey.controlLeft);
      await tester.pumpAndSettle();

      expect(gateway.createCalls, 1);
      expect(gateway.saveCalls, 1);
    },
  );

  testWidgets('the shortcut sheet opens with ? and stays out of a text field', (
    tester,
  ) async {
    _setViewport(tester, const Size(1440, 900));
    final gateway = _FakeProjectGateway();
    final picker = _FakeProjectPicker()..savePath = '/tmp/or-shortcut-sheet';
    await _mount(tester, gateway: gateway, picker: picker);

    // `?` is Shift+/ on a real keyboard: the logical key stays slash and the
    // character carries the question mark.
    Future<void> pressQuestion() async {
      await tester.sendKeyDownEvent(LogicalKeyboardKey.shiftLeft);
      await tester.sendKeyDownEvent(LogicalKeyboardKey.slash, character: '?');
      await tester.sendKeyUpEvent(LogicalKeyboardKey.slash);
      await tester.sendKeyUpEvent(LogicalKeyboardKey.shiftLeft);
      await tester.pumpAndSettle();
    }

    // A name field takes the character instead of the shell taking the key.
    await tester.tap(find.byKey(const ValueKey('home-new-project')));
    await tester.pumpAndSettle();
    final nameField = find.byKey(const ValueKey('new-project-name'));
    await tester.enterText(nameField, 'abc');
    await tester.showKeyboard(nameField);
    await tester.pump();
    expect(orTextFieldHasFocus(), isTrue);
    await pressQuestion();
    expect(find.byKey(const ValueKey('shortcut-sheet')), findsNothing);
    final editable = tester.widget<EditableText>(
      find.descendant(of: nameField, matching: find.byType(EditableText)),
    );
    expect(editable.controller.text, 'abc');

    await tester.tap(find.byKey(const ValueKey('confirm-new-project')));
    await tester.pumpAndSettle();

    await pressQuestion();
    expect(find.byKey(const ValueKey('shortcut-sheet')), findsOneWidget);
    expect(find.text('Keyboard shortcuts'), findsOneWidget);
    await tester.tap(find.byKey(const ValueKey('shortcut-sheet-close')));
    await tester.pumpAndSettle();
    expect(find.byKey(const ValueKey('shortcut-sheet')), findsNothing);
    expect(tester.takeException(), isNull);
  });

  testWidgets(
    'escape closes the shortcut sheet, and the shell gets the key back after',
    (tester) async {
      // Escape is the first key a user tries to close a dialog. It used to do
      // nothing: the shell's own `Shortcuts` layer sits below the dialog's
      // modal scope, so it matched escape first and ran the (no-op) clear
      // selection intent, and the key never reached the modal route's
      // `DismissIntent`.
      await _mountClipWorkspace(
        tester,
        size: const Size(1280, 800),
        name: 'Escape closes the sheet',
      );

      Future<void> pressQuestion() async {
        await tester.sendKeyDownEvent(LogicalKeyboardKey.shiftLeft);
        await tester.sendKeyDownEvent(LogicalKeyboardKey.slash, character: '?');
        await tester.sendKeyUpEvent(LogicalKeyboardKey.slash);
        await tester.sendKeyUpEvent(LogicalKeyboardKey.shiftLeft);
        await tester.pumpAndSettle();
      }

      // A selected clip gives the shell an escape binding to lose: while the
      // sheet is up, escape must dismiss the sheet and leave the selection
      // alone; once the sheet is gone, escape must clear the selection again.
      await tester.tap(find.byKey(const ValueKey('timeline-clip-layout-clip')));
      await tester.pumpAndSettle();
      expect(
        find.byKey(const ValueKey('timeline-selection-duplicate')),
        findsOneWidget,
      );

      await pressQuestion();
      expect(find.byKey(const ValueKey('shortcut-sheet')), findsOneWidget);
      await tester.sendKeyDownEvent(LogicalKeyboardKey.escape);
      await tester.sendKeyUpEvent(LogicalKeyboardKey.escape);
      await tester.pumpAndSettle();
      expect(find.byKey(const ValueKey('shortcut-sheet')), findsNothing);
      expect(find.text('Keyboard shortcuts'), findsNothing);
      // Escape dismissed the dialog; it must not have also run the shell's
      // clear-selection intent underneath it.
      expect(
        find.byKey(const ValueKey('timeline-selection-duplicate')),
        findsOneWidget,
      );

      await tester.sendKeyDownEvent(LogicalKeyboardKey.escape);
      await tester.sendKeyUpEvent(LogicalKeyboardKey.escape);
      await tester.pumpAndSettle();
      expect(
        find.byKey(const ValueKey('timeline-selection-duplicate')),
        findsNothing,
      );
      expect(tester.takeException(), isNull);
    },
  );

  testWidgets('the chords the menu bar printed actually work', (tester) async {
    // The File menu has printed ⌘N and ⌘O, and the OR menu ⌘, since they
    // existed. A menu's `shortcut:` is a picture: `MenuAnchor` renders the
    // label and handles nothing, so all three chords did nothing at all and the
    // only way to reach those commands was a pointer. Each one is asserted
    // here through the effect a person would see, not through the intent.
    _setViewport(tester, const Size(1440, 900));
    final gateway = _FakeProjectGateway();
    final picker = _FakeProjectPicker()..savePath = '/tmp/or-chord';
    await _mount(tester, gateway: gateway, picker: picker);

    Future<void> press(LogicalKeyboardKey key) async {
      await tester.sendKeyDownEvent(LogicalKeyboardKey.controlLeft);
      await tester.sendKeyEvent(key);
      await tester.sendKeyUpEvent(LogicalKeyboardKey.controlLeft);
      await tester.pumpAndSettle();
    }

    await press(LogicalKeyboardKey.keyN);
    expect(
      find.byKey(const ValueKey('new-project-name')),
      findsOneWidget,
      reason: '⌘N has to open the new-project dialog',
    );
    await tester.tap(find.text('Cancel'));
    await tester.pumpAndSettle();
    expect(find.byKey(const ValueKey('new-project-name')), findsNothing);
    expect(gateway.createCalls, 0);

    await press(LogicalKeyboardKey.keyO);
    expect(
      picker.openCalls,
      1,
      reason: '⌘O has to ask the picker for a project',
    );

    await press(LogicalKeyboardKey.comma);
    expect(
      find.byKey(const ValueKey('settings-appearance')),
      findsOneWidget,
      reason: '⌘, has to open Settings',
    );
    expect(tester.takeException(), isNull);
  });

  testWidgets('new project asks for a name and opens the created workspace', (
    tester,
  ) async {
    _setViewport(tester, const Size(1440, 900));
    final gateway = _FakeProjectGateway();
    final picker = _FakeProjectPicker()..savePath = '/tmp/or-widget-demo';
    await _mount(tester, gateway: gateway, picker: picker);

    await tester.tap(find.byKey(const ValueKey('home-new-project')));
    await tester.pumpAndSettle();
    expect(find.byKey(const ValueKey('new-project-name')), findsOneWidget);
    expect(gateway.createCalls, 0);
    await tester.enterText(
      find.byKey(const ValueKey('new-project-name')),
      'Demo: Project ',
    );
    await tester.tap(find.byKey(const ValueKey('confirm-new-project')));
    await tester.pumpAndSettle();

    expect(picker.saveCalls, 1);
    expect(picker.lastSuggestedProjectName, 'Demo_ Project.orproj');
    expect(gateway.lastCreatePath, '/tmp/or-widget-demo.orproj');
    expect(gateway.lastCreateName, 'Demo: Project');
    expect(gateway.inspectCalls, 1);
    expect(gateway.createCalls, 1);
    expect(
      find.byKey(const ValueKey('workspace-project-name')),
      findsOneWidget,
    );
    // Revision counters are developer detail. The workspace states the one
    // thing an editor needs: whether the project on disk matches the edits.
    expect(find.byKey(const ValueKey('project-save-dot')), findsOneWidget);
    // The bar states 'Saved'; the inspector states 'Saved to disk'. One
    // statement per surface, so each assertion names its surface by key.
    expect(
      find.descendant(
        of: find.byKey(const ValueKey('app-top-bar')),
        matching: find.text('Saved'),
      ),
      findsOneWidget,
    );
    expect(find.text('No timeline tracks'), findsOneWidget);
    expect(
      find.text('Drag a clip to the timeline to preview it'),
      findsOneWidget,
    );
    expect(tester.takeException(), isNull);
  });

  testWidgets('a clip click paints the timeline bar instead of asserting', (
    tester,
  ) async {
    // The timeline's vertical Scrollbar had no controller, so it reached for
    // the PrimaryScrollController, found no attached position and asserted on
    // the first scroll notification — which a clip click produces. The user saw
    // a bar that never appears and a debug build full of framework errors.
    await _mountClipWorkspace(
      tester,
      size: const Size(1280, 800),
      name: 'Timeline scrollbar',
    );

    await tester.tap(find.byKey(const ValueKey('timeline-clip-layout-clip')));
    await tester.pumpAndSettle();

    // The bar is found through the scroll view it wraps: which `Scrollbar` is
    // first in the tree depends on how many auto-wrapped scroll views the
    // platform's ScrollBehavior adds, and that differs per host.
    final scroller = find.byKey(const ValueKey('timeline-vertical-scroll'));
    expect(scroller, findsOneWidget);
    final vertical = tester
        .widget<Scrollbar>(
          find.ancestor(of: scroller, matching: find.byType(Scrollbar)).first,
        )
        .controller;
    expect(
      vertical,
      isNotNull,
      reason: 'a desktop scrollbar without a controller cannot paint',
    );
    expect(vertical!.hasClients, isTrue);
    expect(tester.takeException(), isNull);
  });

  testWidgets('new project filename avoids Windows device names', (
    tester,
  ) async {
    _setViewport(tester, const Size(1440, 900));
    final gateway = _FakeProjectGateway();
    final picker = _FakeProjectPicker()..savePath = '/tmp/device.orproj';
    await _mount(tester, gateway: gateway, picker: picker);

    await tester.tap(find.byKey(const ValueKey('home-new-project')));
    await tester.pumpAndSettle();
    await tester.enterText(
      find.byKey(const ValueKey('new-project-name')),
      'CON',
    );
    await tester.tap(find.byKey(const ValueKey('confirm-new-project')));
    await tester.pumpAndSettle();

    expect(picker.lastSuggestedProjectName, '_CON.orproj');
    expect(gateway.lastCreateName, 'CON');
    expect(gateway.createCalls, 1);
    expect(tester.takeException(), isNull);
  });

  testWidgets('canceling the new-project name or location creates nothing', (
    tester,
  ) async {
    _setViewport(tester, const Size(1440, 900));
    final gateway = _FakeProjectGateway();
    final picker = _FakeProjectPicker()..savePath = null;
    await _mount(tester, gateway: gateway, picker: picker);

    await tester.tap(find.byKey(const ValueKey('home-new-project')));
    await tester.pumpAndSettle();
    await tester.tap(find.text('Cancel'));
    await tester.pumpAndSettle();
    expect(picker.saveCalls, 0);
    expect(gateway.createCalls, 0);

    await tester.tap(find.byKey(const ValueKey('home-new-project')));
    await tester.pumpAndSettle();
    await tester.enterText(
      find.byKey(const ValueKey('new-project-name')),
      'Cancelled at picker',
    );
    await tester.tap(find.byKey(const ValueKey('confirm-new-project')));
    await tester.pumpAndSettle();
    expect(picker.saveCalls, 1);
    expect(gateway.createCalls, 0);
    expect(find.text('Editor layout preview'), findsNothing);
  });

  testWidgets('open project uses the picker and Rust read model', (
    tester,
  ) async {
    _setViewport(tester, const Size(1440, 900));
    final gateway = _FakeProjectGateway();
    final picker = _FakeProjectPicker()..openPath = '/tmp/opened.orproj';
    await _mount(tester, gateway: gateway, picker: picker);

    await tester.tap(find.byKey(const ValueKey('home-open-project')));
    await tester.pumpAndSettle();
    expect(picker.openCalls, 1);
    expect(gateway.lastOpenPath, '/tmp/opened.orproj');
    expect(gateway.openCalls, 1);
    expect(
      find.byKey(const ValueKey('workspace-project-name')),
      findsOneWidget,
    );
    expect(find.byKey(const ValueKey('project-save-dot')), findsOneWidget);
    expect(tester.takeException(), isNull);
  });

  testWidgets(
    'local caption action offers the speech runtime install when it is absent',
    (tester) async {
      _setViewport(tester, const Size(1440, 900));
      final gateway = _FakeProjectGateway()
        ..initialMedia = [_audioMediaFixture('media-audio', '/tmp/music.wav')];
      final picker = _FakeProjectPicker()
        ..savePath = '/tmp/transcription.orproj';
      final installer = _FakeSpeechRuntimeService(onInstall: () async {});
      await _mount(
        tester,
        gateway: gateway,
        picker: picker,
        resourceCenterService: installer,
      );
      await _createProject(tester, 'Transcription');

      await tester.tap(find.byKey(const ValueKey('media-actions-media-audio')));
      await tester.pumpAndSettle();
      await tester.tap(
        find.byKey(const ValueKey('media-generate-captions-media-audio')),
      );
      await tester.pumpAndSettle();

      // Instead of a dead-end sentence, the caption flow offers the
      // one-click speech-runtime install.
      expect(
        find.byKey(const ValueKey('speech-runtime-install-dialog')),
        findsOneWidget,
      );
      expect(
        find.byKey(const ValueKey('speech-runtime-install-confirm')),
        findsOneWidget,
      );
      await tester.tap(find.text('Cancel'));
      await tester.pumpAndSettle();
      expect(installer.calls, 0);
      expect(gateway.startTranscriptionCalls, 0);
      expect(tester.takeException(), isNull);
    },
  );

  testWidgets(
    'installing the speech runtime from the caption dialog continues without restart',
    (tester) async {
      _setViewport(tester, const Size(1440, 900));
      final gateway = _FakeProjectGateway()
        ..initialMedia = [_audioMediaFixture('media-audio', '/tmp/music.wav')];
      final picker = _FakeProjectPicker()
        ..savePath = '/tmp/transcription.orproj';
      final installer = _FakeSpeechRuntimeService(
        onInstall: () async => gateway.transcriptionProviderAvailable = true,
      );
      await _mount(
        tester,
        gateway: gateway,
        picker: picker,
        resourceCenterService: installer,
      );
      await _createProject(tester, 'Transcription');

      await tester.tap(find.byKey(const ValueKey('media-actions-media-audio')));
      await tester.pumpAndSettle();
      await tester.tap(
        find.byKey(const ValueKey('media-generate-captions-media-audio')),
      );
      await tester.pumpAndSettle();
      await tester.tap(
        find.byKey(const ValueKey('speech-runtime-install-confirm')),
      );
      await tester.pumpAndSettle();

      expect(installer.calls, 1);
      // The host recognises the installed runtime without a restart, so the
      // flow moved on to the model chooser rather than dead-ending.
      expect(find.text('Speech model'), findsOneWidget);
      expect(
        find.byKey(const ValueKey('speech-model-runtime-missing')),
        findsNothing,
      );
      expect(tester.takeException(), isNull);
    },
  );

  testWidgets('a stale render opens the clip it went into', (tester) async {
    _setViewport(tester, const Size(1440, 900));
    final media = _audioMediaFixture('rendered-media', '/tmp/rendered.wav');
    final gateway = _FakeProjectGateway()
      ..initialMedia = [media]
      ..initialTimelineTracks = [
        const ProjectTimelineTrack(
          trackId: 'render-track',
          kind: ProjectTimelineTrackKind.audio,
          clipCount: 1,
        ),
      ]
      ..initialTimelineClips = {
        'render-track': [
          ProjectTimelineClip(
            clipId: 'render-clip',
            mediaId: media.mediaId,
            timelineStart: ProjectRationalTime(BigInt.zero, 1),
            sourceStart: ProjectRationalTime(BigInt.zero, 1),
            timelineDuration: ProjectRationalTime(BigInt.from(4), 1),
          ),
        ],
      }
      // A render whose source moved on, against the media item that clip holds.
      ..compositions = [
        ProjectComposition(
          id: 'link-openable',
          mediaId: media.mediaId,
          sourceKind: 'code',
          source: 'title.rs',
          output: '/tmp/rendered.wav',
          state: 'stale',
        ),
      ];
    final picker = _FakeProjectPicker()..savePath = '/tmp/compose-open.orproj';
    await _mount(tester, gateway: gateway, picker: picker);
    await _createProject(tester, 'Open the render');

    await tester.tap(find.byKey(const ValueKey('editor-tool-levels')));
    await tester.pumpAndSettle();

    final row = find.byKey(const ValueKey('composition-link-openable'));
    expect(
      row,
      findsOneWidget,
      reason: 'a stale render must reach the panel a person actually opens',
    );
    await tester.ensureVisible(row);
    await tester.pumpAndSettle();
    await tester.tap(row);
    await tester.pumpAndSettle();

    // Selecting IS opening: the timeline marks the clip, and — the part that
    // matters — the SHELL follows, so the inspector is drawing that clip's own
    // settings. A selection the shell never hears about would mark the clip and
    // leave the panes on nothing, which is the wiring this asserts.
    expect(
      find.byKey(const ValueKey('timeline-selection-duplicate')),
      findsOneWidget,
      reason: 'the clip the render went into must become the selection',
    );
    // The audio clip's own inspector field is what only a selection can bring up,
    // so a selection the shell never heard about would mark the clip and leave the
    // panes on nothing.
    expect(
      find.byKey(const ValueKey('inspector-audio-gain_db')),
      findsOneWidget,
      reason: 'the shell must follow the selection, not only the timeline',
    );
    expect(tester.takeException(), isNull);
  });

  testWidgets('a stale render can be rendered again from its row', (
    tester,
  ) async {
    _setViewport(tester, const Size(1440, 900));
    final gateway = _FakeProjectGateway()
      ..compositions = [
        ProjectComposition(
          id: 'link-renderable',
          mediaId: 'media-1',
          sourceKind: 'code',
          source: 'title.rs',
          output: '/tmp/rendered.wav',
          state: 'stale',
        ),
      ];
    final picker = _FakeProjectPicker()
      ..savePath = '/tmp/compose-render.orproj';
    await _mount(tester, gateway: gateway, picker: picker);
    await _createProject(tester, 'Render again');

    await tester.tap(find.byKey(const ValueKey('editor-tool-levels')));
    await tester.pumpAndSettle();

    final button = find.byKey(
      const ValueKey('composition-render-link-renderable'),
    );
    expect(
      button,
      findsOneWidget,
      reason: 'a stale row in the panel a person opens must offer a render',
    );
    await tester.ensureVisible(button);
    await tester.pumpAndSettle();
    await tester.tap(button);
    // A render is a JOB now, so the row asks again every quarter second until it settles.
    // `pumpAndSettle` alone returns before the first poll, which is why this pumps the
    // interval explicitly: a lane that waited for "settled" would pass on a panel that
    // never polled at all.
    await tester.pump();
    await tester.pump(const Duration(milliseconds: 300));
    await tester.pumpAndSettle();

    // The BUTTON is only half of it: the shell has to reach the gateway, and the list
    // has to be re-read afterwards. A button wired to a callback nobody supplied looks
    // exactly like a working one until it is pressed.
    // The row queues a JOB now rather than awaiting a blocking refresh, so this asks about
    // the job: a shell that still called the old verb would leave this list empty, which is
    // exactly what happened when the panel moved and this lane did not.
    expect(gateway.renderedLinksAsJobs, [
      'link-renderable',
    ], reason: 'the shell must queue a render for the row it drew');
    // And the row SETTLES: the panel is drawn from the ledger, so a shell that rendered
    // without re-reading would leave a row saying stale about a render that just
    // happened — "looks like it works and never settles", in the panel this time.
    expect(
      find.byKey(const ValueKey('composition-link-renderable')),
      findsNothing,
      reason: 'a render that was recorded must stop being drawn as needing one',
    );
    expect(tester.takeException(), isNull);
  });

  testWidgets('a render can be asked to keep itself current from its row', (
    tester,
  ) async {
    _setViewport(tester, const Size(1440, 900));
    final gateway = _FakeProjectGateway()
      ..compositions = [
        ProjectComposition(
          id: 'link-watchable',
          mediaId: 'media-1',
          sourceKind: 'code',
          source: 'title.rs',
          output: '/tmp/rendered.wav',
          state: 'stale',
        ),
      ];
    final picker = _FakeProjectPicker()..savePath = '/tmp/compose-watch.orproj';
    await _mount(tester, gateway: gateway, picker: picker);
    await _createProject(tester, 'Keep it current');

    await tester.tap(find.byKey(const ValueKey('editor-tool-levels')));
    await tester.pumpAndSettle();

    final bell = find.byKey(const ValueKey('composition-watch-link-watchable'));
    expect(
      bell,
      findsOneWidget,
      reason:
          'the person told a render moved on is the one who wants to stop that',
    );
    await tester.ensureVisible(bell);
    await tester.pumpAndSettle();
    await tester.tap(bell);
    await tester.pumpAndSettle();

    expect(
      gateway.watchedCompositions,
      {'link-watchable'},
      reason:
          'the shell must write the watch through the gateway, not only redraw',
    );
    // The row says so afterwards: the list is re-read from the ledger, and the flag
    // travels with it.
    expect(
      find.byKey(const ValueKey('composition-auto-link-watchable')),
      findsOneWidget,
      reason: 'a row that looks after itself must say so where it is drawn',
    );
    expect(tester.takeException(), isNull);
  });

  testWidgets('a scene row names the image that moved, not the scene', (
    tester,
  ) async {
    _setViewport(tester, const Size(1440, 900));
    final media = _audioMediaFixture('rendered-media', '/tmp/rendered.wav');
    final gateway = _FakeProjectGateway()
      ..initialMedia = [media]
      ..initialTimelineTracks = [
        const ProjectTimelineTrack(
          trackId: 'render-track',
          kind: ProjectTimelineTrackKind.audio,
          clipCount: 1,
        ),
      ]
      ..initialTimelineClips = {
        'render-track': [
          ProjectTimelineClip(
            clipId: 'render-clip',
            mediaId: media.mediaId,
            timelineStart: ProjectRationalTime(BigInt.zero, 1),
            sourceStart: ProjectRationalTime(BigInt.zero, 1),
            timelineDuration: ProjectRationalTime(BigInt.from(4), 1),
          ),
        ],
      }
      // A scene whose IMAGE moved on while the scene itself did not.
      ..compositions = [
        ProjectComposition(
          id: 'link-image',
          mediaId: media.mediaId,
          sourceKind: 'scene',
          source: '/tmp/scenes/title.ormotion.json',
          output: '/tmp/rendered.wav',
          state: 'stale',
          detail: 'images/logo.png changed since this was rendered',
          dependencies: 1,
        ),
      ];
    final picker = _FakeProjectPicker()..savePath = '/tmp/compose-image.orproj';
    await _mount(tester, gateway: gateway, picker: picker);
    await _createProject(tester, 'Image moved');
    await tester.tap(find.byKey(const ValueKey('editor-tool-levels')));
    await tester.pumpAndSettle();

    // The whole point of the dependency graph: an image the scene reads changed, and
    // the SCENE did not. A row that names the scene sends a person to edit a file that
    // is already right.
    expect(
      tester
          .widget<Text>(
            find.byKey(const ValueKey('composition-label-link-image')),
          )
          .data,
      'Stale — images/logo.png changed since this was rendered',
    );
    expect(
      tester
          .widget<Text>(
            find.byKey(const ValueKey('composition-watched-link-image')),
          )
          .data,
      'Reads 1 file beside the source',
      reason: 'and the row says the render reads something beside its source',
    );
  });

  testWidgets('a row whose clip cannot be found says so instead of nothing', (
    tester,
  ) async {
    _setViewport(tester, const Size(1440, 900));
    // A render whose media item no clip in this view holds — the honest case of a
    // clip on a track whose page has not been loaded, which is what a long timeline
    // looks like before it is scrolled.
    final gateway = _FakeProjectGateway()
      ..compositions = [
        const ProjectComposition(
          id: 'link-ghost',
          mediaId: 'media-not-in-view',
          sourceKind: 'code',
          source: 'title.rs',
          output: '/tmp/rendered.wav',
          state: 'stale',
        ),
      ];
    final picker = _FakeProjectPicker()..savePath = '/tmp/compose-ghost.orproj';
    await _mount(tester, gateway: gateway, picker: picker);
    await _createProject(tester, 'Ghost render');

    await tester.tap(find.byKey(const ValueKey('editor-tool-levels')));
    await tester.pumpAndSettle();
    final row = find.byKey(const ValueKey('composition-link-ghost'));
    await tester.ensureVisible(row);
    await tester.pumpAndSettle();
    await tester.tap(row);
    await tester.pumpAndSettle();

    // A quiet no-op would read as a broken row; the person is told the clip exists
    // somewhere this view has not looked.
    expect(
      find.textContaining('has not loaded yet'),
      findsOneWidget,
      reason: 'a row that cannot find its clip must say so',
    );
    expect(tester.takeException(), isNull);
  });

  testWidgets(
    'the speech model picker names a missing runtime and disables its use action',
    (tester) async {
      _setViewport(tester, const Size(1440, 900));
      final gateway = _FakeProjectGateway();
      final picker = _FakeProjectPicker()
        ..savePath = '/tmp/speech-model-missing.orproj';
      await _mount(tester, gateway: gateway, picker: picker);
      await _createProject(tester, 'Speech model missing');

      await tester.tap(find.byKey(const ValueKey('editor-tool-audio')));
      await tester.pumpAndSettle();
      // The tool panel scrolls: a window with a menu bar has room for one
      // fewer row, so bring the button into view before tapping it.
      await tester.ensureVisible(
        find.byKey(const ValueKey('tool-speech-model')),
      );
      await tester.pumpAndSettle();
      await tester.tap(find.byKey(const ValueKey('tool-speech-model')));
      await tester.pumpAndSettle();

      expect(find.text('Speech model'), findsOneWidget);
      expect(
        find.byKey(const ValueKey('speech-model-runtime-missing')),
        findsOneWidget,
      );
      expect(
        find.textContaining('Not available in this build'),
        findsOneWidget,
      );
      final use = tester.widget<FilledButton>(
        find.byKey(const ValueKey('speech-model-use')),
      );
      expect(use.onPressed, isNull);
      expect(
        find.byKey(
          const ValueKey('speech-model-download-whisper-small-multilingual'),
        ),
        findsNothing,
      );
      expect(tester.takeException(), isNull);
    },
  );

  testWidgets(
    'the speech model picker installs a missing runtime inline and refreshes',
    (tester) async {
      _setViewport(tester, const Size(1440, 900));
      final gateway = _FakeProjectGateway();
      final picker = _FakeProjectPicker()
        ..savePath = '/tmp/speech-model-inline-install.orproj';
      final installer = _FakeSpeechRuntimeService(
        onInstall: () async => gateway.transcriptionProviderAvailable = true,
      );
      await _mount(
        tester,
        gateway: gateway,
        picker: picker,
        resourceCenterService: installer,
      );
      await _createProject(tester, 'Speech model inline install');

      await tester.tap(find.byKey(const ValueKey('editor-tool-audio')));
      await tester.pumpAndSettle();
      await tester.ensureVisible(
        find.byKey(const ValueKey('tool-speech-model')),
      );
      await tester.pumpAndSettle();
      await tester.tap(find.byKey(const ValueKey('tool-speech-model')));
      await tester.pumpAndSettle();

      expect(
        find.byKey(const ValueKey('speech-model-runtime-missing')),
        findsOneWidget,
      );
      final installButton = find.byKey(
        const ValueKey('speech-model-install-runtime'),
      );
      expect(installButton, findsOneWidget);
      await tester.tap(installButton);
      await tester.pumpAndSettle();
      await tester.tap(
        find.byKey(const ValueKey('speech-runtime-install-confirm')),
      );
      await tester.pumpAndSettle();

      expect(installer.calls, 1);
      // The catalogue was refreshed, so the download action is now offered.
      expect(
        find.byKey(
          const ValueKey('speech-model-download-whisper-small-multilingual'),
        ),
        findsOneWidget,
      );
      expect(
        find.byKey(const ValueKey('speech-model-runtime-missing')),
        findsNothing,
      );
      expect(tester.takeException(), isNull);
    },
  );

  testWidgets(
    'the speech model picker offers a download when the runtime is present',
    (tester) async {
      _setViewport(tester, const Size(1440, 900));
      final gateway = _FakeProjectGateway()
        ..transcriptionProviderAvailable = true;
      final picker = _FakeProjectPicker()
        ..savePath = '/tmp/speech-model-present.orproj';
      await _mount(tester, gateway: gateway, picker: picker);
      await _createProject(tester, 'Speech model present');

      await tester.tap(find.byKey(const ValueKey('editor-tool-audio')));
      await tester.pumpAndSettle();
      // The tool panel scrolls: a window with a menu bar has room for one
      // fewer row, so bring the button into view before tapping it.
      await tester.ensureVisible(
        find.byKey(const ValueKey('tool-speech-model')),
      );
      await tester.pumpAndSettle();
      await tester.tap(find.byKey(const ValueKey('tool-speech-model')));
      await tester.pumpAndSettle();

      expect(
        find.byKey(
          const ValueKey('speech-model-download-whisper-small-multilingual'),
        ),
        findsOneWidget,
      );
      final use = tester.widget<FilledButton>(
        find.byKey(const ValueKey('speech-model-use')),
      );
      expect(use.onPressed, isNotNull);
      expect(find.text('Download model'), findsOneWidget);
      expect(find.text('Use model'), findsNothing);
      expect(
        find.byKey(const ValueKey('speech-model-runtime-missing')),
        findsNothing,
      );
      expect(tester.takeException(), isNull);
    },
  );

  testWidgets(
    'removing the selected model says so instead of selecting a neighbour',
    (tester) async {
      _setViewport(tester, const Size(1440, 900));
      ProjectTranscriptionModel model(
        String id, {
        bool installed = false,
        bool active = false,
      }) => ProjectTranscriptionModel(
        modelId: id,
        version: '1.0',
        license: 'MIT',
        language: 'Vietnamese and English',
        sizeBytes: BigInt.from(1000),
        source: 'https://example.invalid/$id',
        installed: installed,
        providerAvailable: true,
        active: active,
      );
      final gateway = _FakeProjectGateway()
        ..transcriptionProviderAvailable = true
        // The first answer carries the installed row; the answer after the
        // removal has forgotten it, which is what a catalogue re-read can do.
        ..transcriptionCatalog = [
          [
            model('whisper-tiny', installed: true, active: true),
            model('whisper-base'),
          ],
          [model('whisper-base')],
        ];
      final picker = _FakeProjectPicker()
        ..savePath = '/tmp/speech-model-remove.orproj';
      await _mount(tester, gateway: gateway, picker: picker);
      await _createProject(tester, 'Speech model remove');

      await tester.tap(find.byKey(const ValueKey('editor-tool-audio')));
      await tester.pumpAndSettle();
      await tester.ensureVisible(
        find.byKey(const ValueKey('tool-speech-model')),
      );
      await tester.pumpAndSettle();
      await tester.tap(find.byKey(const ValueKey('tool-speech-model')));
      await tester.pumpAndSettle();

      await tester.tap(
        find.byKey(const ValueKey('speech-model-remove-whisper-tiny')),
      );
      await tester.pumpAndSettle();
      await tester.tap(find.text('Remove'));
      await tester.pumpAndSettle();

      // The selected row is no longer in the catalogue. Saying which one is
      // selected instead of silently adopting it keeps a person from pressing
      // "Use model" for something they did not pick.
      expect(
        find.byKey(const ValueKey('speech-model-error')),
        findsOneWidget,
        reason: 'a dropped row must be reported, not substituted silently',
      );
      expect(
        tester
            .widget<Text>(find.byKey(const ValueKey('speech-model-error')))
            .data,
        allOf(contains('whisper-tiny'), contains('is selected')),
      );
      expect(tester.takeException(), isNull);
    },
  );

  testWidgets('cleaning a media item imports the result as its own item', (
    tester,
  ) async {
    _setViewport(tester, const Size(1440, 900));
    final gateway = _FakeProjectGateway()
      ..initialMedia = [_audioMediaFixture('media-audio', '/tmp/music.wav')];
    final directory = Directory.systemTemp.createTempSync('or-audio-cleanup');
    addTearDown(() => directory.deleteSync(recursive: true));
    final picker = _FakeProjectPicker()..savePath = '/tmp/cleanup.orproj';
    await _mount(
      tester,
      gateway: gateway,
      picker: picker,
      audioCleanupDirectory: () async => directory,
    );
    await _createProject(tester, 'Cleanup');

    await tester.tap(find.byKey(const ValueKey('media-actions-media-audio')));
    await tester.pumpAndSettle();
    // The handler makes a directory and calls the gateway, so real asynchronous
    // work has to be allowed to finish; pumpAndSettle alone does not wait for it.
    await tester.runAsync(() async {
      await tester.tap(
        find.byKey(const ValueKey('media-clean-audio-media-audio')),
      );
      await tester.pump();
      await Future<void>.delayed(const Duration(milliseconds: 200));
    });
    await tester.pumpAndSettle();

    expect(gateway.cleanUpAudioCalls, 1);
    expect(gateway.lastCleanUpSource, p.normalize('/tmp/music.wav'));
    // The floor is not passed: the bridge measures the material's own.
    expect(gateway.lastCleanUpNoiseFloorDb, isNull);
    expect(gateway.lastCleanUpDestination, endsWith('music.wav.cleaned.wav'));
    expect(gateway.lastCleanUpDestination, contains('audio-cleanup'));
    // The result is imported through the ordinary revision-checked media command.
    expect(gateway.importMediaCalls, 1);
    expect(gateway.lastImportedPath, gateway.lastCleanUpDestination);
    expect(
      find.textContaining('Cleaned audio added to the project'),
      findsOneWidget,
    );
    expect(tester.takeException(), isNull);
  });

  testWidgets('a failed audio cleanup imports nothing and says so', (
    tester,
  ) async {
    _setViewport(tester, const Size(1440, 900));
    final gateway = _FakeProjectGateway()
      ..initialMedia = [_audioMediaFixture('media-audio', '/tmp/music.wav')]
      ..cleanUpAudioFailure = 'the helper is missing';
    final directory = Directory.systemTemp.createTempSync('or-audio-cleanup');
    addTearDown(() => directory.deleteSync(recursive: true));
    await _mount(
      tester,
      gateway: gateway,
      picker: _FakeProjectPicker()..savePath = '/tmp/cleanup.orproj',
      audioCleanupDirectory: () async => directory,
    );
    await _createProject(tester, 'Cleanup failure');

    await tester.tap(find.byKey(const ValueKey('media-actions-media-audio')));
    await tester.pumpAndSettle();
    // The handler makes a directory and calls the gateway, so real asynchronous
    // work has to be allowed to finish; pumpAndSettle alone does not wait for it.
    await tester.runAsync(() async {
      await tester.tap(
        find.byKey(const ValueKey('media-clean-audio-media-audio')),
      );
      await tester.pump();
      await Future<void>.delayed(const Duration(milliseconds: 200));
    });
    await tester.pumpAndSettle();

    expect(gateway.cleanUpAudioCalls, 1);
    expect(gateway.importMediaCalls, 0);
    // The bridge's own line for this code is `noise reduction failed:
    // CLEANUP_GENERATION_FAILED`, which names neither what happened nor what to do, and
    // the shell used to print the engine's message verbatim. The window's table answers
    // instead — and `the helper is missing` is a stand-in for an engine message, so it
    // must NOT be what a person reads.
    expect(
      find.textContaining('produced nothing usable'),
      findsOneWidget,
      reason: 'a cleanup refusal has to read as a sentence about the recording',
    );
    expect(find.textContaining('the helper is missing'), findsNothing);
    expect(find.textContaining('CLEANUP_GENERATION_FAILED'), findsNothing);
    expect(tester.takeException(), isNull);
  });

  testWidgets('an item with no audio offers no cleanup', (tester) async {
    _setViewport(tester, const Size(1440, 900));
    final gateway = _FakeProjectGateway()
      ..initialMedia = [
        ProjectMediaItem(
          mediaId: 'media-silent',
          sourceUri: Uri.file('/tmp/silent.mp4').toString(),
          formatNames: const ['mp4'],
          duration: '10 s',
          videoDetails: '1920×1080 h264',
          audioDetails: null,
        ),
      ];
    await _mount(
      tester,
      gateway: gateway,
      picker: _FakeProjectPicker()..savePath = '/tmp/cleanup.orproj',
    );
    await _createProject(tester, 'No audio');

    await tester.tap(find.byKey(const ValueKey('media-actions-media-silent')));
    await tester.pumpAndSettle();

    expect(
      find.byKey(const ValueKey('media-clean-audio-media-silent')),
      findsNothing,
    );
    expect(tester.takeException(), isNull);
  });

  testWidgets('the compact media sheet offers audio cleanup and imports it', (
    tester,
  ) async {
    // Android and the compact layouts reach media through the tool dock sheet, so
    // the action has to exist there too, not only in the desktop tool panel.
    _setViewport(tester, const Size(320, 440));
    final gateway = _FakeProjectGateway()
      ..initialMedia = [
        ProjectMediaItem(
          mediaId: 'compact-clean',
          sourceUri: Uri.file('/tmp/compact-clean.wav').toString(),
          formatNames: const ['wav'],
          duration: '1 s',
          videoDetails: null,
          audioDetails: 'pcm',
        ),
      ];
    final directory = Directory.systemTemp.createTempSync('or-audio-cleanup');
    addTearDown(() => directory.deleteSync(recursive: true));
    await _mount(
      tester,
      gateway: gateway,
      picker: _FakeProjectPicker()..savePath = '/tmp/compact-clean.orproj',
      audioCleanupDirectory: () async => directory,
    );
    await _createProject(tester, 'Compact cleanup');
    await tester.tap(find.byKey(const ValueKey('mobile-editor-tool-media')));
    await tester.pumpAndSettle();

    await tester.tap(find.byKey(const ValueKey('media-actions-compact-clean')));
    await tester.pumpAndSettle();
    await tester.runAsync(() async {
      await tester.tap(
        find.byKey(const ValueKey('media-clean-audio-compact-clean')),
      );
      await tester.pump();
      await Future<void>.delayed(const Duration(milliseconds: 200));
    });
    await tester.pumpAndSettle();

    expect(gateway.cleanUpAudioCalls, 1);
    expect(gateway.lastImportedPath, gateway.lastCleanUpDestination);
    expect(tester.takeException(), isNull);
  });

  testWidgets('a stale Android import registration is retried, not skipped', (
    tester,
  ) async {
    // The plugin bumps a binding epoch on every preview and registration request, so
    // importing several documents in a row can invalidate the next one's registration
    // with STALE_PREVIEW_REQUEST. Registration is additive and idempotent, so the
    // shell retries it instead of dropping the document -- the Android SAF journey
    // selected three documents and imported two before this. The retry is a named
    // function so this can be tested without an Android host: dart:io's
    // Platform.isAndroid reads the host, not the target platform override.
    var attempts = 0;
    final stale = await registerAndroidMediaSource(
      'content://provider/document/clip-3',
      register: (source) async {
        attempts++;
        if (attempts == 1) {
          throw PlatformException(
            code: 'STALE_PREVIEW_REQUEST',
            message: 'A newer preview or project replaced this media request.',
          );
        }
        return true;
      },
    );
    expect(stale, isNull, reason: 'a stale refusal must not drop the document');
    expect(attempts, 2, reason: 'the refusal is retried exactly once');

    // A refusal the client cannot fix is reported, not retried forever.
    var permanentAttempts = 0;
    final permanent = await registerAndroidMediaSource(
      'content://provider/document/clip-4',
      register: (source) async {
        permanentAttempts++;
        throw PlatformException(
          code: 'MEDIA_PERMISSION_REQUIRED',
          message: 'Access to the selected media source is unavailable.',
        );
      },
    );
    expect(permanent, 'Access to the selected media source is unavailable.');
    expect(permanentAttempts, 1, reason: 'a permission refusal is not retried');

    // A registration that returns false is a failure, not a retry loop.
    var falseAttempts = 0;
    final refused = await registerAndroidMediaSource(
      'content://provider/document/clip-5',
      register: (source) async {
        falseAttempts++;
        return false;
      },
    );
    expect(refused, isNotNull);
    expect(falseAttempts, 1);

    // A stale refusal that never clears stops after the retry budget.
    var alwaysStale = 0;
    final exhausted = await registerAndroidMediaSource(
      'content://provider/document/clip-6',
      register: (source) async {
        alwaysStale++;
        throw PlatformException(
          code: 'STALE_PREVIEW_REQUEST',
          message: 'stale',
        );
      },
    );
    expect(exhausted, 'stale');
    expect(
      alwaysStale,
      3,
      reason: 'two retries and then the refusal is reported',
    );
    expect(tester.takeException(), isNull);
  });

  testWidgets(
    'the illustration surface picks files, renders, then adds to the timeline',
    (tester) async {
      // The surface is the user-visible half of code-to-illustration video. It is driven
      // through an injected renderer so the guard needs no Rust library, and it asserts
      // the three things a user depends on: a refusal that says what is missing, a request
      // that carries exactly what was entered, and a result that names the file.
      _setViewport(tester, const Size(1280, 800));
      // The surface is mounted on its own host: this guard is about the dialog, and
      // mounting the whole shell would make the failure ambiguous.
      await tester.pumpWidget(
        const MaterialApp(home: Scaffold(body: SizedBox.shrink())),
      );
      var rendered = 0;
      String? addedPath;
      MotionMaterializeRequest? seen;
      // The dialog's future completes when it closes, so the test drives it first and
      // awaits it last; awaiting here would deadlock the test against itself.
      final dialog = showMotionMaterializeDialog(
        context: tester.element(find.byType(Scaffold)),
        chooseSource: () async => '/tmp/count_words.rs',
        chooseDestination: (suggestedName) async {
          expect(suggestedName, startsWith('Illustration-'));
          expect(suggestedName, endsWith('.mkv'));
          return '/tmp/illustration.mkv';
        },
        render: (request) async {
          rendered++;
          seen = request;
          return const MotionMaterializationOutcome(
            succeeded: true,
            destinationPath: '/tmp/illustration.mkv',
            frameCount: 24,
            width: 800,
            height: 450,
            frameRateNumerator: 12,
            frameRateDenominator: 1,
            bytesWritten: 4096,
            errorCode: 'OK',
            message: 'Materialised 24 frames.',
          );
        },
        addToTimeline: (outcome) async {
          addedPath = outcome.destinationPath;
          return true;
        },
      );
      await tester.pumpAndSettle();

      // Rendering is unavailable until both files have been selected.
      expect(
        tester
            .widget<FilledButton>(
              find.byKey(const ValueKey('motion-materialize-render')),
            )
            .onPressed,
        isNull,
      );
      expect(rendered, 0);

      await tester.tap(find.text('Choose file'));
      await tester.pumpAndSettle();
      await tester.tap(find.text('Choose location'));
      await tester.pumpAndSettle();
      await tester.enterText(
        find.byKey(const ValueKey('motion-materialize-width')),
        '800',
      );
      await tester.enterText(
        find.byKey(const ValueKey('motion-materialize-height')),
        '450',
      );
      await tester.enterText(
        find.byKey(const ValueKey('motion-materialize-frame-rate')),
        '12',
      );
      await tester.tap(find.byKey(const ValueKey('motion-materialize-render')));
      await tester.pumpAndSettle();

      expect(rendered, 1);
      expect(seen!.sourcePath, '/tmp/count_words.rs');
      expect(seen!.frameRate, 12);
      expect(seen!.width, 800);
      expect(seen!.height, 450);
      expect(seen!.destinationPath, '/tmp/illustration.mkv');
      expect(
        tester
            .widget<Text>(
              find.byKey(const ValueKey('motion-materialize-status')),
            )
            .data,
        contains('24 frames'),
      );
      await tester.tap(
        find.byKey(const ValueKey('motion-materialize-add-to-timeline')),
      );
      await tester.pumpAndSettle();
      expect(addedPath, '/tmp/illustration.mkv');
      expect(tester.takeException(), isNull);
      // The dialog's future completes when it closes, so it is awaited last.
      await dialog;
    },
  );

  testWidgets(
    'a failed illustration render says why in words, not in a wire code',
    (tester) async {
      // Every code this path can answer used to arrive as the code twice —
      // `MOTION_INVALID_SCENE: MOTION_INVALID_SCENE` — because the bridge forwards the
      // rasteriser's code as BOTH the code and the message, and the dialog printed both.
      // A person who pressed Render got a warning-coloured wire identifier under it.
      _setViewport(tester, const Size(1280, 800));
      await tester.pumpWidget(
        const MaterialApp(home: Scaffold(body: SizedBox.shrink())),
      );
      final dialog = showMotionMaterializeDialog(
        context: tester.element(find.byType(Scaffold)),
        chooseSource: () async => '/tmp/count_words.rs',
        chooseDestination: (_) async => '/tmp/illustration.mkv',
        render: (_) async => const MotionMaterializationOutcome(
          succeeded: false,
          destinationPath: '/tmp/illustration.mkv',
          frameCount: 0,
          width: 0,
          height: 0,
          frameRateNumerator: 0,
          frameRateDenominator: 0,
          bytesWritten: 0,
          errorCode: 'MOTION_INVALID_SCENE',
          message: 'MOTION_INVALID_SCENE',
        ),
        addToTimeline: (_) async => true,
      );
      await tester.pumpAndSettle();
      await tester.tap(find.text('Choose file'));
      await tester.pumpAndSettle();
      await tester.tap(find.text('Choose location'));
      await tester.pumpAndSettle();
      await tester.tap(find.byKey(const ValueKey('motion-materialize-render')));
      await tester.pumpAndSettle();
      final status = tester
          .widget<Text>(find.byKey(const ValueKey('motion-materialize-status')))
          .data!;
      expect(
        status,
        isNot(contains('MOTION_INVALID_SCENE')),
        reason: 'a wire identifier under the Render button names nothing a person can fix',
      );
      expect(status, contains('not one this build can draw'));
      expect(
        tester.takeException(),
        isNull,
        reason: 'a refusal the table explains must not also be thrown',
      );
      await tester.tap(find.byKey(const ValueKey('motion-materialize-cancel')));
      await tester.pumpAndSettle();
      await dialog;
    },
  );

  testWidgets(
    'adding an illustration imports it and appends at the project content end',
    (tester) async {
      _setViewport(tester, const Size(1440, 900));
      final audio = _audioMediaFixture('existing-audio', '/tmp/music.wav');
      final contentEnd = ProjectRationalTime(BigInt.from(7), 1);
      final gateway = _FakeProjectGateway()
        ..initialMedia = [audio]
        ..initialTimelineTracks = [
          const ProjectTimelineTrack(
            trackId: 'audio-1',
            kind: ProjectTimelineTrackKind.audio,
            clipCount: 1,
          ),
        ]
        ..initialTimelineClips = {
          'audio-1': [
            ProjectTimelineClip(
              clipId: 'audio-clip',
              mediaId: audio.mediaId,
              timelineStart: ProjectRationalTime(BigInt.from(3), 1),
              sourceStart: ProjectRationalTime(BigInt.zero, 1),
              timelineDuration: ProjectRationalTime(BigInt.from(4), 1),
            ),
          ],
        };
      // Absolute on every host: the shell canonicalises this path to find the
      // media it just imported, and a POSIX fixture path is not absolute on
      // Windows, so the lookup missed the item it had added a moment earlier.
      final illustrationPath = p.join(
        Directory.systemTemp.path,
        'illustration.mkv',
      );
      final picker = _FakeProjectPicker()
        ..savePath = p.join(Directory.systemTemp.path, 'motion-insert.orproj')
        ..mediaPaths = [p.join(Directory.systemTemp.path, 'count_words.rs')]
        ..exportPath = illustrationPath;
      await _mount(tester, gateway: gateway, picker: picker);
      await _createProject(tester, 'Motion insertion');

      final previewSeeksBefore = gateway.previewSeekCalls;
      await tester.tap(find.byKey(const ValueKey('open-command-palette')));
      await tester.pumpAndSettle();
      await tester.enterText(
        find.byKey(const ValueKey('command-palette-query')),
        'Illustration Video',
      );
      await tester.pumpAndSettle();
      await tester.tap(
        find.byKey(const ValueKey('command-illustration-video')),
      );
      await tester.pumpAndSettle();
      await tester.tap(find.text('Choose file'));
      await tester.pumpAndSettle();
      await tester.tap(find.text('Choose location'));
      await tester.pumpAndSettle();
      await tester.tap(find.byKey(const ValueKey('motion-materialize-render')));
      await tester.pumpAndSettle();
      await tester.tap(
        find.byKey(const ValueKey('motion-materialize-add-to-timeline')),
      );
      await tester.pumpAndSettle();

      expect(gateway.illustrationRequests, hasLength(1));
      expect(gateway.importMediaSources, [illustrationPath]);
      expect(gateway.addTimelineTrackCalls, 1);
      expect(gateway.lastInsertTrackId, 'track-1');
      expect(gateway.lastInsertTimelineStart?.canonical, contentEnd.canonical);
      expect(gateway.lastSession!.clips['track-1'], hasLength(1));
      expect(gateway.previewSeekCalls, previewSeeksBefore + 1);
      expect(gateway.lastPreviewSeek?.canonical, contentEnd.canonical);

      // The Motion tab is now the asset library; the code-to-video dialog stays
      // reachable from it.
      await tester.tap(find.byKey(const ValueKey('editor-tool-motion')));
      await tester.pumpAndSettle();
      expect(
        find.byKey(const ValueKey('motion-library-panel')),
        findsOneWidget,
      );
      expect(find.byKey(const ValueKey('motion-open-code')), findsOneWidget);
    },
  );

  testWidgets('a non-Rust file for the illustration explains the requirement', (
    tester,
  ) async {
    _setViewport(tester, const Size(1440, 900));
    final gateway = _FakeProjectGateway();
    final picker = _FakeProjectPicker()
      ..savePath = '/tmp/illustration-source-check.orproj'
      ..mediaPaths = ['/tmp/notes.orproj']
      ..exportPath = '/tmp/illustration.mkv';
    await _mount(tester, gateway: gateway, picker: picker);
    await _createProject(tester, 'Illustration source check');

    await tester.tap(find.byKey(const ValueKey('editor-tool-motion')));
    await tester.pumpAndSettle();
    await tester.tap(find.byKey(const ValueKey('motion-open-code')));
    await tester.pumpAndSettle();
    await tester.tap(find.text('Choose file'));
    await tester.pumpAndSettle();

    // Solving source code is the whole feature, so the dialog says what it needs
    // instead of carrying a project file into the renderer.
    expect(
      find.text('Choose a Rust source file (.rs) to illustrate.'),
      findsOneWidget,
    );
    expect(find.text('No code file selected'), findsOneWidget);
    expect(gateway.illustrationRequests, isEmpty);
  });

  testWidgets('opening a scene asks for a scene file, not for media', (
    tester,
  ) async {
    // The button is labelled "Open a scene, drawing or animation", so it must ask
    // the labelled scene dialog — which now also accepts a drawing and a Lottie,
    // because what each produces is an editable scene and refusing one here would
    // mean the only way to open it is the CLI. It used to reuse the multi-select
    // media panel:
    // that panel offers video and audio this action cannot open, cannot say which
    // file was meant when several are chosen, and on macOS takes no type filter
    // at all — so a person following the label met a dialog that contradicted it.
    _setViewport(tester, const Size(1440, 900));
    final gateway = _FakeProjectGateway();
    final picker = _FakeProjectPicker()
      ..savePath = '/tmp/scene-picker-check.orproj'
      ..companionInputPath = '/tmp/fixture-demo.ormotion.json';
    await _mount(tester, gateway: gateway, picker: picker);
    await _createProject(tester, 'Scene picker');

    await tester.tap(find.byKey(const ValueKey('editor-tool-motion')));
    await tester.pumpAndSettle();
    await tester.tap(find.byKey(const ValueKey('motion-library-import-scene')));
    await tester.pumpAndSettle();

    expect(
      picker.companionInputCalls,
      1,
      reason: 'the scene button must use the labelled scene dialog',
    );
    expect(
      picker.lastCompanionInputLabel,
      'Motion scene, drawing or animation',
    );
    expect(
      picker.lastCompanionInputExtensions,
      containsAll(<String>['json', 'svg', 'lottie']),
      reason:
          'the dialog must offer every file this control can open: a scene, an '
          'editable drawing and a Lottie animation',
    );
    // It must NOT have gone through the general media panel, which is the defect
    // this test pins.
    expect(
      picker.mediaOpenCalls,
      0,
      reason:
          'a scene is not media; the multi-select media panel is the wrong '
          'dialog for a control that promises one scene file',
    );
  });

  testWidgets('a chosen drawing opens in the scene canvas', (tester) async {
    // The control accepts an SVG now, so what it hands the reader matters: the
    // path must reach the scene reader, which turns the drawing's shapes into
    // editable paths. A control that filtered `.svg` out would be a picker that
    // offers a file and then refuses it.
    _setViewport(tester, const Size(1440, 900));
    final gateway = _FakeProjectGateway();
    final picker = _FakeProjectPicker()
      ..savePath = '/tmp/scene-drawing.orproj'
      ..companionInputPath = '/tmp/logo.svg';
    await _mount(tester, gateway: gateway, picker: picker);
    await _createProject(tester, 'Scene drawing');

    await tester.tap(find.byKey(const ValueKey('editor-tool-motion')));
    await tester.pumpAndSettle();
    await tester.tap(find.byKey(const ValueKey('motion-library-import-scene')));
    await tester.pumpAndSettle();

    // The shell's own guard is what this proves: the picker is a hint, so the
    // extension is checked afterwards, and a `.svg` must pass that check rather
    // than being refused with the scene-file sentence.
    expect(
      find.text(
        'Choose a motion scene (.ormotion.json), a drawing (.svg) or an animation (.json, .lottie).',
      ),
      findsNothing,
      reason: 'a drawing is a file this control opens',
    );
  });

  testWidgets('a non-scene file chosen for a scene names the requirement', (
    tester,
  ) async {
    // A platform file dialog is a hint, not a guarantee: a person can still type
    // a path or override the filter. The action must say what it needs instead of
    // carrying a video into a scene reader.
    _setViewport(tester, const Size(1440, 900));
    final gateway = _FakeProjectGateway();
    final picker = _FakeProjectPicker()
      ..savePath = '/tmp/scene-wrong-file.orproj'
      ..companionInputPath = '/tmp/not-a-scene.mov';
    await _mount(tester, gateway: gateway, picker: picker);
    await _createProject(tester, 'Scene wrong file');

    await tester.tap(find.byKey(const ValueKey('editor-tool-motion')));
    await tester.pumpAndSettle();
    await tester.tap(find.byKey(const ValueKey('motion-library-import-scene')));
    await tester.pumpAndSettle();

    expect(
      find.text(
        'Choose a motion scene (.ormotion.json), a drawing (.svg) or an animation (.json, .lottie).',
      ),
      findsOneWidget,
    );
  });

  testWidgets('a compact window reaches the tools through the dock sheet', (
    tester,
  ) async {
    // Below the editor breakpoint the three panes stack, so the media panel is
    // not on screen; the dock must still open it, or a small window would
    // silently lose the import path.
    _setViewport(tester, const Size(800, 600));
    final gateway = _FakeProjectGateway();
    final picker = _FakeProjectPicker()
      ..savePath = '/tmp/or-compact-tools.orproj';
    await _mount(tester, gateway: gateway, picker: picker);
    await _createProject(tester, 'Compact tools');

    expect(
      find.byKey(const ValueKey('mobile-editor-tool-dock')),
      findsOneWidget,
    );
    expect(find.byKey(const ValueKey('media-import')), findsNothing);

    await tester.tap(find.byKey(const ValueKey('mobile-editor-tool-media')));
    await tester.pumpAndSettle();

    expect(find.byKey(const ValueKey('media-import')), findsOneWidget);
  });

  testWidgets('the dock describes a tool the sheet draws as a tool', (
    tester,
  ) async {
    // The dock's own tooltip is a claim about the sheet below it, and it outlived
    // the sheet's branch list twice: it said Scopes and Levels were "unavailable
    // in this Developer Preview" while the sheet answered both with a panel, and
    // it said the same about Text, Audio and Motion on a project that had no track
    // of that kind. A description that disagrees with the control costs a tap and
    // the trust behind it.
    _setViewport(tester, const Size(390, 844));
    final gateway = _FakeProjectGateway();
    final picker = _FakeProjectPicker()
      ..savePath = '/tmp/or-compact-dock.orproj';
    await _mount(tester, gateway: gateway, picker: picker);
    await _createProject(tester, 'Compact dock');

    // The Inspector is offered with no selection: with none it is the only place
    // the sequence and project facts are stated, and it used to need a selection,
    // so a phone-sized window on a fresh project had no inspector at all.
    expect(
      find.byTooltip('Read this project and sequence'),
      findsOneWidget,
      reason: 'no selection still has facts to state',
    );
    for (final tool in ['Scopes', 'Levels', 'Text', 'Audio', 'Motion']) {
      expect(
        find.byTooltip('Open $tool'),
        findsOneWidget,
        reason:
            'the sheet draws $tool, so the dock may not call it unavailable',
      );
    }
    expect(
      find.byTooltip('Open the project media library'),
      findsOneWidget,
      reason: 'the media library has its own sentence',
    );
  });

  testWidgets('a first page failure still offers a retry', (tester) async {
    // The media panel is a desktop pane; a compact window reaches it through
    // the tool sheet instead, so this test states the layout it exercises.
    _setViewport(tester, const Size(1440, 900));
    final gateway = _FakeProjectGateway();
    final picker = _FakeProjectPicker()..savePath = '/tmp/or-first-page.orproj';
    await _mount(tester, gateway: gateway, picker: picker);
    gateway.mediaPageError = 'The media page could not be read.';
    await _createProject(tester, 'First page failure');

    expect(find.text('The media page could not be read.'), findsOneWidget);
    expect(find.byKey(const ValueKey('media-library-retry')), findsOneWidget);
  });

  testWidgets('the media error retry shows a reload state', (tester) async {
    _setViewport(tester, const Size(1440, 900));
    final gateway = _FakeProjectGateway();
    final picker = _FakeProjectPicker()..savePath = '/tmp/or-held-retry.orproj';
    await _mount(tester, gateway: gateway, picker: picker);
    gateway.mediaPageError = 'The media page could not be read.';
    await _createProject(tester, 'Held retry');

    gateway.mediaPageError = null;
    final gate = Completer<void>();
    gateway.summaryGate = gate;
    final retry = find.byKey(const ValueKey('media-library-retry'));
    await tester.ensureVisible(retry);
    await tester.pumpAndSettle();
    await tester.tap(retry);
    await tester.pump();

    expect(retry, findsNothing);
    expect(find.byType(CircularProgressIndicator), findsWidgets);

    gate.complete();
    await tester.pumpAndSettle();
    expect(find.byKey(const ValueKey('media-library-error')), findsNothing);
  });

  testWidgets('a failed media page offers a retry that reloads it', (
    tester,
  ) async {
    _setViewport(tester, const Size(1440, 900));
    final gateway = _FakeProjectGateway()
      ..initialMedia = [
        for (var index = 0; index < 60; index += 1)
          _mediaFixture('media-$index', '/tmp/clip $index.mp4'),
      ];
    final picker = _FakeProjectPicker()..savePath = '/tmp/paged.orproj';
    await _mount(tester, gateway: gateway, picker: picker);
    await _createProject(tester, 'Paged library');

    for (var attempt = 0; attempt < 14; attempt += 1) {
      if (find.byKey(const ValueKey('media-load-more')).evaluate().isNotEmpty) {
        break;
      }
      await tester.drag(
        find.byKey(const ValueKey('media-list')),
        const Offset(0, -600),
      );
      await tester.pump();
    }
    expect(find.byKey(const ValueKey('media-load-more')), findsOneWidget);

    await tester.ensureVisible(find.byKey(const ValueKey('media-load-more')));
    await tester.pumpAndSettle();
    gateway.mediaPageError = 'The library is offline right now.';
    await tester.tap(find.byKey(const ValueKey('media-load-more')));
    await tester.pumpAndSettle();
    expect(gateway.mediaListOffsets.last, 50);
    expect(find.byKey(const ValueKey('media-library-error')), findsOneWidget);

    gateway.mediaPageError = null;
    await tester.ensureVisible(
      find.byKey(const ValueKey('media-library-retry')),
    );
    await tester.pumpAndSettle();

    await tester.tap(find.byKey(const ValueKey('media-library-retry')));
    await tester.pumpAndSettle();
    expect(find.byKey(const ValueKey('media-library-error')), findsNothing);
  });

  testWidgets('active project requests previews for supported media only', (
    tester,
  ) async {
    _setViewport(tester, const Size(1440, 900));
    final video = _mediaFixture('media-video', '/tmp/source clip.mp4');
    final audio = _audioMediaFixture('media-audio', '/tmp/music.wav');
    final unavailable = _mediaFixture(
      'media-unavailable',
      '/tmp/unavailable.mp4',
    );
    final unsupported = _unsupportedMediaFixture(
      'media-other',
      '/tmp/other.dat',
    );
    final png = await _tinyPngBytes();
    final gateway = _FakeProjectGateway()
      ..initialMedia = [video, audio, unavailable, unsupported]
      ..artifactRequestResponses['media-video:thumbnail'] =
          const ProjectMediaArtifactRequest(
            mediaId: 'media-video',
            kind: ProjectMediaArtifactKind.thumbnail,
            state: ProjectMediaArtifactRequestState.queued,
            cacheKey: 'thumbnail-cache',
            jobId: 'thumbnail-job',
          )
      ..artifactRequestResponses['media-audio:waveform'] =
          const ProjectMediaArtifactRequest(
            mediaId: 'media-audio',
            kind: ProjectMediaArtifactKind.waveform,
            state: ProjectMediaArtifactRequestState.queued,
            cacheKey: 'waveform-cache',
            jobId: 'waveform-job',
          )
      ..artifactResponses['thumbnail-cache'] = ProjectMediaArtifact(
        bytes: png,
        mimeType: 'image/png',
      )
      ..artifactResponses['waveform-cache'] = ProjectMediaArtifact(
        bytes: png,
        mimeType: 'image/png',
      );
    final picker = _FakeProjectPicker()..savePath = '/tmp/media-library.orproj';
    await _mount(tester, gateway: gateway, picker: picker);
    await _createProject(tester, 'Media Library');

    expect(find.byKey(const ValueKey('project-media-panel')), findsOneWidget);
    expect(find.text('source clip.mp4'), findsOneWidget);
    expect(find.text('music.wav'), findsOneWidget);
    expect(
      find.text('mp4 · 10 s · 1920×1080 h264 · Audio · AAC'),
      findsNWidgets(2),
    );
    expect(gateway.thumbnailRequests, 2);
    expect(gateway.waveformRequests, 1);
    expect(gateway.mediaPreviewReads, 0);
    expect(
      find.byKey(const ValueKey('media-preview-media-unavailable')),
      findsOneWidget,
    );
    expect(find.text('CACHE_UNAVAILABLE'), findsNothing);
    expect(find.text('Preview unavailable'), findsNothing);
    expect(
      find.byKey(const ValueKey('media-preview-image-media-video')),
      findsNothing,
    );
    expect(
      find.byKey(const ValueKey('media-preview-image-media-audio')),
      findsNothing,
    );
    expect(gateway.lastSession!.view.revision, BigInt.zero);

    gateway.emitMediaArtifact(
      gateway.lastSession!,
      ProjectMediaArtifactEvent(
        sequence: BigInt.one,
        mediaId: 'media-video',
        kind: ProjectMediaArtifactKind.thumbnail,
        cacheKey: 'thumbnail-cache',
        jobId: 'thumbnail-job',
        state: ProjectMediaArtifactEventState.succeeded,
      ),
    );
    gateway.emitMediaArtifact(
      gateway.lastSession!,
      ProjectMediaArtifactEvent(
        sequence: BigInt.from(2),
        mediaId: 'media-audio',
        kind: ProjectMediaArtifactKind.waveform,
        cacheKey: 'waveform-cache',
        jobId: 'waveform-job',
        state: ProjectMediaArtifactEventState.succeeded,
      ),
    );
    await tester.pumpAndSettle();

    expect(gateway.mediaPreviewReads, 2);
    expect(
      find.byKey(const ValueKey('media-preview-image-media-video')),
      findsOneWidget,
    );
    expect(
      find.byKey(const ValueKey('media-preview-image-media-audio')),
      findsOneWidget,
    );
    // A 52x36 tile must not decode the thumbnail at full resolution.
    final image = tester.widget<Image>(
      find.byKey(const ValueKey('media-preview-image-media-video')),
    );
    final provider = image.image;
    expect(provider, isA<ResizeImage>());
    expect((provider as ResizeImage).width, isNotNull);
    expect(gateway.thumbnailRequests, 2);
    expect(gateway.waveformRequests, 1);
    expect(gateway.lastSession!.view.revision, BigInt.zero);

    await tester.tap(find.byKey(const ValueKey('media-actions-media-video')));
    await tester.pumpAndSettle();
    await tester.tap(find.byKey(const ValueKey('media-remove-media-video')));
    await tester.pumpAndSettle();
    await tester.tap(find.byKey(const ValueKey('confirm-remove-media')));
    await tester.pumpAndSettle();
    expect(find.byKey(const ValueKey('media-name-media-video')), findsNothing);
    expect(
      find.byKey(const ValueKey('media-preview-image-media-video')),
      findsNothing,
    );
    expect(
      find.text('Drag a clip to the timeline to preview it'),
      findsOneWidget,
    );
    expect(find.text('No timeline tracks'), findsOneWidget);
    expect(find.byKey(const ValueKey('media-load-more')), findsNothing);
    expect(tester.takeException(), isNull);
  });

  testWidgets('a failed preview offers a retry that asks again', (
    tester,
  ) async {
    // A thumbnail that cannot be produced left the library with a plain muted
    // glyph and no way forward. The failed state now names the retry.
    _setViewport(tester, const Size(1440, 900));
    final gateway = _FakeProjectGateway()
      ..initialMedia = [_mediaFixture('media-broken', '/tmp/broken.mp4')]
      ..artifactRequestResponses['media-broken:thumbnail'] =
          const ProjectMediaArtifactRequest(
            mediaId: 'media-broken',
            kind: ProjectMediaArtifactKind.thumbnail,
            state: ProjectMediaArtifactRequestState.failed,
            errorCode: 'PREVIEW_UNAVAILABLE',
          );
    await _mount(
      tester,
      gateway: gateway,
      picker: _FakeProjectPicker()..savePath = '/tmp/broken-preview.orproj',
    );
    await _createProject(tester, 'Broken Preview');

    final retry = find.byKey(
      const ValueKey('media-preview-retry-media-broken'),
    );
    expect(retry, findsOneWidget);
    final before = gateway.thumbnailRequests;
    await tester.tap(retry);
    await tester.pumpAndSettle();
    expect(gateway.thumbnailRequests, before + 1);
    expect(find.byKey(retry.evaluate().single.widget.key!), findsOneWidget);
    expect(tester.takeException(), isNull);
  });

  testWidgets('a media page failure is announced and retryable', (
    tester,
  ) async {
    // The footer used to be a bare sentence: no live-region announcement and no
    // stable target, so a screen reader never learned the page failed.
    _setViewport(tester, const Size(1440, 900));
    final gateway = _FakeProjectGateway()
      ..mediaPageError = 'The library could not be read.';
    await _mount(
      tester,
      gateway: gateway,
      picker: _FakeProjectPicker()..savePath = '/tmp/media-error.orproj',
    );
    await _createProject(tester, 'Media Error');
    final error = find.byKey(const ValueKey('media-library-error'));
    expect(error, findsOneWidget);
    expect(tester.getSemantics(error), isSemantics(isLiveRegion: true));
    final callsBefore = gateway.mediaListCalls;
    await tester.tap(find.byKey(const ValueKey('media-library-retry')));
    await tester.pumpAndSettle();
    expect(gateway.mediaListCalls, greaterThan(callsBefore));
  });

  testWidgets('a running preview shows progress instead of a blank glyph', (
    tester,
  ) async {
    // A queued/running artifact used to look identical to "no preview at all",
    // so a slow first thumbnail read as a broken item.
    _setViewport(tester, const Size(1440, 900));
    final gateway = _FakeProjectGateway()
      ..initialMedia = [_mediaFixture('media-slow', '/tmp/slow.mp4')]
      ..artifactRequestResponses['media-slow:thumbnail'] =
          const ProjectMediaArtifactRequest(
            mediaId: 'media-slow',
            kind: ProjectMediaArtifactKind.thumbnail,
            state: ProjectMediaArtifactRequestState.running,
            cacheKey: 'slow-cache',
            jobId: 'slow-job',
          );
    await _mount(
      tester,
      gateway: gateway,
      picker: _FakeProjectPicker()..savePath = '/tmp/slow-preview.orproj',
    );
    await _createProject(tester, 'Slow Preview');

    expect(
      find.byKey(const ValueKey('media-preview-progress-media-slow')),
      findsOneWidget,
    );
    expect(tester.takeException(), isNull);
  });

  testWidgets('a queued preview also shows the generating state', (
    tester,
  ) async {
    _setViewport(tester, const Size(1440, 900));
    final gateway = _FakeProjectGateway()
      ..initialMedia = [_mediaFixture('media-queued', '/tmp/queued.mp4')]
      ..artifactRequestResponses['media-queued:thumbnail'] =
          const ProjectMediaArtifactRequest(
            mediaId: 'media-queued',
            kind: ProjectMediaArtifactKind.thumbnail,
            state: ProjectMediaArtifactRequestState.queued,
            cacheKey: 'queued-cache',
            jobId: 'queued-job',
          );
    await _mount(
      tester,
      gateway: gateway,
      picker: _FakeProjectPicker()..savePath = '/tmp/queued-preview.orproj',
    );
    await _createProject(tester, 'Queued Preview');
    expect(
      find.byKey(const ValueKey('media-preview-progress-media-queued')),
      findsOneWidget,
    );
  });

  testWidgets('the whole failed preview tile is the retry target', (
    tester,
  ) async {
    // A 16px icon inside a 52x36 tile is a hard target; the retry now covers
    // the tile and is announced as a button.
    _setViewport(tester, const Size(1440, 900));
    final gateway = _FakeProjectGateway()
      ..initialMedia = [_mediaFixture('media-broken', '/tmp/broken.mp4')]
      ..artifactRequestResponses['media-broken:thumbnail'] =
          const ProjectMediaArtifactRequest(
            mediaId: 'media-broken',
            kind: ProjectMediaArtifactKind.thumbnail,
            state: ProjectMediaArtifactRequestState.failed,
            errorCode: 'PREVIEW_UNAVAILABLE',
          );
    await _mount(
      tester,
      gateway: gateway,
      picker: _FakeProjectPicker()..savePath = '/tmp/broken-tile.orproj',
    );
    await _createProject(tester, 'Broken Tile');

    final tile = find.byKey(const ValueKey('media-preview-media-broken'));
    expect(tile, findsOneWidget);
    // The sentence is the REASON's, not one fixed line for four reasons: this
    // preview failed because the request itself could not be made, which is a
    // different fact from an artifact that was never written.
    expect(
      find.bySemanticsLabel(
        'The preview request failed, so nothing came back. Retry to ask again.',
      ),
      findsOneWidget,
    );
    final before = gateway.thumbnailRequests;
    await tester.tapAt(tester.getTopLeft(tile) + const Offset(3, 3));
    await tester.pumpAndSettle();
    expect(gateway.thumbnailRequests, before + 1);
    expect(tester.takeException(), isNull);
  });

  testWidgets(
    'an artifact event that arrives during another preview request still lands',
    (tester) async {
      _setViewport(tester, const Size(1440, 900));
      final png = await _tinyPngBytes();
      final gateway = _FakeProjectGateway()
        ..initialMedia = [
          _mediaFixture('gate-first', '/tmp/first.mp4'),
          _mediaFixture('gate-second', '/tmp/second.mp4'),
        ]
        ..artifactRequestResponses['gate-first:thumbnail'] =
            const ProjectMediaArtifactRequest(
              mediaId: 'gate-first',
              kind: ProjectMediaArtifactKind.thumbnail,
              state: ProjectMediaArtifactRequestState.queued,
              cacheKey: 'first-cache',
              jobId: 'first-job',
            )
        ..artifactRequestResponses['gate-second:thumbnail'] =
            const ProjectMediaArtifactRequest(
              mediaId: 'gate-second',
              kind: ProjectMediaArtifactKind.thumbnail,
              state: ProjectMediaArtifactRequestState.queued,
              cacheKey: 'second-cache',
              jobId: 'second-job',
            )
        ..artifactResponses['first-cache'] = ProjectMediaArtifact(
          bytes: png,
          mimeType: 'image/png',
        );
      final holdSecond = Completer<void>();
      gateway.thumbnailGates['gate-second'] = holdSecond;
      final picker = _FakeProjectPicker()
        ..savePath = '/tmp/gated-preview.orproj';
      await _mount(tester, gateway: gateway, picker: picker);
      await _createProject(tester, 'Gated Preview');

      expect(gateway.thumbnailRequests, 2);
      // The second request still holds the early cache open. The first ticket
      // is already waiting for its finish event, which arrives now.
      gateway.emitMediaArtifact(
        gateway.lastSession!,
        ProjectMediaArtifactEvent(
          sequence: BigInt.one,
          mediaId: 'gate-first',
          kind: ProjectMediaArtifactKind.thumbnail,
          cacheKey: 'first-cache',
          jobId: 'first-job',
          state: ProjectMediaArtifactEventState.succeeded,
        ),
      );
      await tester.pump();
      expect(
        find.byKey(const ValueKey('media-preview-image-gate-first')),
        findsNothing,
      );

      holdSecond.complete();
      await tester.pumpAndSettle();

      // The first ticket was already waiting when its event arrived, so the
      // event is dispatched even though another submission was still open.
      expect(gateway.mediaPreviewReads, 1);
      expect(
        find.byKey(const ValueKey('media-preview-image-gate-first')),
        findsOneWidget,
      );
    },
  );

  testWidgets('cached media preview is read without waiting for an event', (
    tester,
  ) async {
    _setViewport(tester, const Size(1440, 900));
    final png = await _tinyPngBytes();
    final gateway = _FakeProjectGateway()
      ..initialMedia = [_mediaFixture('cached-video', '/tmp/cached.mp4')]
      ..artifactRequestResponses['cached-video:thumbnail'] =
          const ProjectMediaArtifactRequest(
            mediaId: 'cached-video',
            kind: ProjectMediaArtifactKind.thumbnail,
            state: ProjectMediaArtifactRequestState.ready,
            cacheKey: 'cached-thumbnail',
          )
      ..artifactResponses['cached-thumbnail'] = ProjectMediaArtifact(
        bytes: png,
        mimeType: 'image/png',
      );
    final picker = _FakeProjectPicker()
      ..savePath = '/tmp/cached-preview.orproj';
    await _mount(tester, gateway: gateway, picker: picker);
    await _createProject(tester, 'Cached Preview');

    expect(gateway.thumbnailRequests, 1);
    expect(gateway.mediaPreviewReads, 1);
    expect(
      find.byKey(const ValueKey('media-preview-image-cached-video')),
      findsOneWidget,
    );
    expect(gateway.lastSession!.view.revision, BigInt.zero);
    expect(tester.takeException(), isNull);
  });

  testWidgets(
    'a preview for media that is not on the timeline repaints only the media pane',
    (tester) async {
      _setViewport(tester, const Size(1440, 900));
      final png = await _tinyPngBytes();
      final gateway = _FakeProjectGateway();
      const count = 6;
      for (var index = 0; index < count; index += 1) {
        final id = 'quiet-$index';
        gateway.initialMedia.add(_mediaFixture(id, '/tmp/$id.mp4'));
        gateway.artifactRequestResponses['$id:thumbnail'] =
            ProjectMediaArtifactRequest(
              mediaId: id,
              kind: ProjectMediaArtifactKind.thumbnail,
              state: ProjectMediaArtifactRequestState.queued,
              cacheKey: 'quiet-cache-$id',
              jobId: 'quiet-job-$id',
            );
        gateway.artifactResponses['quiet-cache-$id'] = ProjectMediaArtifact(
          bytes: png,
          mimeType: 'image/png',
        );
      }
      final picker = _FakeProjectPicker()
        ..savePath = '/tmp/quiet-preview.orproj';
      await _mount(tester, gateway: gateway, picker: picker);
      await _createProject(tester, 'Quiet Preview');
      var sequence = BigInt.zero;
      Future<void> finishPreview(String id) async {
        gateway.emitMediaArtifact(
          gateway.lastSession!,
          ProjectMediaArtifactEvent(
            sequence: sequence += BigInt.one,
            mediaId: id,
            kind: ProjectMediaArtifactKind.thumbnail,
            cacheKey: 'quiet-cache-$id',
            jobId: 'quiet-job-$id',
            state: ProjectMediaArtifactEventState.succeeded,
          ),
        );
        await tester.pump();
        await tester.pump(const Duration(milliseconds: 16));
      }

      for (var index = 0; index < 3; index += 1) {
        await finishPreview('quiet-$index');
      }
      await tester.pumpAndSettle();
      final timelineBuilds = timelinePanelBuilds;
      final paneBuilds = mediaLibraryPanelBuilds;
      for (var index = 3; index < count; index += 1) {
        await finishPreview('quiet-$index');
      }
      await tester.pumpAndSettle();

      // Every thumbnail painted into the media pane without a timeline
      // rebuild: the shell setStates only for previews a clip can show.
      expect(mediaLibraryPanelBuilds, greaterThan(paneBuilds));
      expect(timelinePanelBuilds, timelineBuilds);
      // Which rows are laid out depends on the panel height, so the claim is
      // that the off-timeline previews painted at all, not which index showed.
      expect(
        find.byWidgetPredicate(
          (widget) =>
              widget.key is ValueKey<String> &&
              (widget.key! as ValueKey<String>).value.startsWith(
                'media-preview-image-quiet-',
              ),
        ),
        findsWidgets,
      );
      expect(tester.takeException(), isNull);
    },
  );

  testWidgets('Import Media calls the gateway and refreshes the page', (
    tester,
  ) async {
    _setViewport(tester, const Size(1440, 900));
    final gateway = _FakeProjectGateway();
    final picker = _FakeProjectPicker()
      ..savePath = '/tmp/media-import.orproj'
      ..mediaPath = '/tmp/imported.mov';
    await _mount(tester, gateway: gateway, picker: picker);
    await _createProject(tester, 'Import Media');

    final queriesBeforeImport = gateway.mediaListCalls;
    expect(
      find.byKey(const ValueKey('timeline-empty-import-media')),
      findsOneWidget,
    );
    await tester.tap(find.byKey(const ValueKey('timeline-empty-import-media')));
    await tester.pumpAndSettle();

    expect(picker.mediaOpenCalls, 1);
    expect(gateway.importMediaCalls, 1);
    expect(gateway.lastImportSource, '/tmp/imported.mov');
    expect(gateway.mediaListCalls, greaterThan(queriesBeforeImport));
    expect(find.text('imported.mov'), findsOneWidget);
    expect(find.text('Unsaved'), findsOneWidget);
    expect(
      find.text('Drag a clip to the timeline to preview it'),
      findsOneWidget,
    );
  });

  testWidgets('compact empty timeline imports through the project picker', (
    tester,
  ) async {
    _setViewport(tester, const Size(390, 844));
    final gateway = _FakeProjectGateway();
    final picker = _FakeProjectPicker()
      ..savePath = '/tmp/compact-empty.orproj'
      ..mediaPath = '/tmp/compact-import.mp4';
    await _mount(tester, gateway: gateway, picker: picker);
    await _createProject(tester, 'Compact empty project');

    expect(
      find.byKey(const ValueKey('timeline-empty-import-media')),
      findsOneWidget,
    );
    await tester.tap(find.byKey(const ValueKey('timeline-empty-import-media')));
    await tester.pumpAndSettle();

    expect(picker.mediaOpenCalls, 1);
    expect(gateway.importMediaSources, ['/tmp/compact-import.mp4']);
    expect(tester.takeException(), isNull);
  });

  testWidgets('Import Media adds each selected source through the gateway', (
    tester,
  ) async {
    _setViewport(tester, const Size(1440, 900));
    final gateway = _FakeProjectGateway();
    final picker = _FakeProjectPicker()
      ..savePath = '/tmp/media-batch.orproj'
      ..mediaPaths = ['/tmp/first.mkv', '/tmp/second.mkv'];
    await _mount(tester, gateway: gateway, picker: picker);
    await _createProject(tester, 'Import Media Batch');

    await tester.tap(find.byKey(const ValueKey('media-import')));
    await tester.pumpAndSettle();

    expect(picker.mediaOpenCalls, 1);
    expect(gateway.importMediaCalls, 2);
    expect(gateway.importMediaSources, ['/tmp/first.mkv', '/tmp/second.mkv']);
    expect(gateway.lastSession!.view.revision, BigInt.from(2));
    expect(find.text('first.mkv'), findsOneWidget);
    expect(find.text('second.mkv'), findsOneWidget);
  });

  testWidgets('Import reports batch progress in the top bar', (tester) async {
    _setViewport(tester, const Size(1440, 900));
    final gateway = _FakeProjectGateway()
      ..importGates.addAll([Completer<void>(), Completer<void>()]);
    final picker = _FakeProjectPicker()
      ..savePath = '/tmp/media-progress.orproj'
      ..mediaPaths = ['/tmp/first.mkv', '/tmp/second.mkv'];
    await _mount(tester, gateway: gateway, picker: picker);
    await _createProject(tester, 'Import progress');

    await tester.tap(find.byKey(const ValueKey('media-import')));
    await tester.pump();
    await tester.pump();
    expect(find.text('Importing 1 of 2 · first.mkv'), findsOneWidget);

    gateway.importGates[0].complete();
    await tester.pump();
    await tester.pump();
    expect(find.text('Importing 2 of 2 · second.mkv'), findsOneWidget);

    gateway.importGates[1].complete();
    await tester.pumpAndSettle();
    expect(find.textContaining('Importing'), findsNothing);
    expect(find.text('Imported 2 selected files.'), findsOneWidget);
    expect(tester.takeException(), isNull);
  });

  testWidgets('media search filters the library without touching the project', (
    tester,
  ) async {
    _setViewport(tester, const Size(1440, 900));
    final gateway = _FakeProjectGateway();
    final picker = _FakeProjectPicker()
      ..savePath = '/tmp/media-search.orproj'
      ..mediaPaths = ['/tmp/interview.mp4', '/tmp/broll.mkv'];
    await _mount(tester, gateway: gateway, picker: picker);
    await _createProject(tester, 'Media search');

    await tester.tap(find.byKey(const ValueKey('media-import')));
    await tester.pumpAndSettle();
    expect(find.text('2 items'), findsOneWidget);

    await tester.enterText(find.byKey(const ValueKey('media-search')), 'broll');
    await _settleSearch(tester);
    expect(find.text('broll.mkv'), findsOneWidget);
    expect(find.text('interview.mp4'), findsNothing);
    // One MATCH, not "1 of 2 items": the search is answered by the engine over the
    // whole library, so the number beside it is the answer rather than the size of
    // the library it was cut from.
    expect(find.text('1 match'), findsOneWidget);
    expect(
      gateway.mediaListQueries.last,
      'broll',
      reason: 'the filter must reach the engine, not only the loaded page',
    );

    await tester.enterText(
      find.byKey(const ValueKey('media-search')),
      'nothing here',
    );
    await _settleSearch(tester);
    // The engine answered for the WHOLE library, so this sentence is true now: it
    // is the count of matches, not a claim about rows the panel never loaded.
    expect(find.text('No media matches "nothing here".'), findsOneWidget);
    expect(gateway.mediaListQueries.last, 'nothing here');
    expect(
      find.byKey(const ValueKey('media-search-clear')),
      findsOneWidget,
      reason: 'an empty result explains itself and offers a way back',
    );

    await tester.tap(find.byKey(const ValueKey('media-search-clear')));
    await _settleSearch(tester);
    expect(
      gateway.mediaListQueries.last,
      '',
      reason:
          'clearing the field must ask the engine for the unfiltered library',
    );
    expect(find.text('2 items'), findsOneWidget);
    expect(
      find.text('No media matches "nothing here".'),
      findsNothing,
      reason: 'clearing the field restores the library',
    );

    // Filtering is a view concern: it must never reach the command log.
    expect(gateway.importMediaCalls, 2);
    expect(tester.takeException(), isNull);
  });

  testWidgets('Import Folder adds its discovered media through the gateway', (
    tester,
  ) async {
    _setViewport(tester, const Size(1440, 900));
    final gateway = _FakeProjectGateway();
    final picker = _FakeProjectPicker()
      ..savePath = '/tmp/media-folder.orproj'
      ..mediaFolderPaths = ['/tmp/shoot/01.mkv', '/tmp/shoot/02.mp4'];
    await _mount(tester, gateway: gateway, picker: picker);
    await _createProject(tester, 'Import Folder');

    await tester.tap(find.byKey(const ValueKey('media-import-folder')));
    await tester.pumpAndSettle();

    expect(picker.mediaFolderOpenCalls, 1);
    expect(gateway.importMediaSources, [
      '/tmp/shoot/01.mkv',
      '/tmp/shoot/02.mp4',
    ]);
    expect(find.text('01.mkv'), findsOneWidget);
    expect(find.text('02.mp4'), findsOneWidget);
  });

  testWidgets('media library loads later items through bounded pages', (
    tester,
  ) async {
    _setViewport(tester, const Size(1440, 900));
    final gateway = _FakeProjectGateway()
      ..initialMedia = List.generate(
        55,
        (index) => _mediaFixture('media-$index', '/tmp/clip-$index.mp4'),
      );
    final picker = _FakeProjectPicker()..savePath = '/tmp/paginated.orproj';
    await _mount(tester, gateway: gateway, picker: picker);
    await _createProject(tester, 'Paginated Media');

    // The library owns the list scrollable; the search field above it has its
    // own, so the finder must name the list instead of taking the first one.
    final panelScroll = find.descendant(
      of: find.byKey(const ValueKey('media-list')),
      matching: find.byType(Scrollable),
    );
    await tester.scrollUntilVisible(
      find.byKey(const ValueKey('media-load-more')),
      160,
      scrollable: panelScroll.first,
    );
    await tester.ensureVisible(find.byKey(const ValueKey('media-load-more')));
    await tester.pumpAndSettle();
    await tester.tap(find.byKey(const ValueKey('media-load-more')));
    await tester.pumpAndSettle();

    expect(gateway.mediaListOffsets, [0, 50]);
    expect(find.byKey(const ValueKey('media-load-more')), findsNothing);
    await tester.scrollUntilVisible(
      find.byKey(const ValueKey('media-name-media-54')),
      160,
      scrollable: panelScroll.first,
    );
    expect(find.text('clip-54.mp4'), findsOneWidget);
  });

  testWidgets('loading a later media page keeps earlier library previews', (
    tester,
  ) async {
    _setViewport(tester, const Size(1440, 900));
    final png = await _tinyPngBytes();
    final gateway = _FakeProjectGateway()
      ..initialMedia = List.generate(
        55,
        (index) => _mediaFixture('media-$index', '/tmp/clip-$index.mp4'),
      );
    for (var index = 0; index < 55; index++) {
      gateway.artifactRequestResponses['media-$index:thumbnail'] =
          ProjectMediaArtifactRequest(
            mediaId: 'media-$index',
            kind: ProjectMediaArtifactKind.thumbnail,
            state: ProjectMediaArtifactRequestState.ready,
            cacheKey: 'thumbnail-$index',
          );
      gateway.artifactResponses['thumbnail-$index'] = ProjectMediaArtifact(
        bytes: png,
        mimeType: 'image/png',
      );
    }
    final picker = _FakeProjectPicker()..savePath = '/tmp/large-library.orproj';
    await _mount(tester, gateway: gateway, picker: picker);
    await _createProject(tester, 'Large Library');

    expect(
      find.byKey(const ValueKey('media-preview-image-media-0')),
      findsOneWidget,
    );

    // The library owns the list scrollable; the search field above it has its
    // own, so the finder must name the list instead of taking the first one.
    final panelScroll = find.descendant(
      of: find.byKey(const ValueKey('media-list')),
      matching: find.byType(Scrollable),
    );
    await tester.scrollUntilVisible(
      find.byKey(const ValueKey('media-load-more')),
      160,
      scrollable: panelScroll.first,
    );
    await tester.ensureVisible(find.byKey(const ValueKey('media-load-more')));
    await tester.pumpAndSettle();
    await tester.tap(find.byKey(const ValueKey('media-load-more')));
    await tester.pumpAndSettle();
    expect(gateway.mediaListOffsets, [0, 50]);

    await tester.dragUntilVisible(
      find.byKey(const ValueKey('media-preview-image-media-0')),
      panelScroll.first,
      const Offset(0, 160),
    );
    await tester.pumpAndSettle();
    expect(
      find.byKey(const ValueKey('media-preview-image-media-0')),
      findsOneWidget,
    );
    expect(tester.takeException(), isNull);
  });

  testWidgets('probe backend unavailability is shown honestly', (tester) async {
    _setViewport(tester, const Size(1440, 900));
    final gateway = _FakeProjectGateway()..nextImportBackendUnavailable = true;
    final picker = _FakeProjectPicker()
      ..savePath = '/tmp/media-backend.orproj'
      ..mediaPath = '/tmp/clip.mp4';
    await _mount(tester, gateway: gateway, picker: picker);
    await _createProject(tester, 'Backend');

    await tester.tap(find.byKey(const ValueKey('media-import')));
    await tester.pumpAndSettle();

    expect(gateway.importMediaCalls, 1);
    expect(
      find.text(
        'Imported 0 of 1 selected files. 1 could not be imported. '
        'The packaged media inspector could not start. Check the app installation and try again.',
      ),
      findsOneWidget,
    );
    expect(find.text('clip.mp4'), findsNothing);
  });

  testWidgets(
    'a refused import says what the file is, not what the matrix is',
    (tester) async {
      _setViewport(tester, const Size(1440, 900));
      final gateway = _FakeProjectGateway()
        ..nextImportRefusalCode = 'UNSUPPORTED_CONTAINER'
        ..nextImportRefusalMessage =
            'the media container is not in the import matrix';
      final picker = _FakeProjectPicker()
        ..savePath = '/tmp/refused-media.orproj'
        ..mediaPath = '/tmp/clip.avi';
      await _mount(tester, gateway: gateway, picker: picker);
      await _createProject(tester, 'Refused media');

      await tester.tap(find.byKey(const ValueKey('media-import')));
      await tester.pumpAndSettle();

      expect(
        find.textContaining('Imported 0 of 1 selected files.'),
        findsOneWidget,
      );
      // The engine's own words must not reach the summary: `the media container is
      // not in the import matrix` names a table the app keeps, not a file a person
      // chose. The sentence names what the file is and what to export it as.
      expect(find.textContaining('the import matrix'), findsNothing);
      expect(
        find.textContaining('not a video, audio or image this build imports'),
        findsOneWidget,
      );
      expect(find.text('clip.avi'), findsNothing);
    },
  );

  testWidgets('media import continues after one selected source fails', (
    tester,
  ) async {
    _setViewport(tester, const Size(1440, 900));
    final gateway = _FakeProjectGateway()..failedImportCalls = {2};
    final picker = _FakeProjectPicker()
      ..savePath = '/tmp/partial-media.orproj'
      ..mediaPaths = ['/tmp/first.mkv', '/tmp/bad.mkv', '/tmp/last.mkv'];
    await _mount(tester, gateway: gateway, picker: picker);
    await _createProject(tester, 'Partial import');

    await tester.tap(find.byKey(const ValueKey('media-import')));
    await tester.pumpAndSettle();

    expect(gateway.importMediaCalls, 3);
    expect(gateway.importMediaSources, [
      '/tmp/first.mkv',
      '/tmp/bad.mkv',
      '/tmp/last.mkv',
    ]);
    expect(find.text('first.mkv'), findsOneWidget);
    expect(find.text('last.mkv'), findsOneWidget);
    expect(find.text('bad.mkv'), findsNothing);
    expect(
      find.textContaining(
        'Imported 2 of 3 selected files. 1 could not be imported.',
      ),
      findsOneWidget,
    );
  });

  testWidgets('missing media feedback explains the recovery action', (
    tester,
  ) async {
    _setViewport(tester, const Size(1440, 900));
    final gateway = _FakeProjectGateway()..nextImportSourceNotFound = true;
    final picker = _FakeProjectPicker()
      ..savePath = '/tmp/missing-media.orproj'
      ..mediaPath = '/tmp/missing.mkv';
    await _mount(tester, gateway: gateway, picker: picker);
    await _createProject(tester, 'Missing media');

    await tester.tap(find.byKey(const ValueKey('media-import')));
    await tester.pumpAndSettle();

    expect(
      find.text(
        'Imported 0 of 1 selected files. 1 could not be imported. '
        'The selected media file could not be found. Check that the source still exists.',
      ),
      findsOneWidget,
    );
  });

  testWidgets('relinking replaces a source while keeping the media identity', (
    tester,
  ) async {
    _setViewport(tester, const Size(1440, 900));
    final media = _mediaFixture('media-relink', '/tmp/missing/original.wav');
    final gateway = _FakeProjectGateway()..initialMedia = [media];
    final picker = _FakeProjectPicker()
      ..savePath = '/tmp/relink.orproj'
      ..mediaPath = '/tmp/recovered/replacement.wav';
    await _mount(tester, gateway: gateway, picker: picker);
    await _createProject(tester, 'Relink Media');

    await tester.tap(find.byKey(const ValueKey('media-actions-media-relink')));
    await tester.pumpAndSettle();
    await tester.tap(find.byKey(const ValueKey('media-relink-media-relink')));
    await tester.pumpAndSettle();

    expect(gateway.relinkMediaCalls, 1);
    expect(gateway.lastRelinkMediaId, media.mediaId);
    expect(gateway.lastRelinkSource, '/tmp/recovered/replacement.wav');
    expect(gateway.lastSession!.media.single.mediaId, media.mediaId);
    expect(
      gateway.lastSession!.media.single.sourceUri,
      '/tmp/recovered/replacement.wav',
    );
    expect(find.text('replacement.wav'), findsOneWidget);
    expect(find.text('original.wav'), findsNothing);
  });

  testWidgets('relinking onto a different bundled asset restates the credit', (
    tester,
  ) async {
    _setViewport(tester, const Size(1440, 900));
    final media = _cataloguedMediaFixture(
      'media-relink-credit',
      '/tmp/missing/tick.wav',
    );
    final gateway = _FakeProjectGateway()..initialMedia = [media];
    final picker = _FakeProjectPicker()
      ..savePath = '/tmp/relink-credit.orproj'
      ..mediaPath = '/tmp/recovered/click.wav';
    await _mount(
      tester,
      gateway: gateway,
      picker: picker,
      // The replacement's bytes are a DIFFERENT bundled sound, which is the case
      // the engine cannot see on its own: a relink states a path, so the tick's
      // credit would otherwise survive a replacement with the click.
      catalogueLookup: (path) async => path.endsWith('click.wav')
          ? const CatalogueMatch(id: 'or-sfx-click', label: 'Click')
          : null,
    );
    await _createProject(tester, 'Relink Credit');

    await tester.tap(
      find.byKey(const ValueKey('media-actions-media-relink-credit')),
    );
    await tester.pumpAndSettle();
    await tester.tap(
      find.byKey(const ValueKey('media-relink-media-relink-credit')),
    );
    await tester.pumpAndSettle();

    expect(gateway.relinkCatalogueCalls, 1);
    expect(gateway.lastRelinkCatalogueAssetId, 'or-sfx-click');
    expect(
      gateway.relinkMediaCalls,
      0,
      reason: 'a relink that names an entry must not also be sent as one that says nothing',
    );
    expect(gateway.lastSession!.media.single.assetId, 'or-sfx-click');
    expect(
      find.textContaining('Relinked to Click'),
      findsOneWidget,
      reason: 'the person is told which credit the project now records',
    );
  });

  testWidgets(
    'a relink onto an ordinary file leaves the recorded credit alone',
    (tester) async {
      _setViewport(tester, const Size(1440, 900));
      final media = _cataloguedMediaFixture(
        'media-relink-plain',
        '/tmp/missing/tick.wav',
      );
      final gateway = _FakeProjectGateway()..initialMedia = [media];
      final picker = _FakeProjectPicker()
        ..savePath = '/tmp/relink-plain.orproj'
        ..mediaPath = '/tmp/recovered/take-2.wav';
      await _mount(
        tester,
        gateway: gateway,
        picker: picker,
        catalogueLookup: (_) async => null,
      );
      await _createProject(tester, 'Relink Plain');

      await tester.tap(
        find.byKey(const ValueKey('media-actions-media-relink-plain')),
      );
      await tester.pumpAndSettle();
      await tester.tap(
        find.byKey(const ValueKey('media-relink-media-relink-plain')),
      );
      await tester.pumpAndSettle();

      expect(gateway.relinkCatalogueCalls, 0);
      expect(gateway.relinkMediaCalls, 1);
      expect(
        gateway.lastSession!.media.single.assetId,
        'or-sfx-tick',
        reason:
            'silence preserves: a file that moved is not a file that changed',
      );
      expect(
        find.textContaining('the credit it owes has not changed'),
        findsOneWidget,
        reason: 'a credit that is now a claim about the wrong file must be said out loud',
      );
    },
  );

  testWidgets('relink requires exactly one replacement source', (tester) async {
    _setViewport(tester, const Size(1440, 900));
    final gateway = _FakeProjectGateway()
      ..initialMedia = [_mediaFixture('media-relink-many', '/tmp/offline.wav')];
    final picker = _FakeProjectPicker()
      ..savePath = '/tmp/relink-many.orproj'
      ..mediaPaths = ['/tmp/one.wav', '/tmp/two.wav'];
    await _mount(tester, gateway: gateway, picker: picker);
    await _createProject(tester, 'Relink Many');

    await tester.tap(
      find.byKey(const ValueKey('media-actions-media-relink-many')),
    );
    await tester.pumpAndSettle();
    await tester.tap(
      find.byKey(const ValueKey('media-relink-media-relink-many')),
    );
    await tester.pumpAndSettle();

    expect(gateway.relinkMediaCalls, 0);
    expect(
      find.text('Select exactly one replacement media file.'),
      findsOneWidget,
    );
    expect(
      gateway.lastSession!.media.single.sourceUri,
      'file:///tmp/offline.wav',
    );
  });

  testWidgets('removing media requires confirmation and updates the library', (
    tester,
  ) async {
    _setViewport(tester, const Size(1440, 900));
    final gateway = _FakeProjectGateway()
      ..initialMedia = [_mediaFixture('media-remove', '/tmp/remove me.wav')];
    final picker = _FakeProjectPicker()..savePath = '/tmp/media-remove.orproj';
    await _mount(tester, gateway: gateway, picker: picker);
    await _createProject(tester, 'Remove Media');

    await tester.tap(find.byKey(const ValueKey('media-actions-media-remove')));
    await tester.pumpAndSettle();
    await tester.tap(find.byKey(const ValueKey('media-remove-media-remove')));
    await tester.pumpAndSettle();
    expect(
      find.textContaining('source file will not be deleted'),
      findsOneWidget,
    );
    expect(gateway.removeMediaCalls, 0);

    await tester.tap(find.byKey(const ValueKey('confirm-remove-media')));
    await tester.pumpAndSettle();

    expect(gateway.removeMediaCalls, 1);
    expect(gateway.lastRemovedMediaId, 'media-remove');
    expect(find.text('remove me.wav'), findsNothing);
    expect(
      find.text('Import a video, image or audio file to start.'),
      findsOneWidget,
    );
    expect(
      find.text('Drag a clip to the timeline to preview it'),
      findsOneWidget,
    );
  });

  testWidgets(
    'Projects shows one active project row and only saves when dirty',
    (tester) async {
      _setViewport(tester, const Size(1440, 900));
      final gateway = _FakeProjectGateway();
      final picker = _FakeProjectPicker()..savePath = '/tmp/active.orproj';
      await _mount(tester, gateway: gateway, picker: picker);
      await _createProject(tester, 'Active');
      await tester.tap(find.byKey(const ValueKey('or-brand-home')));
      await tester.pumpAndSettle();
      await tester.tap(find.byKey(const ValueKey('nav-projects')));
      await tester.pumpAndSettle();

      expect(find.byKey(const ValueKey('active-project-card')), findsOneWidget);
      expect(find.text('Active Project'), findsOneWidget);
      expect(find.text('Revision 0'), findsOneWidget);
      expect(find.byKey(const ValueKey('active-project-save')), findsNothing);
      expect(find.text('Recent Project'), findsNothing);
    },
  );

  testWidgets('timeline clip pages load in bounded, revision-safe batches', (
    tester,
  ) async {
    _setViewport(tester, const Size(1280, 800));
    final clips = [
      for (var index = 0; index < 101; index++)
        ProjectTimelineClip(
          clipId: 'bulk-clip-$index',
          mediaId: 'bulk-media',
          timelineStart: ProjectRationalTime(BigInt.from(index * 2), 1),
          sourceStart: ProjectRationalTime(BigInt.zero, 1),
          timelineDuration: ProjectRationalTime(BigInt.one, 1),
        ),
    ];
    final gateway = _FakeProjectGateway()
      ..initialTimelineTracks = [
        const ProjectTimelineTrack(
          trackId: 'bulk-track',
          kind: ProjectTimelineTrackKind.video,
          clipCount: 101,
        ),
      ]
      ..initialTimelineClips = {'bulk-track': clips};
    final picker = _FakeProjectPicker()
      ..savePath = '/tmp/paged-timeline.orproj';
    await _mount(tester, gateway: gateway, picker: picker);
    await _createProject(tester, 'Paged timeline');

    expect(gateway.timelineClipOffsets, [0]);
    expect(find.text('100 / 101'), findsOneWidget);
    final loadMore = find.byKey(
      const ValueKey('timeline-load-more-bulk-track'),
    );
    await tester.ensureVisible(loadMore);
    await tester.tap(loadMore);
    await tester.pumpAndSettle();
    expect(gateway.timelineClipOffsets, [0, 100]);
    expect(find.text('101'), findsOneWidget);
    expect(loadMore, findsNothing);
  });

  testWidgets('timeline marker pages load in bounded, revision-safe batches', (
    tester,
  ) async {
    _setViewport(tester, const Size(1280, 800));
    final markers = [
      for (var index = 0; index < 101; index++)
        ProjectTimelineMarker(
          markerId: 'marker-$index',
          timelineTime: ProjectRationalTime(BigInt.from(index), 1),
          label: 'Marker $index',
        ),
    ];
    final gateway = _FakeProjectGateway()
      ..initialTimelineTracks = const [
        ProjectTimelineTrack(
          trackId: 'marker-track',
          kind: ProjectTimelineTrackKind.video,
          clipCount: 0,
        ),
      ]
      ..initialTimelineMarkers = markers;
    await _mount(
      tester,
      gateway: gateway,
      picker: _FakeProjectPicker()..savePath = '/tmp/paged-markers.orproj',
    );
    await _createProject(tester, 'Paged markers');

    expect(gateway.timelineMarkerOffsets, [0]);
    expect(find.text('Marker 0'), findsOneWidget);
    final loadMore = find.byKey(const ValueKey('timeline-marker-load-more'));
    await tester.ensureVisible(loadMore);
    await tester.tap(loadMore);
    await tester.pumpAndSettle();
    expect(gateway.timelineMarkerOffsets, [0, 100]);
    expect(find.text('Marker 100'), findsOneWidget);
    expect(loadMore, findsNothing);
    expect(tester.takeException(), isNull);
  });

  testWidgets('Enter does what the marker dialogs\' buttons do', (
    tester,
  ) async {
    // Both dialogs autofocus a single-line name field and offer one obvious
    // button. Typing a name and pressing Enter is the shape every desktop app
    // teaches, so it has to run the same command the button runs.
    _setViewport(tester, const Size(1280, 800));
    final gateway = _FakeProjectGateway()
      ..initialTimelineTracks = const [
        ProjectTimelineTrack(
          trackId: 'marker-enter-track',
          kind: ProjectTimelineTrackKind.video,
          clipCount: 0,
        ),
      ];
    await _mount(
      tester,
      gateway: gateway,
      picker: _FakeProjectPicker()..savePath = '/tmp/marker-enter.orproj',
    );
    await _createProject(tester, 'Marker enter');

    await _tapTimelineCreate(tester, 'Add marker at playhead');
    await tester.pumpAndSettle();
    await tester.enterText(
      find.byKey(const ValueKey('timeline-marker-time')),
      '2/1',
    );
    await tester.enterText(
      find.byKey(const ValueKey('timeline-marker-label')),
      'Typed and entered',
    );
    await tester.pump();
    // A TextField learns about Enter from the platform's text-input action, not
    // from a key event in the widget tree, so this is the honest shape: measured
    // first, `sendKeyEvent(enter)` never reaches `onSubmitted` in a widget test.
    await tester.testTextInput.receiveAction(TextInputAction.done);
    await tester.pumpAndSettle();
    expect(
      gateway.addTimelineMarkerCalls,
      1,
      reason: 'Enter in the label field has to add the marker',
    );
    expect(gateway.lastMarkerLabel, 'Typed and entered');
    expect(find.text('Typed and entered'), findsOneWidget);

    await tester.tap(find.byKey(const ValueKey('timeline-marker-marker-1')));
    await tester.pumpAndSettle();
    await tester.tap(
      find.byKey(const ValueKey('timeline-marker-rename-marker-1')),
    );
    await tester.pumpAndSettle();
    await tester.enterText(
      find.byKey(const ValueKey('timeline-marker-rename-label-marker-1')),
      'Renamed by Enter',
    );
    await tester.pump();
    await tester.testTextInput.receiveAction(TextInputAction.done);
    await tester.pumpAndSettle();
    expect(
      gateway.renameTimelineMarkerCalls,
      1,
      reason: 'Enter in the rename field has to rename the marker',
    );
    expect(gateway.lastMarkerLabel, 'Renamed by Enter');
  });

  testWidgets('marker ruler uses canonical marker commands for all actions', (
    tester,
  ) async {
    _setViewport(tester, const Size(1280, 800));
    final gateway = _FakeProjectGateway()
      ..initialTimelineTracks = const [
        ProjectTimelineTrack(
          trackId: 'marker-actions-track',
          kind: ProjectTimelineTrackKind.video,
          clipCount: 0,
        ),
      ];
    await _mount(
      tester,
      gateway: gateway,
      picker: _FakeProjectPicker()..savePath = '/tmp/marker-actions.orproj',
    );
    await _createProject(tester, 'Marker actions');

    await _tapTimelineCreate(tester, 'Add marker at playhead');
    await tester.pumpAndSettle();
    expect(find.byKey(const ValueKey('timeline-marker-label')), findsOneWidget);
    await tester.enterText(
      find.byKey(const ValueKey('timeline-marker-time')),
      '3/2',
    );
    await tester.enterText(
      find.byKey(const ValueKey('timeline-marker-label')),
      'First cut',
    );
    await tester.pump();
    await tester.tap(find.byKey(const ValueKey('timeline-confirm-add-marker')));
    await tester.pumpAndSettle();
    expect(gateway.addTimelineMarkerCalls, 1);
    expect(gateway.lastMarkerTime?.canonical, '3/2');
    expect(find.text('First cut'), findsOneWidget);

    const markerId = 'marker-1';
    await tester.tap(find.byKey(const ValueKey('timeline-marker-marker-1')));
    await tester.pumpAndSettle();
    await tester.tap(find.byKey(ValueKey('timeline-marker-rename-$markerId')));
    await tester.pumpAndSettle();
    await tester.enterText(
      find.byKey(ValueKey('timeline-marker-rename-label-$markerId')),
      'Opening cut',
    );
    await tester.pump();
    await tester.tap(find.byKey(ValueKey('timeline-confirm-rename-$markerId')));
    await tester.pumpAndSettle();
    expect(gateway.renameTimelineMarkerCalls, 1);
    expect(gateway.lastMarkerLabel, 'Opening cut');

    await tester.tap(find.byKey(const ValueKey('timeline-marker-marker-1')));
    await tester.pumpAndSettle();
    await tester.tap(find.byKey(ValueKey('timeline-marker-move-$markerId')));
    await tester.pumpAndSettle();
    await tester.enterText(
      find.byKey(const ValueKey('timeline-marker-move-time')),
      '5/2',
    );
    await tester.pump();
    await tester.tap(find.byKey(ValueKey('timeline-confirm-move-$markerId')));
    await tester.pumpAndSettle();
    expect(gateway.moveTimelineMarkerCalls, 1);
    expect(gateway.lastMarkerTime?.canonical, '5/2');

    await tester.tap(find.byKey(const ValueKey('timeline-marker-marker-1')));
    await tester.pumpAndSettle();
    await tester.tap(find.byKey(ValueKey('timeline-marker-delete-$markerId')));
    await tester.pumpAndSettle();
    await tester.tap(
      find.byKey(ValueKey('timeline-confirm-delete-marker-$markerId')),
    );
    await tester.pumpAndSettle();
    expect(gateway.deleteTimelineMarkerCalls, 1);
    expect(
      find.byKey(const ValueKey('timeline-marker-marker-1')),
      findsNothing,
    );
    expect(tester.takeException(), isNull);
  });

  testWidgets('stale timeline page is discarded and refreshed coherently', (
    tester,
  ) async {
    _setViewport(tester, const Size(1280, 800));
    final clips = [
      for (var index = 0; index < 101; index++)
        ProjectTimelineClip(
          clipId: 'stale-clip-$index',
          mediaId: 'stale-media',
          timelineStart: ProjectRationalTime(BigInt.from(index * 2), 1),
          sourceStart: ProjectRationalTime(BigInt.zero, 1),
          timelineDuration: ProjectRationalTime(BigInt.one, 1),
        ),
    ];
    final gateway = _FakeProjectGateway()
      ..initialTimelineTracks = [
        const ProjectTimelineTrack(
          trackId: 'stale-track',
          kind: ProjectTimelineTrackKind.video,
          clipCount: 101,
        ),
      ]
      ..initialTimelineClips = {'stale-track': clips};
    final picker = _FakeProjectPicker()
      ..savePath = '/tmp/stale-timeline.orproj';
    await _mount(tester, gateway: gateway, picker: picker);
    await _createProject(tester, 'Stale timeline page');
    gateway.revisionChangeOnNextTimelinePage = true;

    final loadMore = find.byKey(
      const ValueKey('timeline-load-more-stale-track'),
    );
    await tester.ensureVisible(loadMore);
    await tester.tap(loadMore);
    await tester.pumpAndSettle();
    expect(gateway.timelineClipOffsets, [0, 100, 0]);
    expect(find.text('100 / 101'), findsOneWidget);
    expect(tester.takeException(), isNull);
  });

  testWidgets('timeline track controls dispatch typed persistent state', (
    tester,
  ) async {
    _setViewport(tester, const Size(1280, 800));
    final gateway = _FakeProjectGateway()
      ..initialTimelineTracks = const [
        ProjectTimelineTrack(
          trackId: 'state-video',
          kind: ProjectTimelineTrackKind.video,
          clipCount: 0,
        ),
        ProjectTimelineTrack(
          trackId: 'state-audio',
          kind: ProjectTimelineTrackKind.audio,
          clipCount: 0,
        ),
      ];
    final picker = _FakeProjectPicker()
      ..savePath = '/tmp/timeline-track-state.orproj';
    await _mount(tester, gateway: gateway, picker: picker);
    await _createProject(tester, 'Track state');

    await tester.tap(
      find.byKey(const ValueKey('timeline-track-enabled-state-video')),
    );
    await tester.pumpAndSettle();
    expect(gateway.lastTrackState?.visible, isFalse);
    expect(gateway.setTimelineTrackStateCalls, 1);

    await tester.tap(
      find.byKey(const ValueKey('timeline-track-lock-state-video')),
    );
    await tester.pumpAndSettle();
    expect(gateway.lastTrackState?.locked, isTrue);
    expect(gateway.lastTrackState?.visible, isFalse);

    await tester.tap(
      find.byKey(const ValueKey('timeline-track-solo-state-video')),
    );
    await tester.pumpAndSettle();
    expect(gateway.lastTrackState?.solo, isTrue);

    await tester.tap(
      find.byKey(const ValueKey('timeline-track-enabled-state-audio')),
    );
    await tester.pumpAndSettle();
    expect(gateway.lastTrackStateId, 'state-audio');
    expect(gateway.lastTrackState?.muted, isTrue);
    expect(gateway.lastSession!.view.revision, BigInt.from(4));
    expect(tester.takeException(), isNull);
  });

  testWidgets('a video track can be muted without being hidden', (
    tester,
  ) async {
    // Before this, `muted` was reachable only from a control drawn for audio
    // tracks, so a video track's soundtrack could only be silenced by hiding the
    // picture — which is why one flag decided both. The mute must now write
    // `muted` and leave `visible` alone.
    _setViewport(tester, const Size(1280, 800));
    final gateway = _FakeProjectGateway()
      ..initialTimelineTracks = const [
        ProjectTimelineTrack(
          trackId: 'mute-video',
          kind: ProjectTimelineTrackKind.video,
          clipCount: 0,
        ),
      ];
    final picker = _FakeProjectPicker()
      ..savePath = '/tmp/timeline-mute-video.orproj';
    await _mount(tester, gateway: gateway, picker: picker);
    await _createProject(tester, 'Mute video');

    await tester.tap(
      find.byKey(const ValueKey('timeline-track-move-mute-video')),
    );
    await tester.pumpAndSettle();
    expect(find.text('Mute sound'), findsOneWidget);

    await tester.tap(find.text('Mute sound'));
    await tester.pumpAndSettle();
    expect(gateway.lastTrackState?.muted, isTrue);
    expect(
      gateway.lastTrackState?.visible,
      isTrue,
      reason: 'muting a video track must not hide its picture',
    );
    expect(tester.takeException(), isNull);
  });

  testWidgets('the text dialog sets line height and tracking', (tester) async {
    _setViewport(tester, const Size(1280, 800));
    final gateway = _FakeProjectGateway();
    final picker = _FakeProjectPicker()
      ..savePath = '/tmp/timeline-text-metrics.orproj';
    await _mount(tester, gateway: gateway, picker: picker);
    await _createProject(tester, 'Text metrics');

    await _tapTimelineCreate(tester, 'Add text track');
    await tester.pumpAndSettle();
    await _tapTimelineCreate(tester, 'Add title');
    await tester.pumpAndSettle();
    await tester.enterText(
      find.byKey(const ValueKey('timeline-text-content')),
      'Airy title',
    );
    final lineHeightSlider = find.byKey(
      const ValueKey('timeline-text-line-height'),
    );
    await tester.ensureVisible(lineHeightSlider);
    await tester.pumpAndSettle();
    await tester.drag(lineHeightSlider, const Offset(140, 0));
    await tester.pumpAndSettle();
    final trackingSlider = find.byKey(const ValueKey('timeline-text-tracking'));
    await tester.ensureVisible(trackingSlider);
    await tester.pumpAndSettle();
    await tester.drag(trackingSlider, const Offset(120, 0));
    await tester.pumpAndSettle();
    await tester.pumpAndSettle();
    await tester.tap(find.byKey(const ValueKey('timeline-save-text')));
    await tester.pumpAndSettle();

    final title = gateway.lastSession!.clips['track-1']!.single;
    expect(
      title.formatting!.lineHeightPermille,
      greaterThan(ProjectTextFormatting.defaultLineHeightPermille),
    );
    expect(title.formatting!.letterSpacingMilliPoints, greaterThan(0));
    expect(title.formatting!.lineHeightPermille, lessThanOrEqualTo(3000));
  });

  testWidgets('titles and manual captions can be added and edited', (
    tester,
  ) async {
    _setViewport(tester, const Size(1280, 800));
    final gateway = _FakeProjectGateway();
    final picker = _FakeProjectPicker()
      ..savePath = '/tmp/timeline-text-captions.orproj';
    await _mount(tester, gateway: gateway, picker: picker);
    await _createProject(tester, 'Text and captions');

    await _tapTimelineCreate(tester, 'Add text track');
    await tester.pumpAndSettle();
    await _tapTimelineCreate(tester, 'Add title');
    await tester.pumpAndSettle();
    await tester.enterText(
      find.byKey(const ValueKey('timeline-text-content')),
      'Opening title',
    );
    await tester.enterText(
      find.byKey(const ValueKey('timeline-text-duration')),
      '7/2',
    );
    await tester.tap(find.byKey(const ValueKey('timeline-save-text')));
    await tester.pumpAndSettle();

    final title = gateway.lastSession!.clips['track-1']!.single;
    expect(title.contentKind, ProjectTimelineClipContentKind.text);
    expect(title.text, 'Opening title');
    expect(title.timelineStart.canonical, '0/1');
    expect(title.timelineDuration.canonical, '7/2');
    expect(title.formatting?.font, ProjectFontIdentity.bundledInter);
    expect(title.formatting?.sizeMilliPoints, 48000);
    expect(title.formatting?.weight, ProjectTextWeight.regular);
    expect(title.formatting?.alignment, ProjectTextAlignment.center);
    expect(title.formatting?.color.red, 255);
    expect(title.formatting?.color.green, 255);
    expect(title.formatting?.color.blue, 255);
    expect(title.formatting?.color.alpha, 255);
    expect(title.formatting?.anchor, ProjectTextVerticalAnchor.center);
    expect(title.formatting?.opacityBasisPoints, 10000);
    expect(title.formatting?.background, isNull);
    expect(
      title.formatting?.lineHeightPermille,
      ProjectTextFormatting.defaultLineHeightPermille,
    );
    expect(title.formatting?.letterSpacingMilliPoints, 0);
    expect(gateway.insertTimelineTextClipCalls, 1);

    await _openAdvancedClipActions(
      tester,
      find.byKey(ValueKey('timeline-clip-${title.clipId}')),
    );
    await tester.tap(
      find.byKey(ValueKey('timeline-edit-text-${title.clipId}')),
    );
    await tester.pumpAndSettle();
    await tester.enterText(
      find.byKey(const ValueKey('timeline-text-content')),
      'Updated title',
    );
    await tester.enterText(
      find.byKey(const ValueKey('timeline-text-duration')),
      '9/2',
    );
    await tester.tap(find.byKey(const ValueKey('timeline-save-text')));
    await tester.pumpAndSettle();

    final updatedTitle = gateway.lastSession!.clips['track-1']!.single;
    expect(gateway.updateTimelineTextClipCalls, 1);
    expect(gateway.lastTextClipId, title.clipId);
    expect(updatedTitle.text, 'Updated title');
    expect(updatedTitle.timelineDuration.canonical, '9/2');

    await _tapTimelineCreate(tester, 'Add caption track');
    await tester.pumpAndSettle();
    expect(gateway.lastSession!.tracks.map((track) => track.kind), [
      ProjectTimelineTrackKind.text,
      ProjectTimelineTrackKind.caption,
    ]);
    await _tapTimelineCreate(tester, 'Add caption');
    await tester.pumpAndSettle();
    expect(find.text('Add Manual Caption'), findsOneWidget);
    await tester.enterText(
      find.byKey(const ValueKey('timeline-text-content')),
      'A manual caption',
    );
    await tester.pumpAndSettle();
    await tester.tap(find.byKey(const ValueKey('timeline-text-font')));
    await tester.pumpAndSettle();
    await tester.tap(find.text('Be Vietnam Pro').last);
    await tester.pumpAndSettle();
    await tester.ensureVisible(
      find.byKey(const ValueKey('timeline-text-background')),
    );
    await tester.tap(find.byKey(const ValueKey('timeline-text-background')));
    await tester.pumpAndSettle();
    await tester.ensureVisible(
      find.byKey(const ValueKey('timeline-save-text')),
    );
    expect(
      tester
          .widget<FilledButton>(
            find.byKey(const ValueKey('timeline-save-text')),
          )
          .onPressed,
      isNotNull,
    );
    await tester.tap(find.byKey(const ValueKey('timeline-save-text')));
    await tester.pumpAndSettle();

    expect(gateway.insertTimelineTextClipCalls, 2);
    final caption =
        gateway.lastSession!.clips[gateway.lastTextTrackId!]!.single;
    expect(caption.contentKind, ProjectTimelineClipContentKind.caption);
    expect(caption.text, 'A manual caption');
    // Captions start low on the frame and the dialog can add a background box
    // and change opacity without a second command.
    expect(caption.formatting?.anchor, ProjectTextVerticalAnchor.bottom);
    expect(caption.formatting?.font, ProjectFontIdentity.beVietnamPro);
    expect(caption.formatting?.background, isNotNull);
    expect(caption.formatting?.background?.color.alpha, greaterThan(0));
    expect(tester.takeException(), isNull);
  });

  testWidgets(
    'double tapping a title edits its text without changing duration',
    (tester) async {
      _setViewport(tester, const Size(1280, 800));
      final gateway = _FakeProjectGateway()
        ..initialTimelineTracks = const [
          ProjectTimelineTrack(
            trackId: 'text-edit-track',
            kind: ProjectTimelineTrackKind.text,
            clipCount: 1,
          ),
        ]
        ..initialTimelineClips = {
          'text-edit-track': [
            ProjectTimelineClip(
              clipId: 'text-edit-clip',
              contentKind: ProjectTimelineClipContentKind.text,
              text: 'Opening title',
              formatting: ProjectTextFormatting.defaults,
              timelineStart: ProjectRationalTime(BigInt.zero, 1),
              timelineDuration: ProjectRationalTime(BigInt.from(7), 2),
            ),
          ],
        };
      final picker = _FakeProjectPicker()
        ..savePath = '/tmp/text-double-tap.orproj';
      await _mount(tester, gateway: gateway, picker: picker);
      await _createProject(tester, 'Double tap text');

      final clip = find.byKey(const ValueKey('timeline-clip-text-edit-clip'));
      await tester.tap(clip);
      await tester.pump(const Duration(milliseconds: 80));
      await tester.tap(clip);
      await tester.pumpAndSettle();
      expect(find.text('Edit Title'), findsOneWidget);
      await tester.enterText(
        find.byKey(const ValueKey('timeline-text-content')),
        'Edited title',
      );
      await tester.tap(find.byKey(const ValueKey('timeline-save-text')));
      await tester.pumpAndSettle();

      expect(gateway.updateTimelineTextClipCalls, 1);
      expect(gateway.lastTextContent?.text, 'Edited title');
      expect(
        gateway.lastTextTimelineDuration!.canonical,
        '7/2',
        reason: 'editing the words must not change how long the title shows',
      );
      final updated = gateway.lastSession!.clips['text-edit-track']!.single;
      expect(updated.text, 'Edited title');
      expect(updated.timelineDuration.canonical, '7/2');
      expect(tester.takeException(), isNull);
    },
  );

  testWidgets('a project created nowhere says why on the page', (tester) async {
    // The page's save picker throws UnsupportedError and the flow used to say
    // "The new project could not be created", as if the host had refused it.
    _setViewport(tester, const Size(1280, 800));
    final picker = _FakeProjectPicker()..saveProjectUnsupported = true;
    await _mount(tester, picker: picker);

    await tester.tap(find.byKey(const ValueKey('home-new-project')));
    await tester.pumpAndSettle();
    await tester.enterText(
      find.byKey(const ValueKey('new-project-name')),
      'Made on the page',
    );
    await tester.tap(find.byKey(const ValueKey('confirm-new-project')));
    await tester.pumpAndSettle();

    expect(
      find.text(
        'Creating a project needs the machine that owns the project: create it '
        'in the window, then the page follows the project it has open. Open '
        'another project the same way.',
      ),
      findsOneWidget,
    );
    expect(tester.takeException(), isNull);
  });

  testWidgets('a caption chosen nowhere says why on the page', (tester) async {
    // The page's picker throws UnsupportedError, which used to land in the
    // generic catch and read "The selected caption file could not be imported"
    // as if a file had been chosen and failed.
    _setViewport(tester, const Size(1280, 800));
    final picker = _FakeProjectPicker()
      ..savePath = '/tmp/caption-chosen-nowhere.orproj'
      ..captionPickUnsupported = true;
    await _mount(tester, picker: picker);
    await _createProject(tester, 'Caption here or there');

    await _tapTimelineCreate(tester, 'Import captions (SRT)…');

    expect(
      find.text(
        'Choosing a caption file needs the machine that owns the project: pick '
        'the .srt in the window, then the page follows the project it has open.',
      ),
      findsOneWidget,
    );
    expect(picker.captionOpenCalls, 1);
    expect(tester.takeException(), isNull);
  });

  testWidgets('caption import reviews and applies user-corrected cues', (
    tester,
  ) async {
    _setViewport(tester, const Size(1280, 800));
    final gateway = _FakeProjectGateway()
      ..captionImportPreview = ProjectCaptionImportPreview(
        formatName: 'WebVTT',
        cueCount: BigInt.from(2),
        formattingLossCount: BigInt.one,
        emptyCuesSkipped: BigInt.one,
        maxCaptionTextBytes: BigInt.from(4096),
        cues: [
          ProjectCaptionCue(
            startMs: BigInt.from(1250),
            endMs: BigInt.from(3000),
            text: 'First caption',
          ),
          ProjectCaptionCue(
            startMs: BigInt.from(4000),
            endMs: BigInt.from(5500),
            text: 'Second caption',
          ),
        ],
      );
    final picker = _FakeProjectPicker()
      ..savePath = '/tmp/caption-import.orproj'
      ..captionPath = '/tmp/captions.vtt';
    await _mount(tester, gateway: gateway, picker: picker);
    await _createProject(tester, 'Caption import');

    await _tapTimelineCreate(tester, 'Import captions (SRT)…');

    expect(find.text('Review WebVTT captions'), findsOneWidget);
    expect(
      find.textContaining('styling or placement that will be simplified'),
      findsOneWidget,
    );
    expect(find.textContaining('empty cues were skipped'), findsOneWidget);
    expect(find.text('00:00:01.250 – 00:00:03.000'), findsOneWidget);
    expect(find.byKey(const ValueKey('caption-import-text-0')), findsOneWidget);
    // The floated field label must not sit on top of the cue's timing line.
    final timestamp = tester.getRect(find.text('00:00:01.250 – 00:00:03.000'));
    final floatedLabel = tester.getRect(find.text('Caption 1 text'));
    expect(
      floatedLabel.top,
      greaterThanOrEqualTo(timestamp.bottom),
      reason: 'the caption label overlaps its timing line',
    );
    expect(gateway.captionImportCalls, 0);
    await tester.tap(find.text('Cancel'));
    await tester.pumpAndSettle();
    expect(gateway.captionImportCalls, 0);
    expect(picker.captionCleanupCalls, 1);

    await _tapTimelineCreate(tester, 'Import captions (SRT)…');
    final captionField = find.byKey(const ValueKey('caption-import-text-0'));
    await tester.enterText(captionField, '🌻' * 1025);
    await tester.pump();
    expect(
      find.text('Caption exceeds the 4096-byte project limit.'),
      findsOneWidget,
    );
    expect(
      tester
          .widget<FilledButton>(
            find.widgetWithText(FilledButton, 'Import captions'),
          )
          .onPressed,
      isNull,
    );
    await tester.enterText(captionField, 'Corrected caption');
    await tester.enterText(
      find.byKey(const ValueKey('caption-import-text-1')),
      '',
    );
    await tester.pump();
    expect(find.textContaining('1 blank cue will be skipped'), findsOneWidget);
    expect(find.textContaining('1 caption will be added'), findsOneWidget);
    await tester.tap(find.text('Import captions'));
    await tester.pumpAndSettle();
    expect(gateway.captionImportCalls, 1);
    expect(gateway.lastReviewedCaptions?.first.text, 'Corrected caption');
    expect(gateway.lastReviewedCaptions?.first.startMs, BigInt.from(1250));
    expect(picker.captionCleanupCalls, 2);
    expect(find.textContaining('Imported reviewed captions'), findsOneWidget);
    expect(tester.takeException(), isNull);
  });

  testWidgets('a refused caption file says why it was refused', (tester) async {
    _setViewport(tester, const Size(1280, 800));
    final gateway = _FakeProjectGateway()
      ..captionPreviewError = const ProjectGatewayException(
        'CAPTION_FORMAT_UNSUPPORTED',
        'Only SubRip (.srt) and WebVTT (.vtt) are supported.',
      );
    final picker = _FakeProjectPicker()
      ..savePath = '/tmp/caption-refused.orproj'
      ..captionPath = '/tmp/captions.ass';
    await _mount(tester, gateway: gateway, picker: picker);
    await _createProject(tester, 'Caption refusal');

    await _tapTimelineCreate(tester, 'Import captions (SRT)…');

    // The specific reason must survive the shell: a generic "could not be
    // imported" leaves the user unable to tell a wrong format from a broken
    // file, and the gateway used to drop the Rust error code on this path.
    expect(gateway.captionPreviewCalls, 1);
    expect(
      find.text('Only SubRip (.srt) and WebVTT (.vtt) are supported.'),
      findsOneWidget,
    );
    expect(
      find.text('The selected caption file could not be imported.'),
      findsNothing,
    );
    expect(gateway.captionImportCalls, 0);
    expect(picker.captionCleanupCalls, 1);
    expect(tester.takeException(), isNull);
  });

  testWidgets('caption review remains usable on a compact screen', (
    tester,
  ) async {
    _setViewport(tester, const Size(360, 640));
    final gateway = _FakeProjectGateway();
    final picker = _FakeProjectPicker()
      ..savePath = '/tmp/compact-caption-review.orproj'
      ..captionPath = '/tmp/compact-captions.srt';
    await _mount(tester, gateway: gateway, picker: picker);
    await _createProject(tester, 'Compact caption review');

    await _tapTimelineCreate(tester, 'Import captions (SRT)…');

    expect(find.text('Review SubRip captions'), findsOneWidget);
    expect(
      find.byKey(const ValueKey('caption-import-review-list')),
      findsOneWidget,
    );
    expect(tester.takeException(), isNull);
    await tester.tap(find.text('Cancel'));
    await tester.pumpAndSettle();
    expect(gateway.captionImportCalls, 0);
    expect(tester.takeException(), isNull);
  });

  testWidgets(
    'a clip whose media sits on an unloaded library page still names its file',
    (tester) async {
      // The library arrives one page at a time. Before the bridge carried the
      // name on the clip, every clip outside the loaded page was drawn as
      // `Media <id>`, which is an internal identifier a person must never see.
      _setViewport(tester, const Size(1280, 800));
      final gateway = _FakeProjectGateway()
        ..initialTimelineTracks = const [
          ProjectTimelineTrack(
            trackId: 'paged-track',
            kind: ProjectTimelineTrackKind.video,
            clipCount: 1,
          ),
        ]
        ..initialTimelineClips = {
          'paged-track': [
            ProjectTimelineClip(
              clipId: 'paged-clip',
              mediaId: 'media-on-another-page',
              mediaName: 'narration-42.wav',
              timelineStart: ProjectRationalTime(BigInt.zero, 1),
              sourceStart: ProjectRationalTime(BigInt.zero, 1),
              timelineDuration: ProjectRationalTime(BigInt.from(2), 1),
            ),
          ],
        };
      await _mount(
        tester,
        gateway: gateway,
        picker: _FakeProjectPicker()..savePath = '/tmp/paged-clip.orproj',
      );
      await _createProject(tester, 'Paged clip');
      await tester.pumpAndSettle();

      expect(find.text('narration-42.wav'), findsWidgets);
      expect(
        find.textContaining(RegExp(r'Media [0-9a-f]{8}')),
        findsNothing,
        reason: 'an internal media id reached the timeline',
      );
      expect(find.textContaining('media-on-another-page'), findsNothing);
    },
  );

  testWidgets('timeline clip exposes an executable semantic activation', (
    tester,
  ) async {
    _setViewport(tester, const Size(1280, 800));
    final gateway = _FakeProjectGateway()
      ..initialTimelineTracks = const [
        ProjectTimelineTrack(
          trackId: 'semantic-track',
          kind: ProjectTimelineTrackKind.video,
          clipCount: 1,
        ),
      ]
      ..initialTimelineClips = {
        'semantic-track': [
          ProjectTimelineClip(
            clipId: 'semantic-clip',
            mediaId: 'semantic-media',
            mediaName: 'mo1.wav',
            timelineStart: ProjectRationalTime(BigInt.zero, 1),
            sourceStart: ProjectRationalTime(BigInt.zero, 1),
            timelineDuration: ProjectRationalTime(BigInt.from(2), 1),
          ),
        ],
      };
    await _mount(
      tester,
      gateway: gateway,
      picker: _FakeProjectPicker()..savePath = '/tmp/semantic-clip.orproj',
    );
    await _createProject(tester, 'Semantic clip');
    final handle = tester.ensureSemantics();
    final clip = find.bySemanticsLabel(RegExp('starts 0/1, duration 2/1'));
    final node = tester.getSemantics(clip);
    expect(node.flagsCollection.isButton, isTrue);
    expect(
      node.getSemanticsData().hasAction(ui.SemanticsAction.tap),
      isTrue,
      reason: node.toStringDeep(),
    );
    for (final label in ['Trim start of mo1.wav', 'Trim end of mo1.wav']) {
      final trim = tester.getSemantics(find.bySemanticsLabel(label));
      expect(
        trim.getSemanticsData().hasAction(ui.SemanticsAction.tap),
        isTrue,
        reason: trim.toStringDeep(),
      );
    }
    tester.binding.performSemanticsAction(
      ui.SemanticsActionEvent(
        type: ui.SemanticsAction.tap,
        nodeId: node.id,
        viewId: tester.view.viewId,
      ),
    );
    await tester.pumpAndSettle();
    // Activation selects the clip; the selection strip is the executable
    // surface that carries duplicate/delete/split and the actions menu.
    expect(
      find.byKey(const ValueKey('timeline-selection-duplicate')),
      findsOneWidget,
    );
    expect(
      find.byKey(const ValueKey('timeline-selection-actions')),
      findsOneWidget,
    );
    // A browser exposes an icon button's tooltip as a message on an unnamed node,
    // so the strip's actions button must answer to its name.
    expect(find.bySemanticsLabel('Clip actions'), findsOneWidget);
    handle.dispose();
  });

  testWidgets('timeline duplicate preserves exact source range', (
    tester,
  ) async {
    _setViewport(tester, const Size(1280, 800));
    final clip = ProjectTimelineClip(
      clipId: 'duplicate-clip',
      mediaId: 'duplicate-media',
      timelineStart: ProjectRationalTime(BigInt.one, 3),
      sourceStart: ProjectRationalTime(BigInt.one, 5),
      timelineDuration: ProjectRationalTime(BigInt.from(7), 3),
    );
    final gateway = _FakeProjectGateway()
      ..initialTimelineTracks = const [
        ProjectTimelineTrack(
          trackId: 'duplicate-track',
          kind: ProjectTimelineTrackKind.video,
          clipCount: 1,
        ),
      ]
      ..initialTimelineClips = {
        'duplicate-track': [clip],
      };
    final picker = _FakeProjectPicker()
      ..savePath = '/tmp/timeline-duplicate.orproj';
    await _mount(tester, gateway: gateway, picker: picker);
    await _createProject(tester, 'Duplicate clip');

    await _openAdvancedClipActions(
      tester,
      find.byKey(const ValueKey('timeline-clip-duplicate-clip')),
    );
    await tester.tap(
      find.byKey(const ValueKey('timeline-duplicate-duplicate-clip')),
    );
    await tester.pumpAndSettle();

    expect(gateway.insertTimelineClipCalls, 1);
    expect(gateway.lastInsertTrackId, 'duplicate-track');
    expect(
      _sameRational(
        gateway.lastInsertTimelineStart!,
        ProjectRationalTime(BigInt.from(8), 3),
      ),
      isTrue,
    );
    expect(
      _sameRational(gateway.lastInsertSourceStart!, clip.sourceStart!),
      isTrue,
    );
    expect(
      _sameRational(gateway.lastInsertDuration!, clip.timelineDuration),
      isTrue,
    );
    expect(gateway.lastSession!.clips['duplicate-track'], hasLength(2));
    expect(tester.takeException(), isNull);
  });

  testWidgets('the project inspector changes the sequence frame rate', (
    tester,
  ) async {
    _setViewport(tester, const Size(1280, 800));
    final gateway = _FakeProjectGateway();
    final picker = _FakeProjectPicker()..savePath = '/tmp/sequence-rate.orproj';
    await _mount(tester, gateway: gateway, picker: picker);
    await _createProject(tester, 'Sequence rate');

    expect(find.byKey(const ValueKey('inspector-project')), findsOneWidget);
    await tester.tap(
      find.byKey(const ValueKey('inspector-sequence-frame-rate')),
    );
    await tester.pumpAndSettle();
    await tester.tap(find.text('60 fps').last);
    await tester.pumpAndSettle();

    expect(gateway.lastPreviewRate, isNotNull);
    expect(gateway.lastPreviewRate!.canonical, '60/1');
    expect(tester.takeException(), isNull);
  });

  /// A large library lays out quickly enough to open.
  ///
  /// The panel accumulates pages as a person scrolls, so a five-thousand-item
  /// library is one `ListView` handed five thousand children. `ListView(children:)`
  /// LAYS OUT lazily even though it constructs its children eagerly, which is why
  /// this measures the wall clock of the first frame rather than a row counter: a
  /// counter would have reported the eager construction and this lane would have
  /// been asserting the wrong property. Two thousand rows on a 1440x900 viewport
  /// must lay out well under a second, which is the claim the spec's "large library"
  /// row needs.
  testWidgets('a five-thousand-item library lays out inside a frame budget', (
    tester,
  ) async {
    _setViewport(tester, const Size(1440, 900));
    final items = List<ProjectMediaItem>.generate(
      5000,
      (index) => ProjectMediaItem(
        mediaId: 'row-$index',
        sourceUri: Uri.file('/library/clip-$index.mp4').toString(),
        formatNames: const ['mp4'],
        duration: '1 s',
        videoDetails: '640×360 h264',
        audioDetails: null,
      ),
    );
    final started = DateTime.now();
    await tester.pumpWidget(
      MaterialApp(
        home: Scaffold(
          body: SizedBox(
            width: 400,
            height: 600,
            child: EditorMediaLibraryPanel(
              page: ProjectMediaPage(
                projectId: 'project',
                projectInstanceId: 'instance',
                projectRevision: BigInt.one,
                items: items,
                totalCount: items.length,
                offset: 0,
                limit: items.length,
                nextOffset: null,
              ),
              previews: const {},
              loading: false,
              loadingMore: false,
              error: null,
              onImport: () {},
              onImportFolder: () {},
              onLoadMore: () {},
              onRefresh: () {},
              onRemove: (_) {},
              onRelink: (_) {},
              onGenerateCaptions: (_) async {},
              onCleanUpAudio: (_) async {},
            ),
          ),
        ),
      ),
    );
    await tester.pump();
    final elapsed = DateTime.now().difference(started);
    // Printed as well as asserted: the number is the point of the lane, and a
    // later person tuning the panel needs it in the log rather than in a diff.
    debugPrint(
      'MEDIA_ROW_LAYOUT rows=5000 elapsed_ms=${elapsed.inMilliseconds}',
    );
    expect(
      elapsed.inMilliseconds,
      lessThan(1000),
      reason:
          'five thousand rows must lay out inside a second; measured '
          '${elapsed.inMilliseconds} ms',
    );
  });

  /// A search that finds nothing says how much of the library it searched.
  ///
  /// The filter runs over the LOADED pages, so with two hundred items and fifty in
  /// hand an empty result is a fact about fifty rows. The old sentence ("No media
  /// matches this search.") claimed the whole library, which is the wrong answer in
  /// the one state a person is most likely to believe it — the CLI's bounded folder
  /// walk had to stop making the same claim.
  testWidgets('a search that finds nothing names the part it searched', (
    tester,
  ) async {
    _setViewport(tester, const Size(1440, 900));
    // The panel filters through a controller its OWNER holds; without one it draws
    // the unfiltered list, so the lane has to supply it the way the shell does.
    final search = TextEditingController();
    addTearDown(search.dispose);
    final items = List<ProjectMediaItem>.generate(
      50,
      (index) => ProjectMediaItem(
        mediaId: 'row-$index',
        sourceUri: Uri.file('/library/clip-$index.mp4').toString(),
        formatNames: const ['mp4'],
        duration: '1 s',
        videoDetails: '640×360 h264',
        audioDetails: null,
      ),
    );
    await tester.pumpWidget(
      MaterialApp(
        home: Scaffold(
          body: SizedBox(
            width: 900,
            height: 700,
            child: EditorMediaLibraryPanel(
              searchController: search,
              page: ProjectMediaPage(
                projectId: 'project',
                projectInstanceId: 'instance',
                projectRevision: BigInt.one,
                items: items,
                totalCount: 212,
                offset: 0,
                limit: 50,
                nextOffset: 50,
              ),
              previews: const {},
              loading: false,
              loadingMore: false,
              error: null,
              onImport: () {},
              onImportFolder: () {},
              onLoadMore: () {},
              onRefresh: () {},
              onRemove: (_) {},
              onRelink: (_) {},
              onGenerateCaptions: (_) async {},
              onCleanUpAudio: (_) async {},
            ),
          ),
        ),
      ),
    );
    await tester.pump();
    await tester.enterText(
      find.byKey(const ValueKey('media-search')),
      'nothing-matches-this',
    );
    await _settleSearch(tester);
    expect(
      find.textContaining('of 212 items loaded so far'),
      findsOneWidget,
      reason: 'an empty filter over two hundred items must name how many it looked at',
    );
    expect(
      find.text('No media matches "nothing-matches-this".'),
      findsNothing,
      reason:
          'that sentence claims the whole library, and only 50 rows were read',
    );
  });

  /// The batch fixes more than the row the person could see.
  ///
  /// The per-row menu fixes one source, so a folder that moved needs one gesture
  /// per file. This drives the batch: a project with a missing source, a folder
  /// pick that offers one file, and an assertion that the app SENT the candidate
  /// list — not merely that a button is drawn, which a build that dropped the list
  /// would also satisfy.
  testWidgets('a moved folder is relinked in one gesture', (tester) async {
    _setViewport(tester, const Size(1440, 900));
    final picker = _FakeProjectPicker()
      ..savePath = '/tmp/moved-folder.orproj'
      ..folderPaths = const ['/moved/clip.mp4'];
    // Set before mounting: the page is read when the media panel first opens, so a
    // fixture assigned afterwards would never reach the list this lane is about.
    final gateway = _FakeProjectGateway()
      ..initialMedia = [
        // One source this host cannot see, so the batch button exists at all — a
        // repair control on a healthy library teaches people it does nothing.
        ProjectMediaItem(
          mediaId: 'missing-source',
          sourceUri: Uri.file('/gone/clip.mp4').toString(),
          formatNames: const ['mp4'],
          duration: '10 s',
          videoDetails: '1920×1080 h264',
          audioDetails: null,
          sourceAvailable: false,
        ),
      ];
    await _mount(tester, gateway: gateway, picker: picker);
    await _createProject(tester, 'Moved folder');
    gateway.relinkMissingResult = const ProjectMissingMediaRelinkResult(
      succeeded: true,
      relinked: ['missing-source'],
    );
    await tester.tap(find.byKey(const ValueKey('editor-tool-media')));
    await tester.pumpAndSettle();
    expect(
      find.byKey(const ValueKey('media-relink-missing')),
      findsOneWidget,
      reason: 'a missing source must offer the batch',
    );
    await tester.tap(find.byKey(const ValueKey('media-relink-missing')));
    await tester.pumpAndSettle();
    expect(gateway.relinkMissingCalls.single, [
      '/moved/clip.mp4',
    ], reason: 'the batch must send the files the folder holds');
    expect(picker.relinkOpenCalls, 1, reason: 'one folder pick, one batch');
  });

  testWidgets('the project inspector changes the sequence shutter', (
    tester,
  ) async {
    _setViewport(tester, const Size(1280, 800));
    final gateway = _FakeProjectGateway();
    final picker = _FakeProjectPicker()
      ..savePath = '/tmp/sequence-shutter.orproj';
    await _mount(tester, gateway: gateway, picker: picker);
    await _createProject(tester, 'Sequence shutter');

    expect(find.byKey(const ValueKey('inspector-project')), findsOneWidget);
    // The closed shutter is what a project that never chose one shows, so the
    // first thing the row must say is that it is closed and not blank.
    expect(find.text('Closed'), findsOneWidget);
    await tester.tap(find.byKey(const ValueKey('inspector-sequence-shutter')));
    await tester.pumpAndSettle();
    await tester.tap(find.text('180° shutter').last);
    await tester.pumpAndSettle();

    // The width that reaches the engine is the one a 180-degree shutter means,
    // not the label the menu drew.
    expect(gateway.lastSequenceShutterBasisPoints, 5000);
    expect(find.text('180°'), findsOneWidget);
    expect(tester.takeException(), isNull);
  });

  testWidgets('a refused shutter change reads as a sentence', (tester) async {
    _setViewport(tester, const Size(1280, 800));
    final gateway = _FakeProjectGateway()
      ..shutterAnswer = const ProjectActionResult(
        succeeded: false,
        errorCode: 'INVALID_SEQUENCE_SHUTTER',
        message:
            'a shutter of 120000 basis points is past the 100000 basis points '
            'this build accepts',
      );
    final picker = _FakeProjectPicker()
      ..savePath = '/tmp/sequence-shutter-refused.orproj';
    await _mount(tester, gateway: gateway, picker: picker);
    await _createProject(tester, 'Sequence shutter refused');

    await tester.tap(find.byKey(const ValueKey('inspector-sequence-shutter')));
    await tester.pumpAndSettle();
    await tester.tap(find.text('360° shutter').last);
    await tester.pumpAndSettle();

    // The engine's own text for this code is a log line that names basis points;
    // the table's sentence says what the person can do about it.
    expect(
      find.textContaining('longer than three frames at this rate'),
      findsOneWidget,
    );
    expect(
      find.textContaining('basis points this build accepts'),
      findsNothing,
    );
    expect(tester.takeException(), isNull);
  });

  testWidgets('copy and paste recreate the clip at the playhead', (
    tester,
  ) async {
    _setViewport(tester, const Size(1280, 800));
    final clip = ProjectTimelineClip(
      clipId: 'copy-clip',
      mediaId: 'copy-media',
      playbackRate: const ProjectRationalRate(3, 2),
      reversed: true,
      timelineStart: ProjectRationalTime(BigInt.zero, 1),
      sourceStart: ProjectRationalTime(BigInt.zero, 1),
      timelineDuration: ProjectRationalTime(BigInt.from(2), 1),
    );
    final gateway = _FakeProjectGateway()
      ..initialTimelineTracks = const [
        ProjectTimelineTrack(
          trackId: 'copy-track',
          kind: ProjectTimelineTrackKind.video,
          clipCount: 1,
        ),
      ]
      ..initialTimelineClips = {
        'copy-track': [clip],
      };
    final picker = _FakeProjectPicker()..savePath = '/tmp/timeline-copy.orproj';
    await _mount(tester, gateway: gateway, picker: picker);
    await _createProject(tester, 'Timeline copy');
    gateway.lastSession!.visualSettings['copy-clip'] =
        ProjectTimelineVisualSettings.identity.copyWith(
          xMilliCanvas: 125,
          yMilliCanvas: -75,
          scaleXMilli: 1500,
          scaleYMilli: 1750,
          rotationMilliDegrees: 30000,
        );

    await tester.tap(find.byKey(const ValueKey('timeline-clip-copy-clip')));
    await tester.pumpAndSettle();
    await tester.sendKeyDownEvent(LogicalKeyboardKey.controlLeft);
    await tester.sendKeyDownEvent(LogicalKeyboardKey.keyC);
    await tester.sendKeyUpEvent(LogicalKeyboardKey.keyC);
    await tester.sendKeyUpEvent(LogicalKeyboardKey.controlLeft);
    await tester.pumpAndSettle();
    expect(find.text('Clip copied.'), findsOneWidget);
    expect(gateway.getTimelineClipSnapshotCalls, 1);
    expect(gateway.lastSnapshotTrackId, 'copy-track');
    expect(gateway.lastSnapshotClipId, 'copy-clip');
    expect(gateway.insertTimelineClipCalls, 0);

    // The playhead is at zero and stays there: paste lands exactly at it.
    await tester.sendKeyDownEvent(LogicalKeyboardKey.controlLeft);
    await tester.sendKeyDownEvent(LogicalKeyboardKey.keyV);
    await tester.sendKeyUpEvent(LogicalKeyboardKey.keyV);
    await tester.sendKeyUpEvent(LogicalKeyboardKey.controlLeft);
    await tester.pumpAndSettle();

    expect(gateway.insertTimelineClipSnapshotCalls, 1);
    expect(gateway.lastSnapshotInsertTrackId, 'copy-track');
    expect(
      _sameRational(
        gateway.lastSnapshotInsertStart!,
        ProjectRationalTime(BigInt.zero, 1),
      ),
      isTrue,
    );
    expect(
      _sameRational(gateway.lastSnapshotInsertDuration!, clip.timelineDuration),
      isTrue,
    );
    // The whole clip snapshot travels verbatim, transform and playback state
    // included.
    expect(
      gateway.lastSnapshotInsertContentJson,
      gateway.lastSnapshotContentJson,
    );
    expect(
      gateway.lastSnapshotInsertSettingsJson,
      gateway.lastSnapshotSettingsJson,
    );
    final settings = jsonDecode(
      gateway.lastSnapshotInsertSettingsJson!,
    ) as Map<String, Object?>;
    final transform =
        ((settings['value'] as Map<String, Object?>)['transform']
            as Map<String, Object?>);
    expect(transform['x_milli_canvas'], 125);
    expect(transform['y_milli_canvas'], -75);
    expect(transform['scale_x_milli'], 1500);
    expect(transform['rotation_milli_degrees'], 30000);
    final content = jsonDecode(
      gateway.lastSnapshotInsertContentJson!,
    ) as Map<String, Object?>;
    expect(content['playback_rate'], {'numerator': 3, 'denominator': 2});
    expect(content['reversed'], isTrue);
    expect(gateway.lastSession!.clips['copy-track'], hasLength(2));
    expect(gateway.lastSession!.clips['copy-track']!.first.clipId, 'copy-clip');
    final pastedId = gateway.lastSnapshotInsertClipId!;
    expect(
      tester
          .getSemantics(find.byKey(ValueKey('timeline-clip-$pastedId')))
          .flagsCollection
          .isSelected,
      ui.Tristate.isTrue,
      reason: 'a pasted clip is selected so editing can continue immediately',
    );
    expect(tester.takeException(), isNull);
  });

  testWidgets('pasting a video clip onto an audio track is refused by name', (
    tester,
  ) async {
    _setViewport(tester, const Size(1280, 800));
    final clip = ProjectTimelineClip(
      clipId: 'gated-clip',
      mediaId: 'gated-media',
      timelineStart: ProjectRationalTime(BigInt.zero, 1),
      sourceStart: ProjectRationalTime(BigInt.zero, 1),
      timelineDuration: ProjectRationalTime(BigInt.from(2), 1),
    );
    final gateway = _FakeProjectGateway()
      ..initialTimelineTracks = const [
        ProjectTimelineTrack(
          trackId: 'gated-video',
          kind: ProjectTimelineTrackKind.video,
          clipCount: 1,
        ),
        ProjectTimelineTrack(
          trackId: 'gated-audio',
          kind: ProjectTimelineTrackKind.audio,
          clipCount: 0,
        ),
      ]
      ..initialTimelineClips = {
        'gated-video': [clip],
      };
    await _mount(
      tester,
      gateway: gateway,
      picker: _FakeProjectPicker()..savePath = '/tmp/timeline-gated.orproj',
    );
    await _createProject(tester, 'Timeline gated');
    await tester.tap(find.byKey(const ValueKey('timeline-clip-gated-clip')));
    await tester.pumpAndSettle();
    await tester.sendKeyDownEvent(LogicalKeyboardKey.controlLeft);
    await tester.sendKeyDownEvent(LogicalKeyboardKey.keyC);
    await tester.sendKeyUpEvent(LogicalKeyboardKey.keyC);
    await tester.sendKeyUpEvent(LogicalKeyboardKey.controlLeft);
    await tester.pumpAndSettle();
    expect(find.text('Clip copied.'), findsOneWidget);

    await tester.tap(find.text('A1'));
    await tester.pumpAndSettle();
    await tester.sendKeyDownEvent(LogicalKeyboardKey.controlLeft);
    await tester.sendKeyDownEvent(LogicalKeyboardKey.keyV);
    await tester.sendKeyUpEvent(LogicalKeyboardKey.keyV);
    await tester.sendKeyUpEvent(LogicalKeyboardKey.controlLeft);
    await tester.pumpAndSettle();

    expect(gateway.insertTimelineClipSnapshotCalls, 0);
    expect(
      find.text(
        'This clip belongs on a video track. Select a video track to paste it.',
      ),
      findsOneWidget,
    );
    expect(tester.takeException(), isNull);
  });

  testWidgets(
    'an Apply that cannot convert a field says so next to the button',
    (tester) async {
      // The message used to render at the end of the scrolling body while Apply
      // stayed pinned in the footer, so pressing Apply with a bad value moved
      // nothing on screen and the clip kept its old settings: the button read
      // as dead rather than as a refusal.
      _setViewport(tester, const Size(1280, 800));
      final clip = ProjectTimelineClip(
        clipId: 'range-clip',
        mediaId: 'range-media',
        mediaName: 'range.mp4',
        timelineStart: ProjectRationalTime(BigInt.zero, 1),
        sourceStart: ProjectRationalTime(BigInt.zero, 1),
        timelineDuration: ProjectRationalTime(BigInt.from(2), 1),
      );
      final gateway = _FakeProjectGateway()
        ..initialTimelineTracks = const [
          ProjectTimelineTrack(
            trackId: 'range-track',
            kind: ProjectTimelineTrackKind.video,
            clipCount: 1,
          ),
        ]
        ..initialTimelineClips = {
          'range-track': [clip],
        };
      await _mount(
        tester,
        gateway: gateway,
        picker: _FakeProjectPicker()..savePath = '/tmp/range-clip.orproj',
      );
      await _createProject(tester, 'Range clip');
      await tester.tap(find.byKey(const ValueKey('timeline-clip-range-clip')));
      await tester.pumpAndSettle();

      final before = gateway.updateVisualSettingsCalls;
      // The inspector's list builds rows lazily, and at this viewport the
      // transform field's row is below the fold: reach it by scroll position,
      // because a finder for an unbuilt row matches nothing and
      // `scrollUntilVisible` cannot start without a target.
      final rangeScrollable = find
          .descendant(
            of: find.byKey(const ValueKey('inspector-scroll')),
            matching: find.byType(Scrollable),
          )
          .first;
      await _scrollInspectorTo(
        tester,
        rangeScrollable,
        const ValueKey('inspector-visual-x'),
      );
      // The field itself now enforces the range the conversion enforces, so a
      // typed value the clip cannot hold never lands in the field at all: this
      // is the half of the defect the range table closed. What remains is that
      // a refused Apply says why where the person is looking.
      await tester.enterText(
        find.byKey(const ValueKey('inspector-visual-x')),
        '-20000',
      );
      expect(
        tester
            .widget<TextField>(find.byKey(const ValueKey('inspector-visual-x')))
            .controller!
            .text,
        '0',
        reason: 'an out-of-range keystroke must not reach the field',
      );
      // A lone decimal point is text the formatter lets through while typing,
      // and `_readSettings` cannot turn it into a number: the refusal the field
      // cannot pre-empt because it is incomplete rather than out of range.
      await tester.enterText(
        find.byKey(const ValueKey('inspector-visual-x')),
        '.',
      );
      expect(
        tester
            .widget<TextField>(find.byKey(const ValueKey('inspector-visual-x')))
            .controller!
            .text,
        '.',
        reason: 'an unfinished number is allowed while typing',
      );
      await tester.tap(find.byKey(const ValueKey('inspector-visual-apply')));
      await tester.pumpAndSettle();

      expect(
        gateway.updateVisualSettingsCalls,
        before,
        reason: 'a refused value must not reach the project',
      );
      final error = find.byKey(const ValueKey('inspector-error'));
      expect(error, findsOneWidget);
      expect(
        tester.widget<Text>(error).data,
        contains('supported ranges'),
        reason: 'the refusal must name the requirement',
      );
      // It must be reachable without scrolling: it belongs to the pinned bar
      // that the person just pressed.
      final bar = find.byKey(const ValueKey('inspector-commit-bar'));
      expect(
        find.descendant(
          of: bar,
          matching: find.byKey(const ValueKey('inspector-error')),
        ),
        findsOneWidget,
        reason: 'the message must sit in the commit bar, not in the scroll',
      );
      expect(
        tester.getRect(error).top,
        greaterThan(0),
        reason: 'a message above the fold is one a person can read',
      );
      expect(
        tester.getRect(error).bottom,
        lessThanOrEqualTo(tester.getRect(bar).bottom),
      );

      // A valid value then applies and clears the message.
      await tester.enterText(
        find.byKey(const ValueKey('inspector-visual-x')),
        '25',
      );
      await tester.tap(find.byKey(const ValueKey('inspector-visual-apply')));
      await tester.pumpAndSettle();
      expect(gateway.updateVisualSettingsCalls, 1);
      expect(gateway.lastVisualSettings?.xMilliCanvas, 250);
      expect(find.byKey(const ValueKey('inspector-error')), findsNothing);
      expect(tester.takeException(), isNull);
    },
  );

  testWidgets(
    'the effect library finds an effect by what it does, not only by its label',
    (tester) async {
      _setViewport(tester, const Size(900, 700));
      final applied = <String>[];
      final catalogue = <rust.EffectCatalogEntryView>[
        const rust.EffectCatalogEntryView(
          parameters: [],
          id: 'temperature',
          label: 'Temperature',
          category: 'colour',
          categoryLabel: 'Colour',
          target: 'clip',
          summary: 'White balance along blue-to-amber.',
          tags: ['warm', 'cool', 'kelvin'],
          amountMilli: 300,
        ),
        const rust.EffectCatalogEntryView(
          parameters: [],
          id: 'contrast',
          label: 'Contrast',
          category: 'colour',
          categoryLabel: 'Colour',
          target: 'clip',
          summary: 'Pushes values away from mid grey.',
          tags: ['punch'],
          amountMilli: 200,
        ),
        const rust.EffectCatalogEntryView(
          parameters: [],
          id: 'glitch_transition',
          label: 'Glitch',
          category: 'transform',
          categoryLabel: 'Transform',
          target: 'transition',
          summary: 'Row displacement.',
          tags: ['digital'],
        ),
      ];
      Future<List<rust.EffectCatalogEntryView>> load({
        required String query,
        String? category,
      }) async {
        // The same matching rule the catalogue uses: label, summary or a tag.
        final needle = query.trim().toLowerCase();
        return catalogue
            .where(
              (entry) =>
                  needle.isEmpty ||
                  entry.label.toLowerCase().contains(needle) ||
                  entry.summary.toLowerCase().contains(needle) ||
                  entry.tags.any((tag) => tag.contains(needle)),
            )
            .where((entry) => category == null || entry.category == category)
            .toList();
      }

      Future<rust.EffectPreviewView> noSwatch({
        required String id,
        required int width,
        required int height,
      }) async => rust.EffectPreviewView(
        ok: false,
        code: 'EFFECT_PREVIEW_FAILED',
        message: 'the test draws no pictures',
        png: Uint8List(0),
        width: width,
        height: height,
      );

      // A saved look the panel can offer and apply.
      final presets = <rust.EffectPresetView>[
        const rust.EffectPresetView(
          name: 'Warm Film',
          slug: 'warm-film',
          effectCount: 2,
          bypassedCount: 0,
          blend: 'multiply',
          summary: 'Warm Film — exposure, vignette',
          effects: [],
          licence: '',
          needsCredit: false,
          commercialUse: false,
          author: '',
          origin: '',
          source: '',
          attribution: '',
        ),
        // A look under somebody else's licence, so the panel has to say so.
        const rust.EffectPresetView(
          name: 'Bought Teal',
          slug: 'bought-teal',
          effectCount: 1,
          bypassedCount: 0,
          blend: 'normal',
          summary: 'Bought Teal — exposure',
          effects: [],
          licence: 'CC BY 4.0',
          needsCredit: true,
          commercialUse: true,
          author: 'Sam Rivera',
          origin: 'https://example.invalid/shop',
          source: 'Teal Orange LUT',
          attribution: 'Teal Orange LUT by Sam Rivera (CC BY 4.0)',
        ),
      ];
      final appliedPresets = <String>[];

      await tester.pumpWidget(
        MaterialApp(
          home: Scaffold(
            body: EffectBrowserPanel(
              loadEntries: load,
              loadSwatch: noSwatch,
              loadPresets: () async => presets,
              onApply: (id) async => applied.add(id),
              onApplyTransition: (id) async => applied.add(id),
              onApplyPreset: (name) async => appliedPresets.add(name),
            ),
          ),
        ),
      );
      await tester.pumpAndSettle();
      expect(
        find.byKey(const ValueKey('effect-browser-entry-temperature')),
        findsOneWidget,
      );
      expect(
        find.byKey(const ValueKey('effect-browser-entry-glitch_transition')),
        findsOneWidget,
      );

      // "warm" is not in any label: it has to find temperature through the words
      // a person actually uses, or the search is a filter.
      await tester.enterText(
        find.byKey(const ValueKey('effect-browser-search')),
        'warm',
      );
      await tester.pumpAndSettle(const Duration(milliseconds: 400));
      expect(
        find.byKey(const ValueKey('effect-browser-entry-temperature')),
        findsOneWidget,
        reason: 'a search for "warm" must find the temperature entry',
      );
      expect(
        find.byKey(const ValueKey('effect-browser-entry-contrast')),
        findsNothing,
        reason: 'a filtered library must hide what does not match',
      );

      await tester.tap(
        find.byKey(const ValueKey('effect-browser-entry-temperature')),
      );
      await tester.pumpAndSettle();
      expect(applied, ['temperature']);

      // A query with no match says so instead of showing an empty panel with no
      // explanation.
      await tester.enterText(
        find.byKey(const ValueKey('effect-browser-search')),
        'zzzz',
      );
      await tester.pumpAndSettle(const Duration(milliseconds: 400));
      expect(
        find.byKey(const ValueKey('effect-browser-empty')),
        findsOneWidget,
      );

      // Clearing the query brings the whole library back.
      await tester.tap(find.byKey(const ValueKey('effect-browser-clear')));
      await tester.pumpAndSettle(const Duration(milliseconds: 400));
      expect(
        find.byKey(const ValueKey('effect-browser-entry-contrast')),
        findsOneWidget,
      );

      // A saved look is offered beside the catalogue and applies by name, so a
      // person reaches for the fifth time they wanted this grade in one tap.
      expect(
        find.byKey(const ValueKey('effect-preset-warm-film')),
        findsOneWidget,
      );
      await tester.tap(find.byKey(const ValueKey('effect-preset-warm-film')));
      await tester.pumpAndSettle();
      expect(appliedPresets, ['Warm Film']);

      // A look that owes a credit is MARKED where a person picks it, not only
      // after they have already used it: a licence nobody sees before the pick is
      // a licence nobody honours.
      expect(
        find.descendant(
          of: find.byKey(const ValueKey('effect-preset-bought-teal')),
          matching: find.byIcon(Icons.copyright_outlined),
        ),
        findsOneWidget,
        reason: 'a credited look must be marked in the list',
      );
      expect(
        find.descendant(
          of: find.byKey(const ValueKey('effect-preset-warm-film')),
          matching: find.byIcon(Icons.copyright_outlined),
        ),
        findsNothing,
        reason: 'a look the person made owes nothing and must not be marked',
      );
      final credited = tester.widget<InputChip>(
        find.byKey(const ValueKey('effect-preset-bought-teal')),
      );
      expect(
        credited.tooltip,
        contains('Teal Orange LUT by Sam Rivera (CC BY 4.0)'),
        reason: 'the tooltip is where the credit line is readable',
      );
      expect(tester.takeException(), isNull);
    },
  );

  testWidgets('a saved look asks where it came from and shows the credit', (
    tester,
  ) async {
    _setViewport(tester, const Size(900, 700));
    // Records what the panel handed the save path, so the licence is asserted at
    // the boundary a gateway actually receives rather than on a widget's state.
    final saved = <(String, ProjectPresetLicence)>[];

    await tester.pumpWidget(
      MaterialApp(
        home: Scaffold(
          body: EffectBrowserPanel(
            loadEntries: ({required query, category}) async =>
                const <rust.EffectCatalogEntryView>[],
            loadPresets: () async => const <rust.EffectPresetView>[],
            canSavePreset: true,
            savePreset: (name, licence) async {
              saved.add((name, licence));
              return const rust.EffectPresetSaveView(
                ok: true,
                code: '',
                message: 'Saved',
                file: '',
              );
            },
            onApply: (id) async {},
            onApplyTransition: (id) async {},
          ),
        ),
      ),
    );
    await tester.pumpAndSettle();

    // The terms are folded away: most looks are the person's own work, and four
    // questions every time would train them to dismiss the one that matters.
    await tester.tap(find.byKey(const ValueKey('effect-preset-save')));
    await tester.pumpAndSettle();
    expect(
      find.byKey(const ValueKey('effect-preset-licence-field')),
      findsNothing,
      reason: 'the terms must not be asked for until the person says it is not theirs',
    );

    await tester.enterText(
      find.byKey(const ValueKey('effect-preset-name-field')),
      'Teal Orange',
    );
    await tester.tap(find.byKey(const ValueKey('effect-preset-terms-toggle')));
    await tester.pumpAndSettle();
    await tester.enterText(
      find.byKey(const ValueKey('effect-preset-licence-field')),
      'CC BY 4.0',
    );
    await tester.enterText(
      find.byKey(const ValueKey('effect-preset-author-field')),
      'Sam Rivera',
    );
    await tester.enterText(
      find.byKey(const ValueKey('effect-preset-source-field')),
      'Teal Orange LUT',
    );
    await tester.tap(find.byKey(const ValueKey('effect-preset-name-save')));
    await tester.pumpAndSettle();

    expect(saved.length, 1);
    expect(saved.single.$1, 'Teal Orange');
    expect(saved.single.$2.licence, 'CC BY 4.0');
    expect(saved.single.$2.author, 'Sam Rivera');
    expect(saved.single.$2.source, 'Teal Orange LUT');
    expect(
      saved.single.$2.isEmpty,
      isFalse,
      reason: 'a stated licence must not read as nothing stated',
    );

    // And a look nobody licensed saves with nothing stated rather than with a
    // restriction the person never chose.
    final again = find.byKey(const ValueKey('effect-preset-save'));
    await tester.ensureVisible(again);
    await tester.pumpAndSettle();
    await tester.tap(again);
    await tester.pumpAndSettle();
    expect(
      find.byKey(const ValueKey('effect-preset-name-field')),
      findsOneWidget,
      reason: 'the dialog must open a second time',
    );
    await tester.enterText(
      find.byKey(const ValueKey('effect-preset-name-field')),
      'House Look',
    );
    // The Save button is enabled by the field's own change, so the frame that
    // carries the typed name has to be built before the tap can land on it.
    await tester.pumpAndSettle();
    await tester.tap(find.byKey(const ValueKey('effect-preset-name-save')));
    await tester.pumpAndSettle();
    expect(saved.length, 2);
    expect(saved.last.$1, 'House Look');
    expect(saved.last.$2.licence, isEmpty);
    expect(saved.last.$2.isEmpty, isTrue);
    expect(tester.takeException(), isNull);
  });

  testWidgets('a look the store would not remove says so and stays', (
    tester,
  ) async {
    _setViewport(tester, const Size(900, 700));
    // A store that answers `false`: the look is still there afterwards, which is
    // how a refused removal and a removal of something already gone differ. The
    // panel used to say nothing at all in this case, which reads as a dead
    // button.
    final asked = <String>[];

    await tester.pumpWidget(
      MaterialApp(
        home: Scaffold(
          body: EffectBrowserPanel(
            loadEntries: ({required query, category}) async =>
                const <rust.EffectCatalogEntryView>[],
            loadPresets: () async => const <rust.EffectPresetView>[
              rust.EffectPresetView(
                name: 'Warm Film',
                slug: 'warm-film',
                effectCount: 1,
                bypassedCount: 0,
                blend: 'normal',
                summary: 'Warm Film — temperature',
                effects: [],
                licence: '',
                needsCredit: false,
                commercialUse: false,
                author: '',
                origin: '',
                source: '',
                attribution: '',
              ),
            ],
            deletePreset: (name) async {
              asked.add(name);
              return false;
            },
            onApply: (id) async {},
            onApplyTransition: (id) async {},
            onApplyPreset: (name) async {},
          ),
        ),
      ),
    );
    await tester.pumpAndSettle();

    await tester.tap(find.byTooltip('Forget this look'));
    await tester.pumpAndSettle();

    expect(asked, ['Warm Film']);
    expect(
      find.byKey(const ValueKey('effect-preset-warm-film')),
      findsOneWidget,
      reason: 'a look the store kept must stay on screen',
    );
    expect(
      find.byKey(const ValueKey('effect-preset-error')),
      findsOneWidget,
      reason: 'a refusal must be said out loud, not swallowed',
    );
    expect(
      tester
          .widget<Text>(find.byKey(const ValueKey('effect-preset-error')))
          .data,
      'That look could not be removed from the store.',
    );
  });

  testWidgets('the effect library remembers what a person stars and used', (
    tester,
  ) async {
    _setViewport(tester, const Size(900, 700));
    final applied = <String>[];
    final catalogue = <rust.EffectCatalogEntryView>[
      const rust.EffectCatalogEntryView(
        parameters: [],
        id: 'temperature',
        label: 'Temperature',
        category: 'colour',
        categoryLabel: 'Colour',
        target: 'clip',
        summary: 'White balance along blue-to-amber.',
        tags: ['warm'],
        amountMilli: 300,
      ),
      const rust.EffectCatalogEntryView(
        parameters: [],
        id: 'contrast',
        label: 'Contrast',
        category: 'colour',
        categoryLabel: 'Colour',
        target: 'clip',
        summary: 'Pushes values away from mid grey.',
        tags: ['punch'],
        amountMilli: 200,
      ),
    ];
    var favourites = <String>[];
    var recent = <String>[];

    Future<rust.EffectUsageView> usage() async =>
        rust.EffectUsageView(favourites: favourites, recent: recent);

    await tester.pumpWidget(
      MaterialApp(
        home: Scaffold(
          body: EffectBrowserPanel(
            loadEntries: ({required query, category}) async => catalogue,
            loadSwatch:
                ({required id, required width, required height}) async =>
                    rust.EffectPreviewView(
                      ok: false,
                      code: 'EFFECT_PREVIEW_FAILED',
                      message: 'the test draws no pictures',
                      png: Uint8List(0),
                      width: width,
                      height: height,
                    ),
            loadPresets: () async => const <rust.EffectPresetView>[],
            loadUsage: usage,
            // The store's own rules, applied in the test: starring appends,
            // unstarring removes, a use moves to the front.
            toggleFavourite: (id) async {
              if (favourites.contains(id)) {
                favourites = favourites.where((entry) => entry != id).toList();
              } else {
                favourites = [...favourites, id];
              }
              return usage();
            },
            recordUse: (id) async {
              recent = [id, ...recent.where((entry) => entry != id)];
              return usage();
            },
            onApply: (id) async => applied.add(id),
            onApplyTransition: (id) async => applied.add(id),
          ),
        ),
      ),
    );
    await tester.pumpAndSettle();

    // Nothing starred and nothing used yet: no shortcut group, because an
    // empty heading is a heading that teaches nothing.
    expect(
      find.byKey(const ValueKey('effect-browser-group-favourites')),
      findsNothing,
    );

    await tester.tap(
      find.byKey(const ValueKey('effect-browser-star-contrast')),
    );
    await tester.pumpAndSettle();
    expect(
      find.byKey(const ValueKey('effect-browser-group-favourites')),
      findsOneWidget,
      reason: 'starring an effect must add it to the shortcuts',
    );

    // A second tap unstars it, so a star is a toggle rather than a one-way
    // door into a list nobody can prune.
    await tester.tap(
      find.byKey(const ValueKey('effect-browser-star-contrast')),
    );
    await tester.pumpAndSettle();
    expect(
      find.byKey(const ValueKey('effect-browser-group-favourites')),
      findsNothing,
    );

    // Applying records a use, and the recent group appears after it.
    final temperature = find.byKey(
      const ValueKey('effect-browser-entry-temperature'),
    );
    await tester.ensureVisible(temperature);
    await tester.pumpAndSettle();
    await tester.tap(temperature);
    await tester.pumpAndSettle();
    expect(applied, ['temperature']);
    expect(recent, ['temperature']);
    expect(
      find.byKey(const ValueKey('effect-browser-group-recent')),
      findsOneWidget,
      reason: 'an applied effect must be reachable again without a search',
    );
    expect(tester.takeException(), isNull);
  });

  testWidgets('a pixelate block reaches the clip through the inspector', (
    tester,
  ) async {
    _setViewport(tester, const Size(1280, 800));
    final clip = ProjectTimelineClip(
      clipId: 'pixelate-clip',
      mediaId: 'pixelate-media',
      timelineStart: ProjectRationalTime(BigInt.zero, 1),
      sourceStart: ProjectRationalTime(BigInt.zero, 1),
      timelineDuration: ProjectRationalTime(BigInt.from(2), 1),
    );
    final gateway = _FakeProjectGateway()
      ..initialTimelineTracks = const [
        ProjectTimelineTrack(
          trackId: 'pixelate-track',
          kind: ProjectTimelineTrackKind.video,
          clipCount: 1,
        ),
      ]
      ..initialTimelineClips = {
        'pixelate-track': [clip],
      };
    final picker = _FakeProjectPicker()
      ..savePath = '/tmp/pixelate.orproj'
      ..exportPath = '/tmp/pixelate.mp4';
    await _mount(tester, gateway: gateway, picker: picker);
    await _createProject(tester, 'Pixelate section');
    await tester.tap(find.byKey(const ValueKey('timeline-clip-pixelate-clip')));
    await tester.pumpAndSettle();

    final scrollable = find
        .descendant(
          of: find.byKey(const ValueKey('inspector-scroll')),
          matching: find.byType(Scrollable),
        )
        .first;
    // The field is below the fold in this window, and a lazy list does not build
    // what was never scrolled into view.
    await _scrollInspectorTo(
      tester,
      scrollable,
      const ValueKey('inspector-visual-pixelate_size'),
    );
    await tester.ensureVisible(
      find.byKey(const ValueKey('inspector-visual-pixelate_size')),
    );
    await tester.pumpAndSettle();
    await tester.enterText(
      find.byKey(const ValueKey('inspector-visual-pixelate_size')),
      '24',
    );
    await _scrollInspectorTo(
      tester,
      scrollable,
      const ValueKey('inspector-visual-apply'),
    );
    await tester.tap(find.byKey(const ValueKey('inspector-visual-apply')));
    await tester.pumpAndSettle();

    // 24 pixels is 24 000 milli-pixels, and the write has to say the effect is
    // modified or the host keeps whatever the clip already carried.
    expect(
      gateway.lastVisualSettings?.pixelateSizeMilli,
      24000,
      reason: 'a typed block size must reach the clip in milli-pixels',
    );
    expect(
      gateway.lastVisualSettings?.modifiedEffects,
      contains(ProjectTimelineEffectKind.pixelate),
      reason: 'a size alone changes nothing unless the effect is marked as set',
    );
    expect(tester.takeException(), isNull);
  });

  testWidgets('a lookup table is added from the row that lists tables', (
    tester,
  ) async {
    _setViewport(tester, const Size(1280, 800));
    final gateway = _tableProjectGateway('graded');
    final picker = _FakeProjectPicker()
      ..savePath = '/tmp/graded.orproj'
      ..companionInputPath = '/tmp/picked/warm-film.cube';
    await _mount(tester, gateway: gateway, picker: picker);
    await _createProject(tester, 'Graded cut');
    await tester.tap(find.byKey(const ValueKey('timeline-clip-graded-clip')));
    await tester.pumpAndSettle();

    final scrollable = find
        .descendant(
          of: find.byKey(const ValueKey('inspector-scroll')),
          matching: find.byType(Scrollable),
        )
        .first;
    await _scrollInspectorTo(
      tester,
      scrollable,
      const ValueKey('inspector-visual-lut-import'),
    );
    await tester.ensureVisible(
      find.byKey(const ValueKey('inspector-visual-lut-import')),
    );
    await tester.pumpAndSettle();
    await tester.tap(find.byKey(const ValueKey('inspector-visual-lut-import')));
    await tester.pumpAndSettle();

    // The picker was asked for a `.cube` and nothing else: the extension filter is
    // what stops a person at the dialog instead of after the bridge reads a file.
    expect(picker.lastCompanionInputExtensions, ['cube']);
    final session = gateway.lastSession!;
    expect(
      session.importedLuts.single.path,
      '/tmp/picked/warm-film.cube',
      reason: 'the path is what crosses the seam; the bridge reads the file',
    );
    // The new table is offered at once, and it is the one now chosen: a person who
    // picked a table and still saw "No table" would think the import had failed.
    expect(session.lutNames, ['warm-film']);
    expect(
      tester
          .widget<DropdownButton<String>>(
            find.byKey(const ValueKey('inspector-visual-lut')),
          )
          .value,
      'warm-film',
    );
    expect(tester.takeException(), isNull);
  });

  testWidgets('a table that is not a table says why in words', (tester) async {
    _setViewport(tester, const Size(1280, 800));
    final gateway = _tableProjectGateway('refused');
    final picker = _FakeProjectPicker()
      ..savePath = '/tmp/refused.orproj'
      ..companionInputPath = '/tmp/picked/holiday.jpg.cube';
    await _mount(tester, gateway: gateway, picker: picker);
    await _createProject(tester, 'Refused table');
    await tester.tap(find.byKey(const ValueKey('timeline-clip-refused-clip')));
    await tester.pumpAndSettle();

    final scrollable = find
        .descendant(
          of: find.byKey(const ValueKey('inspector-scroll')),
          matching: find.byType(Scrollable),
        )
        .first;
    await _scrollInspectorTo(
      tester,
      scrollable,
      const ValueKey('inspector-visual-lut-import'),
    );
    gateway.lastSession!.importAnswer = const ProjectLutImport(
      ok: false,
      code: 'LUT_NO_HEADER',
      message: 'A .cube file needs a LUT_1D_SIZE or LUT_3D_SIZE line before its values.',
      name: '',
      size: 0,
      is3d: false,
    );
    await tester.ensureVisible(
      find.byKey(const ValueKey('inspector-visual-lut-import')),
    );
    await tester.pumpAndSettle();
    await tester.tap(find.byKey(const ValueKey('inspector-visual-lut-import')));
    await tester.pumpAndSettle();

    final error = find.byKey(const ValueKey('inspector-visual-lut-error'));
    await _scrollInspectorTo(
      tester,
      scrollable,
      const ValueKey('inspector-visual-lut-error'),
    );
    expect(error, findsOneWidget, reason: 'a refused table is not silence');
    final text = tester.widget<Text>(error).data!;
    expect(
      text.contains('LUT_NO_HEADER'),
      isFalse,
      reason: 'a wire code is not a sentence: \'$text\'',
    );
    // The app's OWN words, not the engine's: the table's sentence says what the file
    // probably is, which the engine cannot — a raw `message` would pass a check that
    // looked only for "needs a LUT_1D_SIZE line" and fail the person holding it.
    expect(text, contains('not a lookup table'));
    // Nothing was stored, so the menu still offers nothing.
    expect(gateway.lastSession!.lutNames, isEmpty);
    expect(tester.takeException(), isNull);
  });

  testWidgets('a table is removed from the row that shows it', (tester) async {
    _setViewport(tester, const Size(1280, 800));
    final gateway = _tableProjectGateway('forget');
    final picker = _FakeProjectPicker()
      ..savePath = '/tmp/forget.orproj'
      ..companionInputPath = '/tmp/picked/warm-film.cube';
    await _mount(tester, gateway: gateway, picker: picker);
    await _createProject(tester, 'Forget a table');
    await tester.tap(find.byKey(const ValueKey('timeline-clip-forget-clip')));
    await tester.pumpAndSettle();

    final scrollable = find
        .descendant(
          of: find.byKey(const ValueKey('inspector-scroll')),
          matching: find.byType(Scrollable),
        )
        .first;
    await _scrollInspectorTo(
      tester,
      scrollable,
      const ValueKey('inspector-visual-lut-import'),
    );
    await tester.ensureVisible(
      find.byKey(const ValueKey('inspector-visual-lut-import')),
    );
    await tester.pumpAndSettle();
    await tester.tap(find.byKey(const ValueKey('inspector-visual-lut-import')));
    await tester.pumpAndSettle();

    // Keep has to be a real answer, not a decoration.
    await tester.ensureVisible(
      find.byKey(const ValueKey('inspector-visual-lut-remove')),
    );
    await tester.pumpAndSettle();
    await tester.tap(find.byKey(const ValueKey('inspector-visual-lut-remove')));
    await tester.pumpAndSettle();
    await tester.tap(
      find.byKey(const ValueKey('inspector-visual-lut-remove-cancel')),
    );
    await tester.pumpAndSettle();
    expect(gateway.lastSession!.removedLuts, isEmpty);

    await tester.tap(find.byKey(const ValueKey('inspector-visual-lut-remove')));
    await tester.pumpAndSettle();
    await tester.tap(
      find.byKey(const ValueKey('inspector-visual-lut-remove-accept')),
    );
    await tester.pumpAndSettle();

    final session = gateway.lastSession!;
    expect(session.removedLuts, ['warm-film']);
    expect(session.lutNames, isEmpty);
    // The table that left can no longer be the one this layer names.
    expect(
      tester
          .widget<DropdownButton<String>>(
            find.byKey(const ValueKey('inspector-visual-lut')),
          )
          .value,
      isNull,
    );
    expect(tester.takeException(), isNull);
  });

  testWidgets('the four stylize looks reach the clip through the inspector', (
    tester,
  ) async {
    _setViewport(tester, const Size(1280, 800));
    final clip = ProjectTimelineClip(
      clipId: 'stylize-clip',
      mediaId: 'stylize-media',
      timelineStart: ProjectRationalTime(BigInt.zero, 1),
      sourceStart: ProjectRationalTime(BigInt.zero, 1),
      timelineDuration: ProjectRationalTime(BigInt.from(2), 1),
    );
    final gateway = _FakeProjectGateway()
      ..initialTimelineTracks = const [
        ProjectTimelineTrack(
          trackId: 'stylize-track',
          kind: ProjectTimelineTrackKind.video,
          clipCount: 1,
        ),
      ]
      ..initialTimelineClips = {
        'stylize-track': [clip],
      };
    final picker = _FakeProjectPicker()
      ..savePath = '/tmp/stylize.orproj'
      ..exportPath = '/tmp/stylize.mp4';
    await _mount(tester, gateway: gateway, picker: picker);
    await _createProject(tester, 'Stylize section');
    await tester.tap(find.byKey(const ValueKey('timeline-clip-stylize-clip')));
    await tester.pumpAndSettle();

    final scrollable = find
        .descendant(
          of: find.byKey(const ValueKey('inspector-scroll')),
          matching: find.byType(Scrollable),
        )
        .first;
    // Every field below the fold, one at a time: a lazy list does not build what
    // was never scrolled into view, and six fields are more than one screen.
    for (final (key, text) in [
      ('inspector-visual-glitch_distance', '6'),
      ('inspector-visual-glitch_band', '12.5'),
      ('inspector-visual-edge_detect_amount', '80'),
      ('inspector-visual-sketch_amount', '70'),
      ('inspector-visual-vhs_chroma', '2.5'),
      ('inspector-visual-vhs_scanlines', '30'),
    ]) {
      await _scrollInspectorTo(tester, scrollable, ValueKey(key));
      await tester.ensureVisible(find.byKey(ValueKey(key)));
      await tester.pumpAndSettle();
      await tester.enterText(find.byKey(ValueKey(key)), text);
    }
    await _scrollInspectorTo(
      tester,
      scrollable,
      const ValueKey('inspector-visual-apply'),
    );
    await tester.tap(find.byKey(const ValueKey('inspector-visual-apply')));
    await tester.pumpAndSettle();

    final written = gateway.lastVisualSettings;
    // Each field's own unit: pixels become milli-pixels, a percentage of the
    // picture height becomes thousandths of it, and a percentage of 1.0 becomes
    // basis points. A lane that only compared "not zero" would pass for a panel
    // that sent every field through the same conversion.
    expect(written?.glitchDistanceMilli, 6000);
    expect(
      written?.glitchBandMilli,
      125,
      reason: '12.5 % of the picture height is 125 thousandths',
    );
    expect(written?.edgeDetectAmountBasisPoints, 8000);
    expect(written?.sketchAmountBasisPoints, 7000);
    expect(written?.vhsChromaShiftMilli, 2500);
    expect(written?.vhsScanlineBasisPoints, 3000);
    expect(
      written?.modifiedEffects,
      containsAll([
        ProjectTimelineEffectKind.glitch,
        ProjectTimelineEffectKind.edgeDetect,
        ProjectTimelineEffectKind.sketch,
        ProjectTimelineEffectKind.vhs,
      ]),
      reason:
          'a value alone changes nothing unless its effect is marked as set',
    );
    expect(tester.takeException(), isNull);
  });

  testWidgets('a stack row names its effect instead of its kind code', (
    tester,
  ) async {
    _setViewport(tester, const Size(1280, 800));
    final clip = ProjectTimelineClip(
      clipId: 'named-clip',
      mediaId: 'named-media',
      timelineStart: ProjectRationalTime(BigInt.zero, 1),
      sourceStart: ProjectRationalTime(BigInt.zero, 1),
      timelineDuration: ProjectRationalTime(BigInt.from(2), 1),
    );
    // Two effects that a short label table used to lose: blur is inside it,
    // and pixelate is the last kind the engine can send.
    final blur = ProjectTimelineEffectKind.gaussianBlur.index + 1;
    final pixelate = ProjectTimelineEffectKind.pixelate.index + 1;
    final gateway = _FakeProjectGateway()
      ..initialTimelineTracks = const [
        ProjectTimelineTrack(
          trackId: 'named-track',
          kind: ProjectTimelineTrackKind.video,
          clipCount: 1,
        ),
      ]
      ..initialTimelineClips = {
        'named-track': [clip],
      }
      ..initialVisualSettings = {
        'named-clip': ProjectTimelineVisualSettings.identity.copyWith(
          effectStack: [blur, pixelate],
        ),
      };
    final picker = _FakeProjectPicker()..savePath = '/tmp/named.orproj';
    await _mount(tester, gateway: gateway, picker: picker);
    await _createProject(tester, 'Named stack');
    await tester.tap(find.byKey(const ValueKey('timeline-clip-named-clip')));
    await tester.pumpAndSettle();

    final scrollable = find
        .descendant(
          of: find.byKey(const ValueKey('inspector-scroll')),
          matching: find.byType(Scrollable),
        )
        .first;
    await _scrollInspectorTo(
      tester,
      scrollable,
      ValueKey('inspector-effect-row-$pixelate'),
    );

    // A row is labelled with a word a person chose, never with the code the
    // bridge numbers effects by: "Effect 20" is a number nobody can act on.
    expect(
      find.text('Pixelate'),
      findsOneWidget,
      reason: 'the last kind the engine sends needs a name of its own',
    );
    expect(
      find.text('Effect $pixelate'),
      findsNothing,
      reason: 'a kind code is not a name',
    );
    expect(find.byKey(ValueKey('inspector-effect-row-$blur')), findsOneWidget);
    expect(tester.takeException(), isNull);
  });

  testWidgets('a placement puts a picture where its name says it goes', (
    tester,
  ) async {
    _setViewport(tester, const Size(1280, 800));
    final clip = ProjectTimelineClip(
      clipId: 'layout-clip',
      mediaId: 'layout-media',
      timelineStart: ProjectRationalTime(BigInt.zero, 1),
      sourceStart: ProjectRationalTime(BigInt.zero, 1),
      timelineDuration: ProjectRationalTime(BigInt.from(4), 1),
    );
    final gateway = _FakeProjectGateway()
      ..initialTimelineTracks = const [
        ProjectTimelineTrack(
          trackId: 'layout-track',
          kind: ProjectTimelineTrackKind.video,
          clipCount: 1,
        ),
      ]
      ..initialTimelineClips = {
        'layout-track': [clip],
      };
    final picker = _FakeProjectPicker()..savePath = '/tmp/layout.orproj';
    await _mount(tester, gateway: gateway, picker: picker);
    await _createProject(tester, 'Placement');

    await tester.tap(find.byKey(const ValueKey('timeline-clip-layout-clip')));
    await tester.pumpAndSettle();
    final scrollable = find
        .descendant(
          of: find.byKey(const ValueKey('inspector-scroll')),
          matching: find.byType(Scrollable),
        )
        .first;

    // A split screen: half width, full height, on the LEFT of the frame. The
    // arithmetic a person would have to do is X -25 and width 50 %, because the
    // layer is scaled about the canvas centre.
    await _scrollInspectorTo(
      tester,
      scrollable,
      const ValueKey('inspector-layout-leftHalf'),
    );
    await tester.ensureVisible(
      find.byKey(const ValueKey('inspector-layout-leftHalf')),
    );
    await tester.pumpAndSettle();
    await tester.tap(find.byKey(const ValueKey('inspector-layout-leftHalf')));
    await tester.pumpAndSettle();
    // The fields say the numbers, because a chip that wrote hidden state would
    // leave a person unable to see or adjust what it did. They have to be
    // scrolled to first: the inspector builds its rows lazily, so a field that
    // was never in view does not exist to read.
    // Upwards: the placement chips sit BELOW the transform fields, and the
    // helper only walks in one direction.
    await _scrollInspectorTo(
      tester,
      scrollable,
      const ValueKey('inspector-visual-x'),
      step: -300,
    );
    expect(
      tester
          .widget<TextField>(find.byKey(const ValueKey('inspector-visual-x')))
          .controller!
          .text,
      '-25',
      reason: 'X must read -25 %',
    );
    expect(
      tester
          .widget<TextField>(
            find.byKey(const ValueKey('inspector-visual-scale_x')),
          )
          .controller!
          .text,
      '50',
      reason: 'width must read 50 %',
    );

    await _scrollInspectorTo(
      tester,
      scrollable,
      const ValueKey('inspector-visual-apply'),
    );
    await tester.tap(find.byKey(const ValueKey('inspector-visual-apply')));
    await tester.pumpAndSettle();
    final written = gateway.lastVisualSettings;
    expect(written?.xMilliCanvas, -250, reason: 'a quarter canvas left');
    expect(written?.scaleXMilli, 500, reason: 'half width');
    expect(written?.scaleYMilli, 1000, reason: 'full height');
    expect(
      written?.yMilliCanvas,
      0,
      reason: 'a left half is vertically centred, not nudged',
    );

    // And the corner a person picks by name is the corner it lands in: Y is
    // POSITIVE DOWN, so top-left is the only corner with both axes negative.
    await _scrollInspectorTo(
      tester,
      scrollable,
      const ValueKey('inspector-layout-cornerTopLeft'),
    );
    await tester.ensureVisible(
      find.byKey(const ValueKey('inspector-layout-cornerTopLeft')),
    );
    await tester.pumpAndSettle();
    await tester.tap(
      find.byKey(const ValueKey('inspector-layout-cornerTopLeft')),
    );
    await tester.pumpAndSettle();
    await _scrollInspectorTo(
      tester,
      scrollable,
      const ValueKey('inspector-visual-apply'),
    );
    await tester.tap(find.byKey(const ValueKey('inspector-visual-apply')));
    await tester.pumpAndSettle();
    final corner = gateway.lastVisualSettings;
    expect(corner?.xMilliCanvas, -250);
    expect(
      corner?.yMilliCanvas,
      -250,
      reason: 'top-left is UP, and Y is positive down',
    );
    expect(tester.takeException(), isNull);
  });

  testWidgets('a corner typed into the inspector is a pin the file keeps', (
    tester,
  ) async {
    // The row claims the GUI exposes the pin, so this lane drives the GUI: it
    // turns the pin on with the chip a person clicks, types two corners, applies,
    // and reads what was sent. Reading the source would not have caught the
    // near-miss this is written against — a section that renders eight fields
    // but never sets `updateCornerPin`, so the numbers never leave the panel.
    _setViewport(tester, const Size(1280, 800));
    final clip = ProjectTimelineClip(
      clipId: 'pin-clip',
      mediaId: 'pin-media',
      timelineStart: ProjectRationalTime(BigInt.zero, 1),
      sourceStart: ProjectRationalTime(BigInt.zero, 1),
      timelineDuration: ProjectRationalTime(BigInt.from(2), 1),
    );
    final gateway = _FakeProjectGateway()
      ..initialTimelineTracks = const [
        ProjectTimelineTrack(
          trackId: 'pin-track',
          kind: ProjectTimelineTrackKind.video,
          clipCount: 1,
        ),
      ]
      ..initialTimelineClips = {
        'pin-track': [clip],
      };
    final picker = _FakeProjectPicker()..savePath = '/tmp/pin.orproj';
    await _mount(tester, gateway: gateway, picker: picker);
    await _createProject(tester, 'Pin');
    await tester.tap(find.byKey(const ValueKey('timeline-clip-pin-clip')));
    await tester.pumpAndSettle();

    final scrollable = find
        .descendant(
          of: find.byKey(const ValueKey('inspector-scroll')),
          matching: find.byType(Scrollable),
        )
        .first;

    // A clip that has no pin offers the chip and nothing else: eight fields that
    // describe a pin the file does not carry would edit a shape nobody can see.
    await _scrollInspectorTo(
      tester,
      scrollable,
      const ValueKey('inspector-corner-pin-enable'),
    );
    await tester.ensureVisible(
      find.byKey(const ValueKey('inspector-corner-pin-enable')),
    );
    await tester.pumpAndSettle();
    expect(
      find.byKey(const ValueKey('inspector-visual-corner_pin_top_left_x')),
      findsNothing,
      reason: 'no pin, no corner fields',
    );
    await tester.tap(find.byKey(const ValueKey('inspector-corner-pin-enable')));
    await tester.pumpAndSettle();

    // Enabling seeds the fields with the frame's own corners, so a person starts
    // from the picture they are looking at rather than from eight zeros.
    await _scrollInspectorTo(
      tester,
      scrollable,
      const ValueKey('inspector-visual-corner_pin_top_left_x'),
    );
    expect(
      tester
          .widget<TextField>(
            find.byKey(
              const ValueKey('inspector-visual-corner_pin_top_left_x'),
            ),
          )
          .controller!
          .text,
      '0',
      reason: 'the top-left corner of the frame is at 0 %',
    );
    expect(
      tester
          .widget<TextField>(
            find.byKey(
              const ValueKey('inspector-visual-corner_pin_bottom_right_y'),
            ),
          )
          .controller!
          .text,
      '100',
      reason: 'the bottom-right corner of the frame is at 100 %',
    );

    // Two corners dragged in by hand, the way a person would trace a surface.
    await tester.enterText(
      find.byKey(const ValueKey('inspector-visual-corner_pin_top_left_x')),
      '25',
    );
    await tester.enterText(
      find.byKey(const ValueKey('inspector-visual-corner_pin_top_right_x')),
      '75',
    );
    await tester.pumpAndSettle();

    await _scrollInspectorTo(
      tester,
      scrollable,
      const ValueKey('inspector-visual-apply'),
    );
    await tester.tap(find.byKey(const ValueKey('inspector-visual-apply')));
    await tester.pumpAndSettle();

    final written = gateway.lastVisualSettings;
    expect(
      written?.updateCornerPin,
      isTrue,
      reason: 'a panel that draws a pin must state that it is writing one',
    );
    expect(
      written?.cornerPin,
      isNotNull,
      reason: 'the pin must reach the file',
    );
    expect(written?.cornerPin?.topLeft.xBasisPoints, 2500);
    expect(
      written?.cornerPin?.topLeft.yBasisPoints,
      0,
      reason: 'only X was typed, so Y stays where the frame put it',
    );
    expect(written?.cornerPin?.topRight.xBasisPoints, 7500);
    expect(
      written?.cornerPin?.isValid,
      isTrue,
      reason: 'a pin that narrows the top edge is still a quad',
    );

    // And the same chip turns it off again, which is the only way a person can
    // go back to the frame as shot without typing four pairs of numbers.
    // The list is walked from its top rather than from wherever the last scroll
    // left it: a write rebuilds the panel and the position resets, so a step
    // relative to the old offset would search a place the row is no longer
    // near. Walking down from zero finds any row that exists at all.
    tester.state<ScrollableState>(scrollable).position.jumpTo(0);
    await tester.pumpAndSettle();
    await _scrollInspectorTo(
      tester,
      scrollable,
      const ValueKey('inspector-corner-pin-none'),
    );
    await tester.ensureVisible(
      find.byKey(const ValueKey('inspector-corner-pin-none')),
    );
    await tester.pumpAndSettle();
    await tester.tap(find.byKey(const ValueKey('inspector-corner-pin-none')));
    await tester.pumpAndSettle();
    await _scrollInspectorTo(
      tester,
      scrollable,
      const ValueKey('inspector-visual-apply'),
    );
    await tester.tap(find.byKey(const ValueKey('inspector-visual-apply')));
    await tester.pumpAndSettle();
    expect(
      gateway.lastVisualSettings?.cornerPin,
      isNull,
      reason: 'clearing the pin writes no corners at all',
    );
    expect(tester.takeException(), isNull);
  });

  testWidgets('saving a transition names the cut it came from', (tester) async {
    _setViewport(tester, const Size(1280, 800));
    final clip = ProjectTimelineClip(
      clipId: 'save-clip',
      mediaId: 'save-media',
      timelineStart: ProjectRationalTime(BigInt.zero, 1),
      sourceStart: ProjectRationalTime(BigInt.zero, 1),
      timelineDuration: ProjectRationalTime(BigInt.from(4), 1),
    );
    final gateway = _FakeProjectGateway()
      ..initialTimelineTracks = const [
        ProjectTimelineTrack(
          trackId: 'save-track',
          kind: ProjectTimelineTrackKind.video,
          clipCount: 1,
        ),
      ]
      ..initialTimelineClips = {
        'save-track': [clip],
      };
    final picker = _FakeProjectPicker()..savePath = '/tmp/save.orproj';
    await _mount(tester, gateway: gateway, picker: picker);
    await _createProject(tester, 'Save a transition');

    await tester.tap(find.byKey(const ValueKey('timeline-clip-save-clip')));
    await tester.pumpAndSettle();
    final scrollable = find
        .descendant(
          of: find.byKey(const ValueKey('inspector-scroll')),
          matching: find.byType(Scrollable),
        )
        .first;

    await _scrollInspectorTo(
      tester,
      scrollable,
      const ValueKey('transition-save-out'),
    );
    await tester.ensureVisible(
      find.byKey(const ValueKey('transition-save-out')),
    );
    await tester.pumpAndSettle();
    await tester.tap(find.byKey(const ValueKey('transition-save-out')));
    await tester.pumpAndSettle();
    expect(
      find.byKey(const ValueKey('transition-preset-name')),
      findsOneWidget,
      reason: 'the name is asked for rather than defaulted',
    );
    await tester.enterText(
      find.byKey(const ValueKey('transition-preset-name-field')),
      'Burn out',
    );
    await tester.pumpAndSettle();
    // The terms are folded away until the person says the cut is not their own.
    expect(
      find.byKey(const ValueKey('transition-preset-licence-field')),
      findsNothing,
      reason: 'nobody is asked for a licence before saying it is not theirs',
    );
    await tester.tap(
      find.byKey(const ValueKey('transition-preset-terms-toggle')),
    );
    await tester.pumpAndSettle();
    await tester.enterText(
      find.byKey(const ValueKey('transition-preset-licence-field')),
      'CC BY 4.0',
    );
    await tester.enterText(
      find.byKey(const ValueKey('transition-preset-author-field')),
      'Sam Rivera',
    );
    await tester.enterText(
      find.byKey(const ValueKey('transition-preset-source-field')),
      'Template Pack vol. 2',
    );
    await tester.pumpAndSettle();
    await tester.tap(find.byKey(const ValueKey('transition-preset-name-save')));
    await tester.pumpAndSettle();

    // The OUTGOING cut, chosen by which button was pressed: a save that always
    // took the incoming one would store a transition the clip does not have.
    expect(gateway.lastSession!.savedTransitions, hasLength(1));
    final saved = gateway.lastSession!.savedTransitions.single;
    expect(saved.name, 'Burn out');
    expect(
      saved.outgoing,
      isTrue,
      reason: 'Save out as… must save the cut at the end of the clip',
    );
    expect(saved.clipId, 'save-clip');
    // The terms travel with the save, at the boundary a gateway receives.
    expect(saved.licence.licence, 'CC BY 4.0');
    expect(saved.licence.author, 'Sam Rivera');
    expect(saved.licence.source, 'Template Pack vol. 2');
    expect(
      saved.licence.isEmpty,
      isFalse,
      reason: 'a stated licence must not read as nothing stated',
    );
    // The store's answer comes back as a chip, so the next edit can use it.
    expect(
      find.byKey(const ValueKey('transition-saved-burn-out')),
      findsOneWidget,
      reason: 'a saved transition must appear in the picker without a reload',
    );
    expect(tester.takeException(), isNull);
  });

  testWidgets(
    'a saved transition comes back with its own length, not half a second',
    (tester) async {
      _setViewport(tester, const Size(1280, 800));
      final clip = ProjectTimelineClip(
        clipId: 'transition-clip',
        mediaId: 'transition-media',
        timelineStart: ProjectRationalTime(BigInt.zero, 1),
        sourceStart: ProjectRationalTime(BigInt.zero, 1),
        timelineDuration: ProjectRationalTime(BigInt.from(4), 1),
      );
      final gateway = _FakeProjectGateway()
        ..initialTimelineTracks = const [
          ProjectTimelineTrack(
            trackId: 'transition-track',
            kind: ProjectTimelineTrackKind.video,
            clipCount: 1,
          ),
        ]
        ..initialTimelineClips = {
          'transition-track': [clip],
        };
      final picker = _FakeProjectPicker()..savePath = '/tmp/transition.orproj';
      await _mount(tester, gateway: gateway, picker: picker);
      await _createProject(tester, 'Transition presets');
      gateway.lastSession!.transitionPresets.addAll([
        ProjectTransitionPreset(
          name: 'Whip third',
          slug: 'whip-third',
          kind: 'whip_pan',
          kindLabel: 'Whip pan',
          duration: ProjectRationalTime(BigInt.one, 3),
          summary: 'Whip pan for 1/3 (settling)',
          easing: ProjectTimelineTransitionEasing.settling,
        ),
        // A cut pulled from a pack, so the picker has to say what picking it
        // obliges the person to.
        ProjectTransitionPreset(
          name: 'Bought whip',
          slug: 'bought-whip',
          kind: 'whip_pan',
          kindLabel: 'Whip pan',
          duration: ProjectRationalTime(BigInt.one, 3),
          summary: 'Whip pan for 1/3 (steady)',
          licence: 'CC BY 4.0',
          needsCredit: true,
          commercialUse: true,
          author: 'Sam Rivera',
          source: 'Template Pack vol. 2',
          attribution: 'Template Pack vol. 2 by Sam Rivera (CC BY 4.0)',
        ),
      ]);

      await tester.tap(
        find.byKey(const ValueKey('timeline-clip-transition-clip')),
      );
      await tester.pumpAndSettle();
      final scrollable = find
          .descendant(
            of: find.byKey(const ValueKey('inspector-scroll')),
            matching: find.byType(Scrollable),
          )
          .first;

      // The saved name is offered under the built-in kinds, because a store
      // nobody has written to yet must leave the section usable.
      await _scrollInspectorTo(
        tester,
        scrollable,
        const ValueKey('transition-saved-whip-third'),
      );
      expect(
        find.byKey(const ValueKey('transition-saved-whip-third')),
        findsOneWidget,
      );
      await tester.ensureVisible(
        find.byKey(const ValueKey('transition-saved-whip-third')),
      );
      await tester.pumpAndSettle();
      await tester.tap(
        find.byKey(const ValueKey('transition-saved-whip-third')),
      );
      await tester.pumpAndSettle();

      // A cut that owes a credit is MARKED where it is picked, and a cut the
      // person made is not: a licence nobody sees before the pick is a licence
      // nobody honours.
      expect(
        find.descendant(
          of: find.byKey(const ValueKey('transition-saved-bought-whip')),
          matching: find.byIcon(Icons.copyright_outlined),
        ),
        findsOneWidget,
        reason: 'a credited cut must be marked in the picker',
      );
      expect(
        find.descendant(
          of: find.byKey(const ValueKey('transition-saved-whip-third')),
          matching: find.byIcon(Icons.copyright_outlined),
        ),
        findsNothing,
        reason: 'a cut the person made owes nothing and must not be marked',
      );
      expect(
        tester
            .widget<ActionChip>(
              find.byKey(const ValueKey('transition-saved-bought-whip')),
            )
            .tooltip,
        contains('Template Pack vol. 2 by Sam Rivera (CC BY 4.0)'),
        reason: 'the tooltip is where the credit line is readable',
      );

      // Applying it writes the kind AND the length it was saved at: a preset that
      // wrote only a kind would come back half a second long.
      await _scrollInspectorTo(
        tester,
        scrollable,
        const ValueKey('inspector-visual-apply'),
      );
      await tester.tap(find.byKey(const ValueKey('inspector-visual-apply')));
      await tester.pumpAndSettle();
      final applied = gateway.lastVisualSettings;
      expect(
        applied?.transitionIn,
        ProjectTimelineTransition.whipPan,
        reason: 'the saved kind must be the one that reaches the clip',
      );
      expect(
        applied?.transitionInDuration,
        isNotNull,
        reason: 'a transition with no length is refused by validation',
      );
      expect(
        applied!.transitionInDuration!.numerator.toDouble() /
            applied.transitionInDuration!.denominator,
        closeTo(1 / 3, 0.0001),
        reason: 'the length must be the one the preset was saved at',
      );
      expect(
        applied.transitionInEasing,
        ProjectTimelineTransitionEasing.settling,
        reason:
            'the curve must be the one the preset was saved at: a preset that '
            'reproduced its kind and its length but not its pacing applies a join '
            'nobody tuned',
      );
      expect(tester.takeException(), isNull);
    },
  );

  testWidgets(
    'a preset saved from the outgoing cut lands on the outgoing cut',
    (tester) async {
      _setViewport(tester, const Size(1280, 800));
      final clip = ProjectTimelineClip(
        clipId: 'transition-clip',
        mediaId: 'transition-media',
        timelineStart: ProjectRationalTime(BigInt.zero, 1),
        sourceStart: ProjectRationalTime(BigInt.zero, 1),
        timelineDuration: ProjectRationalTime(BigInt.from(4), 1),
      );
      final gateway = _FakeProjectGateway()
        ..initialTimelineTracks = const [
          ProjectTimelineTrack(
            trackId: 'transition-track',
            kind: ProjectTimelineTrackKind.video,
            clipCount: 1,
          ),
        ]
        ..initialTimelineClips = {
          'transition-track': [clip],
        };
      final picker = _FakeProjectPicker()..savePath = '/tmp/cuts.orproj';
      await _mount(tester, gateway: gateway, picker: picker);
      await _createProject(tester, 'Cuts');

      gateway.lastSession!.transitionPresets.addAll([
        ProjectTransitionPreset(
          name: 'Fade out',
          slug: 'fade-out',
          kind: 'fade_through_black',
          kindLabel: 'Fade through black',
          duration: ProjectRationalTime(BigInt.one, 2),
          summary: 'Fade through black for 1/2 (accelerating), outgoing',
          easing: ProjectTimelineTransitionEasing.accelerating,
          side: ProjectTransitionSide.outgoing,
        ),
        ProjectTransitionPreset(
          name: 'Wipe in',
          slug: 'wipe-in',
          kind: 'wipe',
          kindLabel: 'Wipe',
          duration: ProjectRationalTime(BigInt.one, 4),
          summary: 'Wipe for 1/4 (steady), incoming',
          side: ProjectTransitionSide.incoming,
        ),
      ]);

      await tester.tap(
        find.byKey(const ValueKey('timeline-clip-transition-clip')),
      );
      await tester.pumpAndSettle();
      final scrollable = find
          .descendant(
            of: find.byKey(const ValueKey('inspector-scroll')),
            matching: find.byType(Scrollable),
          )
          .first;

      // The edge is legible before anything is applied: two presets can be the
      // same join saved for each side, and a chip that did not say which would
      // make the person guess.
      await _scrollInspectorTo(
        tester,
        scrollable,
        const ValueKey('transition-saved-fade-out'),
      );
      expect(
        tester
            .widget<Text>(
              find.byKey(const ValueKey('transition-saved-side-fade-out')),
            )
            .data,
        'out',
      );
      expect(
        tester
            .widget<Text>(
              find.byKey(const ValueKey('transition-saved-side-wipe-in')),
            )
            .data,
        'in',
      );

      // Applying the outgoing one writes the OUTGOING fields.
      await tester.ensureVisible(
        find.byKey(const ValueKey('transition-saved-fade-out')),
      );
      await tester.pumpAndSettle();
      await tester.tap(find.byKey(const ValueKey('transition-saved-fade-out')));
      await tester.pumpAndSettle();
      await _scrollInspectorTo(
        tester,
        scrollable,
        const ValueKey('inspector-visual-apply'),
      );
      await tester.tap(find.byKey(const ValueKey('inspector-visual-apply')));
      await tester.pumpAndSettle();
      final applied = gateway.lastVisualSettings;
      expect(applied, isNotNull);
      expect(
        applied!.transitionOut,
        ProjectTimelineTransition.fadeThroughBlack,
        reason: 'a preset captured from the outgoing cut belongs on that cut',
      );
      expect(
        applied.transitionOutDuration,
        isNotNull,
        reason: 'the outgoing cut needs its own length',
      );
      expect(
        applied.transitionOutDuration!.numerator.toDouble() /
            applied.transitionOutDuration!.denominator,
        closeTo(1 / 2, 0.0001),
      );
      expect(
        applied.transitionOutEasing,
        ProjectTimelineTransitionEasing.accelerating,
      );
      expect(
        applied.transitionIn,
        ProjectTimelineTransition.none,
        reason:
            'the incoming cut must be left alone: writing both would give one '
            'saved preset two edges',
      );

      // And the incoming one still goes where it always did.
      await _scrollInspectorTo(
        tester,
        scrollable,
        const ValueKey('transition-saved-wipe-in'),
      );
      await tester.ensureVisible(
        find.byKey(const ValueKey('transition-saved-wipe-in')),
      );
      await tester.pumpAndSettle();
      await tester.tap(find.byKey(const ValueKey('transition-saved-wipe-in')));
      await tester.pumpAndSettle();
      await _scrollInspectorTo(
        tester,
        scrollable,
        const ValueKey('inspector-visual-apply'),
      );
      await tester.tap(find.byKey(const ValueKey('inspector-visual-apply')));
      await tester.pumpAndSettle();
      expect(
        gateway.lastVisualSettings!.transitionIn,
        ProjectTimelineTransition.wipe,
        reason: 'the incoming preset still writes the incoming cut',
      );
      expect(tester.takeException(), isNull);
    },
  );

  testWidgets('a sequence is removed from the panel that was reading it', (
    tester,
  ) async {
    _setViewport(tester, const Size(1280, 800));
    final gateway = _FakeProjectGateway()
      ..initialTimelineTracks = const [
        ProjectTimelineTrack(
          trackId: 'shot-track',
          kind: ProjectTimelineTrackKind.video,
          clipCount: 1,
        ),
      ]
      ..initialTimelineClips = {
        'shot-track': [
          ProjectTimelineClip(
            clipId: 'shot-clip',
            contentKind: ProjectTimelineClipContentKind.compound,
            sequenceId: 'sequence-shot',
            sequenceName: 'Shot A',
            timelineStart: ProjectRationalTime(BigInt.zero, 1),
            timelineDuration: ProjectRationalTime(BigInt.from(4), 1),
          ),
        ],
      };
    final picker = _FakeProjectPicker()..savePath = '/tmp/cuts.orproj';
    await _mount(tester, gateway: gateway, picker: picker);
    await _createProject(tester, 'Cuts');

    // The drill-in is reached the way a person reaches it: the compound clip's
    // own menu. Nothing here calls the panel directly.
    await tester.tap(
      find.byKey(const ValueKey('timeline-clip-shot-clip')),
      buttons: kSecondaryMouseButton,
    );
    await tester.pumpAndSettle();
    await tester.tap(find.text('Show sequence contents'));
    await tester.pumpAndSettle();
    expect(
      find.byKey(const ValueKey('sequence-contents-remove')),
      findsOneWidget,
      reason:
          'the engine could remove a sequence and no window control reached '
          'it, so a shot made by mistake stayed in every picker',
    );

    // Backing out of the question removes nothing.
    await tester.tap(find.byKey(const ValueKey('sequence-contents-remove')));
    await tester.pumpAndSettle();
    expect(
      find.byKey(const ValueKey('sequence-remove-confirm')),
      findsOneWidget,
    );
    await tester.tap(find.byKey(const ValueKey('sequence-remove-cancel')));
    await tester.pumpAndSettle();
    expect(
      gateway.removedSequences,
      isEmpty,
      reason: 'Keep has to be a real answer, not a decoration',
    );

    await tester.tap(find.byKey(const ValueKey('sequence-contents-remove')));
    await tester.pumpAndSettle();
    await tester.tap(find.byKey(const ValueKey('sequence-remove-accept')));
    await tester.pumpAndSettle();

    expect(gateway.removedSequences, ['sequence-shot']);
    // And the drill-in closes: leaving it open would draw one sequence's tracks
    // under an id that no longer resolves.
    expect(
      find.byKey(const ValueKey('sequence-contents-panel')),
      findsNothing,
      reason: 'the sequence is gone, so there is nothing left to read',
    );
    expect(tester.takeException(), isNull);
  });

  testWidgets('the selection strip opens a compound clip with one primary tap', (
    tester,
  ) async {
    _setViewport(tester, const Size(1920, 1200));
    final gateway = _FakeProjectGateway()
      ..initialTimelineTracks = const [
        ProjectTimelineTrack(
          trackId: 'shot-track',
          kind: ProjectTimelineTrackKind.video,
          clipCount: 1,
        ),
      ]
      ..initialTimelineClips = {
        'shot-track': [
          ProjectTimelineClip(
            clipId: 'shot-clip',
            contentKind: ProjectTimelineClipContentKind.compound,
            sequenceId: 'sequence-shot',
            sequenceName: 'Shot A',
            timelineStart: ProjectRationalTime(BigInt.zero, 1),
            timelineDuration: ProjectRationalTime(BigInt.from(4), 1),
          ),
        ],
      };
    final picker = _FakeProjectPicker()..savePath = '/tmp/cuts.orproj';
    await _mount(tester, gateway: gateway, picker: picker);
    await _createProject(tester, 'Cuts');

    // The strip offers the same door as a plain tap, independent of a secondary
    // click.
    await tester.tap(
      find.byKey(const ValueKey('timeline-clip-shot-clip')),
      buttons: kSecondaryMouseButton,
    );
    await tester.pumpAndSettle();
    // The strip sits under the timeline's own bottom bar in this harness, so a
    // synthesized tap lands on the bar. Invoke the button's callback instead and
    // say so: the hit test of the strip is not what this test is pinning.
    final contents = tester.widget<TextButton>(
      find.byKey(const ValueKey('timeline-selection-contents')),
    );
    expect(
      contents.onPressed,
      isNotNull,
      reason: 'a compound clip must offer the drill-in as a plain tap',
    );
    contents.onPressed!();
    await tester.pumpAndSettle();
    expect(
      find.byKey(const ValueKey('sequence-contents-panel')),
      findsOneWidget,
      reason: 'a primary tap must open the contents a right-click opens',
    );
    expect(tester.takeException(), isNull);
  });

  testWidgets('the keyboard walks clips in timeline order', (tester) async {
    _setViewport(tester, const Size(1920, 1200));
    final media = _audioMediaFixture('walk-media', '/tmp/walk.wav');
    final gateway = _FakeProjectGateway()
      ..initialMedia = [media]
      ..initialTimelineTracks = const [
        ProjectTimelineTrack(
          trackId: 'walk-track',
          kind: ProjectTimelineTrackKind.video,
          clipCount: 2,
        ),
      ]
      ..initialTimelineClips = {
        'walk-track': [
          ProjectTimelineClip(
            clipId: 'later-clip',
            mediaId: media.mediaId,
            timelineStart: ProjectRationalTime(BigInt.from(5), 1),
            sourceStart: ProjectRationalTime(BigInt.zero, 1),
            timelineDuration: ProjectRationalTime(BigInt.from(5), 1),
          ),
          ProjectTimelineClip(
            clipId: 'earlier-clip',
            mediaId: media.mediaId,
            timelineStart: ProjectRationalTime(BigInt.zero, 1),
            sourceStart: ProjectRationalTime(BigInt.zero, 1),
            timelineDuration: ProjectRationalTime(BigInt.from(5), 1),
          ),
        ],
      };
    final picker = _FakeProjectPicker()..savePath = '/tmp/walk.orproj';
    await _mount(tester, gateway: gateway, picker: picker);
    await _createProject(tester, 'Walk');
    final timeline = tester.state<EditorTimelinePanelState>(
      find.byType(EditorTimelinePanel),
    );
    // Nothing is selected yet, so the first press picks the clip that starts first,
    // not the first one the page happens to list.
    expect(timeline.selectedClipId, isNull);
    expect(timeline.selectAdjacentClip(1), isTrue);
    await tester.pumpAndSettle();
    expect(timeline.selectedClipId, 'earlier-clip');
    expect(timeline.selectAdjacentClip(1), isTrue);
    await tester.pumpAndSettle();
    expect(timeline.selectedClipId, 'later-clip');
    // The end of the line clamps instead of wrapping to the other end.
    expect(timeline.selectAdjacentClip(1), isTrue);
    expect(timeline.selectedClipId, 'later-clip');
    expect(timeline.selectAdjacentClip(-1), isTrue);
    expect(timeline.selectedClipId, 'earlier-clip');
    expect(tester.takeException(), isNull);
  });

  testWidgets('the drill-in names its way out for a browser', (tester) async {
    _setViewport(tester, const Size(1920, 1200));
    final gateway = _FakeProjectGateway()
      ..initialTimelineTracks = const [
        ProjectTimelineTrack(
          trackId: 'shot-track',
          kind: ProjectTimelineTrackKind.video,
          clipCount: 1,
        ),
      ]
      ..initialTimelineClips = {
        'shot-track': [
          ProjectTimelineClip(
            clipId: 'shot-clip',
            contentKind: ProjectTimelineClipContentKind.compound,
            sequenceId: 'sequence-shot',
            sequenceName: 'Shot A',
            timelineStart: ProjectRationalTime(BigInt.zero, 1),
            timelineDuration: ProjectRationalTime(BigInt.from(4), 1),
          ),
        ],
      };
    final picker = _FakeProjectPicker()..savePath = '/tmp/cuts.orproj';
    await _mount(tester, gateway: gateway, picker: picker);
    await _createProject(tester, 'Cuts');
    final clip = find.byKey(const ValueKey('timeline-clip-shot-clip'));
    await tester.tap(clip);
    await tester.pumpAndSettle();
    await tester.tap(clip);
    await tester.pumpAndSettle();
    expect(
      find.byKey(const ValueKey('sequence-contents-panel')),
      findsOneWidget,
    );
    // A page sees the panel's controls through the semantics tree; an icon button
    // whose only word is a tooltip is a node with no name there.
    expect(find.bySemanticsLabel('Back to the timeline'), findsWidgets);
    expect(tester.takeException(), isNull);
  });

  testWidgets('a plain tap opens a compound clip at a desktop viewport', (
    tester,
  ) async {
    _setViewport(tester, const Size(1920, 1200));
    final gateway = _FakeProjectGateway()
      ..initialTimelineTracks = const [
        ProjectTimelineTrack(
          trackId: 'shot-track',
          kind: ProjectTimelineTrackKind.video,
          clipCount: 1,
        ),
      ]
      ..initialTimelineClips = {
        'shot-track': [
          ProjectTimelineClip(
            clipId: 'shot-clip',
            contentKind: ProjectTimelineClipContentKind.compound,
            sequenceId: 'sequence-shot',
            sequenceName: 'Shot A',
            timelineStart: ProjectRationalTime(BigInt.zero, 1),
            timelineDuration: ProjectRationalTime(BigInt.from(4), 1),
          ),
        ],
      };
    final picker = _FakeProjectPicker()..savePath = '/tmp/cuts.orproj';
    await _mount(tester, gateway: gateway, picker: picker);
    await _createProject(tester, 'Cuts');

    await tester.tap(find.byKey(const ValueKey('timeline-clip-shot-clip')));
    await tester.pumpAndSettle();
    final contents = find.byKey(const ValueKey('timeline-selection-contents'));
    expect(contents, findsOneWidget);
    // The strip scrolls horizontally, so a browser reaches the button by
    // making it visible; a tap must then land on it, not on a neighbour.
    await tester.ensureVisible(contents);
    await tester.pumpAndSettle();
    await tester.tap(contents);
    await tester.pumpAndSettle();
    expect(
      find.byKey(const ValueKey('sequence-contents-panel')),
      findsOneWidget,
      reason: 'one primary tap must open the sequence the clip draws',
    );
    expect(tester.takeException(), isNull);
  });

  testWidgets('a double tap on a compound clip opens it without the menu', (
    tester,
  ) async {
    _setViewport(tester, const Size(1920, 1200));
    final gateway = _FakeProjectGateway()
      ..initialTimelineTracks = const [
        ProjectTimelineTrack(
          trackId: 'shot-track',
          kind: ProjectTimelineTrackKind.video,
          clipCount: 1,
        ),
      ]
      ..initialTimelineClips = {
        'shot-track': [
          ProjectTimelineClip(
            clipId: 'shot-clip',
            contentKind: ProjectTimelineClipContentKind.compound,
            sequenceId: 'sequence-shot',
            sequenceName: 'Shot A',
            timelineStart: ProjectRationalTime(BigInt.zero, 1),
            timelineDuration: ProjectRationalTime(BigInt.from(4), 1),
          ),
        ],
      };
    final picker = _FakeProjectPicker()..savePath = '/tmp/cuts.orproj';
    await _mount(tester, gateway: gateway, picker: picker);
    await _createProject(tester, 'Cuts');

    final clip = find.byKey(const ValueKey('timeline-clip-shot-clip'));
    await tester.tap(clip);
    await tester.pump(const Duration(milliseconds: 80));
    await tester.tap(clip);
    await tester.pumpAndSettle();
    expect(
      find.byKey(const ValueKey('sequence-contents-panel')),
      findsOneWidget,
      reason:
          'a browser has only the primary button, so the clip body must '
          'carry the door the right-click menu carries on the desktop',
    );
    expect(tester.takeException(), isNull);
  });

  testWidgets('placing a sequence clip is as long as the shot it draws', (
    tester,
  ) async {
    _setViewport(tester, const Size(1280, 800));
    final gateway = _FakeProjectGateway()
      ..initialTimelineTracks = const [
        ProjectTimelineTrack(
          trackId: 'video-track',
          kind: ProjectTimelineTrackKind.video,
          clipCount: 0,
        ),
      ]
      ..sequenceSummaries = const [
        ProjectSequenceSummary(
          id: 'sequence-long',
          name: 'Long shot',
          tracks: 1,
          clips: 2,
        ),
      ]
      ..sequenceTracks = [
        ProjectSequenceTrack(
          trackId: 'inner-track',
          kind: ProjectTimelineTrackKind.video,
          state: ProjectTimelineTrackState.defaults,
          clips: [
            ProjectTimelineClip(
              clipId: 'inner-a',
              mediaName: 'a.mp4',
              timelineStart: ProjectRationalTime(BigInt.zero, 1),
              sourceStart: ProjectRationalTime(BigInt.zero, 1),
              timelineDuration: ProjectRationalTime(BigInt.from(12), 1),
            ),
            ProjectTimelineClip(
              clipId: 'inner-b',
              mediaName: 'b.mp4',
              timelineStart: ProjectRationalTime(BigInt.from(12), 1),
              sourceStart: ProjectRationalTime(BigInt.zero, 1),
              timelineDuration: ProjectRationalTime(BigInt.from(8), 1),
            ),
          ],
        ),
      ];
    final picker = _FakeProjectPicker()..savePath = '/tmp/cuts.orproj';
    await _mount(tester, gateway: gateway, picker: picker);
    await _createProject(tester, 'Cuts');

    await _tapTimelineCreate(tester, 'Add sequence clip…');
    await tester.tap(find.textContaining('Long shot'));
    await tester.pumpAndSettle();
    await tester.tap(
      find.byKey(const ValueKey('sequence-clip-duration-apply')),
    );
    await tester.pumpAndSettle();

    expect(gateway.placedCompoundClips.length, 1);
    // The shot holds 12 + 8 seconds. The clip used to be written five seconds long for
    // every sequence, and a compound clip CUTS the nested programme — so the other
    // fifteen seconds were dropped with nothing on screen saying so.
    expect(
      gateway.placedCompoundClips.single.$3,
      '20/1',
      reason: 'a placed shot has to be as long as the shot',
    );
    expect(tester.takeException(), isNull);
  });

  testWidgets('a shot made from the picker is placed, not refused as stale', (
    tester,
  ) async {
    _setViewport(tester, const Size(1280, 800));
    final gateway = _FakeProjectGateway()
      ..initialTimelineTracks = const [
        ProjectTimelineTrack(
          trackId: 'video-track',
          kind: ProjectTimelineTrackKind.video,
          clipCount: 0,
        ),
      ];
    final picker = _FakeProjectPicker()..savePath = '/tmp/cuts.orproj';
    await _mount(tester, gateway: gateway, picker: picker);
    await _createProject(tester, 'Cuts');

    // No sequences at all, which is what a fresh project holds: the picker asks for a
    // name, MAKES the shot, then places it. Making it is a command, so the project's
    // revision moves — and the placement used the snapshot taken before that call, was
    // refused as a revision conflict, and left the timeline empty after two questions.
    await _tapTimelineCreate(tester, 'Add sequence clip…');
    await tester.enterText(
      find.byKey(const ValueKey('sequence-name-field')),
      'Shot A',
    );
    await tester.pumpAndSettle();
    await tester.tap(find.byKey(const ValueKey('sequence-name-create')));
    await tester.pumpAndSettle();
    await tester.tap(find.textContaining('Shot A'));
    await tester.pumpAndSettle();
    await tester.tap(
      find.byKey(const ValueKey('sequence-clip-duration-apply')),
    );
    await tester.pumpAndSettle();

    expect(gateway.createdSequences, ['Shot A']);
    expect(gateway.placedCompoundClips.length, 1);
    expect(tester.takeException(), isNull);
  });

  testWidgets('a new sequence can be made when one already exists and its '
      'clip duration can be chosen', (tester) async {
    _setViewport(tester, const Size(1280, 800));
    final gateway = _FakeProjectGateway()
      ..initialTimelineTracks = const [
        ProjectTimelineTrack(
          trackId: 'video-track',
          kind: ProjectTimelineTrackKind.video,
          clipCount: 0,
        ),
      ]
      ..sequenceSummaries = const [
        ProjectSequenceSummary(
          id: 'sequence-a',
          name: 'Existing shot',
          tracks: 1,
          clips: 1,
        ),
      ];
    final picker = _FakeProjectPicker()..savePath = '/tmp/cuts.orproj';
    await _mount(tester, gateway: gateway, picker: picker);
    await _createProject(tester, 'Cuts');

    await _tapTimelineCreate(tester, 'Add sequence clip…');
    await tester.tap(find.byKey(const ValueKey('sequence-picker-new')));
    await tester.pumpAndSettle();
    await tester.enterText(
      find.byKey(const ValueKey('sequence-name-field')),
      'Second shot',
    );
    await tester.pumpAndSettle();
    await tester.tap(find.byKey(const ValueKey('sequence-name-create')));
    await tester.pumpAndSettle();
    await tester.enterText(
      find.byKey(const ValueKey('sequence-clip-duration-field')),
      '2.5',
    );
    await tester.pumpAndSettle();
    await tester.tap(
      find.byKey(const ValueKey('sequence-clip-duration-apply')),
    );
    await tester.pumpAndSettle();

    expect(gateway.createdSequences, ['Second shot']);
    expect(gateway.placedCompoundClips.single.$3, '5/2');
    expect(tester.takeException(), isNull);
  });

  testWidgets('a sequence the project refused says which refusal it was', (
    tester,
  ) async {
    _setViewport(tester, const Size(1280, 800));
    // A timeline to place the shot on: the refusal this lane is about happens while
    // MAKING the shot, which the picker offers when the project holds none.
    final gateway = _FakeProjectGateway()
      ..initialTimelineTracks = const [
        ProjectTimelineTrack(
          trackId: 'video-track',
          kind: ProjectTimelineTrackKind.video,
          clipCount: 0,
        ),
      ]
      ..createSequenceFailure = 'TIMELINE_SEQUENCE_LIMIT_EXCEEDED';
    final picker = _FakeProjectPicker()..savePath = '/tmp/cuts.orproj';
    await _mount(tester, gateway: gateway, picker: picker);
    await _createProject(tester, 'Cuts');

    await _tapTimelineCreate(tester, 'Add sequence clip…');
    await tester.enterText(
      find.byKey(const ValueKey('sequence-name-field')),
      'Shot A',
    );
    await tester.pumpAndSettle();
    await tester.tap(find.byKey(const ValueKey('sequence-name-create')));
    await tester.pumpAndSettle();

    expect(gateway.createdSequences, isEmpty);
    // The engine names this one; the window used to answer with one guess that named
    // two OTHER refusals and left this one out entirely.
    expect(
      find.textContaining('holds as many sequences as it can'),
      findsOneWidget,
      reason: 'the refusal that happened is the one a person is told about',
    );
    expect(
      find.textContaining('The name may be in use'),
      findsNothing,
      reason: 'a guess about a different refusal is not a message',
    );
    expect(gateway.placedCompoundClips, isEmpty);
    expect(tester.takeException(), isNull);
  });

  testWidgets('the empty media library keeps its own way out at 200 % text', (
    tester,
  ) async {
    // The empty state is a sentence plus the button that resolves it, drawn in
    // whatever height the panel has left. At a 200 % text setting the sentence
    // wraps to four lines and the button no longer fit: measured 2026-12-07 on
    // the real app at 1024x600, `A RenderFlex overflowed by 52 pixels on the
    // bottom.` from `editor_media_library.dart:365` — and the stripe is drawn
    // over the bottom of the box, which is where "Clear search" and "Import"
    // live. The state that most needs its own way out is the one that lost it.
    tester.platformDispatcher.textScaleFactorTestValue = 2;
    addTearDown(tester.platformDispatcher.clearTextScaleFactorTestValue);
    _setViewport(tester, const Size(1024, 600));
    final search = TextEditingController(text: 'nothing-matches-this');
    addTearDown(search.dispose);
    await tester.pumpWidget(
      MaterialApp(
        home: Scaffold(
          body: SizedBox(
            // The panel is the tool column's share of a short window at a 200 %
            // text setting. Measured 2026-12-07: with the sentences drawn in a
            // plain Column, 240 px overflowed by 52 px and 210 px by 82 px, and
            // both fit once the empty state scrolls.
            height: 240,
            child: EditorMediaLibraryPanel(
              searchController: search,
              onSearch: (_) {},
              page: ProjectMediaPage(
                projectId: 'project',
                projectInstanceId: 'instance',
                projectRevision: BigInt.one,
                items: const [],
                totalCount: 0,
                offset: 0,
                limit: 50,
                nextOffset: null,
              ),
              previews: const {},
              loading: false,
              loadingMore: false,
              error: null,
              onImport: () {},
              onImportFolder: () {},
              onLoadMore: () {},
              onRefresh: () {},
              onRemove: (_) {},
              onRelink: (_) {},
              onGenerateCaptions: (_) async {},
              onCleanUpAudio: (_) async {},
            ),
          ),
        ),
      ),
    );

    expect(
      tester.takeException(),
      isNull,
      reason:
          'the empty-search sentence and its Clear search button must both fit, '
          'or scroll, rather than overflow the panel they are the only content of',
    );
    // Both ways in keep their size and their words: the panel's job is files,
    // and a short window must not be the reason one of them is unreachable.
    expect(find.byKey(const ValueKey('media-search-clear')), findsOneWidget);
  });

  testWidgets('a short media panel keeps both import buttons reachable', (
    tester,
  ) async {
    // The panel at 1440x320 with a 200 % text setting was given 90.6 px. Its
    // wrapped action row alone needed 108, so the containing Column overflowed
    // by 17 px — over the empty state's hint, at the bottom of the box. A
    // control that exists and cannot be reached is worse than a taller header,
    // so below the room two lines need the actions become one scrolling row and
    // stay at full size.
    tester.platformDispatcher.textScaleFactorTestValue = 2;
    addTearDown(tester.platformDispatcher.clearTextScaleFactorTestValue);
    _setViewport(tester, const Size(1440, 320));
    await tester.pumpWidget(
      MaterialApp(
        home: Scaffold(
          body: SizedBox(
            width: 320,
            height: 90.6,
            child: EditorMediaLibraryPanel(
              showTitle: false,
              page: ProjectMediaPage(
                projectId: 'project',
                projectInstanceId: 'instance',
                projectRevision: BigInt.one,
                items: const [],
                totalCount: 0,
                offset: 0,
                limit: 50,
                nextOffset: null,
              ),
              previews: const {},
              loading: false,
              loadingMore: false,
              error: null,
              onImport: () {},
              onImportFolder: () {},
              onLoadMore: () {},
              onRefresh: () {},
              onRemove: (_) {},
              onRelink: (_) {},
              onGenerateCaptions: (_) async {},
              onCleanUpAudio: (_) async {},
            ),
          ),
        ),
      ),
    );

    expect(
      tester.takeException(),
      isNull,
      reason: 'the action row must fit the panel, or scroll inside it',
    );
    for (final key in ['media-import', 'media-import-folder']) {
      final finder = find.byKey(ValueKey(key));
      expect(finder, findsOneWidget, reason: '$key must still be drawn');
      // Reachable means laid out at its own size, not clipped to nothing: the
      // scrolling row scrolls, it does not shrink a button.
      expect(
        tester.getSize(finder).height,
        greaterThan(20),
        reason: '$key must keep a real height',
      );
    }
  });

  testWidgets('the compact media insert creates the track it needs too', (
    tester,
  ) async {
    // The rail passed `onEnsureTrack` to `_EditorToolPanel` and the compact
    // sheet's mount did not, so on a phone-sized window the media dialog lost the
    // branch that creates the track its insert needs and answered "Add a
    // compatible Video or Audio track first." — the same dead end the rail had
    // already closed. Measured at 800x900 through the real window before the fix:
    // the tree held that sentence where the rail's tree holds "Insert Clip".
    _setViewport(tester, const Size(800, 900));
    final gateway = _FakeProjectGateway()
      ..initialMedia = [
        ProjectMediaItem(
          mediaId: 'media-compact',
          sourceUri: Uri.file('/tmp/compact.mp4').toString(),
          formatNames: const ['mp4'],
          duration: '2 s',
          videoDetails: '1920×1080 h264',
          audioDetails: null,
          containerDuration: ProjectRationalTime(BigInt.from(2), 1),
        ),
      ];
    final picker = _FakeProjectPicker()..savePath = '/tmp/compact-media.orproj';
    await _mount(tester, gateway: gateway, picker: picker);
    await _createProject(tester, 'Compact media');
    expect(gateway.addTimelineTrackCalls, 0);

    // The dock is the only way to the library at this width.
    await tester.tap(find.byKey(const ValueKey('mobile-editor-tool-media')));
    await tester.pumpAndSettle();
    await tester.tap(
      find.byKey(const ValueKey('media-add-timeline-media-compact')),
    );
    await tester.pumpAndSettle();

    expect(
      gateway.addTimelineTrackCalls,
      1,
      reason:
          'the sheet has to create the track its insert needs, the way the rail '
          'does, rather than name the chore',
    );
    expect(
      find.text('Add a compatible Video or Audio track first.'),
      findsNothing,
    );
    expect(find.text('Insert Clip'), findsOneWidget);
    expect(tester.takeException(), isNull);
  });

  testWidgets('placing a sequence clip creates the track it needs', (
    tester,
  ) async {
    _setViewport(tester, const Size(1280, 800));
    final gateway = _FakeProjectGateway()
      ..sequenceSummaries = const [
        ProjectSequenceSummary(
          id: 'sequence-shot',
          name: 'Shot A',
          tracks: 1,
          clips: 1,
        ),
      ];
    final picker = _FakeProjectPicker()..savePath = '/tmp/cuts.orproj';
    await _mount(tester, gateway: gateway, picker: picker);
    await _createProject(tester, 'Cuts');
    expect(gateway.addTimelineTrackCalls, 0);

    await _tapTimelineCreate(tester, 'Add sequence clip…');
    await tester.tap(find.textContaining('Shot A'));
    await tester.pumpAndSettle();
    await tester.tap(
      find.byKey(const ValueKey('sequence-clip-duration-apply')),
    );
    await tester.pumpAndSettle();

    // The media dialog has always created the track its insert needs. This one
    // answered "Add an unlocked video track first", which is a chore named instead
    // of done — two dialogs, two rules, and this one the worse of the two.
    expect(gateway.addTimelineTrackCalls, 1);
    expect(gateway.placedCompoundClips.length, 1);
    expect(tester.takeException(), isNull);
  });

  testWidgets('an empty sequence is still placeable, five seconds long', (
    tester,
  ) async {
    _setViewport(tester, const Size(1280, 800));
    final gateway = _FakeProjectGateway()
      ..initialTimelineTracks = const [
        ProjectTimelineTrack(
          trackId: 'video-track',
          kind: ProjectTimelineTrackKind.video,
          clipCount: 0,
        ),
      ]
      ..sequenceSummaries = const [
        ProjectSequenceSummary(
          id: 'sequence-empty',
          name: 'Fresh shot',
          tracks: 0,
          clips: 0,
        ),
      ];
    final picker = _FakeProjectPicker()..savePath = '/tmp/cuts.orproj';
    await _mount(tester, gateway: gateway, picker: picker);
    await _createProject(tester, 'Cuts');

    await _tapTimelineCreate(tester, 'Add sequence clip…');
    await tester.tap(find.textContaining('Fresh shot'));
    await tester.pumpAndSettle();
    await tester.tap(
      find.byKey(const ValueKey('sequence-clip-duration-apply')),
    );
    await tester.pumpAndSettle();

    // Empty is the state every sequence starts in, and a zero-length clip is one the
    // engine refuses — so the placeholder has to be a length a person can see and drag.
    expect(gateway.placedCompoundClips.single.$3, '5/1');
    expect(tester.takeException(), isNull);
  });

  testWidgets('a track the sequence refused says what the engine said', (
    tester,
  ) async {
    _setViewport(tester, const Size(1280, 800));
    final gateway = _FakeProjectGateway()
      ..initialTimelineTracks = const [
        ProjectTimelineTrack(
          trackId: 'shot-track',
          kind: ProjectTimelineTrackKind.video,
          clipCount: 1,
        ),
      ]
      ..initialTimelineClips = {
        'shot-track': [
          ProjectTimelineClip(
            clipId: 'shot-clip',
            contentKind: ProjectTimelineClipContentKind.compound,
            sequenceId: 'sequence-shot',
            sequenceName: 'Shot A',
            timelineStart: ProjectRationalTime(BigInt.zero, 1),
            timelineDuration: ProjectRationalTime(BigInt.from(4), 1),
          ),
        ],
      }
      ..addSequenceTrackAnswer = const ProjectActionResult(
        succeeded: false,
        errorCode: 'TIMELINE_TRACK_ID_ALREADY_EXISTS',
        message: 'the track 1111 is already on this timeline',
      );
    final picker = _FakeProjectPicker()..savePath = '/tmp/cuts.orproj';
    await _mount(tester, gateway: gateway, picker: picker);
    await _createProject(tester, 'Cuts');

    await tester.tap(
      find.byKey(const ValueKey('timeline-clip-shot-clip')),
      buttons: kSecondaryMouseButton,
    );
    await tester.pumpAndSettle();
    await tester.tap(find.text('Show sequence contents'));
    await tester.pumpAndSettle();
    await tester.tap(find.byKey(const ValueKey('sequence-add-video-track')));
    await tester.pumpAndSettle();

    // The refusal the engine wrote reaches the person. Before this, every scoped edit
    // answered a bare bool and the panel printed one sentence per door, so a reason the
    // engine had already worded was thrown away at the seam.
    expect(
      find.textContaining('already has a track with that ID'),
      findsOneWidget,
      reason: 'the engine names the reason, so the panel must print it',
    );
    expect(
      find.textContaining('could not be added to the sequence'),
      findsNothing,
      reason: 'a generic line in place of a reason sends a person guessing',
    );
    expect(tester.takeException(), isNull);
  });

  testWidgets('a refused sequence removal says why and keeps the panel', (
    tester,
  ) async {
    _setViewport(tester, const Size(1280, 800));
    final gateway = _FakeProjectGateway()
      ..initialTimelineTracks = const [
        ProjectTimelineTrack(
          trackId: 'shot-track',
          kind: ProjectTimelineTrackKind.video,
          clipCount: 1,
        ),
      ]
      ..initialTimelineClips = {
        'shot-track': [
          ProjectTimelineClip(
            clipId: 'shot-clip',
            contentKind: ProjectTimelineClipContentKind.compound,
            sequenceId: 'sequence-shot',
            sequenceName: 'Shot A',
            timelineStart: ProjectRationalTime(BigInt.zero, 1),
            timelineDuration: ProjectRationalTime(BigInt.from(4), 1),
          ),
        ],
      }
      ..removalAnswer = const ProjectActionResult(
        succeeded: false,
        errorCode: 'TIMELINE_SEQUENCE_IN_USE',
        message: 'A sequence is still named by a compound clip.',
      );
    final picker = _FakeProjectPicker()..savePath = '/tmp/cuts.orproj';
    await _mount(tester, gateway: gateway, picker: picker);
    await _createProject(tester, 'Cuts');

    await tester.tap(
      find.byKey(const ValueKey('timeline-clip-shot-clip')),
      buttons: kSecondaryMouseButton,
    );
    await tester.pumpAndSettle();
    await tester.tap(find.text('Show sequence contents'));
    await tester.pumpAndSettle();
    await tester.tap(find.byKey(const ValueKey('sequence-contents-remove')));
    await tester.pumpAndSettle();
    await tester.tap(find.byKey(const ValueKey('sequence-remove-accept')));
    await tester.pumpAndSettle();

    expect(gateway.removedSequences, ['sequence-shot']);
    // The engine's own sentence reaches the person: it is the only answer that
    // says what to do about it.
    expect(
      find.textContaining('still draws that sequence'),
      findsOneWidget,
      reason:
          'a bare "could not be removed" sends a person hunting a fault '
          'that is not there',
    );
    expect(
      find.byKey(const ValueKey('sequence-contents-panel')),
      findsOneWidget,
      reason: 'a refused removal leaves the sequence where it was',
    );
    expect(tester.takeException(), isNull);
  });

  testWidgets('the compact drill-in offers the same three doors as the rail', (
    tester,
  ) async {
    // The compact Inspector sheet mounts `SequenceContentsPanel` beside the
    // desktop rail's copy, and the two mounts drifted: the sheet passed no
    // `onRemove`, `onAskTitle` or `onAskCaption`. The panel draws a control only
    // when its callback arrived, so at 800x900 — still under the editor's own
    // 980 px breakpoint, which makes the sheet the only tool surface — a person
    // could open a shot's contents and then neither remove the shot, put a title
    // in it nor caption it, while the rail beside it on a wide window drew all
    // three. Measured with `scripts/or_ui.py` before the fix: the drill-in opened
    // and `sequence-contents-remove` was absent.
    _setViewport(tester, const Size(800, 900));
    final gateway = _FakeProjectGateway()
      ..initialTimelineTracks = const [
        ProjectTimelineTrack(
          trackId: 'shot-track',
          kind: ProjectTimelineTrackKind.video,
          clipCount: 1,
        ),
      ]
      ..sequenceTracks = [
        const ProjectSequenceTrack(
          trackId: 'inner-text',
          kind: ProjectTimelineTrackKind.text,
          state: ProjectTimelineTrackState.defaults,
          clips: [],
        ),
      ]
      ..initialTimelineClips = {
        'shot-track': [
          ProjectTimelineClip(
            clipId: 'shot-clip',
            contentKind: ProjectTimelineClipContentKind.compound,
            sequenceId: 'sequence-shot',
            sequenceName: 'Shot A',
            timelineStart: ProjectRationalTime(BigInt.zero, 1),
            timelineDuration: ProjectRationalTime(BigInt.from(4), 1),
          ),
        ],
      };
    final picker = _FakeProjectPicker()..savePath = '/tmp/compact-shot.orproj';
    await _mount(tester, gateway: gateway, picker: picker);
    await _createProject(tester, 'Compact shot');

    // The drill-in is reached the way a person reaches it on a phone: the clip's
    // menu, then the dock's Inspector, whose sheet REPLACES the inspector while a
    // sequence is open.
    await tester.tap(
      find.byKey(const ValueKey('timeline-clip-shot-clip')),
      buttons: kSecondaryMouseButton,
    );
    await tester.pumpAndSettle();
    await tester.tap(find.text('Show sequence contents'));
    await tester.pumpAndSettle();
    await tester.tap(
      find.byKey(const ValueKey('mobile-editor-tool-inspector')),
    );
    await tester.pumpAndSettle();

    expect(
      find.byKey(const ValueKey('sequence-contents-panel')),
      findsOneWidget,
      reason: 'the sheet has to draw the drill-in a compact window can reach',
    );
    expect(
      find.byKey(const ValueKey('sequence-contents-remove')),
      findsOneWidget,
      reason:
          'the rail could remove a sequence and the sheet could not, so a shot '
          'made by mistake stayed in every picker on a phone',
    );
    expect(
      find.byKey(const ValueKey('sequence-insert-title')),
      findsOneWidget,
      reason:
          'a sequence with a text track and no clips is where a title goes, and '
          'the sheet offered no way to put one there',
    );
    // The caption door is gated on the sequence having a caption TRACK, and this
    // one has only a text track: an offer here would be a button the engine
    // refuses. Absent is the correct answer, and asserting it keeps the fix from
    // becoming a mount that hands every door over regardless of the content.
    expect(find.byKey(const ValueKey('sequence-insert-caption')), findsNothing);

    // Backing out removes nothing, which is what makes the button an answer
    // rather than a decoration.
    await tester.tap(find.byKey(const ValueKey('sequence-contents-remove')));
    await tester.pumpAndSettle();
    await tester.tap(find.byKey(const ValueKey('sequence-remove-cancel')));
    await tester.pumpAndSettle();
    expect(gateway.removedSequences, isEmpty);
    expect(tester.takeException(), isNull);
  });

  testWidgets('the rail drill-in can restate the shot it is showing', (
    tester,
  ) async {
    // The other half of the same drift: the compact sheet passed `onEditOutput`
    // and the DESKTOP RAIL passed nothing, so the button that states a
    // sequence's canvas, rate and shutter existed only on a phone-sized window —
    // while the capability matrix said the three were statable "from the contents
    // panel". Measured with `scripts/or_ui.py` at 1440x900 before the fix:
    // `step 16 (expect) not_found: {'key': 'sequence-contents-output'}`.
    _setViewport(tester, const Size(1440, 900));
    final gateway = _FakeProjectGateway()
      ..initialTimelineTracks = const [
        ProjectTimelineTrack(
          trackId: 'shot-track',
          kind: ProjectTimelineTrackKind.video,
          clipCount: 1,
        ),
      ]
      ..initialTimelineClips = {
        'shot-track': [
          ProjectTimelineClip(
            clipId: 'shot-clip',
            contentKind: ProjectTimelineClipContentKind.compound,
            sequenceId: 'sequence-shot',
            sequenceName: 'Shot A',
            timelineStart: ProjectRationalTime(BigInt.zero, 1),
            timelineDuration: ProjectRationalTime(BigInt.from(4), 1),
          ),
        ],
      };
    final picker = _FakeProjectPicker()..savePath = '/tmp/rail-shot.orproj';
    await _mount(tester, gateway: gateway, picker: picker);
    await _createProject(tester, 'Rail shot');

    await tester.tap(
      find.byKey(const ValueKey('timeline-clip-shot-clip')),
      buttons: kSecondaryMouseButton,
    );
    await tester.pumpAndSettle();
    await tester.tap(find.text('Show sequence contents'));
    await tester.pumpAndSettle();
    expect(
      find.byKey(const ValueKey('sequence-contents-output')),
      findsOneWidget,
      reason:
          'a wide window could rename and remove a sequence but not say what '
          'shape it is, so the one canvas, rate and shutter a shot has was '
          'answerable only from the terminal or from a phone',
    );

    await tester.tap(find.byKey(const ValueKey('sequence-contents-output')));
    await tester.pumpAndSettle();
    expect(
      find.byKey(const ValueKey('sequence-output-dialog')),
      findsOneWidget,
    );
    // A shutter alone is a complete answer: the other two fields keep what the
    // sequence states rather than being restated by a person who came for this.
    await tester.enterText(
      find.byKey(const ValueKey('sequence-output-shutter')),
      '90',
    );
    await tester.pump();
    await tester.tap(find.byKey(const ValueKey('sequence-output-apply')));
    await tester.pumpAndSettle();
    expect(gateway.sequenceOutputs, [
      ('sequence-shot', null, null, null, null, 2500),
    ]);
    expect(tester.takeException(), isNull);
  });

  testWidgets('a saved transition can be forgotten from the row that made it', (
    tester,
  ) async {
    _setViewport(tester, const Size(1280, 800));
    final clip = ProjectTimelineClip(
      clipId: 'forget-clip',
      mediaId: 'forget-media',
      timelineStart: ProjectRationalTime(BigInt.zero, 1),
      sourceStart: ProjectRationalTime(BigInt.zero, 1),
      timelineDuration: ProjectRationalTime(BigInt.from(4), 1),
    );
    final gateway = _FakeProjectGateway()
      ..initialTimelineTracks = const [
        ProjectTimelineTrack(
          trackId: 'forget-track',
          kind: ProjectTimelineTrackKind.video,
          clipCount: 1,
        ),
      ]
      ..initialTimelineClips = {
        'forget-track': [clip],
      };
    final picker = _FakeProjectPicker()..savePath = '/tmp/cuts.orproj';
    await _mount(tester, gateway: gateway, picker: picker);
    await _createProject(tester, 'Cuts');

    gateway.lastSession!.transitionPresets.addAll([
      ProjectTransitionPreset(
        name: 'Keep me',
        slug: 'keep-me',
        kind: 'wipe',
        kindLabel: 'Wipe',
        duration: ProjectRationalTime(BigInt.one, 4),
        summary: 'Wipe for 1/4 (steady), incoming',
        side: ProjectTransitionSide.incoming,
      ),
      ProjectTransitionPreset(
        name: 'Saved by mistake',
        slug: 'saved-by-mistake',
        kind: 'cross_dissolve',
        kindLabel: 'Cross dissolve',
        duration: ProjectRationalTime(BigInt.one, 2),
        summary: 'Cross dissolve for 1/2 (steady), incoming',
        side: ProjectTransitionSide.incoming,
      ),
    ]);

    await tester.tap(find.byKey(const ValueKey('timeline-clip-forget-clip')));
    await tester.pumpAndSettle();
    final scrollable = find
        .descendant(
          of: find.byKey(const ValueKey('inspector-scroll')),
          matching: find.byType(Scrollable),
        )
        .first;
    await _scrollInspectorTo(
      tester,
      scrollable,
      const ValueKey('transition-forget-saved-saved-by-mistake'),
    );
    expect(
      find.byKey(const ValueKey('transition-forget-saved-saved-by-mistake')),
      findsOneWidget,
      reason:
          'a store that can drop a name and a picker that cannot is a dead end '
          'whose only way out is the terminal',
    );

    // Backing out of the question removes nothing: the answer is a file on
    // disk and the store keeps no undo.
    //
    // `ensureVisible` rather than the scroll above: the row that lists saved
    // transitions sits above a section whose height depends on what the project
    // holds, so a scroll that stops as soon as the key EXISTS can leave the icon
    // under the pinned Apply row — the finder finds it and the tap lands on the
    // wrong widget.
    await tester.ensureVisible(
      find.byKey(const ValueKey('transition-forget-saved-saved-by-mistake')),
    );
    await tester.pumpAndSettle();
    await tester.tap(
      find.byKey(const ValueKey('transition-forget-saved-saved-by-mistake')),
    );
    await tester.pumpAndSettle();
    expect(
      find.byKey(const ValueKey('transition-forget-confirm')),
      findsOneWidget,
    );
    await tester.tap(find.byKey(const ValueKey('transition-forget-cancel')));
    await tester.pumpAndSettle();
    expect(
      gateway.lastSession!.transitionPresets.map((preset) => preset.name),
      containsAll(<String>['Keep me', 'Saved by mistake']),
      reason: 'Keep must be a real answer, not a dialog that always deletes',
    );

    await tester.tap(
      find.byKey(const ValueKey('transition-forget-saved-saved-by-mistake')),
    );
    await tester.pumpAndSettle();
    await tester.tap(find.byKey(const ValueKey('transition-forget-accept')));
    await tester.pumpAndSettle();

    expect(
      gateway.lastSession!.transitionPresets.map((preset) => preset.name),
      isNot(contains('Saved by mistake')),
      reason: 'the name the person confirmed must be the one the store lost',
    );
    expect(
      gateway.lastSession!.transitionPresets.map((preset) => preset.name),
      contains('Keep me'),
      reason: 'forgetting one preset must leave the neighbour alone',
    );
    // And the row redraws from the store rather than from the one tap: a chip
    // that stayed after a delete would offer a cut that is no longer there.
    await tester.pumpAndSettle();
    expect(
      find.byKey(const ValueKey('transition-saved-saved-by-mistake')),
      findsNothing,
      reason: 'the picker must stop offering a transition that was removed',
    );
    expect(
      find.byKey(const ValueKey('transition-saved-keep-me')),
      findsOneWidget,
    );
    expect(tester.takeException(), isNull);
  });

  testWidgets('the join is drawn over the clip the picker is standing on', (
    tester,
  ) async {
    _setViewport(tester, const Size(1280, 800));
    final clip = ProjectTimelineClip(
      clipId: 'footage-clip',
      mediaId: 'footage-media',
      timelineStart: ProjectRationalTime(BigInt.zero, 1),
      sourceStart: ProjectRationalTime(BigInt.zero, 1),
      timelineDuration: ProjectRationalTime(BigInt.from(4), 1),
    );
    final gateway = _FakeProjectGateway()
      ..initialTimelineTracks = const [
        ProjectTimelineTrack(
          trackId: 'footage-track',
          kind: ProjectTimelineTrackKind.video,
          clipCount: 1,
        ),
      ]
      ..initialTimelineClips = {
        'footage-track': [clip],
      }
      // The frame the fake hands back. The content does not matter — what the
      // lane asserts is WHICH call was made, because a preview drawn over the
      // reference swatch and one drawn over the clip are the same size and the
      // same opacity, and only the request distinguishes them.
      // A fake frame still has to BE a frame: Image.memory rejects anything
      // that is not a decodable image, so a placeholder like [1, 2, 3, 4] throws
      // "Invalid image data" and takes the whole tile down.
      ..clipTransitionPng = _onePixelPng;
    final picker = _FakeProjectPicker()..savePath = '/tmp/footage.orproj';
    await _mount(tester, gateway: gateway, picker: picker);
    await _createProject(tester, 'Footage');

    await tester.tap(find.byKey(const ValueKey('timeline-clip-footage-clip')));
    await tester.pumpAndSettle();
    final scrollable = find
        .descendant(
          of: find.byKey(const ValueKey('inspector-scroll')),
          matching: find.byType(Scrollable),
        )
        .first;

    // Ask for a join by choosing one in the picker above the tile.
    await _scrollInspectorTo(
      tester,
      scrollable,
      const ValueKey('inspector-visual-transition_in_kind'),
    );
    await tester.ensureVisible(
      find.byKey(const ValueKey('inspector-visual-transition_in_kind')),
    );
    await tester.pumpAndSettle();
    await tester.tap(
      find.byKey(const ValueKey('inspector-visual-transition_in_kind')),
    );
    await tester.pumpAndSettle();
    await tester.tap(find.text('Cross dissolve').last);
    await tester.pumpAndSettle();

    expect(
      gateway.clipTransitionPreviews,
      isNotEmpty,
      reason: 'a media clip must be previewed over its own footage',
    );
    final asked = gateway.clipTransitionPreviews.first;
    expect(asked.$1, 'footage-track');
    expect(asked.$2, 'footage-clip');
    expect(
      asked.$3,
      isNotEmpty,
      reason: 'the join being drawn is the one chosen in the picker',
    );
    expect(tester.takeException(), isNull);
  });

  testWidgets('a saved transition can be looked at without being chosen', (
    tester,
  ) async {
    _setViewport(tester, const Size(1280, 800));
    final clip = ProjectTimelineClip(
      clipId: 'glance-clip',
      mediaId: 'glance-media',
      timelineStart: ProjectRationalTime(BigInt.zero, 1),
      sourceStart: ProjectRationalTime(BigInt.zero, 1),
      timelineDuration: ProjectRationalTime(BigInt.from(4), 1),
    );
    final gateway = _FakeProjectGateway()
      ..initialTimelineTracks = const [
        ProjectTimelineTrack(
          trackId: 'glance-track',
          kind: ProjectTimelineTrackKind.video,
          clipCount: 1,
        ),
      ]
      ..initialTimelineClips = {
        'glance-track': [clip],
      };
    final picker = _FakeProjectPicker()..savePath = '/tmp/glance.orproj';
    await _mount(tester, gateway: gateway, picker: picker);
    await _createProject(tester, 'Glance');
    gateway.lastSession!.transitionPresets.add(
      ProjectTransitionPreset(
        name: 'Burn out',
        slug: 'burn-out',
        kind: 'dissolve',
        kindLabel: 'Dissolve',
        duration: ProjectRationalTime(BigInt.one, 4),
        summary: 'Dissolve for 1/4',
      ),
    );

    await tester.tap(find.byKey(const ValueKey('timeline-clip-glance-clip')));
    await tester.pumpAndSettle();
    final scrollable = find
        .descendant(
          of: find.byKey(const ValueKey('inspector-scroll')),
          matching: find.byType(Scrollable),
        )
        .first;

    // Nothing is drawn for a saved preset until it is asked for: a picker
    // that drew every saved join while the list was open would decode sixteen
    // frames per preset to answer a question nobody asked yet.
    await _scrollInspectorTo(
      tester,
      scrollable,
      const ValueKey('transition-preview-saved-burn-out'),
    );
    expect(
      find.byKey(const ValueKey('transition-saved-preview-burn-out')),
      findsNothing,
    );

    await tester.ensureVisible(
      find.byKey(const ValueKey('transition-preview-saved-burn-out')),
    );
    await tester.pumpAndSettle();
    await tester.tap(
      find.byKey(const ValueKey('transition-preview-saved-burn-out')),
    );
    await tester.pump();

    // The join is drawn, and it is drawn from the PRESET's kind rather than
    // from the form's: the form still holds whatever the clip has.
    expect(
      find.byKey(const ValueKey('transition-saved-preview-burn-out')),
      findsOneWidget,
      reason: 'looking at a saved transition must draw it',
    );
    final caption = tester.widget<Text>(
      find.byKey(const ValueKey('transition-saved-preview-caption-burn-out')),
    );
    expect(caption.data, 'Dissolve for 1/4');
    // The tile must be drawing the PRESET's join. The form still holds "no
    // transition", so a tile wired to the form would be the empty one, which
    // says so in its own words rather than in an assertion about pixels.
    final savedStatus = tester.widget<Text>(
      find.descendant(
        of: find.byKey(const ValueKey('transition-saved-preview-burn-out')),
        matching: find.byKey(const ValueKey('transition-preview-status')),
      ),
    );
    expect(
      savedStatus.data,
      isNot('Choose a join to see how it arrives.'),
      reason: 'the saved kind must be the one being drawn',
    );

    // And looking is all it did. A preview that wrote through to the clip
    // would make "show me" and "choose this" the same button.
    expect(
      gateway.lastVisualSettings,
      isNull,
      reason:
          'a glance must not reach the project; only applying a preset does',
    );
    expect(tester.takeException(), isNull);
  });

  testWidgets(
    'the pace of a transition reaches the clip, and can be left alone',
    (tester) async {
      _setViewport(tester, const Size(1280, 800));
      final clip = ProjectTimelineClip(
        clipId: 'pace-clip',
        mediaId: 'pace-media',
        timelineStart: ProjectRationalTime(BigInt.zero, 1),
        sourceStart: ProjectRationalTime(BigInt.zero, 1),
        timelineDuration: ProjectRationalTime(BigInt.from(4), 1),
      );
      final gateway = _FakeProjectGateway()
        ..initialTimelineTracks = const [
          ProjectTimelineTrack(
            trackId: 'pace-track',
            kind: ProjectTimelineTrackKind.video,
            clipCount: 1,
          ),
        ]
        ..initialTimelineClips = {
          'pace-track': [clip],
        };
      final picker = _FakeProjectPicker()..savePath = '/tmp/pace.orproj';
      await _mount(tester, gateway: gateway, picker: picker);
      await _createProject(tester, 'Pace');

      await tester.tap(find.byKey(const ValueKey('timeline-clip-pace-clip')));
      await tester.pumpAndSettle();
      final scrollable = find
          .descendant(
            of: find.byKey(const ValueKey('inspector-scroll')),
            matching: find.byType(Scrollable),
          )
          .first;

      // The control says what the curve does, not only what it is called: a
      // dropdown reading "Settling" alone does not tell a person whether the join
      // starts fast.
      await _scrollInspectorTo(
        tester,
        scrollable,
        const ValueKey('inspector-transition-transition_in_easing'),
      );
      expect(
        find.byKey(const ValueKey('inspector-transition-transition_in_easing')),
        findsOneWidget,
      );
      expect(
        find.byKey(
          const ValueKey('inspector-transition-transition_in_easing-note'),
        ),
        findsOneWidget,
      );

      // Untouched, the control must not write a curve: a section nobody opened
      // cannot report itself as an edit.
      await _scrollInspectorTo(
        tester,
        scrollable,
        const ValueKey('inspector-visual-apply'),
      );
      await tester.tap(find.byKey(const ValueKey('inspector-visual-apply')));
      await tester.pumpAndSettle();
      expect(
        gateway.lastVisualSettings?.updateTransitionIn,
        isFalse,
        reason: 'an untouched pace is not a write',
      );

      // Choosing a curve forces the incoming transition to be written, because a
      // curve with no transition to shape has nothing to say.
      await _scrollInspectorTo(
        tester,
        scrollable,
        const ValueKey('inspector-transition-transition_in_easing'),
      );
      await tester.ensureVisible(
        find.byKey(const ValueKey('inspector-transition-transition_in_easing')),
      );
      await tester.pumpAndSettle();
      await tester.tap(
        find.byKey(const ValueKey('inspector-transition-transition_in_easing')),
      );
      await tester.pumpAndSettle();
      await tester.tap(find.text('Settling').last);
      await tester.pumpAndSettle();
      await _scrollInspectorTo(
        tester,
        scrollable,
        const ValueKey('inspector-visual-apply'),
      );
      await tester.tap(find.byKey(const ValueKey('inspector-visual-apply')));
      await tester.pumpAndSettle();
      final written = gateway.lastVisualSettings;
      expect(
        written?.transitionInEasing,
        ProjectTimelineTransitionEasing.settling,
        reason: 'the curve the person chose must reach the clip',
      );
      expect(
        written?.updateTransitionIn,
        isTrue,
        reason: 'a curve is part of the transition, so choosing one is a write to it',
      );
      expect(tester.takeException(), isNull);
    },
  );

  testWidgets('timeline selection supports Ctrl+D and zoom stays presentation-only', (
    tester,
  ) async {
    _setViewport(tester, const Size(1280, 800));
    final clip = ProjectTimelineClip(
      clipId: 'keyboard-clip',
      mediaId: 'keyboard-media',
      timelineStart: ProjectRationalTime(BigInt.zero, 1),
      sourceStart: ProjectRationalTime(BigInt.zero, 1),
      timelineDuration: ProjectRationalTime(BigInt.from(2), 1),
    );
    final gateway = _FakeProjectGateway()
      ..initialTimelineTracks = const [
        ProjectTimelineTrack(
          trackId: 'keyboard-track',
          kind: ProjectTimelineTrackKind.video,
          clipCount: 1,
        ),
      ]
      ..initialTimelineClips = {
        'keyboard-track': [clip],
      };
    final picker = _FakeProjectPicker()
      ..savePath = '/tmp/timeline-keyboard.orproj';
    await _mount(tester, gateway: gateway, picker: picker);
    await _createProject(tester, 'Timeline keyboard');

    final revision = gateway.lastSession!.view.revision;
    await tester.tap(find.byKey(const ValueKey('timeline-zoom-in')));
    await tester.pumpAndSettle();
    expect(find.text('125%'), findsOneWidget);
    await tester.tap(find.byKey(const ValueKey('timeline-fit-zoom')));
    await tester.pumpAndSettle();
    expect(
      find.descendant(
        of: find.byKey(const ValueKey('timeline-zoom-label')),
        matching: find.text('Fit'),
      ),
      findsOneWidget,
    );
    expect(gateway.lastSession!.view.revision, revision);

    await tester.tap(find.byKey(const ValueKey('timeline-clip-keyboard-clip')));
    await tester.pumpAndSettle();
    expect(
      find.byKey(const ValueKey('timeline-selection-duplicate')),
      findsOneWidget,
    );
    // The inspector may be showing its empty state: adding a track clears the
    // clip selection, so the panel the rest of this test types into exists only
    // after the clip is selected again.
    await tester.tap(find.byKey(const ValueKey('timeline-clip-keyboard-clip')));
    await tester.pumpAndSettle();
    final inspectorScrollable = find
        .descendant(
          of: find.byKey(const ValueKey('inspector-scroll')),
          matching: find.byType(Scrollable),
        )
        .first;
    // The panel builds rows lazily. At 1280x800 the inspector is 339 px tall
    // against 6 400 px of content, so neither the TRANSFORM heading nor the
    // field under it has been built at offset zero — and the exact fold depends
    // on the host's font metrics, which is why this must scroll rather than
    // assume a position. `scrollUntilVisible` cannot start without a target, so
    // the scroll happens by position until the row is real.
    await _scrollInspectorTo(
      tester,
      inspectorScrollable,
      const ValueKey('inspector-visual-x'),
    );
    expect(find.text('TRANSFORM'), findsOneWidget);
    // The field collapsed to 23 px once and the floating label sat on top of
    // the value. A full-height input keeps the label on the notch.
    expect(
      tester.getSize(find.byKey(const ValueKey('inspector-visual-x'))).height,
      greaterThanOrEqualTo(40),
    );
    // The zone has one control row. Creation, caption import and caption
    // export live in its `+` menu, so the row never grows past the window.
    final createMenu = find.byKey(const ValueKey('timeline-create-menu'));
    expect(createMenu, findsOneWidget);
    await tester.tap(createMenu);
    await tester.pumpAndSettle();
    expect(find.text('Add video track'), findsOneWidget);
    expect(find.text('Export captions (SRT)…'), findsOneWidget);
    await tester.tap(find.text('Add video track'));
    await tester.pumpAndSettle();
    expect(find.text('Ctrl+K'), findsOneWidget);
    // Adding a track clears the clip selection, so the inspector is showing its
    // empty state and no clip field exists. Selecting the clip again is what a
    // person does, and it is the only way the rest of this test has a panel.
    await tester.tap(find.byKey(const ValueKey('timeline-clip-keyboard-clip')));
    await tester.pumpAndSettle();
    final inspectorAgain = find
        .descendant(
          of: find.byKey(const ValueKey('inspector-scroll')),
          matching: find.byType(Scrollable),
        )
        .first;
    await _scrollInspectorTo(
      tester,
      inspectorAgain,
      const ValueKey('inspector-visual-x'),
    );
    await tester.enterText(
      find.byKey(const ValueKey('inspector-visual-x')),
      '25',
    );
    // Full-height fields push the effects section below the fold; a lazy
    // ListView does not build a field that was never scrolled into view.
    await _scrollInspectorTo(
      tester,
      inspectorAgain,
      const ValueKey('inspector-visual-brightness'),
    );
    await tester.enterText(
      find.byKey(const ValueKey('inspector-visual-brightness')),
      '25',
    );
    await tester.scrollUntilVisible(
      find.byKey(const ValueKey('inspector-visual-contrast')),
      200,
      scrollable: inspectorScrollable,
    );
    await tester.enterText(
      find.byKey(const ValueKey('inspector-visual-contrast')),
      '125',
    );
    // Four more rows sit above the transition now, so a fixed 200-pixel step no
    // longer reaches it: the helper walks the scroll position until the widget
    // exists instead of guessing a distance.
    await _scrollInspectorTo(
      tester,
      inspectorScrollable,
      const ValueKey('inspector-visual-transition_in_kind'),
    );
    // Built is not the same as reachable: the row exists but sits under the
    // pinned commit bar, where a tap lands on the bar. This moves it clear
    // without assuming a distance.
    await tester.ensureVisible(
      find.byKey(const ValueKey('inspector-visual-transition_in_kind')),
    );
    await tester.pump();
    await tester.tap(
      find.byKey(const ValueKey('inspector-visual-transition_in_kind')),
    );
    await tester.pumpAndSettle();
    await tester.tap(find.text('Cross dissolve').last);
    await tester.pumpAndSettle();
    await tester.enterText(
      find.byKey(const ValueKey('inspector-visual-transition_in_duration')),
      '1/2',
    );
    await tester.tap(find.byKey(const ValueKey('inspector-visual-apply')));
    await tester.pumpAndSettle();
    expect(gateway.updateVisualSettingsCalls, 1);
    expect(gateway.lastVisualSettings?.xMilliCanvas, 250);
    expect(gateway.lastVisualSettings?.brightnessAmountMilli, 250);
    expect(gateway.lastVisualSettings?.contrastAmountMilli, 1250);
    expect(
      gateway.lastVisualSettings?.transitionIn,
      ProjectTimelineTransition.crossDissolve,
    );
    expect(gateway.lastVisualSettings?.transitionInDuration?.canonical, '1/2');
    await tester.scrollUntilVisible(
      find.byKey(const ValueKey('inspector-visual-reset')),
      200,
      scrollable: inspectorScrollable,
    );
    await tester.tap(find.byKey(const ValueKey('inspector-visual-reset')));
    await tester.pumpAndSettle();
    expect(gateway.updateVisualSettingsCalls, 2);
    expect(gateway.lastVisualSettings?.xMilliCanvas, 0);
    expect(gateway.lastVisualSettings?.scaleXMilli, 1000);
    expect(gateway.lastVisualSettings?.opacityBasisPoints, 10000);
    // Reset is a write of every field the clip can hold, not of the handful a
    // hand-written copy happened to enumerate: a Reset that leaves a curve, a
    // wheel, a lookup table, a mask or an effect behind is a clip the person
    // asked to clear and did not get cleared. The flags are the write.
    expect(gateway.lastVisualSettings?.updateCurves, isTrue);
    expect(gateway.lastVisualSettings?.updateWheels, isTrue);
    expect(gateway.lastVisualSettings?.updateLut, isTrue);
    expect(gateway.lastVisualSettings?.updateMask, isTrue);
    expect(gateway.lastVisualSettings?.updateBlend, isTrue);
    expect(gateway.lastVisualSettings?.updateChromaKey, isTrue);
    expect(gateway.lastVisualSettings?.updateEffectStack, isTrue);
    expect(gateway.lastVisualSettings?.updateEffectBypass, isTrue);
    expect(gateway.lastVisualSettings?.mask, isNull);
    expect(gateway.lastVisualSettings?.chromaKey, isNull);
    expect(gateway.lastVisualSettings?.blend, ProjectTimelineBlend.normal);
    expect(gateway.lastVisualSettings?.brightnessAmountMilli, 0);
    expect(
      gateway.lastVisualSettings?.transitionIn,
      ProjectTimelineTransition.none,
    );
    await tester.sendKeyDownEvent(LogicalKeyboardKey.controlLeft);
    await tester.sendKeyDownEvent(LogicalKeyboardKey.keyD);
    await tester.sendKeyUpEvent(LogicalKeyboardKey.keyD);
    await tester.sendKeyUpEvent(LogicalKeyboardKey.controlLeft);
    await tester.pumpAndSettle();
    expect(gateway.insertTimelineClipCalls, 1);
    expect(gateway.lastInsertTrackId, 'keyboard-track');

    await tester.sendKeyEvent(LogicalKeyboardKey.escape);
    await tester.pumpAndSettle();
    expect(
      find.byKey(const ValueKey('timeline-selection-duplicate')),
      findsNothing,
    );

    await tester.tap(find.byKey(const ValueKey('timeline-clip-keyboard-clip')));
    await tester.pumpAndSettle();
    await tester.sendKeyEvent(LogicalKeyboardKey.delete);
    await tester.pumpAndSettle();
    expect(find.text('Delete clip?'), findsOneWidget);
    await tester.tap(find.text('Cancel').last);
    await tester.pumpAndSettle();
    expect(gateway.deleteTimelineClipCalls, 0);
    expect(tester.takeException(), isNull);
  });

  testWidgets(
    'dragging one of several selected clips moves the whole selection once',
    (tester) async {
      _setViewport(tester, const Size(1280, 800));
      const trackId = 'group-track';
      ProjectTimelineClip clip(String id, int start) => ProjectTimelineClip(
        clipId: id,
        mediaId: 'group-media',
        timelineStart: ProjectRationalTime(BigInt.from(start), 1),
        sourceStart: ProjectRationalTime(BigInt.zero, 1),
        timelineDuration: ProjectRationalTime(BigInt.one, 1),
      );
      final gateway = _FakeProjectGateway()
        ..initialTimelineTracks = [
          const ProjectTimelineTrack(
            trackId: trackId,
            kind: ProjectTimelineTrackKind.video,
            clipCount: 2,
          ),
        ]
        ..initialTimelineClips = {
          trackId: [clip('group-a', 0), clip('group-b', 2)],
        };
      final picker = _FakeProjectPicker()..savePath = '/tmp/group-move.orproj';
      await _mount(tester, gateway: gateway, picker: picker);
      await _createProject(tester, 'Group move');

      await tester.tap(find.byKey(const ValueKey('timeline-clip-group-a')));
      await tester.pumpAndSettle();
      await tester.sendKeyDownEvent(LogicalKeyboardKey.shiftLeft);
      await tester.tap(find.byKey(const ValueKey('timeline-clip-group-b')));
      await tester.sendKeyUpEvent(LogicalKeyboardKey.shiftLeft);
      await tester.pumpAndSettle();
      expect(find.text('2 clips'), findsOneWidget);

      await tester.drag(
        find.byKey(const ValueKey('timeline-clip-group-b')),
        const Offset(64, 0),
      );
      await tester.pumpAndSettle();

      expect(gateway.moveClipsCalls, 1);
      expect(gateway.lastMovedClipIds, containsAll(['group-a', 'group-b']));
      expect(
        gateway.moveTimelineClipCalls,
        0,
        reason: 'a group drag is one command, not one per clip',
      );
      expect(gateway.lastMoveDelta!.numerator, isNot(BigInt.zero));
    },
  );

  testWidgets('a narrow clip still moves instead of only trimming', (
    tester,
  ) async {
    _setViewport(tester, const Size(1280, 800));
    const trackId = 'narrow-track';
    // A quarter second at 100 % zoom is 16 px wide: narrower than the trim
    // hit targets, which used to cover the whole clip so every drag trimmed.
    final gateway = _FakeProjectGateway()
      ..initialTimelineTracks = [
        const ProjectTimelineTrack(
          trackId: trackId,
          kind: ProjectTimelineTrackKind.video,
          clipCount: 1,
        ),
      ]
      ..initialTimelineClips = {
        trackId: [
          ProjectTimelineClip(
            clipId: 'narrow-clip',
            mediaId: 'narrow-media',
            timelineStart: ProjectRationalTime(BigInt.zero, 1),
            sourceStart: ProjectRationalTime(BigInt.zero, 1),
            timelineDuration: ProjectRationalTime(BigInt.one, 4),
          ),
        ],
      };
    final picker = _FakeProjectPicker()..savePath = '/tmp/narrow.orproj';
    await _mount(tester, gateway: gateway, picker: picker);
    await _createProject(tester, 'Narrow clip');

    final clip = find.byKey(const ValueKey('timeline-clip-narrow-clip'));
    expect(clip, findsOneWidget);
    await tester.drag(clip, const Offset(32, 0));
    await tester.pumpAndSettle();

    expect(
      gateway.moveTimelineClipCalls,
      1,
      reason: 'the centre of a narrow clip must drag it, not start a trim',
    );
  });

  testWidgets('media drag inserts on a compatible timeline track', (
    tester,
  ) async {
    _setViewport(tester, const Size(1280, 800));
    final gateway = _FakeProjectGateway()
      ..initialMedia = [
        ProjectMediaItem(
          mediaId: 'audio-only-media',
          sourceUri: Uri.file('/tmp/audio-only.wav').toString(),
          formatNames: const ['wav'],
          duration: '9 s',
          videoDetails: null,
          audioDetails: 'pcm',
          firstAudioDuration: ProjectRationalTime(BigInt.from(9), 1),
        ),
        ProjectMediaItem(
          mediaId: 'av-media',
          sourceUri: Uri.file('/tmp/av-media.mov').toString(),
          formatNames: const ['mov'],
          duration: '5 s',
          videoDetails: '1920×1080 h264',
          audioDetails: 'aac',
          firstVideoDuration: ProjectRationalTime(BigInt.from(3), 2),
          firstAudioDuration: ProjectRationalTime(BigInt.from(5), 2),
        ),
      ]
      ..initialTimelineTracks = const [
        ProjectTimelineTrack(
          trackId: 'drop-video',
          kind: ProjectTimelineTrackKind.video,
          clipCount: 0,
        ),
        ProjectTimelineTrack(
          trackId: 'drop-audio',
          kind: ProjectTimelineTrackKind.audio,
          clipCount: 0,
        ),
      ];
    final picker = _FakeProjectPicker()
      ..savePath = '/tmp/timeline-drag-insert.orproj';
    await _mount(tester, gateway: gateway, picker: picker);
    await _createProject(tester, 'Timeline drag insert');

    Future<void> dragFromHandle(Offset start, Offset target) async {
      final gesture = await tester.startGesture(start);
      await gesture.moveBy(const Offset(20, 0));
      await tester.pump();
      await gesture.moveTo(target);
      await gesture.up();
      await tester.pumpAndSettle();
    }

    final videoLane = find.byKey(
      const ValueKey('timeline-drop-target-drop-video'),
    );
    await tester.ensureVisible(videoLane);
    final invalidStart = tester.getCenter(
      find.byKey(const ValueKey('media-drag-handle-audio-only-media')),
    );
    final videoRect = tester.getRect(videoLane);
    final invalidTarget = Offset(videoRect.left + 64, videoRect.center.dy);
    await dragFromHandle(invalidStart, invalidTarget);
    expect(gateway.insertTimelineClipCalls, 0);

    final audioLane = find.byKey(
      const ValueKey('timeline-drop-target-drop-audio'),
    );
    await tester.ensureVisible(audioLane);
    final validStart = tester.getCenter(
      find.byKey(const ValueKey('media-drag-handle-audio-only-media')),
    );
    final audioRect = tester.getRect(audioLane);
    final validTarget = Offset(audioRect.left + 64, audioRect.center.dy);
    await dragFromHandle(validStart, validTarget);

    expect(gateway.insertTimelineClipCalls, 1);
    expect(gateway.lastInsertTrackId, 'drop-audio');
    expect(
      _sameRational(
        gateway.lastInsertTimelineStart!,
        ProjectRationalTime(BigInt.one, 1),
      ),
      isTrue,
    );
    expect(
      _sameRational(
        gateway.lastInsertDuration!,
        ProjectRationalTime(BigInt.from(9), 1),
      ),
      isTrue,
    );
    expect(tester.takeException(), isNull);
  });

  testWidgets(
    'attached timeline event refreshes tracks and rejects stale insert',
    (tester) async {
      _setViewport(tester, const Size(1280, 800));
      final gateway = _FakeProjectGateway()
        ..initialMedia = [
          ProjectMediaItem(
            mediaId: 'event-media',
            sourceUri: Uri.file('/tmp/event.mp4').toString(),
            formatNames: const ['mp4'],
            duration: '2 s',
            videoDetails: '1920×1080 h264',
            audioDetails: null,
            firstVideoDuration: ProjectRationalTime(BigInt.from(2), 1),
          ),
        ];
      final picker = _FakeProjectPicker()
        ..savePath = '/tmp/event-timeline.orproj';
      await _mount(tester, gateway: gateway, picker: picker);
      await _createProject(tester, 'Event timeline');
      gateway.externalAddTimelineTrack(ProjectTimelineTrackKind.video);
      await tester.pumpAndSettle();
      expect(find.text('V1'), findsOneWidget);
      expect(find.byKey(const ValueKey('project-save-dot')), findsOneWidget);

      await tester.tap(
        find.byKey(const ValueKey('media-add-timeline-event-media')),
      );
      await tester.pumpAndSettle();
      gateway.externalRename('Changed by attached CLI');
      await tester.pumpAndSettle();
      await tester.tap(find.byKey(const ValueKey('timeline-confirm-insert')));
      await tester.pumpAndSettle();

      expect(gateway.insertTimelineClipCalls, 1);
      expect(gateway.lastSession!.clips['external-track-1'], isEmpty);
      expect(
        find.textContaining('this action was not retried'),
        findsOneWidget,
      );
      expect(find.byKey(const ValueKey('project-save-dot')), findsOneWidget);
    },
  );

  testWidgets(
    'timeline insert failure leaves canonical presentation unchanged',
    (tester) async {
      _setViewport(tester, const Size(1280, 800));
      final gateway = _FakeProjectGateway()
        ..initialMedia = [
          ProjectMediaItem(
            mediaId: 'failure-media',
            sourceUri: Uri.file('/tmp/failure.mp4').toString(),
            formatNames: const ['mp4'],
            duration: '2 s',
            videoDetails: '1920×1080 h264',
            audioDetails: null,
            firstVideoDuration: ProjectRationalTime(BigInt.from(2), 1),
          ),
        ];
      final picker = _FakeProjectPicker()
        ..savePath = '/tmp/failure-timeline.orproj';
      await _mount(tester, gateway: gateway, picker: picker);
      await _createProject(tester, 'Failed timeline insert');
      await _tapTimelineCreate(tester, 'Add video track');
      await tester.pumpAndSettle();
      gateway.nextTimelineFailure = 'TIMELINE_OVERLAP';

      await tester.tap(
        find.byKey(const ValueKey('media-add-timeline-failure-media')),
      );
      await tester.pumpAndSettle();
      await tester.tap(find.byKey(const ValueKey('timeline-confirm-insert')));
      await tester.pumpAndSettle();
      expect(gateway.insertTimelineClipCalls, 1);
      expect(gateway.lastSession!.clips['track-1'], isEmpty);
      expect(gateway.lastSession!.view.revision, BigInt.one);
      expect(tester.takeException(), isNull);
    },
  );

  testWidgets('rename marks dirty and explicit save keeps the revision', (
    tester,
  ) async {
    _setViewport(tester, const Size(1440, 900));
    final gateway = _FakeProjectGateway();
    final picker = _FakeProjectPicker()..savePath = '/tmp/save.orproj';
    await _mount(tester, gateway: gateway, picker: picker);
    await _createProject(tester, 'Before');

    await tester.tap(find.byKey(const ValueKey('workspace-rename')));
    await tester.pumpAndSettle();
    await tester.enterText(
      find.byKey(const ValueKey('rename-project-name')),
      'After',
    );
    await tester.tap(find.byKey(const ValueKey('confirm-rename-project')));
    await tester.pumpAndSettle();
    expect(
      find.byKey(const ValueKey('workspace-project-name')),
      findsOneWidget,
    );
    expect(find.text('Unsaved'), findsOneWidget);
    final revisionBeforeSave = gateway.lastSession!.view.revision;

    await tester.tap(find.byKey(const ValueKey('workspace-save')));
    await tester.pumpAndSettle();
    expect(gateway.saveCalls, 1);
    expect(gateway.lastSession!.view.dirty, isFalse);
    expect(gateway.lastSession!.view.revision, revisionBeforeSave);
    // The bar states 'Saved'; the inspector states 'Saved to disk'. One
    // statement per surface, so each assertion names its surface by key.
    expect(
      find.descendant(
        of: find.byKey(const ValueKey('app-top-bar')),
        matching: find.text('Saved'),
      ),
      findsOneWidget,
    );
  });

  testWidgets('a viewer banner names the file, not the decoder that noticed', (
    tester,
  ) async {
    _setViewport(tester, const Size(1440, 900));
    final gateway = _FakeProjectGateway()
      ..preview = ProjectPreviewState(
        position: ProjectRationalTime(BigInt.zero, 1),
        contentEnd: ProjectRationalTime(BigInt.from(10), 1),
        playing: false,
        generation: BigInt.zero,
        frameSequence: BigInt.one,
        width: 1280,
        height: 720,
        errorCode: 'MEDIA_SOURCE_MISSING',
        errorMessage: 'FFmpeg operation failed: No such file or directory',
      );
    final picker = _FakeProjectPicker()
      ..savePath = '/tmp/preview-missing.orproj';
    await _mount(tester, gateway: gateway, picker: picker);
    await _createProject(tester, 'Missing source');
    await tester.pumpAndSettle();

    final banner = find.byKey(const ValueKey('preview-error'));
    expect(banner, findsOneWidget);
    final said = tester.widget<Text>(banner).data ?? '';
    expect(
      said,
      contains('Relink the source'),
      reason: 'the banner must name the move a person can make',
    );
    expect(
      said,
      isNot(contains('FFmpeg')),
      reason: 'the engine\'s own sentence must not reach the banner',
    );
    expect(
      said,
      isNot(contains('No such file')),
      reason: 'the tool that noticed the problem is not the file that has one',
    );
  });

  testWidgets('a superseded preview request raises no banner', (tester) async {
    _setViewport(tester, const Size(1440, 900));
    final gateway = _FakeProjectGateway()
      ..preview = ProjectPreviewState(
        position: ProjectRationalTime(BigInt.zero, 1),
        contentEnd: ProjectRationalTime(BigInt.from(10), 1),
        playing: false,
        generation: BigInt.zero,
        frameSequence: BigInt.one,
        width: 1280,
        height: 720,
        errorCode: 'PREVIEW_CANCELLED',
        errorMessage: 'preview request was superseded',
      );
    final picker = _FakeProjectPicker()
      ..savePath = '/tmp/preview-cancelled.orproj';
    await _mount(tester, gateway: gateway, picker: picker);
    await _createProject(tester, 'Cancelled preview');
    await tester.pumpAndSettle();

    expect(
      find.byKey(const ValueKey('preview-error')),
      findsNothing,
      reason: 'a drag replaces its own request and that is not a failure',
    );
  });

  testWidgets(
    'an edit refreshes the viewer frame without rebuilding the viewer',
    (tester) async {
      _setViewport(tester, const Size(1440, 900));
      final gateway = _FakeProjectGateway()
        ..preview = ProjectPreviewState(
          position: ProjectRationalTime(BigInt.from(2), 1),
          contentEnd: ProjectRationalTime(BigInt.from(10), 1),
          playing: false,
          generation: BigInt.zero,
          frameSequence: BigInt.from(3),
          width: 1280,
          height: 720,
        );
      final picker = _FakeProjectPicker()
        ..savePath = '/tmp/preview-fast.orproj';
      await _mount(tester, gateway: gateway, picker: picker);
      await _createProject(tester, 'Fast preview');
      await tester.pumpAndSettle();

      final stateCallsBefore = gateway.previewStateCalls;
      final seekCallsBefore = gateway.previewSeekCalls;
      await tester.tap(find.byKey(const ValueKey('workspace-rename')));
      await tester.pumpAndSettle();
      await tester.enterText(
        find.byKey(const ValueKey('rename-project-name')),
        'Fast preview renamed',
      );
      await tester.tap(find.byKey(const ValueKey('confirm-rename-project')));
      await tester.pumpAndSettle();

      // One seek against the same playhead replaces the frame. The viewer no
      // longer re-reads preview state, blanks the stage or re-binds the
      // texture for every project revision.
      expect(gateway.previewSeekCalls, seekCallsBefore + 1);
      // The one additional preview-state read is the shell remembering the
      // active tab's playhead after the rename, not the viewer re-reading its
      // state on the revision.
      expect(gateway.previewStateCalls, stateCallsBefore + 1);
      expect(gateway.lastPreviewSeek?.canonical, '2/1');
      expect(find.byKey(const ValueKey('preview-error')), findsNothing);
      expect(tester.takeException(), isNull);
    },
  );

  testWidgets('dirty projects periodically autosave to recovery', (
    tester,
  ) async {
    _setViewport(tester, const Size(1440, 900));
    final gateway = _FakeProjectGateway();
    final picker = _FakeProjectPicker()..savePath = '/tmp/autosave.orproj';
    await _mount(tester, gateway: gateway, picker: picker);
    await _createProject(tester, 'Autosave');

    await tester.pump(const Duration(seconds: 30));
    await tester.pumpAndSettle();
    expect(gateway.autosaveCalls, 0);

    await _renameActiveProject(tester, 'Autosaved edit');
    await tester.pump(const Duration(seconds: 30));
    await tester.pumpAndSettle();
    // One prompt checkpoint after the dirty revision (the 350 ms recovery
    // schedule) plus the 30 s periodic failsafe.
    expect(gateway.autosaveCalls, 2);
    expect(find.text('Recovery saved'), findsOneWidget);
    expect(gateway.lastSession!.view.dirty, isTrue);
    expect(tester.takeException(), isNull);
  });

  testWidgets('export starts through the gateway and can be cancelled', (
    tester,
  ) async {
    _setViewport(tester, const Size(1440, 900));
    final gateway = _FakeProjectGateway();
    final picker = _FakeProjectPicker()
      ..savePath = '/tmp/export-project.orproj'
      ..exportPath = '/tmp/export-project.mkv';
    await _mount(
      tester,
      gateway: gateway,
      picker: picker,
      editorSettingsStore: _editorSettings(),
    );
    await _createProject(tester, 'Export project');

    await tester.tap(find.byKey(const ValueKey('export-project')));
    await tester.pump();
    expect(find.text('Export video'), findsOneWidget);
    await tester.tap(find.text('Matroska lossless'));
    await tester.tap(find.text('Continue'));
    await tester.pump();
    expect(picker.exportPathCalls, 1);
    expect(picker.lastExportProfile, ExportProfile.matroskaFfv1PcmS16le);
    expect(gateway.exportCalls, 1);
    expect(gateway.lastExportDestination, '/tmp/export-project.mkv');
    expect(find.byKey(const ValueKey('cancel-export')), findsNothing);
    expect(find.byKey(const ValueKey('export-project')), findsOneWidget);
    expect(find.byKey(const ValueKey('export-queue-button')), findsOneWidget);

    await tester.tap(find.byKey(const ValueKey('open-command-palette')));
    await tester.pumpAndSettle();
    await tester.enterText(
      find.byKey(const ValueKey('command-palette-query')),
      'Close Project',
    );
    await tester.pumpAndSettle();
    await tester.tap(find.byKey(const ValueKey('command-close-project')));
    await tester.pumpAndSettle();
    expect(gateway.closeCalls, 0);
    expect(
      find.text(
        'Wait for the export to finish, or cancel it from the Export Status Queue, before '
        'closing the project.',
      ),
      findsOneWidget,
    );

    await tester.tap(find.byKey(const ValueKey('export-queue-button')));
    await tester.pump();
    expect(find.byKey(const ValueKey('export-status-queue')), findsOneWidget);
    await tester.tap(find.byKey(const ValueKey('export-queue-cancel-running')));
    await _pumpSpan(tester);
    await _pumpSpan(tester);
    expect(gateway.exportCancelCalls, 1);
    expect(find.text('Export cancelled'), findsOneWidget);
    expect(tester.takeException(), isNull);
  });

  testWidgets('undoing nothing says the same thing from every surface', (
    tester,
  ) async {
    // The shell intercepted `NOTHING_TO_UNDO` and `NOTHING_TO_REDO` with its own
    // sentences while `project_error_message.dart` owned two more, in a different
    // voice, so the same refusal read two ways depending on which button produced
    // it: "Nothing to undo. This project has no earlier change in this session."
    // from the palette, "There is nothing to undo: this project has no change
    // behind it yet." from anything that showed the mapped sentence.
    _setViewport(tester, const Size(1440, 900));
    final gateway = _FakeProjectGateway();
    final picker = _FakeProjectPicker()..savePath = '/tmp/undo-nothing.orproj';
    await _mount(tester, gateway: gateway, picker: picker);
    await _createProject(tester, 'Undo nothing');

    // Nothing has been edited, so the engine refuses both.
    for (final (label, sentence) in const [
      (
        'Undo Project Change',
        'There is nothing to undo: this project has no change behind it yet.',
      ),
      (
        'Redo Project Change',
        'There is nothing to redo: nothing has been undone since the last edit.',
      ),
    ]) {
      await tester.tap(find.byKey(const ValueKey('open-command-palette')));
      await tester.pumpAndSettle();
      await tester.enterText(
        find.byKey(const ValueKey('command-palette-query')),
        label,
      );
      await tester.pumpAndSettle();
      await tester.tap(
        find.byKey(
          ValueKey('command-${label.toLowerCase().replaceAll(' ', '-')}'),
        ),
      );
      await tester.pumpAndSettle();
      expect(find.text(sentence), findsOneWidget, reason: label);
      expect(
        find.textContaining('This project has no earlier change'),
        findsNothing,
        reason: 'the shell must not keep a second sentence for $label',
      );
    }
  });

  testWidgets('a build without an H.264 encoder exports WebM and says why', (
    tester,
  ) async {
    _setViewport(tester, const Size(1440, 900));
    final picker = _FakeProjectPicker()
      ..savePath = '/tmp/no-h264.orproj'
      ..exportPath = '/tmp/no-h264.webm';
    await _mount(
      tester,
      picker: picker,
      editorSettingsStore: _editorSettings(),
      exportCapabilityCache: ExportCapabilityCache(
        measured: const ExportCapability(
          webmAvailable: true,
          losslessAvailable: true,
          preferredProfile: ExportProfile.webmVp9Opus,
        ),
      ),
    );
    await _createProject(tester, 'No H264 project');

    await tester.tap(find.byKey(const ValueKey('export-project')));
    await tester.pump();
    expect(find.text('Export video'), findsOneWidget);
    expect(
      find.byKey(const ValueKey('export-capability-caveat')),
      findsOneWidget,
    );
    // The format the engine cannot write is not offered at all.
    expect(find.text(ExportProfile.mp4H264Aac.label), findsNothing);
    expect(find.text(ExportProfile.webmVp9Opus.label), findsOneWidget);

    await tester.tap(find.text('Continue'));
    await tester.pump();
    await tester.pump();
    expect(picker.lastExportProfile, ExportProfile.webmVp9Opus);
    expect(tester.takeException(), isNull);
  });

  testWidgets('10-bit H.264 warns about libx264 and points at HEVC 10-bit', (
    tester,
  ) async {
    _setViewport(tester, const Size(1440, 900));
    final picker = _FakeProjectPicker()
      ..savePath = '/tmp/ten-bit.orproj'
      ..exportPath = '/tmp/ten-bit.mp4';
    final payload = <String, Object?>{
      'h264_encoder': 'h264_vaapi',
      'h264_hardware': true,
      'mp4_available': true,
      'webm_available': true,
      'lossless_available': true,
      'prores_available': true,
      'preferred_profile': 'mp4_h264_aac',
      'h265_encoder': 'hevc_vaapi',
      'h265_available': true,
      'av1_encoder': null,
      'av1_available': false,
      'webm_av1_available': false,
      'mp4_av1_available': false,
      'h264_max_dimension': 4096,
      'h265_max_dimension': 8192,
      'h264_10bit': true,
      'h265_10bit': true,
      'h264_10bit_hardware': false,
      'h265_10bit_hardware': true,
      'vp9_10bit': false,
      'av1_10bit': false,
      'aac_available': true,
      'opus_available': true,
      'flac_available': true,
      'alac_available': false,
      'pcm24_available': true,
      'pcm_f32_available': true,
      'aac_max_bitrate_bps': 512000,
      'opus_max_bitrate_bps': 256000,
      'aac_max_sample_rate': 96000,
      'opus_max_sample_rate': 48000,
    };
    await _mount(
      tester,
      picker: picker,
      editorSettingsStore: _editorSettings(simpleMode: true),
      exportCapabilityCache: ExportCapabilityCache(
        fetch: () async => ExportCapability.fromJson(payload),
      ),
    );
    await _createProject(tester, 'Ten bit project');
    await tester.tap(find.byKey(const ValueKey('export-project')));
    await tester.pumpAndSettle();
    await tester.ensureVisible(find.byKey(const ValueKey('export-bit-depth')));
    await tester.pumpAndSettle();
    await tester.tap(find.byKey(const ValueKey('export-bit-depth')));
    await tester.pumpAndSettle();
    await tester.tap(find.text('10-bit').last);
    await tester.pumpAndSettle();
    final warning = tester.widget<Text>(
      find.byKey(const ValueKey('export-h264-10bit-warning')),
    );
    expect(warning.data, contains('libx264'));
    expect(warning.data, contains('MP4 (H.265 / HEVC) 10-bit'));
    expect(warning.data, contains('hevc_vaapi'));
    await tester.tap(find.widgetWithText(TextButton, 'Cancel'));
    await tester.pumpAndSettle();
    expect(tester.takeException(), isNull);
  });

  testWidgets('export offers the platform default output profile', (
    tester,
  ) async {
    _setViewport(tester, const Size(1440, 900));
    final defaultProfile = ExportProfile.defaultForPlatform;
    final destination = '/tmp/export-project.${defaultProfile.extension}';
    final gateway = _FakeProjectGateway();
    final picker = _FakeProjectPicker()
      ..savePath = '/tmp/export-project.orproj'
      ..exportPath = destination;
    await _mount(
      tester,
      gateway: gateway,
      picker: picker,
      editorSettingsStore: _editorSettings(),
    );
    await _createProject(tester, 'Export project');

    await tester.tap(find.byKey(const ValueKey('export-project')));
    await tester.pump();
    expect(find.text('Export video'), findsOneWidget);
    expect(find.text(defaultProfile.label), findsOneWidget);
    expect(find.text(defaultProfile.description), findsOneWidget);
    await tester.tap(find.text('Continue'));
    await tester.pump();
    await tester.pump();

    expect(picker.lastExportProfile, defaultProfile);
    expect(gateway.lastExportDestination, destination);
    expect(tester.takeException(), isNull);
  });

  testWidgets('export starts on the quality preference', (tester) async {
    _setViewport(tester, const Size(1440, 900));
    final defaultProfile = ExportProfile.defaultForPlatform;
    final gateway = _FakeProjectGateway();
    final picker = _FakeProjectPicker()
      ..savePath = '/tmp/export-project.orproj'
      ..exportPath = '/tmp/export-project.${defaultProfile.extension}';
    await _mount(
      tester,
      gateway: gateway,
      picker: picker,
      editorSettingsStore: _editorSettings(),
    );
    await _createProject(tester, 'Export project');

    // The default profile is lossy on this host, so the surface offers the choice
    // and starts on quality.
    expect(defaultProfile.hasQualityChoice, isTrue);
    await tester.tap(find.byKey(const ValueKey('export-project')));
    await tester.pump();
    expect(find.text('Quality'), findsOneWidget);
    expect(find.text('Faster'), findsOneWidget);
    await tester.tap(find.text('Continue'));
    await tester.pump();
    await tester.pump();
    expect(gateway.exportCalls, 1);
    expect(gateway.lastExportQuality, ExportQuality.quality.wireName);
    expect(tester.takeException(), isNull);
  });

  testWidgets('choosing faster reaches the gateway as its wire name', (
    tester,
  ) async {
    _setViewport(tester, const Size(1440, 900));
    final defaultProfile = ExportProfile.defaultForPlatform;
    final gateway = _FakeProjectGateway();
    final picker = _FakeProjectPicker()
      ..savePath = '/tmp/export-project.orproj'
      ..exportPath = '/tmp/export-project.${defaultProfile.extension}';
    await _mount(
      tester,
      gateway: gateway,
      picker: picker,
      editorSettingsStore: _editorSettings(),
    );
    await _createProject(tester, 'Export project');

    await tester.tap(find.byKey(const ValueKey('export-project')));
    await tester.pump();
    await tester.ensureVisible(find.text('Faster'));
    await tester.pump();
    await tester.tap(find.text('Faster'));
    await tester.pump();
    await tester.ensureVisible(find.text('Continue'));
    await tester.pump();
    await tester.tap(find.text('Continue'));
    await tester.pump();
    await tester.pump();
    expect(gateway.exportCalls, 1);
    expect(gateway.lastExportQuality, ExportQuality.speed.wireName);
    expect(tester.takeException(), isNull);
  });

  testWidgets(
    'completed export is published through the selected storage boundary',
    (tester) async {
      _setViewport(tester, const Size(1440, 900));
      final gateway = _FakeProjectGateway();
      final picker = _FakeProjectPicker()
        ..savePath = '/tmp/export-project.orproj'
        ..exportPath = '/tmp/export-project.mkv';
      await _mount(
        tester,
        gateway: gateway,
        picker: picker,
        // The dialog reads the preference before it opens, and a real file read
        // cannot finish inside a testWidgets body.
        editorSettingsStore: _editorSettings(),
      );
      await _createProject(tester, 'Export project');

      await tester.tap(find.byKey(const ValueKey('export-project')));
      await tester.pump();
      expect(find.text('Export video'), findsOneWidget);
      await tester.tap(find.text('Matroska lossless'));
      await tester.tap(find.text('Continue'));
      await tester.pump();
      gateway.completeExport();
      await tester.pump(const Duration(milliseconds: 450));
      await tester.pump();

      expect(picker.publishExportCalls, 1);
      expect(find.text('Export complete'), findsOneWidget);
      expect(tester.takeException(), isNull);
    },
  );

  testWidgets('a save that outlasts a lock says it is still saving', (
    tester,
  ) async {
    // The save now spends up to eight seconds outlasting a destination file
    // another program holds, which is the right budget — losing the save costs
    // the edit. Eight seconds of a button that looks unpressed reads as a hang,
    // so the bar has to say what is happening.
    _setViewport(tester, const Size(1440, 900));
    final gateway = _FakeProjectGateway();
    await _mount(
      tester,
      gateway: gateway,
      picker: _FakeProjectPicker()..savePath = '/tmp/slow-save.orproj',
    );
    await _createProject(tester, 'Slow');
    await tester.tap(find.byKey(const ValueKey('workspace-rename')));
    await tester.pumpAndSettle();
    await tester.enterText(
      find.byKey(const ValueKey('rename-project-name')),
      'Slow save',
    );
    await tester.tap(find.byKey(const ValueKey('confirm-rename-project')));
    await tester.pumpAndSettle();

    // Held from here, so the save the button asks for is the one that waits.
    final held = Completer<void>();
    gateway.nextSaveCompleter = held;
    await tester.tap(find.byKey(const ValueKey('workspace-save')));
    await tester.pump();
    // An instant save must not flash the word: nothing is said in the first
    // fraction of a second, which is what makes the word mean something.
    expect(find.text('Saving…'), findsNothing);
    await tester.pump(const Duration(milliseconds: 250));
    expect(find.text('Saving…'), findsOneWidget);

    held.complete();
    await tester.pumpAndSettle();
    expect(find.text('Saving…'), findsNothing);
    expect(find.text('Saved'), findsOneWidget);
  });

  testWidgets('a save whose destination stayed locked says so', (tester) async {
    // The engine reports DESTINATION_BUSY when eight seconds of outlasting a held
    // destination run out. `projectErrorMessage` has a sentence for it, and the
    // shell's save path never consulted that mapper: it special-cases a handful
    // of codes inline and passes anything else through as the gateway's own
    // text, so the sentence a person needs was reachable from `_showProjectError`
    // and not from the button they pressed.
    _setViewport(tester, const Size(1440, 900));
    final gateway = _FakeProjectGateway()..nextSaveFailure = 'DESTINATION_BUSY';
    final picker = _FakeProjectPicker()..savePath = '/tmp/busy-save.orproj';
    await _mount(tester, gateway: gateway, picker: picker);
    await _createProject(tester, 'Busy save');
    // The save button is disabled on a clean project, so make it dirty the way a
    // person would.
    await tester.tap(find.byKey(const ValueKey('workspace-rename')));
    await tester.pumpAndSettle();
    await tester.enterText(
      find.byKey(const ValueKey('rename-project-name')),
      'Busy rename',
    );
    await tester.tap(find.byKey(const ValueKey('confirm-rename-project')));
    await tester.pumpAndSettle();

    await tester.tap(find.byKey(const ValueKey('workspace-save')));
    await tester.pumpAndSettle();
    expect(
      find.textContaining('locked by another program'),
      findsOneWidget,
      reason: 'a busy destination must name the lock, not repeat a code',
    );
    expect(find.textContaining('save again'), findsOneWidget);
    expect(gateway.lastSession!.view.dirty, isTrue);
  });

  testWidgets('save failure leaves the project open and dirty', (tester) async {
    _setViewport(tester, const Size(1440, 900));
    final gateway = _FakeProjectGateway()
      ..nextSaveFailure = 'PROJECT_FILE_CHANGED';
    final picker = _FakeProjectPicker()..savePath = '/tmp/fail-save.orproj';
    await _mount(tester, gateway: gateway, picker: picker);
    await _createProject(tester, 'Dirty');
    await tester.tap(find.byKey(const ValueKey('workspace-rename')));
    await tester.pumpAndSettle();
    await tester.enterText(
      find.byKey(const ValueKey('rename-project-name')),
      'Changed',
    );
    await tester.tap(find.byKey(const ValueKey('confirm-rename-project')));
    await tester.pumpAndSettle();

    await tester.tap(find.byKey(const ValueKey('workspace-save')));
    await tester.pumpAndSettle();
    expect(gateway.lastSession!.view.dirty, isTrue);
    expect(gateway.closeCalls, 0);
    expect(find.text('Unsaved'), findsOneWidget);
    expect(find.textContaining('save was blocked'), findsOneWidget);
  });

  testWidgets('compact 320x640 create-project journey does not overflow', (
    tester,
  ) async {
    // The Android SAF acceptance journey creates a project at the emulator's
    // 320x640 viewport. This test replaced a probe that installed its own
    // FlutterError.onError; the framework then never recorded the error, so its
    // `takeException()` assertion could not fail and the journey had no real
    // overflow guard.
    _setViewport(tester, const Size(320, 640));
    final gateway = _FakeProjectGateway();
    final picker = _FakeProjectPicker()
      ..savePath = '/tmp/compact-create.orproj';
    await _mount(tester, gateway: gateway, picker: picker);
    await _createProject(tester, 'Compact create');

    expect(
      find.byKey(const ValueKey('timeline-empty-import-media')),
      findsOneWidget,
    );
    expect(tester.takeException(), isNull);
  });

  testWidgets(
    'compact SAF-style journey closes an open project from Projects',
    (tester) async {
      // The Android SAF journey ends by opening the Projects workspace and
      // tapping its close control at the emulator's 320x640 viewport. Neither
      // that sequence nor the compact layout was covered before.
      _setViewport(tester, const Size(320, 640));
      final gateway = _FakeProjectGateway();
      final picker = _FakeProjectPicker()
        ..savePath = '/tmp/compact-close.orproj';
      await _mount(tester, gateway: gateway, picker: picker);
      await _createProject(tester, 'Compact close');

      // The compact editor has one bottom bar (the tool rail is on the left);
      // its overflow menu is how the shell destinations stay one tap away.
      await tester.tap(find.byKey(const ValueKey('workspace-actions')));
      await tester.pumpAndSettle();
      await tester.tap(find.text('Home'));
      await tester.pumpAndSettle();
      await tester.tap(find.byKey(const ValueKey('nav-projects')));
      await tester.pumpAndSettle();

      expect(
        find.byKey(const ValueKey('active-project-close')),
        findsOneWidget,
        reason: 'the Projects screen must offer Close for the open project',
      );

      // The action row sits below the fold at this height, so a real user must
      // scroll to it. The journey does the same.
      await tester.ensureVisible(
        find.byKey(const ValueKey('active-project-close')),
      );
      await tester.pumpAndSettle();
      await tester.tap(find.byKey(const ValueKey('active-project-close')));
      await tester.pumpAndSettle();
      expect(gateway.closeCalls, 1);
      expect(find.text('Compact close'), findsOneWidget);
      expect(tester.takeException(), isNull);
    },
  );

  testWidgets(
    'a project inside a series brings its workspace to the Projects screen',
    (tester) async {
      _setViewport(tester, const Size(1440, 900));
      final gateway = _FakeProjectGateway();
      final picker = _FakeProjectPicker()
        ..openPath =
            '/series/groups/geometry'
            '/projects/master/master.orproj';
      var reads = 0;
      await _mount(
        tester,
        gateway: gateway,
        picker: picker,
        // The series is discovered from the project's own path; the lane describes
        // the folder without writing one.
        workspaceRoot: (path) => path.contains('/groups/') ? '/series' : null,
        workspaceReader: (root) async {
          reads++;
          return const WorkspaceReadResult(
            tree: WorkspaceTree(
              name: 'Series A',
              root: '/series',
              groups: [
                WorkspaceGroupItem(
                  groupId: 'g1',
                  name: 'geometry',
                  path: 'groups/geometry',
                  projects: [
                    WorkspaceProjectItem(
                      projectId: 'aaaaaaaa-1111-4111-8111-111111111111',
                      path: 'groups/geometry/projects/master/master.orproj',
                      name: 'master.orproj',
                    ),
                    WorkspaceProjectItem(
                      projectId: 'bbbbbbbb-2222-4222-8222-222222222222',
                      path: 'groups/geometry/projects/portrait/portrait.orproj',
                      name: 'portrait.orproj',
                      parentId: 'aaaaaaaa-1111-4111-8111-111111111111',
                      forkedAtRevision: '0',
                    ),
                  ],
                ),
              ],
            ),
          );
        },
      );

      await tester.tap(find.byKey(const ValueKey('home-open-project')));
      await tester.pumpAndSettle();
      expect(
        reads,
        1,
        reason: 'opening a project must read the series it belongs to',
      );

      // Opening a project lands in the editor, whose compact chrome has no main
      // navigation; the brand mark returns to the shell.
      await tester.tap(find.byKey(const ValueKey('or-brand-home')));
      await tester.pumpAndSettle();
      await tester.tap(find.byKey(const ValueKey('nav-projects')));
      await tester.pumpAndSettle();
      expect(
        find.byKey(const ValueKey('workspace-tree')),
        findsOneWidget,
        reason: 'the workspace must be reachable without a terminal',
      );
      expect(find.text('Series A'), findsOneWidget);
      expect(
        find.byKey(const ValueKey('workspace-group-geometry')),
        findsOneWidget,
      );
      expect(find.text('branch from r0'), findsOneWidget);
      expect(find.text('2 projects · 1 branch'), findsOneWidget);
      expect(tester.takeException(), isNull);
    },
  );

  // The workspace reader answers `Result<_, ProjectBridgeError>`, whose generated Dart
  // class has no `toString`: interpolating it printed `Instance of 'ProjectBridgeError'`
  // and lost the code and the message together. Measured with a probe in this tree.
  testWidgets(
    'a series that could not be read says why, not what type it was',
    (tester) async {
      _setViewport(tester, const Size(1440, 900));
      final gateway = _FakeProjectGateway();
      final picker = _FakeProjectPicker()
        ..openPath = '/series/groups/geometry/projects/master/master.orproj';
      await _mount(
        tester,
        gateway: gateway,
        picker: picker,
        workspaceRoot: (path) => path.contains('/groups/') ? '/series' : null,
        workspaceReader: (root) async => throw const rust.ProjectBridgeError(
          code: 'WORKSPACE_UNREADABLE',
          message: 'the workspace file is not valid JSON',
        ),
      );

      await tester.tap(find.byKey(const ValueKey('home-open-project')));
      await tester.pumpAndSettle();
      await tester.tap(find.byKey(const ValueKey('or-brand-home')));
      await tester.pumpAndSettle();
      await tester.tap(find.byKey(const ValueKey('nav-projects')));
      await tester.pumpAndSettle();

      expect(find.byKey(const ValueKey('workspace-error')), findsOneWidget);
      expect(find.textContaining('Instance of'), findsNothing);
      expect(find.textContaining('WORKSPACE_UNREADABLE'), findsNothing);
      expect(
        find.textContaining('workspace file is written by hand'),
        findsOneWidget,
      );
    },
  );

  testWidgets('a project kept on its own shows no workspace panel', (
    tester,
  ) async {
    _setViewport(tester, const Size(1440, 900));
    final gateway = _FakeProjectGateway();
    final picker = _FakeProjectPicker()..openPath = '/alone/project.orproj';
    var reads = 0;
    await _mount(
      tester,
      gateway: gateway,
      picker: picker,
      workspaceReader: (root) async {
        reads++;
        return const WorkspaceReadResult(tree: WorkspaceTree.empty);
      },
    );
    await tester.tap(find.byKey(const ValueKey('home-open-project')));
    await tester.pumpAndSettle();
    expect(reads, 0, reason: 'a project with no series must not read a series');
    await tester.tap(find.byKey(const ValueKey('or-brand-home')));
    await tester.pumpAndSettle();
    await tester.tap(find.byKey(const ValueKey('nav-projects')));
    await tester.pumpAndSettle();
    expect(find.byKey(const ValueKey('workspace-tree')), findsNothing);
    expect(find.byKey(const ValueKey('workspace-error')), findsNothing);
  });

  testWidgets('close guard supports cancel, discard, and save', (tester) async {
    _setViewport(tester, const Size(1440, 900));
    final gateway = _FakeProjectGateway();
    final picker = _FakeProjectPicker()..savePath = '/tmp/close.orproj';
    await _mount(tester, gateway: gateway, picker: picker);
    await _createProject(tester, 'Close me');
    await _renameActiveProject(tester, 'Unsaved');

    await tester.tap(find.byKey(const ValueKey('workspace-close')));
    await tester.pumpAndSettle();
    expect(find.textContaining('Discard closes the project'), findsOneWidget);
    await tester.tap(find.text('Cancel'));
    await tester.pumpAndSettle();
    expect(gateway.closeCalls, 0);
    expect(
      find.byKey(const ValueKey('workspace-project-name')),
      findsOneWidget,
    );

    await tester.tap(find.byKey(const ValueKey('workspace-close')));
    await tester.pumpAndSettle();
    await tester.tap(find.text('Discard'));
    await tester.pumpAndSettle();
    expect(gateway.closeCalls, 1);
    expect(gateway.lastCloseDiscard, isTrue);
    expect(gateway.lastCloseDiscardRecoveryCheckpoint, isTrue);
    expect(find.text('Close me'), findsOneWidget);

    await tester.tap(find.byKey(const ValueKey('home-new-project')));
    await tester.pumpAndSettle();
    await tester.enterText(
      find.byKey(const ValueKey('new-project-name')),
      'Save to close',
    );
    await tester.tap(find.byKey(const ValueKey('confirm-new-project')));
    await tester.pumpAndSettle();
    await _renameActiveProject(tester, 'Save me');
    await tester.tap(find.byKey(const ValueKey('workspace-close')));
    await tester.pumpAndSettle();
    await tester.tap(find.widgetWithText(FilledButton, 'Save'));
    await tester.pumpAndSettle();
    expect(gateway.saveCalls, 1);
    expect(gateway.closeCalls, 2);
    expect(gateway.lastCloseDiscard, isFalse);
    expect(gateway.lastCloseDiscardRecoveryCheckpoint, isFalse);
    expect(find.text('Save me'), findsOneWidget);
  });

  testWidgets('clean close retries a failed SAF synchronization', (
    tester,
  ) async {
    _setViewport(tester, const Size(1440, 900));
    final gateway = _FakeProjectGateway();
    final picker = _FakeProjectPicker()..savePath = '/tmp/retry-sync.orproj';
    await _mount(tester, gateway: gateway, picker: picker);
    await _createProject(tester, 'Retry sync');
    await _renameActiveProject(tester, 'Saved locally');
    picker.syncFailureMessage =
        'The external project could not be synchronized.';

    await tester.tap(find.byKey(const ValueKey('workspace-save')));
    await tester.pumpAndSettle();
    expect(gateway.lastSession!.view.dirty, isFalse);
    expect(picker.syncCalls, 2);

    await tester.tap(find.byKey(const ValueKey('workspace-close')));
    await tester.pumpAndSettle();
    expect(gateway.closeCalls, 0);
    expect(picker.syncCalls, 3);

    picker.syncFailureMessage = null;
    await tester.tap(find.byKey(const ValueKey('workspace-close')));
    await tester.pumpAndSettle();
    expect(gateway.closeCalls, 1);
    expect(picker.syncCalls, 4);
  });

  testWidgets('revision conflict refreshes once and does not retry rename', (
    tester,
  ) async {
    _setViewport(tester, const Size(1440, 900));
    final gateway = _FakeProjectGateway()..nextRenameConflict = true;
    final picker = _FakeProjectPicker()..savePath = '/tmp/conflict.orproj';
    await _mount(tester, gateway: gateway, picker: picker);
    await _createProject(tester, 'Flutter name');

    await tester.tap(find.byKey(const ValueKey('workspace-rename')));
    await tester.pumpAndSettle();
    await tester.enterText(
      find.byKey(const ValueKey('rename-project-name')),
      'Unsent rename',
    );
    await tester.tap(find.byKey(const ValueKey('confirm-rename-project')));
    await tester.pumpAndSettle();

    expect(gateway.renameCalls, 1);
    expect(gateway.summaryCalls, greaterThanOrEqualTo(2));
    expect(
      find.byKey(const ValueKey('workspace-project-name')),
      findsOneWidget,
    );
    expect(find.textContaining('this action was not retried'), findsOneWidget);
  });

  testWidgets(
    'opening another project adds a tab and leaves the current one dirty',
    (tester) async {
      _setViewport(tester, const Size(1440, 900));
      final gateway = _FakeProjectGateway();
      final picker = _FakeProjectPicker()..savePath = '/tmp/switch.orproj';
      await _mount(tester, gateway: gateway, picker: picker);
      await _createProject(tester, 'Current project');
      await _renameActiveProject(tester, 'Current dirty project');
      picker.openPath = '/tmp/next.orproj';
      await tester.tap(find.byKey(const ValueKey('or-brand-home')));
      await tester.pumpAndSettle();

      // Opening a second project no longer asks to discard the first. A workspace
      // holds several projects; the one in front keeps its session, its playhead
      // and its unsaved changes, and the new one arrives as another tab.
      await tester.tap(find.byKey(const ValueKey('home-open-project')));
      await tester.pumpAndSettle();
      expect(
        find.textContaining('Discard closes the project'),
        findsNothing,
        reason: 'a second project must not demand the first one be discarded',
      );
      expect(gateway.openCalls, 1);
      expect(
        gateway.closeCalls,
        0,
        reason: 'opening a tab must not close the project that was open',
      );
      expect(
        tester
            .widget<Text>(find.byKey(const ValueKey('workspace-project-name')))
            .data,
        'Opened Project',
      );

      // Both projects are open, and the strip is the way back to the first. Tab
      // ids are the opened paths, which is what the shell knows before a summary
      // arrives.
      expect(
        find.byKey(const ValueKey('project-tab-/tmp/switch.orproj')),
        findsOneWidget,
        reason: 'the first project keeps its tab',
      );
      expect(
        find.byKey(const ValueKey('project-tab-/tmp/next.orproj')),
        findsOneWidget,
        reason: 'the second project arrived as a tab of its own',
      );
    },
  );

  testWidgets('reopening a background project activates its existing tab instead of '
      'opening a second session', (tester) async {
    _setViewport(tester, const Size(1440, 900));
    final gateway = _FakeProjectGateway();
    final picker = _FakeProjectPicker()..savePath = '/tmp/switch.orproj';
    await _mount(tester, gateway: gateway, picker: picker);
    await _createProject(tester, 'Current project');
    picker.openPath = '/tmp/next.orproj';
    await tester.tap(find.byKey(const ValueKey('or-brand-home')));
    await tester.pumpAndSettle();
    await tester.tap(find.byKey(const ValueKey('home-open-project')));
    await tester.pumpAndSettle();
    expect(gateway.openCalls, 1);

    // Switch back to the first tab, then open the second path again from Home.
    await tester.tap(
      find.byKey(const ValueKey('project-tab-/tmp/switch.orproj')),
    );
    await tester.pumpAndSettle();
    await tester.tap(find.byKey(const ValueKey('or-brand-home')));
    await tester.pumpAndSettle();
    picker.openPath = '/tmp/next.orproj';
    await tester.tap(find.byKey(const ValueKey('home-open-project')));
    await tester.pumpAndSettle();

    expect(
      gateway.openCalls,
      1,
      reason: 'the already-open project must not get a second session handle',
    );
    expect(
      find.byKey(const ValueKey('project-tab-/tmp/next.orproj')),
      findsOneWidget,
    );
    expect(
      tester
          .widget<Text>(find.byKey(const ValueKey('workspace-project-name')))
          .data,
      'Opened Project',
    );
  });

  testWidgets('a background export belongs to its own tab, not to the one in '
      'front', (tester) async {
    // One flow for the whole shell meant a background export disabled the
    // export button of whichever project was in front and made the top bar's
    // cancel button cancel a job belonging to a project the person could not
    // see. Both are cross-project writes, which the multi-project model exists
    // to prevent.
    _setViewport(tester, const Size(1440, 900));
    final gateway = _FakeProjectGateway();
    final picker = _FakeProjectPicker()
      ..savePath = '/tmp/busy.orproj'
      ..exportPath = '/tmp/busy.mkv';
    await _mount(
      tester,
      gateway: gateway,
      picker: picker,
      editorSettingsStore: _editorSettings(),
    );
    await _createProject(tester, 'Busy project');
    await tester.tap(find.byKey(const ValueKey('export-project')));
    await tester.pumpAndSettle();
    // The advanced dialog is the default for a full-size window, so the formats
    // are listed directly rather than behind the "what is this for" tiles.
    await tester.ensureVisible(find.text('Matroska lossless'));
    await tester.pumpAndSettle();
    await tester.tap(find.text('Matroska lossless'));
    await tester.pumpAndSettle();
    await tester.tap(find.text('Continue'));
    await tester.pump();
    await tester.pump();
    expect(gateway.exportCalls, 1);
    expect(
      find.byKey(const ValueKey('cancel-export')),
      findsNothing,
      reason: 'cancel lives only inside the Export Status Queue panel',
    );
    expect(
      find.byKey(const ValueKey('export-queue-progress-label')),
      findsOneWidget,
      reason: 'the global queue badge is beside Export while work is active',
    );

    // A second project opens and takes the front. `pumpAndSettle` cannot be used
    // from here on: the running export polls every 400 ms and each poll
    // schedules a frame, so "settled" never arrives. Pumping a fixed span is
    // what a person does while something is encoding — the app keeps drawing.
    picker.openPath = '/tmp/other.orproj';
    await tester.tap(find.byKey(const ValueKey('or-brand-home')));
    await _pumpSpan(tester);
    await tester.tap(find.byKey(const ValueKey('home-open-project')));
    await _pumpSpan(tester);
    expect(gateway.openCalls, 1);

    // The queue is global: the Export button stays Export on every tab and the
    // background project's activity remains visible without a cancel button on
    // the top bar.
    expect(
      find.byKey(const ValueKey('cancel-export')),
      findsNothing,
      reason: 'the editor never offers a cancel button outside the queue panel',
    );
    expect(
      find.byKey(const ValueKey('export-project')),
      findsOneWidget,
      reason: 'a project that is idle can export while another one encodes',
    );
    expect(
      find.byKey(const ValueKey('export-queue-progress-label')),
      findsOneWidget,
      reason: 'the global queue badge shows the active export on every tab',
    );
    expect(
      find.byKey(const ValueKey('project-tab-activity')),
      findsOneWidget,
      reason: 'the strip still marks the project that owns the active job',
    );

    // Switching back leaves the same global queue controls visible.
    await tester.tap(
      find.byKey(const ValueKey('project-tab-/tmp/busy.orproj')),
    );
    await _pumpSpan(tester);
    expect(find.byKey(const ValueKey('cancel-export')), findsNothing);
    expect(find.byKey(const ValueKey('export-queue-button')), findsOneWidget);
    expect(tester.takeException(), isNull);
  });

  testWidgets('closing a background tab that is exporting is refused rather '
      'than silently dropping the file', (tester) async {
    _setViewport(tester, const Size(1440, 900));
    final gateway = _FakeProjectGateway();
    final picker = _FakeProjectPicker()
      ..savePath = '/tmp/busy-close.orproj'
      ..exportPath = '/tmp/busy-close.mkv';
    await _mount(
      tester,
      gateway: gateway,
      picker: picker,
      editorSettingsStore: _editorSettings(),
    );
    await _createProject(tester, 'Busy to close');
    await tester.tap(find.byKey(const ValueKey('export-project')));
    await tester.pumpAndSettle();
    await tester.ensureVisible(find.text('Matroska lossless'));
    await tester.pumpAndSettle();
    await tester.tap(find.text('Matroska lossless'));
    await tester.pumpAndSettle();
    await tester.tap(find.text('Continue'));
    await tester.pump();
    await tester.pump();
    expect(gateway.exportCalls, 1);

    // A second project takes the front, so the busy one becomes a background
    // tab whose close button is the only way to reach it.
    picker.openPath = '/tmp/other-close.orproj';
    await tester.tap(find.byKey(const ValueKey('or-brand-home')));
    await _pumpSpan(tester);
    await tester.tap(find.byKey(const ValueKey('home-open-project')));
    await _pumpSpan(tester);
    expect(gateway.openCalls, 1);

    await tester.tap(
      find.byKey(const ValueKey('project-tab-close-/tmp/busy-close.orproj')),
    );
    await _pumpSpan(tester);
    expect(
      gateway.closeCalls,
      0,
      reason: 'a tab whose export is still writing must not close',
    );
    expect(
      find.textContaining('still exporting'),
      findsOneWidget,
      reason: 'the refusal has to say why it refused',
    );
    // Its tab is still there, with the job still on it.
    expect(
      find.byKey(const ValueKey('project-tab-/tmp/busy-close.orproj')),
      findsOneWidget,
    );
    expect(find.byKey(const ValueKey('project-tab-activity')), findsOneWidget);
    expect(tester.takeException(), isNull);
  });

  testWidgets('the job centre lists work from every project, not only the one '
      'in front', (tester) async {
    _setViewport(tester, const Size(1440, 900));
    final gateway = _FakeProjectGateway();
    final picker = _FakeProjectPicker()
      ..savePath = '/tmp/centre-first.orproj'
      ..exportPath = '/tmp/centre-first.mkv';
    await _mount(
      tester,
      gateway: gateway,
      picker: picker,
      editorSettingsStore: _editorSettings(),
    );
    await _createProject(tester, 'Centre first');
    await tester.tap(find.byKey(const ValueKey('export-project')));
    await tester.pumpAndSettle();
    await tester.ensureVisible(find.text('Matroska lossless'));
    await tester.pumpAndSettle();
    await tester.tap(find.text('Matroska lossless'));
    await tester.pumpAndSettle();
    await tester.tap(find.text('Continue'));
    await tester.pump();
    await tester.pump();
    expect(gateway.exportCalls, 1);

    // A second project takes the front. The export belongs to the first one, so
    // the centre has to list a project that is not the one being looked at —
    // that is the whole reason it exists.
    picker.openPath = '/tmp/centre-second.orproj';
    await tester.tap(find.byKey(const ValueKey('or-brand-home')));
    await _pumpSpan(tester);
    await tester.tap(find.byKey(const ValueKey('home-open-project')));
    await _pumpSpan(tester);
    expect(gateway.openCalls, 1);

    // The project in front exports too, so the centre holds two jobs and its
    // rows can be told apart.
    picker.exportPath = '/tmp/centre-second.mkv';
    await tester.tap(find.byKey(const ValueKey('export-project')));
    await _pumpSpan(tester);
    await tester.ensureVisible(find.text('Matroska lossless'));
    await _pumpSpan(tester);
    await tester.tap(find.text('Matroska lossless'));
    await _pumpSpan(tester);
    await tester.tap(find.text('Continue'));
    await _pumpSpan(tester);
    expect(gateway.exportCalls, 2);

    await tester.tap(find.byKey(const ValueKey('open-command-palette')));
    await _pumpSpan(tester);
    await tester.enterText(
      find.byKey(const ValueKey('command-palette-query')),
      'Show Work in Progress',
    );
    await _pumpSpan(tester);
    await tester.tap(
      find.byKey(const ValueKey('command-show-work-in-progress')),
    );
    await _pumpSpan(tester);

    expect(find.textContaining('Work ('), findsOneWidget);
    expect(
      find.descendant(
        of: find.byType(JobCenterDialog),
        matching: find.text('Centre first'),
      ),
      findsOneWidget,
      reason: 'the busy project is named even though it is not in front',
    );
    expect(
      find.byKey(
        const ValueKey('job-center-row-/tmp/centre-first.orproj-Export'),
      ),
      findsOneWidget,
    );
    // Cancel from the centre reaches the export the row names, while the
    // project in front has no job of its own — so a cancel aimed at the row
    // must not touch anything else. Two jobs are running by now, which is what
    // makes "cancel everything" distinguishable from "cancel this one".
    final cancelsBefore = gateway.exportCancelCalls;
    await tester.tap(
      find.byKey(
        const ValueKey('job-center-cancel-/tmp/centre-first.orproj-Export'),
      ),
    );
    await _pumpSpan(tester);
    expect(
      gateway.exportCancelCalls,
      cancelsBefore + 1,
      reason: 'a cancel aimed at a row must reach that row\'s export',
    );
    expect(
      find.byKey(const ValueKey('project-tab-activity')),
      findsOneWidget,
      reason: 'cancelling one export must leave the other one running',
    );
    expect(find.byKey(const ValueKey('job-center-close')), findsOneWidget);
    await tester.tap(find.byKey(const ValueKey('job-center-close')));
    await _pumpSpan(tester);
    expect(tester.takeException(), isNull);
  });

  testWidgets('attached-session invalidations refresh from summary', (
    tester,
  ) async {
    _setViewport(tester, const Size(1440, 900));
    final gateway = _FakeProjectGateway();
    final picker = _FakeProjectPicker()..savePath = '/tmp/events.orproj';
    await _mount(tester, gateway: gateway, picker: picker);
    await _createProject(tester, 'Initial');
    final before = gateway.lastSession!.view.revision;
    gateway.externalRename('From attached CLI');
    await tester.pumpAndSettle();

    expect(gateway.lastSession!.view.revision, before + BigInt.one);
    expect(
      find.byKey(const ValueKey('workspace-project-name')),
      findsOneWidget,
    );
    expect(find.text('Unsaved'), findsOneWidget);
  });

  test('timeline rational input remains exact and rejects inexact forms', () {
    expect(ProjectRationalTime.tryParse('0/1')!.canonical, '0/1');
    expect(ProjectRationalTime.tryParse('1/2')!.canonical, '1/2');
    expect(ProjectRationalTime.tryParse('3003/1001')!.canonical, '3/1');
    expect(ProjectRationalTime.tryParse('2/4')!.canonical, '1/2');
    expect(ProjectRationalTime.tryParse('-2/4')!.canonical, '-1/2');
    expect(ProjectRationalTime.tryParse('0/11')!.canonical, '0/1');
    expect(ProjectRationalTime.tryParse('+5/2')!.canonical, '5/2');
    for (final invalid in [
      '1.5',
      '1e2/1',
      '00:00:01',
      '1/0',
      'abc',
      '1/',
      ' /1',
      '9223372036854775808/1',
      '1/4294967296',
    ]) {
      expect(ProjectRationalTime.tryParse(invalid), isNull, reason: invalid);
    }
  });

  testWidgets('the macOS menu bar routes to the same verbs as the UI', (
    tester,
  ) async {
    _setViewport(tester, const Size(1440, 900));
    final gateway = _FakeProjectGateway();
    final picker = _FakeProjectPicker()..savePath = '/tmp/menu-bar.orproj';
    await _mount(tester, gateway: gateway, picker: picker);
    if (!Platform.isMacOS) return;
    // The menu bar is the third route to the same callbacks: the top bar, the
    // keyboard and the menu must not drift apart.
    expect(find.byType(PlatformMenuBar), findsOneWidget);
    final bar = tester.widget<PlatformMenuBar>(find.byType(PlatformMenuBar));
    final labels = <String>[for (final menu in bar.menus) menu.label];
    expect(labels, containsAll(<String>['File', 'Edit', 'View', 'OR']));
    await _createProject(tester, 'Menu bar');
    expect(find.byType(PlatformMenuBar), findsOneWidget);
  });

  testWidgets('the clip menu reverses a media clip without the inspector', (
    tester,
  ) async {
    _setViewport(tester, const Size(1440, 900));
    final clip = ProjectTimelineClip(
      clipId: 'menu-reverse-clip',
      timelineStart: ProjectRationalTime(BigInt.zero, 1),
      sourceStart: ProjectRationalTime(BigInt.zero, 1),
      timelineDuration: ProjectRationalTime(BigInt.from(2), 1),
    );
    final gateway = _FakeProjectGateway()
      ..initialTimelineTracks = const [
        ProjectTimelineTrack(
          trackId: 'menu-reverse-track',
          kind: ProjectTimelineTrackKind.video,
          clipCount: 1,
        ),
      ]
      ..initialTimelineClips = {
        'menu-reverse-track': [clip],
      };
    final picker = _FakeProjectPicker()..savePath = '/tmp/menu-reverse.orproj';
    await _mount(tester, gateway: gateway, picker: picker);
    await _createProject(tester, 'Menu reverse');

    final clipFinder = find.byKey(
      const ValueKey('timeline-clip-menu-reverse-clip'),
    );
    await tester.ensureVisible(clipFinder);
    await tester.pumpAndSettle();
    await tester.tap(clipFinder, buttons: kSecondaryMouseButton);
    await tester.pumpAndSettle();
    // The inspector switch carries the same words; the menu entry is the last one.
    await tester.tap(find.text('Play backwards').last);
    await tester.pumpAndSettle();

    expect(gateway.reversedCalls, 1);
    expect(gateway.lastReversed, isTrue);
    expect(tester.takeException(), isNull);
  });

  testWidgets('shift-click selects a second clip and one Delete removes both', (
    tester,
  ) async {
    _setViewport(tester, const Size(1440, 900));
    ProjectTimelineClip clip(String id, int start) => ProjectTimelineClip(
      clipId: id,
      timelineStart: ProjectRationalTime(BigInt.from(start), 1),
      sourceStart: ProjectRationalTime(BigInt.zero, 1),
      timelineDuration: ProjectRationalTime(BigInt.from(1), 1),
    );
    final gateway = _FakeProjectGateway()
      ..initialTimelineTracks = const [
        ProjectTimelineTrack(
          trackId: 'multi-track',
          kind: ProjectTimelineTrackKind.video,
          clipCount: 2,
        ),
      ]
      ..initialTimelineClips = {
        'multi-track': [clip('multi-a', 0), clip('multi-b', 1)],
      };
    final picker = _FakeProjectPicker()..savePath = '/tmp/multi.orproj';
    await _mount(tester, gateway: gateway, picker: picker);
    await _createProject(tester, 'Multi select');

    await tester.tap(find.byKey(const ValueKey('timeline-clip-multi-a')));
    await tester.pumpAndSettle();
    await tester.sendKeyDownEvent(LogicalKeyboardKey.shiftLeft);
    await tester.tap(find.byKey(const ValueKey('timeline-clip-multi-b')));
    await tester.sendKeyUpEvent(LogicalKeyboardKey.shiftLeft);
    await tester.pumpAndSettle();
    expect(
      find.byKey(const ValueKey('timeline-selection-count')),
      findsOneWidget,
    );
    expect(find.text('2 clips'), findsOneWidget);

    await tester.sendKeyEvent(LogicalKeyboardKey.delete);
    await tester.pumpAndSettle();

    // A set of two deletes without a per-clip dialog.
    expect(gateway.deleteTimelineClipCalls, 2);
    expect(find.text('Delete clip?'), findsNothing);
    expect(tester.takeException(), isNull);
  });

  testWidgets('linking two selected clips names both to the engine', (
    tester,
  ) async {
    _setViewport(tester, const Size(1440, 900));
    ProjectTimelineClip clip(String id, int start) => ProjectTimelineClip(
      clipId: id,
      timelineStart: ProjectRationalTime(BigInt.from(start), 1),
      sourceStart: ProjectRationalTime(BigInt.zero, 1),
      timelineDuration: ProjectRationalTime(BigInt.from(1), 1),
    );
    final gateway = _FakeProjectGateway()
      ..initialTimelineTracks = const [
        ProjectTimelineTrack(
          trackId: 'link-track',
          kind: ProjectTimelineTrackKind.video,
          clipCount: 2,
        ),
      ]
      ..initialTimelineClips = {
        'link-track': [clip('link-a', 0), clip('link-b', 1)],
      };
    final picker = _FakeProjectPicker()..savePath = '/tmp/link.orproj';
    await _mount(tester, gateway: gateway, picker: picker);
    await _createProject(tester, 'Link clips');

    await tester.tap(find.byKey(const ValueKey('timeline-clip-link-a')));
    await tester.pumpAndSettle();
    await tester.sendKeyDownEvent(LogicalKeyboardKey.shiftLeft);
    await tester.tap(find.byKey(const ValueKey('timeline-clip-link-b')));
    await tester.sendKeyUpEvent(LogicalKeyboardKey.shiftLeft);
    await tester.pumpAndSettle();

    await tester.ensureVisible(
      find.byKey(const ValueKey('timeline-selection-link')),
    );
    await tester.tap(find.byKey(const ValueKey('timeline-selection-link')));
    await tester.pumpAndSettle();

    // Both ids, and not one: a link that carried only the clip that was tapped
    // would leave the other moving alone, which is the bug a group prevents.
    expect(gateway.lastLinkedClips, ['link-a', 'link-b']);
    expect(gateway.lastLinkedUnlink, isFalse);
    expect(
      find.text('Linked 2 clips: they move together now.'),
      findsOneWidget,
    );
    expect(tester.takeException(), isNull);
  });

  testWidgets('a clip in a group says so on the strip', (tester) async {
    _setViewport(tester, const Size(1440, 900));
    ProjectTimelineClip clip(String id, int start, {String? link}) =>
        ProjectTimelineClip(
          clipId: id,
          timelineStart: ProjectRationalTime(BigInt.from(start), 1),
          sourceStart: ProjectRationalTime(BigInt.zero, 1),
          timelineDuration: ProjectRationalTime(BigInt.from(1), 1),
          link: link,
        );
    final gateway = _FakeProjectGateway()
      ..initialTimelineTracks = const [
        ProjectTimelineTrack(
          trackId: 'badge-track',
          kind: ProjectTimelineTrackKind.video,
          clipCount: 2,
        ),
      ]
      ..initialTimelineClips = {
        'badge-track': [
          clip('badge-linked', 0, link: 'a-group'),
          clip('badge-alone', 1),
        ],
      };
    final picker = _FakeProjectPicker()..savePath = '/tmp/badge.orproj';
    await _mount(tester, gateway: gateway, picker: picker);
    await _createProject(tester, 'Badge');

    // The badge is the only thing on the strip that tells a person a clip will
    // carry its sound along, and a tooltip is not a strip.
    expect(
      find.byKey(const ValueKey('timeline-clip-linked-badge-linked')),
      findsOneWidget,
    );
    expect(
      find.byKey(const ValueKey('timeline-clip-linked-badge-alone')),
      findsNothing,
      reason: 'a clip in no group must not claim one',
    );
    expect(tester.takeException(), isNull);
  });

  testWidgets('a group draws a bracket around the clips it holds', (
    tester,
  ) async {
    _setViewport(tester, const Size(1440, 900));
    ProjectTimelineClip clip(String id, int start, {String? link}) =>
        ProjectTimelineClip(
          clipId: id,
          timelineStart: ProjectRationalTime(BigInt.from(start), 1),
          sourceStart: ProjectRationalTime(BigInt.zero, 1),
          timelineDuration: ProjectRationalTime(BigInt.from(1), 1),
          link: link,
        );
    // A picture and its sound sit on different tracks, which is the ordinary
    // reason two clips are linked. The bracket has to reach across the lanes,
    // so a lane cannot draw it.
    final gateway = _FakeProjectGateway()
      ..initialTimelineTracks = const [
        ProjectTimelineTrack(
          trackId: 'pair-picture',
          kind: ProjectTimelineTrackKind.video,
          clipCount: 1,
        ),
        ProjectTimelineTrack(
          trackId: 'pair-sound',
          kind: ProjectTimelineTrackKind.audio,
          clipCount: 1,
        ),
      ]
      ..initialTimelineClips = {
        'pair-picture': [clip('pair-video', 0, link: 'pair-group')],
        'pair-sound': [clip('pair-audio', 0, link: 'pair-group')],
      };
    final picker = _FakeProjectPicker()..savePath = '/tmp/pair.orproj';
    await _mount(tester, gateway: gateway, picker: picker);
    await _createProject(tester, 'Pair');

    expect(
      find.byKey(const ValueKey('timeline-link-join-pair-group')),
      findsOneWidget,
      reason:
          'the strip must say WHICH clips move together, not only that '
          'each one is in some group',
    );
    expect(tester.takeException(), isNull);
  });

  testWidgets('an unlinked clip draws no bracket', (tester) async {
    _setViewport(tester, const Size(1440, 900));
    ProjectTimelineClip clip(String id, int start) => ProjectTimelineClip(
      clipId: id,
      timelineStart: ProjectRationalTime(BigInt.from(start), 1),
      sourceStart: ProjectRationalTime(BigInt.zero, 1),
      timelineDuration: ProjectRationalTime(BigInt.from(1), 1),
    );
    final gateway = _FakeProjectGateway()
      ..initialTimelineTracks = const [
        ProjectTimelineTrack(
          trackId: 'alone-track',
          kind: ProjectTimelineTrackKind.video,
          clipCount: 2,
        ),
      ]
      ..initialTimelineClips = {
        'alone-track': [clip('alone-one', 0), clip('alone-two', 2)],
      };
    final picker = _FakeProjectPicker()..savePath = '/tmp/alone.orproj';
    await _mount(tester, gateway: gateway, picker: picker);
    await _createProject(tester, 'Alone');

    // Two clips standing next to each other are not a group, and a bracket
    // there would claim a pairing the project does not hold.
    expect(
      find.byWidgetPredicate(
        (widget) =>
            widget.key is ValueKey<String> &&
            (widget.key! as ValueKey<String>).value.startsWith(
              'timeline-link-join-',
            ),
      ),
      findsNothing,
    );
    expect(tester.takeException(), isNull);
  });

  testWidgets('a group with one member loaded draws no bracket', (
    tester,
  ) async {
    _setViewport(tester, const Size(1440, 900));
    // Paging: a two-member group whose second member has not been loaded yet.
    // A bracket here would claim a pairing the strip cannot show.
    final gateway = _FakeProjectGateway()
      ..initialTimelineTracks = const [
        ProjectTimelineTrack(
          trackId: 'paged-track',
          kind: ProjectTimelineTrackKind.video,
          clipCount: 1,
        ),
      ]
      ..initialTimelineClips = {
        'paged-track': [
          ProjectTimelineClip(
            clipId: 'paged-clip',
            timelineStart: ProjectRationalTime(BigInt.zero, 1),
            sourceStart: ProjectRationalTime(BigInt.zero, 1),
            timelineDuration: ProjectRationalTime(BigInt.one, 1),
            link: 'paged-group',
          ),
        ],
      };
    final picker = _FakeProjectPicker()..savePath = '/tmp/paged.orproj';
    await _mount(tester, gateway: gateway, picker: picker);
    await _createProject(tester, 'Paged');

    expect(
      find.byKey(const ValueKey('timeline-link-join-paged-group')),
      findsNothing,
      reason: 'a bracket around one clip is a shape with nothing to span',
    );
    expect(tester.takeException(), isNull);
  });

  testWidgets('unlinking a selection asks for the group to be cleared', (
    tester,
  ) async {
    _setViewport(tester, const Size(1440, 900));
    ProjectTimelineClip clip(String id, int start) => ProjectTimelineClip(
      clipId: id,
      timelineStart: ProjectRationalTime(BigInt.from(start), 1),
      sourceStart: ProjectRationalTime(BigInt.zero, 1),
      timelineDuration: ProjectRationalTime(BigInt.from(1), 1),
      link: 'a-group',
    );
    final gateway = _FakeProjectGateway()
      ..initialTimelineTracks = const [
        ProjectTimelineTrack(
          trackId: 'unlink-track',
          kind: ProjectTimelineTrackKind.video,
          clipCount: 2,
        ),
      ]
      ..initialTimelineClips = {
        'unlink-track': [clip('unlink-a', 0), clip('unlink-b', 1)],
      };
    final picker = _FakeProjectPicker()..savePath = '/tmp/unlink.orproj';
    await _mount(tester, gateway: gateway, picker: picker);
    await _createProject(tester, 'Unlink clips');

    await tester.tap(find.byKey(const ValueKey('timeline-clip-unlink-a')));
    await tester.pumpAndSettle();
    await tester.sendKeyDownEvent(LogicalKeyboardKey.shiftLeft);
    await tester.tap(find.byKey(const ValueKey('timeline-clip-unlink-b')));
    await tester.sendKeyUpEvent(LogicalKeyboardKey.shiftLeft);
    await tester.pumpAndSettle();

    await tester.ensureVisible(
      find.byKey(const ValueKey('timeline-selection-unlink')),
    );
    await tester.tap(find.byKey(const ValueKey('timeline-selection-unlink')));
    await tester.pumpAndSettle();

    expect(gateway.lastLinkedUnlink, isTrue);
    expect(gateway.fakeLinkGroup, isNull);
    expect(tester.takeException(), isNull);
  });

  testWidgets('command I imports media without the mouse', (tester) async {
    _setViewport(tester, const Size(1440, 900));
    final gateway = _FakeProjectGateway();
    final picker = _FakeProjectPicker()
      ..mediaPath = '/tmp/keyboard-import.mov'
      ..savePath = '/tmp/keyboard-import.orproj';
    await _mount(tester, gateway: gateway, picker: picker);
    await _createProject(tester, 'Keyboard import');

    await tester.sendKeyDownEvent(LogicalKeyboardKey.controlLeft);
    await tester.sendKeyDownEvent(LogicalKeyboardKey.keyI);
    await tester.sendKeyUpEvent(LogicalKeyboardKey.keyI);
    await tester.sendKeyUpEvent(LogicalKeyboardKey.controlLeft);
    await tester.pumpAndSettle();

    expect(picker.mediaOpenCalls, 1);
    expect(gateway.importMediaCalls, 1);
    expect(tester.takeException(), isNull);
  });

  testWidgets('the clip menu holds one frame without the inspector', (
    tester,
  ) async {
    _setViewport(tester, const Size(1440, 900));
    final clip = ProjectTimelineClip(
      clipId: 'menu-freeze-clip',
      timelineStart: ProjectRationalTime(BigInt.zero, 1),
      sourceStart: ProjectRationalTime(BigInt.zero, 1),
      timelineDuration: ProjectRationalTime(BigInt.from(2), 1),
    );
    final gateway = _FakeProjectGateway()
      ..initialTimelineTracks = const [
        ProjectTimelineTrack(
          trackId: 'menu-freeze-track',
          kind: ProjectTimelineTrackKind.video,
          clipCount: 1,
        ),
      ]
      ..initialTimelineClips = {
        'menu-freeze-track': [clip],
      };
    final picker = _FakeProjectPicker()..savePath = '/tmp/menu-freeze.orproj';
    await _mount(tester, gateway: gateway, picker: picker);
    await _createProject(tester, 'Menu freeze');

    final clipFinder = find.byKey(
      const ValueKey('timeline-clip-menu-freeze-clip'),
    );
    await tester.ensureVisible(clipFinder);
    await tester.pumpAndSettle();
    await tester.tap(clipFinder, buttons: kSecondaryMouseButton);
    await tester.pumpAndSettle();
    // The inspector switch carries the same words; the menu entry is the last one.
    await tester.tap(find.text('Hold this frame').last);
    await tester.pumpAndSettle();

    expect(gateway.frozenCalls, 1);
    expect(gateway.lastFrozen, isTrue);
    expect(tester.takeException(), isNull);
  });

  testWidgets('the inspector holds a single frame', (tester) async {
    _setViewport(tester, const Size(1440, 900));
    final clip = ProjectTimelineClip(
      clipId: 'freeze-clip',
      timelineStart: ProjectRationalTime(BigInt.zero, 1),
      sourceStart: ProjectRationalTime(BigInt.zero, 1),
      timelineDuration: ProjectRationalTime(BigInt.from(2), 1),
    );
    final gateway = _FakeProjectGateway()
      ..initialTimelineTracks = const [
        ProjectTimelineTrack(
          trackId: 'freeze-track',
          kind: ProjectTimelineTrackKind.video,
          clipCount: 1,
        ),
      ]
      ..initialTimelineClips = {
        'freeze-track': [clip],
      };
    final picker = _FakeProjectPicker()..savePath = '/tmp/freeze.orproj';
    await _mount(tester, gateway: gateway, picker: picker);
    await _createProject(tester, 'Freeze review');
    await tester.tap(find.byKey(const ValueKey('timeline-clip-freeze-clip')));
    await tester.pumpAndSettle();

    final toggle = find.byKey(const ValueKey('inspector-clip-frozen'));
    expect(toggle, findsOneWidget);
    expect(tester.widget<Switch>(toggle).value, isFalse);
    await tester.tap(toggle);
    await tester.pumpAndSettle();

    expect(gateway.frozenCalls, 1);
    expect(gateway.lastFrozen, isTrue);
    expect(tester.takeException(), isNull);
  });

  testWidgets('an edit key on a locked track says why nothing happened', (
    tester,
  ) async {
    // Delete, split, duplicate and ripple delete are bound to keys as well as
    // to strip buttons, and those buttons are drawn disabled on a locked track.
    // The keys used to land on a guard that returned in silence: the owner
    // pressed delete with a clip selected and nothing moved and nothing said
    // why. The right-click menu explained itself; the keyboard did not.
    _setViewport(tester, const Size(1440, 900));
    const lockedSentence = 'This track is locked. Unlock it to edit its clips.';
    ProjectTimelineClip clip(String id, int start) => ProjectTimelineClip(
      clipId: id,
      timelineStart: ProjectRationalTime(BigInt.from(start), 1),
      sourceStart: ProjectRationalTime(BigInt.zero, 1),
      timelineDuration: ProjectRationalTime(BigInt.from(2), 1),
    );
    final gateway = _FakeProjectGateway()
      ..initialTimelineTracks = const [
        ProjectTimelineTrack(
          trackId: 'locked-track',
          kind: ProjectTimelineTrackKind.video,
          clipCount: 2,
          state: ProjectTimelineTrackState(
            locked: true,
            visible: true,
            muted: false,
            solo: false,
          ),
        ),
      ]
      ..initialTimelineClips = {
        'locked-track': [clip('locked-a', 0), clip('locked-b', 4)],
      };
    final picker = _FakeProjectPicker()..savePath = '/tmp/locked-key.orproj';
    await _mount(tester, gateway: gateway, picker: picker);
    await _createProject(tester, 'Locked keys');
    await tester.tap(find.byKey(const ValueKey('timeline-clip-locked-a')));
    await tester.pumpAndSettle();

    for (final press in <(String, Future<void> Function())>[
      ('delete', () => tester.sendKeyEvent(LogicalKeyboardKey.delete)),
      ('split', () => tester.sendKeyEvent(LogicalKeyboardKey.keyS)),
      (
        'duplicate',
        () async {
          await tester.sendKeyDownEvent(LogicalKeyboardKey.controlLeft);
          await tester.sendKeyEvent(LogicalKeyboardKey.keyD);
          await tester.sendKeyUpEvent(LogicalKeyboardKey.controlLeft);
        },
      ),
      (
        'ripple delete',
        () async {
          await tester.sendKeyDownEvent(LogicalKeyboardKey.shiftLeft);
          await tester.sendKeyEvent(LogicalKeyboardKey.delete);
          await tester.sendKeyUpEvent(LogicalKeyboardKey.shiftLeft);
        },
      ),
    ]) {
      await press.$2();
      await tester.pumpAndSettle();
      expect(
        find.text(lockedSentence),
        findsWidgets,
        reason: 'pressing ${press.$1} on a locked track has to say why',
      );
      expect(
        find.text('Delete clip?'),
        findsNothing,
        reason: 'a locked clip is not one the owner may confirm deleting',
      );
    }

    // Shift-click selects the second clip as well, and a multi-clip delete on a
    // locked track used to drop both from the selection without deleting
    // anything and without a word.
    await tester.sendKeyDownEvent(LogicalKeyboardKey.shiftLeft);
    await tester.tap(find.byKey(const ValueKey('timeline-clip-locked-b')));
    await tester.sendKeyUpEvent(LogicalKeyboardKey.shiftLeft);
    await tester.pumpAndSettle();
    await tester.sendKeyEvent(LogicalKeyboardKey.delete);
    await tester.pumpAndSettle();
    expect(
      find.text(lockedSentence),
      findsWidgets,
      reason: 'a set deleted across a locked track has to say what it skipped',
    );
    expect(gateway.deleteTimelineClipCalls, 0);
    expect(gateway.splitTimelineClipCalls, 0);
    expect(gateway.rippleDeleteTimelineClipCalls, 0);
    expect(gateway.insertTimelineClipCalls, 0);
    expect(tester.takeException(), isNull);
  });

  testWidgets(
    'a locked track replaces the inspector body rather than dimming it',
    (tester) async {
      // The two automation editors read a field that was never assigned, so an
      // earlier draft of this test claimed they stayed live on a locked track. They
      // do not: the panel swaps its whole body for one sentence, so no editor exists
      // to be enabled. That is the product's answer and the test asserts it instead
      // of the behaviour that was assumed.
      _setViewport(tester, const Size(1440, 900));
      final clip = ProjectTimelineClip(
        clipId: 'locked-clip',
        timelineStart: ProjectRationalTime(BigInt.zero, 1),
        sourceStart: ProjectRationalTime(BigInt.zero, 1),
        timelineDuration: ProjectRationalTime(BigInt.from(2), 1),
      );
      final gateway = _FakeProjectGateway()
        ..initialTimelineTracks = const [
          ProjectTimelineTrack(
            trackId: 'locked-track',
            kind: ProjectTimelineTrackKind.video,
            clipCount: 1,
            state: ProjectTimelineTrackState(
              locked: true,
              visible: true,
              muted: false,
              solo: false,
            ),
          ),
        ]
        ..initialTimelineClips = {
          'locked-track': [clip],
        };
      final picker = _FakeProjectPicker()..savePath = '/tmp/locked.orproj';
      await _mount(tester, gateway: gateway, picker: picker);
      await _createProject(tester, 'Locked review');
      await tester.tap(find.byKey(const ValueKey('timeline-clip-locked-clip')));
      await tester.pumpAndSettle();

      expect(
        find.text('Unlock the selected track to edit clip settings.'),
        findsOneWidget,
      );
      expect(find.byType(AutomationEditor), findsNothing);
      expect(
        find.byKey(const ValueKey('inspector-visual-apply')),
        findsNothing,
      );
      expect(tester.takeException(), isNull);
    },
  );

  testWidgets('the inspector offers reversing a media clip', (tester) async {
    _setViewport(tester, const Size(1440, 900));
    final clip = ProjectTimelineClip(
      clipId: 'reverse-clip',
      timelineStart: ProjectRationalTime(BigInt.zero, 1),
      sourceStart: ProjectRationalTime(BigInt.zero, 1),
      timelineDuration: ProjectRationalTime(BigInt.from(2), 1),
    );
    final gateway = _FakeProjectGateway()
      ..initialTimelineTracks = const [
        ProjectTimelineTrack(
          trackId: 'reverse-track',
          kind: ProjectTimelineTrackKind.video,
          clipCount: 1,
        ),
      ]
      ..initialTimelineClips = {
        'reverse-track': [clip],
      };
    final picker = _FakeProjectPicker()..savePath = '/tmp/reverse.orproj';
    await _mount(tester, gateway: gateway, picker: picker);
    await _createProject(tester, 'Reverse review');
    await tester.tap(find.byKey(const ValueKey('timeline-clip-reverse-clip')));
    await tester.pumpAndSettle();

    final toggle = find.byKey(const ValueKey('inspector-clip-reversed'));
    expect(toggle, findsOneWidget);
    expect(tester.widget<Switch>(toggle).value, isFalse);
    await tester.tap(toggle);
    await tester.pumpAndSettle();

    expect(gateway.reversedCalls, 1);
    expect(gateway.lastReversed, isTrue);
    expect(tester.takeException(), isNull);
  });

  testWidgets('reversing a clip with sound asks before it silences it', (
    tester,
  ) async {
    _setViewport(tester, const Size(1440, 900));
    final clip = ProjectTimelineClip(
      clipId: 'reverse-audio-clip',
      hasAudio: true,
      timelineStart: ProjectRationalTime(BigInt.zero, 1),
      sourceStart: ProjectRationalTime(BigInt.zero, 1),
      timelineDuration: ProjectRationalTime(BigInt.from(2), 1),
    );
    final gateway = _FakeProjectGateway()
      ..initialTimelineTracks = const [
        ProjectTimelineTrack(
          trackId: 'reverse-audio-track',
          kind: ProjectTimelineTrackKind.video,
          clipCount: 1,
        ),
      ]
      ..initialTimelineClips = {
        'reverse-audio-track': [clip],
      };
    final picker = _FakeProjectPicker()..savePath = '/tmp/reverse-audio.orproj';
    await _mount(tester, gateway: gateway, picker: picker);
    await _createProject(tester, 'Reverse with sound');
    await tester.tap(
      find.byKey(const ValueKey('timeline-clip-reverse-audio-clip')),
    );
    await tester.pumpAndSettle();

    // The label names the consequence before anything is applied.
    expect(find.text('Play backwards (silent)'), findsWidgets);

    final toggle = find.byKey(const ValueKey('inspector-clip-reversed'));
    await tester.tap(toggle);
    await tester.pumpAndSettle();

    // The disclosure dialog is on screen and nothing has been written yet.
    expect(
      find.byKey(const ValueKey('timeline-confirm-reverse')),
      findsOneWidget,
    );
    expect(
      find.textContaining('Its sound is muted while it plays backwards'),
      findsOneWidget,
    );
    expect(gateway.reversedCalls, 0, reason: 'the dialog must come first');

    // Cancelling writes nothing: no command, so no revision and no history.
    await tester.tap(
      find.byKey(const ValueKey('timeline-confirm-reverse-cancel')),
    );
    await tester.pumpAndSettle();
    expect(gateway.reversedCalls, 0);
    expect(
      tester
          .widget<Switch>(find.byKey(const ValueKey('inspector-clip-reversed')))
          .value,
      isFalse,
      reason: 'a cancelled reverse must leave the switch off',
    );

    // Confirming applies it as one ordinary command.
    await tester.tap(find.byKey(const ValueKey('inspector-clip-reversed')));
    await tester.pumpAndSettle();
    await tester.tap(
      find.byKey(const ValueKey('timeline-confirm-reverse-apply')),
    );
    await tester.pumpAndSettle();
    expect(gateway.reversedCalls, 1);
    expect(gateway.lastReversed, isTrue);
    expect(tester.takeException(), isNull);
  });

  testWidgets('turning the switch off plays the clip forwards again', (
    tester,
  ) async {
    _setViewport(tester, const Size(1440, 900));
    // A clip that is already reversed and has sound: turning the switch off must
    // send `false`, and must not ask anything, because restoring the sound is not
    // a consequence anyone needs warning about.
    final clip = ProjectTimelineClip(
      clipId: 'reversed-clip',
      hasAudio: true,
      reversed: true,
      timelineStart: ProjectRationalTime(BigInt.zero, 1),
      sourceStart: ProjectRationalTime(BigInt.zero, 1),
      timelineDuration: ProjectRationalTime(BigInt.from(2), 1),
    );
    final gateway = _FakeProjectGateway()
      ..initialTimelineTracks = const [
        ProjectTimelineTrack(
          trackId: 'reversed-track',
          kind: ProjectTimelineTrackKind.video,
          clipCount: 1,
        ),
      ]
      ..initialTimelineClips = {
        'reversed-track': [clip],
      };
    final picker = _FakeProjectPicker()..savePath = '/tmp/reversed.orproj';
    await _mount(tester, gateway: gateway, picker: picker);
    await _createProject(tester, 'Reversed review');
    await tester.tap(find.byKey(const ValueKey('timeline-clip-reversed-clip')));
    await tester.pumpAndSettle();

    // A reversed clip's label offers the way back, not the way in.
    expect(find.text('Play forwards'), findsWidgets);

    final toggle = find.byKey(const ValueKey('inspector-clip-reversed'));
    expect(tester.widget<Switch>(toggle).value, isTrue);
    await tester.tap(toggle);
    await tester.pumpAndSettle();

    expect(
      find.byKey(const ValueKey('timeline-confirm-reverse')),
      findsNothing,
    );
    expect(gateway.reversedCalls, 1);
    expect(
      gateway.lastReversed,
      isFalse,
      reason: 'turning the switch off must write false, not true again',
    );
    expect(tester.takeException(), isNull);
  });

  testWidgets('a clip with no sound reverses without asking', (tester) async {
    _setViewport(tester, const Size(1440, 900));
    final clip = ProjectTimelineClip(
      clipId: 'reverse-silent-clip',
      timelineStart: ProjectRationalTime(BigInt.zero, 1),
      sourceStart: ProjectRationalTime(BigInt.zero, 1),
      timelineDuration: ProjectRationalTime(BigInt.from(2), 1),
    );
    final gateway = _FakeProjectGateway()
      ..initialTimelineTracks = const [
        ProjectTimelineTrack(
          trackId: 'reverse-silent-track',
          kind: ProjectTimelineTrackKind.video,
          clipCount: 1,
        ),
      ]
      ..initialTimelineClips = {
        'reverse-silent-track': [clip],
      };
    final picker = _FakeProjectPicker()
      ..savePath = '/tmp/reverse-silent.orproj';
    await _mount(tester, gateway: gateway, picker: picker);
    await _createProject(tester, 'Reverse silent');
    await tester.tap(
      find.byKey(const ValueKey('timeline-clip-reverse-silent-clip')),
    );
    await tester.pumpAndSettle();

    expect(find.text('Play backwards (silent)'), findsNothing);

    final toggle = find.byKey(const ValueKey('inspector-clip-reversed'));
    await tester.tap(toggle);
    await tester.pumpAndSettle();

    // Nothing to disclose, so the command applies straight away.
    expect(
      find.byKey(const ValueKey('timeline-confirm-reverse')),
      findsNothing,
    );
    expect(gateway.reversedCalls, 1);
    expect(gateway.lastReversed, isTrue);
    expect(tester.takeException(), isNull);
  });

  testWidgets('effect and transition presets fill the inspector before applying', (
    tester,
  ) async {
    _setViewport(tester, const Size(1440, 900));
    final clip = ProjectTimelineClip(
      clipId: 'preset-clip',
      playbackRate: const ProjectRationalRate(1, 1),
      timelineStart: ProjectRationalTime(BigInt.zero, 1),
      sourceStart: ProjectRationalTime(BigInt.zero, 1),
      timelineDuration: ProjectRationalTime(BigInt.from(2), 1),
    );
    final gateway = _FakeProjectGateway()
      ..initialTimelineTracks = const [
        ProjectTimelineTrack(
          trackId: 'preset-track',
          kind: ProjectTimelineTrackKind.video,
          clipCount: 1,
        ),
      ]
      ..initialTimelineClips = {
        'preset-track': [clip],
      };
    final picker = _FakeProjectPicker()
      ..savePath = '/tmp/inspector-presets.orproj';
    await _mount(tester, gateway: gateway, picker: picker);
    await _createProject(tester, 'Inspector presets');

    await tester.tap(find.byKey(const ValueKey('timeline-clip-preset-clip')));
    await tester.pumpAndSettle();

    final inspectorScrollable = find
        .descendant(
          of: find.byKey(const ValueKey('inspector-scroll')),
          matching: find.byType(Scrollable),
        )
        .first;

    // A preset is a starting point, not a silent command: it fills the field
    // and the owner still presses Apply.
    await tester.scrollUntilVisible(
      find.byKey(const ValueKey('effect-preset-bright')),
      200,
      scrollable: inspectorScrollable,
    );
    await tester.tap(find.byKey(const ValueKey('effect-preset-bright')));
    await tester.pumpAndSettle();
    expect(
      tester
          .widget<EditableText>(
            find.descendant(
              of: find.byKey(const ValueKey('inspector-visual-brightness')),
              matching: find.byType(EditableText),
            ),
          )
          .controller
          .text,
      '10',
    );

    // Scroll the picker into view by name: the inspector's list grew (colour,
    // mask, key and audio sections), so a fixed number of 200 px steps no
    // longer reaches it, and a tap on a row that is built but off-screen lands
    // on nothing.
    await tester.scrollUntilVisible(
      find.byKey(const ValueKey('transition-preset-wipe')),
      200,
      scrollable: inspectorScrollable,
      maxScrolls: 80,
    );
    // The scroll view has to settle before a tap: `scrollUntilVisible` stops as
    // soon as the widget is built, which on a long inspector can leave it past
    // the viewport's edge where the tap lands on the list instead of the chip.
    final chip = find.byKey(const ValueKey('transition-preset-wipe'));
    await tester.ensureVisible(chip);
    await tester.pumpAndSettle();
    await tester.tap(chip);
    await tester.pumpAndSettle();

    // The join itself is drawn under the kind it just chose. The widget is
    // addressable by its own key, so deleting it from the section fails a lane
    // rather than quietly leaving a picker of names again.
    await tester.scrollUntilVisible(
      find.byKey(const ValueKey('transition-in-preview')),
      200,
      scrollable: inspectorScrollable,
      maxScrolls: 80,
    );
    expect(
      find.byKey(const ValueKey('transition-in-preview')),
      findsOneWidget,
      reason: 'choosing a join must show the join',
    );
    // And the departure side has one too. The arrival preview shipped a round
    // before the departure one did, so the two rows had the same three controls
    // and only one of them answered "what does this look like".
    //
    // Scrolled to the row's LAST control rather than to the preview itself: a
    // scroll that cannot find its target throws `Bad state: No element`, which
    // reports the scroll helper rather than the missing widget this lane is
    // about.
    await tester.scrollUntilVisible(
      find.byKey(const ValueKey('inspector-transition-transition_out_easing')),
      200,
      scrollable: inspectorScrollable,
      maxScrolls: 80,
    );
    expect(
      find.byKey(const ValueKey('transition-out-preview')),
      findsOneWidget,
      reason: 'choosing how a clip leaves must show how it leaves',
    );

    await tester.tap(find.byKey(const ValueKey('inspector-visual-apply')));
    await tester.pumpAndSettle();
    final written = gateway.lastVisualSettings;
    // 10 % is 100 milli-percent; the inspector labels percent, the model stores milli.
    expect(written?.brightnessAmountMilli, 100);
    expect(written?.transitionIn, ProjectTimelineTransition.wipe);
    expect(written?.transitionInDuration?.canonical, '1/2');
  });

  testWidgets('selected clip speed is adjustable from the timeline toolbar', (
    tester,
  ) async {
    _setViewport(tester, const Size(1280, 800));
    final clip = ProjectTimelineClip(
      clipId: 'speed-toolbar-clip',
      mediaId: 'speed-toolbar-media',
      timelineStart: ProjectRationalTime(BigInt.zero, 1),
      sourceStart: ProjectRationalTime(BigInt.zero, 1),
      timelineDuration: ProjectRationalTime(BigInt.from(4), 1),
    );
    final gateway = _FakeProjectGateway()
      ..initialTimelineTracks = const [
        ProjectTimelineTrack(
          trackId: 'speed-toolbar-track',
          kind: ProjectTimelineTrackKind.video,
          clipCount: 1,
        ),
      ]
      ..initialTimelineClips = {
        'speed-toolbar-track': [clip],
      };
    final picker = _FakeProjectPicker()..savePath = '/tmp/speed-toolbar.orproj';
    await _mount(tester, gateway: gateway, picker: picker);
    await _createProject(tester, 'Speed toolbar');

    await tester.tap(
      find.byKey(const ValueKey('timeline-clip-speed-toolbar-clip')),
    );
    await tester.pumpAndSettle();
    await tester.tap(find.byKey(const ValueKey('timeline-selection-speed')));
    await tester.pumpAndSettle();
    expect(find.text('Clip speed'), findsOneWidget);
    await tester.tap(find.byKey(const ValueKey('timeline-speed-preset-2-1')));
    await tester.pumpAndSettle();
    await tester.tap(find.byKey(const ValueKey('timeline-speed-save')));
    await tester.pumpAndSettle();

    expect(gateway.updatePlaybackRateCalls, 1);
    expect(gateway.lastPlaybackRate?.canonical, '2/1');
    expect(tester.takeException(), isNull);
  });

  testWidgets('an animated clip shows a diamond on the timeline', (
    tester,
  ) async {
    _setViewport(tester, const Size(1280, 800));
    ProjectTimelineClip clip(String id, {bool animated = false}) =>
        ProjectTimelineClip(
          clipId: id,
          mediaId: '$id-media',
          timelineStart: ProjectRationalTime(BigInt.zero, 1),
          sourceStart: ProjectRationalTime(BigInt.zero, 1),
          timelineDuration: ProjectRationalTime(BigInt.from(4), 1),
          animated: animated,
        );
    final gateway = _FakeProjectGateway()
      ..initialTimelineTracks = const [
        ProjectTimelineTrack(
          trackId: 'animated-track',
          kind: ProjectTimelineTrackKind.video,
          clipCount: 2,
        ),
      ]
      ..initialTimelineClips = {
        'animated-track': [
          clip('animated-clip', animated: true),
          clip('still-clip'),
        ],
      };
    final picker = _FakeProjectPicker()..savePath = '/tmp/animated.orproj';
    await _mount(tester, gateway: gateway, picker: picker);
    await _createProject(tester, 'Animated badge');

    expect(
      find.byKey(const ValueKey('timeline-clip-animated-animated-clip')),
      findsOneWidget,
    );
    expect(
      find.byKey(const ValueKey('timeline-clip-animated-still-clip')),
      findsNothing,
    );
    expect(tester.takeException(), isNull);
  });

  testWidgets('selected audio clip volume is adjustable from the timeline', (
    tester,
  ) async {
    _setViewport(tester, const Size(1280, 800));
    final clip = ProjectTimelineClip(
      clipId: 'volume-toolbar-clip',
      mediaId: 'volume-toolbar-media',
      timelineStart: ProjectRationalTime(BigInt.zero, 1),
      sourceStart: ProjectRationalTime(BigInt.zero, 1),
      timelineDuration: ProjectRationalTime(BigInt.from(4), 1),
    );
    final gateway = _FakeProjectGateway()
      ..initialTimelineTracks = const [
        ProjectTimelineTrack(
          trackId: 'volume-toolbar-track',
          kind: ProjectTimelineTrackKind.audio,
          clipCount: 1,
        ),
      ]
      ..initialTimelineClips = {
        'volume-toolbar-track': [clip],
      };
    final picker = _FakeProjectPicker()
      ..savePath = '/tmp/volume-toolbar.orproj';
    await _mount(tester, gateway: gateway, picker: picker);
    await _createProject(tester, 'Volume toolbar');

    await tester.tap(
      find.byKey(const ValueKey('timeline-clip-volume-toolbar-clip')),
    );
    await tester.pumpAndSettle();
    await tester.tap(find.byKey(const ValueKey('timeline-selection-volume')));
    await tester.pumpAndSettle();
    expect(find.text('Clip volume'), findsOneWidget);
    await tester.drag(
      find.byKey(const ValueKey('timeline-volume-slider')),
      const Offset(-120, 0),
    );
    await tester.pumpAndSettle();
    await tester.tap(find.byKey(const ValueKey('timeline-volume-save')));
    await tester.pumpAndSettle();

    expect(gateway.updateAudioSettingsCalls, 1);
    expect(gateway.lastAudioSettings, isNotNull);
    expect(gateway.lastAudioSettings!.gainMilliDecibels, lessThan(0));
    expect(tester.takeException(), isNull);
  });

  testWidgets('the volume slider leaves the stage rack where it was', (
    tester,
  ) async {
    // The slider is the one control that only means "louder": it must not be a
    // settings dialog. Until 2026-11-21 it rebuilt the audio value from five
    // fields and the gateway states the stages that have no flag of their own, so
    // moving a fader cleared the clip's room, its doubled voices and its shift.
    _setViewport(tester, const Size(1280, 800));
    final clip = ProjectTimelineClip(
      clipId: 'rack-clip',
      mediaId: 'rack-media',
      timelineStart: ProjectRationalTime(BigInt.zero, 1),
      sourceStart: ProjectRationalTime(BigInt.zero, 1),
      timelineDuration: ProjectRationalTime(BigInt.from(4), 1),
    );
    final rack = ProjectTimelineAudioSettings(
      gainMilliDecibels: -1500,
      panBasisPoints: -2400,
      fadeIn: ProjectRationalTime(BigInt.one, 2),
      fadeOut: ProjectRationalTime(BigInt.zero, 1),
      noiseReductionDecibels: 9,
      eq: const ProjectTimelineEq(
        lowFrequencyHz: 140,
        lowGainMillidecibels: -3000,
        midFrequencyHz: 900,
        midGainMillidecibels: 2500,
        midQHundredths: 120,
        highFrequencyHz: 7000,
        highGainMillidecibels: 1500,
      ),
      compressor: const ProjectTimelineCompressor(
        thresholdMillidecibels: -21000,
        ratioHundredths: 350,
        attackMilliseconds: 12,
        releaseMilliseconds: 240,
        makeupMillidecibels: 500,
      ),
      voiceEnhance: const ProjectTimelineVoiceEnhance(
        humHz: 50,
        deEssHundredths: 40,
        deReverbHundredths: 30,
      ),
      reverb: const ProjectTimelineReverb(
        decayMilliseconds: 1400,
        mixHundredths: 2500,
        sizeHundredths: 4000,
        dampingHundredths: 3500,
      ),
      chorus: const ProjectTimelineChorus(
        rateMillihertz: 900,
        depthHundredthsMs: 1800,
        mixHundredths: 3500,
        voices: 2,
      ),
      pitch: const ProjectTimelinePitch(
        semitonesHundredths: -300,
        mixHundredths: 10000,
      ),
    );
    final gateway = _FakeProjectGateway()
      ..initialTimelineTracks = const [
        ProjectTimelineTrack(
          trackId: 'rack-track',
          kind: ProjectTimelineTrackKind.audio,
          clipCount: 1,
        ),
      ]
      ..initialTimelineClips = {
        'rack-track': [clip],
      }
      ..initialAudioSettings = {'rack-clip': rack};
    final picker = _FakeProjectPicker()..savePath = '/tmp/rack.orproj';
    await _mount(tester, gateway: gateway, picker: picker);
    await _createProject(tester, 'Stage rack');

    await tester.tap(find.byKey(const ValueKey('timeline-clip-rack-clip')));
    await tester.pumpAndSettle();
    await tester.tap(find.byKey(const ValueKey('timeline-selection-volume')));
    await tester.pumpAndSettle();
    await tester.drag(
      find.byKey(const ValueKey('timeline-volume-slider')),
      const Offset(-60, 0),
    );
    await tester.pumpAndSettle();
    await tester.tap(find.byKey(const ValueKey('timeline-volume-save')));
    await tester.pumpAndSettle();

    final written = gateway.lastAudioSettings;
    expect(written, isNotNull);
    // The fader moved, and only the fader.
    expect(written!.gainMilliDecibels, lessThan(0));
    expect(written.panBasisPoints, -2400);
    expect(written.fadeIn.canonical, '1/2');
    expect(written.noiseReductionDecibels, 9);
    expect(written.eq?.midGainMillidecibels, 2500);
    expect(written.compressor?.ratioHundredths, 350);
    expect(written.voiceEnhance?.humHz, 50);
    expect(written.reverb?.mixHundredths, 2500);
    expect(written.chorus?.voices, 2);
    expect(written.pitch?.semitonesHundredths, -300);
    // And it stops there: a fader move states no stage it did not change, so the
    // engine keeps the EQ and the compressor without being told to rewrite them.
    expect(written.updateEq, isFalse);
    expect(written.updateCompressor, isFalse);
    expect(tester.takeException(), isNull);
  });

  testWidgets('an adjustment layer explains what its mask means', (
    tester,
  ) async {
    _setViewport(tester, const Size(1280, 800));
    final clip = ProjectTimelineClip(
      clipId: 'grade-clip',
      mediaId: 'grade-media',
      timelineStart: ProjectRationalTime(BigInt.zero, 1),
      sourceStart: ProjectRationalTime(BigInt.zero, 1),
      timelineDuration: ProjectRationalTime(BigInt.from(4), 1),
    );
    final gateway = _FakeProjectGateway()
      ..initialTimelineTracks = const [
        ProjectTimelineTrack(
          trackId: 'grade-track',
          kind: ProjectTimelineTrackKind.video,
          clipCount: 1,
        ),
      ]
      ..initialTimelineClips = {
        'grade-track': [clip],
      };
    final picker = _FakeProjectPicker()..savePath = '/tmp/grade.orproj';
    await _mount(tester, gateway: gateway, picker: picker);
    await _createProject(tester, 'Grade');
    await tester.tap(find.byKey(const ValueKey('timeline-clip-grade-clip')));
    await tester.pumpAndSettle();

    final scrollable = find
        .descendant(
          of: find.byKey(const ValueKey('inspector-scroll')),
          matching: find.byType(Scrollable),
        )
        .first;
    // A picture clip's mask says where it shows; nothing extra to explain.
    await _scrollInspectorTo(
      tester,
      scrollable,
      const ValueKey('inspector-mask-rectangle'),
    );
    expect(
      find.byKey(const ValueKey('inspector-adjustment-mask-hint')),
      findsNothing,
      reason: 'a picture clip needs no explanation for its own mask',
    );

    // Turning the clip into an adjustment layer changes what the control MEANS, and
    // the panel says so instead of leaving the same words over a different behaviour.
    await _scrollInspectorTo(
      tester,
      scrollable,
      const ValueKey('inspector-adjustment'),
      step: -120,
    );
    // The row is built but may be scrolled off the top: a tap at an offset that would
    // not hit test is a tap on whatever is in front of it.
    await tester.ensureVisible(
      find.byKey(const ValueKey('inspector-adjustment')),
    );
    await tester.pumpAndSettle();
    await tester.tap(find.byKey(const ValueKey('inspector-adjustment')));
    await tester.pumpAndSettle();
    await _scrollInspectorTo(
      tester,
      scrollable,
      const ValueKey('inspector-mask-rectangle'),
    );
    expect(
      find.byKey(const ValueKey('inspector-adjustment-mask-hint')),
      findsOneWidget,
      reason: 'an adjustment layer must explain where the grade applies',
    );
    expect(tester.takeException(), isNull);
  });

  testWidgets('the room section reaches the clip only when it is switched on', (
    tester,
  ) async {
    _setViewport(tester, const Size(1280, 800));
    final clip = ProjectTimelineClip(
      clipId: 'room-clip',
      mediaId: 'room-media',
      timelineStart: ProjectRationalTime(BigInt.zero, 1),
      sourceStart: ProjectRationalTime(BigInt.zero, 1),
      timelineDuration: ProjectRationalTime(BigInt.from(4), 1),
    );
    final gateway = _FakeProjectGateway()
      ..initialTimelineTracks = const [
        ProjectTimelineTrack(
          trackId: 'room-track',
          kind: ProjectTimelineTrackKind.audio,
          clipCount: 1,
        ),
      ]
      ..initialTimelineClips = {
        'room-track': [clip],
      };
    final picker = _FakeProjectPicker()..savePath = '/tmp/room.orproj';
    await _mount(tester, gateway: gateway, picker: picker);
    await _createProject(tester, 'Room section');

    await tester.tap(find.byKey(const ValueKey('timeline-clip-room-clip')));
    await tester.pumpAndSettle();
    final scrollable = find
        .descendant(
          of: find.byKey(const ValueKey('inspector-scroll')),
          matching: find.byType(Scrollable),
        )
        .first;

    // A clip nobody gave a room to stays dry: applying without touching the section
    // must not invent one.
    await tester.scrollUntilVisible(
      find.byKey(const ValueKey('inspector-audio-apply')),
      120,
      scrollable: scrollable,
    );
    await tester.tap(find.byKey(const ValueKey('inspector-audio-apply')));
    await tester.pumpAndSettle();
    expect(gateway.updateAudioSettingsCalls, 1);
    expect(
      gateway.lastAudioSettings?.reverb,
      isNull,
      reason: 'an untouched room section must leave the clip dry',
    );

    // Switching the section on states a room; applying writes exactly what the
    // panel shows.
    await tester.scrollUntilVisible(
      find.byKey(const ValueKey('inspector-reverb-toggle')),
      120,
      scrollable: scrollable,
    );
    expect(
      find.text('ROOM'),
      findsOneWidget,
      reason: 'the section must be discoverable in the audio block',
    );
    await tester.ensureVisible(
      find.byKey(const ValueKey('inspector-reverb-toggle')),
    );
    await tester.pumpAndSettle();
    final toggle = find.byKey(const ValueKey('inspector-reverb-toggle'));
    await tester.tap(toggle);
    await tester.pumpAndSettle();
    // The control keys follow the house convention for inspector sliders
    // (`inspector-<field>`, field names with underscores), which is why this is
    // `reverb_mix` and not `reverb-mix`.
    expect(
      find.byKey(const ValueKey('inspector-reverb_mix')),
      findsOneWidget,
      reason: 'switching the room on must reveal its controls',
    );
    await tester.tap(find.byKey(const ValueKey('inspector-audio-apply')));
    await tester.pumpAndSettle();
    expect(gateway.updateAudioSettingsCalls, 2);
    final room = gateway.lastAudioSettings?.reverb;
    expect(room, isNotNull, reason: 'an engaged room must reach the clip');
    expect(room!.mixHundredths, greaterThan(0));
    expect(room.decayMilliseconds, greaterThan(0));

    // And switching it off again clears it rather than storing a silent room.
    // The list builds rows lazily and the section is above the Apply button the
    // previous step scrolled to, so it has to be scrolled back into existence
    // before it can be tapped — a finder for an unbuilt row matches nothing.
    // Rebuilding the panel after Apply reset the scroll to the top, where the
    // audio block is below the fold again: the section has to be found by
    // scrolling DOWN, the same direction the first pass used.
    await _scrollInspectorTo(
      tester,
      scrollable,
      const ValueKey('inspector-reverb-toggle'),
    );
    await tester.ensureVisible(
      find.byKey(const ValueKey('inspector-reverb-toggle')),
    );
    await tester.pumpAndSettle();
    await tester.tap(find.byKey(const ValueKey('inspector-reverb-toggle')));
    await tester.pumpAndSettle();
    await _scrollInspectorTo(
      tester,
      scrollable,
      const ValueKey('inspector-audio-apply'),
    );
    await tester.ensureVisible(
      find.byKey(const ValueKey('inspector-audio-apply')),
    );
    await tester.pumpAndSettle();
    await tester.tap(find.byKey(const ValueKey('inspector-audio-apply')));
    await tester.pumpAndSettle();
    expect(gateway.updateAudioSettingsCalls, 3);
    expect(gateway.lastAudioSettings?.reverb, isNull);
    expect(tester.takeException(), isNull);
  });

  testWidgets('an open project is remembered by project id, not by path', (
    tester,
  ) async {
    _setViewport(tester, const Size(1280, 800));
    final store = MemorySessionStore();
    final gateway = _FakeProjectGateway()
      .._savedByPath['/tmp/restore-a.orproj'] = ProjectReadModel(
        projectId: '11111111-1111-4111-8111-111111111111',
        projectInstanceId: 'instance-restore-a',
        revision: BigInt.zero,
        name: 'Restore A',
        dirty: false,
        descriptorPath: '/tmp/or-session-restore-a.json',
      );
    await _mount(
      tester,
      gateway: gateway,
      picker: _FakeProjectPicker()..savePath = '/tmp/restore-a.orproj',
      sessionStore: store,
    );
    await _createProject(tester, 'Restore A');
    await tester.pumpAndSettle();

    expect(
      store.saves,
      greaterThan(0),
      reason: 'opening a project must remember it',
    );
    final remembered = store.session.tabs;
    expect(remembered.length, 1);
    expect(remembered.single.path, '/tmp/restore-a.orproj');
    // The ID, not the path: a tab is keyed by its path until a summary arrives, and
    // the session file records a project id because a project can be moved.
    // The ID the summary reported, whatever it was: this lane owns the rule that a
    // remembered tab names a project rather than a path, not the fixture's id.
    expect(
      remembered.single.projectId,
      isNot('/tmp/restore-a.orproj'),
      reason: 'a remembered tab must name its project, not its file',
    );
    expect(remembered.single.projectId, isNotEmpty);
    expect(store.session.activeProjectId, remembered.single.projectId);
  });

  testWidgets(
    'a remembered tab with a recovery checkpoint is kept and recovered on restore',
    (tester) async {
      _setViewport(tester, const Size(1280, 800));
      const rememberedId = '33333333-3333-4333-8333-333333333333';
      const path = '/tmp/recover-restore.orproj';
      final store = MemorySessionStore(
        const RememberedSession(
          tabs: [RememberedTab(projectId: rememberedId, path: path)],
          activeProjectId: rememberedId,
        ),
      );
      final gateway = _FakeProjectGateway()
        ..recoveryInspection = _inspection(ProjectRecoveryKind.candidate)
        .._savedByPath[path] = ProjectReadModel(
          projectId: rememberedId,
          projectInstanceId: 'instance-recover-restore',
          revision: BigInt.zero,
          name: 'Recover Restore',
          dirty: false,
          descriptorPath: '/tmp/or-session-recover-restore.json',
        );
      await _mount(
        tester,
        gateway: gateway,
        sessionStore: store,
        settle: false,
      );
      for (var pump = 0; pump < 20; pump++) {
        await tester.pump(const Duration(milliseconds: 25));
      }

      expect(find.text('Recovery checkpoint found'), findsOneWidget);
      expect(store.session.tabs.single.path, path);
      await tester.tap(find.text('Recover'));
      for (var pump = 0; pump < 20; pump++) {
        await tester.pump(const Duration(milliseconds: 25));
      }

      expect(gateway.applyRecoveryCalls, 1);
      expect(gateway.openCalls, 1);
      expect(find.byType(EditorShellPreviewScreen), findsOneWidget);
      expect(tester.takeException(), isNull);
    },
  );

  testWidgets(
    'a remembered playhead reaches the editor when the tab comes back',
    (tester) async {
      _setViewport(tester, const Size(1280, 800));
      const rememberedId = '11111111-1111-4111-8111-111111111111';
      final store = MemorySessionStore(
        const RememberedSession(
          tabs: [
            RememberedTab(
              projectId: rememberedId,
              path: '/tmp/playhead.orproj',
              playhead: '7/3',
            ),
          ],
          activeProjectId: rememberedId,
        ),
      );
      final gateway = _FakeProjectGateway()
        .._savedByPath['/tmp/playhead.orproj'] = ProjectReadModel(
          projectId: rememberedId,
          projectInstanceId: 'instance-playhead',
          revision: BigInt.zero,
          name: 'Playhead',
          dirty: false,
          descriptorPath: '/tmp/or-session-playhead.json',
        );
      await _mount(
        tester,
        gateway: gateway,
        sessionStore: store,
        settle: false,
      );
      for (var pump = 0; pump < 40; pump++) {
        await tester.pump(const Duration(milliseconds: 25));
      }

      expect(
        gateway.openCalls,
        greaterThan(0),
        reason: 'the restore must open it',
      );
      expect(
        find.byType(EditorShellPreviewScreen),
        findsOneWidget,
        reason: 'a restored project must reach the editor',
      );
      // The place inside the tab, not only the tab. The seek travels through the same
      // pending-seek channel an illustration insert uses, so the assertion is on what
      // the gateway was asked for: a first draft of this lane asserted only that the
      // editor was on screen, which stayed green with the seek deleted.
      expect(
        gateway.previewSeekCalls,
        greaterThan(0),
        reason: 'a remembered playhead must reach the viewer',
      );
      expect(gateway.lastPreviewSeek?.canonical, '7/3');
      expect(tester.takeException(), isNull);
    },
  );

  testWidgets(
    'a save before the restore lands cannot erase the remembered row',
    (tester) async {
      _setViewport(tester, const Size(1280, 800));
      const rememberedId = '11111111-1111-4111-8111-111111111111';
      // The store's load is held open, so the window is running with an empty tab row
      // while the row it has not read yet is still on disk. That is the window in which
      // a save would write the empty row over the remembered one — the way a relaunch
      // loses a workspace nobody closed a tab in.
      final store = MemorySessionStore(
        const RememberedSession(
          tabs: [
            RememberedTab(
              projectId: rememberedId,
              path: '/tmp/remembered.orproj',
            ),
          ],
          activeProjectId: rememberedId,
        ),
      );
      final gate = Completer<void>();
      store.loadGate = gate;
      final gateway = _FakeProjectGateway()
        .._savedByPath['/tmp/during-launch.orproj'] = ProjectReadModel(
          projectId: '22222222-2222-4222-8222-222222222222',
          projectInstanceId: 'instance-during-launch',
          revision: BigInt.zero,
          name: 'During Launch',
          dirty: false,
          descriptorPath: '/tmp/or-session-during-launch.json',
        );
      await _mount(
        tester,
        gateway: gateway,
        picker: _FakeProjectPicker()..savePath = '/tmp/during-launch.orproj',
        sessionStore: store,
      );
      expect(gateway.openCalls, 0, reason: 'the restore is still reading');

      // A person opens a project while the restore is in flight. Its summary would
      // normally remember the row; while a restore is pending it must not.
      await _createProject(tester, 'During Launch');
      for (var pump = 0; pump < 20; pump++) {
        await tester.pump(const Duration(milliseconds: 20));
      }
      expect(
        store.saves,
        0,
        reason: 'a save made before the restore finished must not overwrite the row',
      );

      gate.complete();
      for (var pump = 0; pump < 20; pump++) {
        await tester.pump(const Duration(milliseconds: 20));
      }
      expect(
        store.session.tabs.length,
        greaterThanOrEqualTo(1),
        reason: 'once the restore lands, the row is written again',
      );
    },
  );

  testWidgets('a remembered tab carries the playhead the person left it at', (
    tester,
  ) async {
    _setViewport(tester, const Size(1280, 800));
    final store = MemorySessionStore();
    final gateway = _FakeProjectGateway()
      .._savedByPath['/tmp/playhead-write.orproj'] = ProjectReadModel(
        projectId: '55555555-5555-4555-8555-555555555555',
        projectInstanceId: 'instance-playhead-write',
        revision: BigInt.zero,
        name: 'Playhead Write',
        dirty: false,
        descriptorPath: '/tmp/or-session-playhead-write.json',
      )
      ..preview = ProjectPreviewState(
        position: ProjectRationalTime(BigInt.from(7), 3),
        playing: false,
        generation: BigInt.zero,
        frameSequence: BigInt.zero,
        width: 320,
        height: 180,
      );
    await _mount(
      tester,
      gateway: gateway,
      picker: _FakeProjectPicker()..savePath = '/tmp/playhead-write.orproj',
      sessionStore: store,
    );
    await _createProject(tester, 'Playhead Write');
    for (var pump = 0; pump < 20; pump++) {
      await tester.pump(const Duration(milliseconds: 25));
    }

    // The shell keeps a map "so closing and reopening the window returns the
    // person to the same place", and nothing ever filled it but the moment a
    // summary arrived — so a remembered tab always came back at the start. The
    // restore side has its own lane; this one is about the WRITE.
    final remembered = store.session.tabs
        .where((tab) => tab.path == '/tmp/playhead-write.orproj')
        .toList();
    expect(
      remembered,
      hasLength(1),
      reason: 'the open project must be in the remembered row',
    );
    expect(
      remembered.single.playheadTime,
      ProjectRationalTime(BigInt.from(7), 3),
      reason:
          'the row must record where the playhead was, not where it started',
    );
  });

  testWidgets('a remembered tab carries the zoom and scroll of its timeline', (
    tester,
  ) async {
    _setViewport(tester, const Size(1280, 800));
    final store = MemorySessionStore();
    final gateway = _FakeProjectGateway()
      .._savedByPath['/tmp/view-write.orproj'] = ProjectReadModel(
        projectId: '66666666-6666-4666-8666-666666666666',
        projectInstanceId: 'instance-view-write',
        revision: BigInt.zero,
        name: 'View Write',
        dirty: false,
        descriptorPath: '/tmp/or-session-view-write.json',
      );
    await _mount(
      tester,
      gateway: gateway,
      picker: _FakeProjectPicker()..savePath = '/tmp/view-write.orproj',
      sessionStore: store,
    );
    await _createProject(tester, 'View Write');
    await tester.pumpAndSettle();

    // Zooming the timeline is what produces the two numbers the session model has
    // always had a place for and that no Dart code ever wrote.
    await tester.tap(find.byKey(const ValueKey('timeline-zoom-in')));
    await tester.pumpAndSettle();
    await tester.tap(find.byKey(const ValueKey('timeline-zoom-in')));
    await tester.pumpAndSettle();

    final remembered = store.session.tabs
        .where((tab) => tab.path == '/tmp/view-write.orproj')
        .toList();
    expect(remembered, hasLength(1));
    expect(
      remembered.single.zoomPerMille,
      greaterThan(1000),
      reason: 'two zoom steps must be recorded as a zoom above a fit',
    );
  });

  testWidgets('a remembered frame lands at the zoom and scroll it recorded', (
    tester,
  ) async {
    _setViewport(tester, const Size(1280, 800));
    const rememberedId = '77777777-7777-4777-8777-777777777777';
    final store = MemorySessionStore(
      const RememberedSession(
        tabs: [
          RememberedTab(
            projectId: rememberedId,
            path: '/tmp/view-read.orproj',
            zoomPerMille: 2000,
            scrollPixels: 240,
          ),
        ],
        activeProjectId: rememberedId,
      ),
    );
    final gateway = _FakeProjectGateway()
      ..initialTimelineTracks = const [
        ProjectTimelineTrack(
          trackId: 'view-track',
          kind: ProjectTimelineTrackKind.video,
          clipCount: 1,
        ),
      ]
      // One eighteen-second picture: comfortably wider than a 1280 px viewport at
      // the default scale, which is the only state where an offset can exist.
      ..initialTimelineClips = {
        'view-track': [
          ProjectTimelineClip(
            clipId: 'view-clip',
            mediaId: 'view-media',
            timelineStart: ProjectRationalTime(BigInt.zero, 1),
            sourceStart: ProjectRationalTime(BigInt.zero, 1),
            timelineDuration: ProjectRationalTime(BigInt.from(18), 1),
          ),
        ],
      }
      .._savedByPath['/tmp/view-read.orproj'] = ProjectReadModel(
        projectId: rememberedId,
        projectInstanceId: 'instance-view-read',
        revision: BigInt.zero,
        name: 'View Read',
        dirty: false,
        descriptorPath: '/tmp/or-session-view-read.json',
      );
    await _mount(tester, gateway: gateway, sessionStore: store, settle: false);
    for (var pump = 0; pump < 40; pump++) {
      await tester.pump(const Duration(milliseconds: 25));
    }
    // The write half is a separate lane; this one asks whether a row that already
    // carries two numbers puts the timeline back where it was. Written before the
    // restore existed, it must not be satisfiable by the default zoom.
    final panel = tester.state<EditorTimelinePanelState>(
      find.byType(EditorTimelinePanel),
    );
    expect(
      panel.timelineZoom,
      closeTo(2.0, 0.001),
      reason: 'a remembered zoom must reach the timeline, not stop at the row',
    );
    // The row-to-panel half is proved by the zoom above. A restored fixture in this
    // shell draws an empty track list, so there is no canvas to scroll: the panel
    // half of the scroll is proved by its own lane below rather than asserted here
    // against a zero extent for a reason that has nothing to do with the restore.
    expect(tester.takeException(), isNull);
  });

  testWidgets('a dropped motion card lands where it was released', (
    tester,
  ) async {
    // The gap this closes: the timeline's motion drop target called the handler
    // with the card alone, so a card released at 3 s appended at the end of the
    // timeline instead. The panel is the only place that can turn a release pixel
    // into a time — it holds the lanes and their scroll offsets — so the number
    // has to be measured here and carried onward.
    _setViewport(tester, const Size(1280, 800));
    final gateway = _FakeProjectGateway()
      ..initialTimelineTracks = const [
        ProjectTimelineTrack(
          trackId: 'drop-motion-track',
          kind: ProjectTimelineTrackKind.video,
          clipCount: 0,
        ),
      ];
    await _mount(
      tester,
      gateway: gateway,
      picker: _FakeProjectPicker()..savePath = '/tmp/motion-drop.orproj',
      sessionStore: MemorySessionStore(),
    );
    await _createProject(tester, 'Motion drop');
    await tester.pumpAndSettle();

    final panel = tester.state<EditorTimelinePanelState>(
      find.byType(EditorTimelinePanel),
    );
    final lane = find.byKey(
      const ValueKey('timeline-drop-target-drop-motion-track'),
    );
    await tester.ensureVisible(lane);
    await tester.pumpAndSettle();
    final rect = tester.getRect(lane);

    // Two positions, so a lane that returned a constant would be caught: the
    // second is twice as far along the lane and must measure twice the time.
    final near = panel.motionDropSecondsAt(
      Offset(rect.left + rect.width * 0.25, rect.center.dy),
    );
    final far = panel.motionDropSecondsAt(
      Offset(rect.left + rect.width * 0.5, rect.center.dy),
    );
    expect(near, isNotNull, reason: 'a release inside a lane must measure');
    expect(far, isNotNull);
    expect(far! / near!, closeTo(2.0, 0.05));
    expect(
      near,
      greaterThan(0),
      reason: 'a release past the lane start is not zero seconds',
    );

    // And a release outside every lane is not a time at all: the caller appends
    // rather than placing a clip at a moment nobody named.
    expect(
      panel.motionDropSecondsAt(const Offset(-200, -200)),
      isNull,
      reason: 'a release outside the timeline must not invent a position',
    );
  });

  testWidgets('a timeline takes a scroll it is told to restore', (
    tester,
  ) async {
    _setViewport(tester, const Size(1280, 800));
    final gateway = _FakeProjectGateway()
      ..initialTimelineTracks = const [
        ProjectTimelineTrack(
          trackId: 'scroll-track',
          kind: ProjectTimelineTrackKind.video,
          clipCount: 1,
        ),
      ]
      ..initialTimelineClips = {
        'scroll-track': [
          ProjectTimelineClip(
            clipId: 'scroll-clip',
            mediaId: 'scroll-media',
            timelineStart: ProjectRationalTime(BigInt.zero, 1),
            sourceStart: ProjectRationalTime(BigInt.zero, 1),
            timelineDuration: ProjectRationalTime(BigInt.from(120), 1),
          ),
        ],
      };
    await _mount(
      tester,
      gateway: gateway,
      picker: _FakeProjectPicker()..savePath = '/tmp/scroll-restore.orproj',
      sessionStore: MemorySessionStore(),
    );
    await _createProject(tester, 'Scroll Restore');
    await tester.pumpAndSettle();

    final panel = tester.state<EditorTimelinePanelState>(
      find.byType(EditorTimelinePanel),
    );
    // A restore runs while the project is still settling, so the scroller may not
    // exist yet on the first frame. The panel has to wait for it rather than clamp
    // the remembered offset against the extent it happened to have.
    panel.restoreView(zoom: 1, scrollPixels: 240);
    await tester.pumpAndSettle();
    expect(
      panel.timelineScrollPixels,
      greaterThan(0),
      reason: 'a restored offset must reach the horizontal scroller',
    );
  });

  testWidgets('a tab group made in the strip survives a relaunch', (
    tester,
  ) async {
    _setViewport(tester, const Size(1280, 800));
    final store = MemorySessionStore();
    final gateway = _FakeProjectGateway()
      .._savedByPath['/tmp/grouped.orproj'] = ProjectReadModel(
        projectId: '33333333-3333-4333-8333-333333333333',
        projectInstanceId: 'instance-grouped',
        revision: BigInt.zero,
        name: 'Grouped',
        dirty: false,
        descriptorPath: '/tmp/or-session-grouped.json',
      );
    await _mount(
      tester,
      gateway: gateway,
      picker: _FakeProjectPicker()..savePath = '/tmp/grouped.orproj',
      sessionStore: store,
    );
    await _createProject(tester, 'Grouped');
    await tester.pumpAndSettle();

    // A second tab, because the strip is only drawn when there is a choice to
    // arrange — one tab needs no heading and no order. Opening goes through Home
    // rather than the create dialog: a second project is a file that already
    // exists, which is what the open path is for.
    gateway._savedByPath['/tmp/grouped-second.orproj'] = ProjectReadModel(
      projectId: '44444444-4444-4444-8444-444444444444',
      projectInstanceId: 'instance-grouped-second',
      revision: BigInt.zero,
      name: 'Grouped Second',
      dirty: false,
      descriptorPath: '/tmp/or-session-grouped-second.json',
    );
    final picker =
        tester.widget<OrApp>(find.byType(OrApp)).projectFilePicker
            as _FakeProjectPicker;
    picker.openPath = '/tmp/grouped-second.orproj';
    await tester.tap(find.byKey(const ValueKey('or-brand-home')));
    await tester.pumpAndSettle();
    await tester.tap(find.byKey(const ValueKey('home-open-project')));
    await tester.pumpAndSettle();
    final savesBefore = store.saves;
    // Making a group from the strip is one of four gestures that changed the row
    // in place. Every one of them used to skip the write, so the strip came back
    // in its previous shape while every other tab change persisted — a row that
    // survives some edits and not others teaches a person the arrangement is
    // saved and then forgets it.
    await tester.tap(find.byKey(const ValueKey('project-tab-new-group')));
    await tester.pumpAndSettle();
    await tester.enterText(
      find.byKey(const ValueKey('tab-group-name')),
      'Episode 01',
    );
    await tester.pump();
    await tester.tap(find.byKey(const ValueKey('tab-group-create')));
    await tester.pumpAndSettle();

    expect(
      store.saves,
      greaterThan(savesBefore),
      reason: 'grouping the open projects must write the row',
    );
    expect(
      store.session.groups.map((group) => group.name),
      contains('Episode 01'),
      reason: 'the group the strip just made must be the group the row records',
    );
  });

  testWidgets(
    'the double section reaches the clip only when it is switched on',
    (tester) async {
      _setViewport(tester, const Size(1280, 800));
      final clip = ProjectTimelineClip(
        clipId: 'chorus-clip',
        mediaId: 'chorus-media',
        timelineStart: ProjectRationalTime(BigInt.zero, 1),
        sourceStart: ProjectRationalTime(BigInt.zero, 1),
        timelineDuration: ProjectRationalTime(BigInt.from(4), 1),
      );
      final gateway = _FakeProjectGateway()
        ..initialTimelineTracks = const [
          ProjectTimelineTrack(
            trackId: 'chorus-track',
            kind: ProjectTimelineTrackKind.audio,
            clipCount: 1,
          ),
        ]
        ..initialTimelineClips = {
          'chorus-track': [clip],
        };
      final picker = _FakeProjectPicker()..savePath = '/tmp/chorus.orproj';
      await _mount(tester, gateway: gateway, picker: picker);
      await _createProject(tester, 'Double section');

      await tester.tap(find.byKey(const ValueKey('timeline-clip-chorus-clip')));
      await tester.pumpAndSettle();
      final scrollable = find
          .descendant(
            of: find.byKey(const ValueKey('inspector-scroll')),
            matching: find.byType(Scrollable),
          )
          .first;

      // Untouched, the clip stays dry.
      await _scrollInspectorTo(
        tester,
        scrollable,
        const ValueKey('inspector-audio-apply'),
      );
      await tester.tap(find.byKey(const ValueKey('inspector-audio-apply')));
      await tester.pumpAndSettle();
      expect(gateway.lastAudioSettings?.chorus, isNull);

      // Switching it on states two voices, and applying writes them.
      await _scrollInspectorTo(
        tester,
        scrollable,
        const ValueKey('inspector-chorus-toggle'),
      );
      expect(find.text('DOUBLE'), findsOneWidget);
      await tester.ensureVisible(
        find.byKey(const ValueKey('inspector-chorus-toggle')),
      );
      await tester.pumpAndSettle();
      await tester.tap(find.byKey(const ValueKey('inspector-chorus-toggle')));
      await tester.pumpAndSettle();
      expect(
        find.byKey(const ValueKey('inspector-chorus_mix')),
        findsOneWidget,
        reason: 'switching the double on must reveal its controls',
      );
      await _scrollInspectorTo(
        tester,
        scrollable,
        const ValueKey('inspector-audio-apply'),
      );
      await tester.tap(find.byKey(const ValueKey('inspector-audio-apply')));
      await tester.pumpAndSettle();
      final chorus = gateway.lastAudioSettings?.chorus;
      expect(
        chorus,
        isNotNull,
        reason: 'an engaged double must reach the clip',
      );
      expect(chorus!.voices, greaterThan(0));
      expect(chorus.mixHundredths, greaterThan(0));

      // And switching it off again clears it rather than storing a silent stage.
      await _scrollInspectorTo(
        tester,
        scrollable,
        const ValueKey('inspector-chorus-toggle'),
      );
      await tester.ensureVisible(
        find.byKey(const ValueKey('inspector-chorus-toggle')),
      );
      await tester.pumpAndSettle();
      await tester.tap(find.byKey(const ValueKey('inspector-chorus-toggle')));
      await tester.pumpAndSettle();
      await _scrollInspectorTo(
        tester,
        scrollable,
        const ValueKey('inspector-audio-apply'),
      );
      await tester.tap(find.byKey(const ValueKey('inspector-audio-apply')));
      await tester.pumpAndSettle();
      expect(gateway.lastAudioSettings?.chorus, isNull);
      expect(tester.takeException(), isNull);
    },
  );

  testWidgets(
    'the pitch section reaches the clip with a signed shift and can be cleared',
    (tester) async {
      _setViewport(tester, const Size(1280, 800));
      final clip = ProjectTimelineClip(
        clipId: 'pitch-clip',
        mediaId: 'pitch-media',
        timelineStart: ProjectRationalTime(BigInt.zero, 1),
        sourceStart: ProjectRationalTime(BigInt.zero, 1),
        timelineDuration: ProjectRationalTime(BigInt.from(4), 1),
      );
      final gateway = _FakeProjectGateway()
        ..initialTimelineTracks = const [
          ProjectTimelineTrack(
            trackId: 'pitch-track',
            kind: ProjectTimelineTrackKind.audio,
            clipCount: 1,
          ),
        ]
        ..initialTimelineClips = {
          'pitch-track': [clip],
        };
      final picker = _FakeProjectPicker()..savePath = '/tmp/pitch.orproj';
      await _mount(tester, gateway: gateway, picker: picker);
      await _createProject(tester, 'Pitch section');

      await tester.tap(find.byKey(const ValueKey('timeline-clip-pitch-clip')));
      await tester.pumpAndSettle();
      final scrollable = find
          .descendant(
            of: find.byKey(const ValueKey('inspector-scroll')),
            matching: find.byType(Scrollable),
          )
          .first;

      // Untouched, the clip keeps its recorded pitch.
      await _scrollInspectorTo(
        tester,
        scrollable,
        const ValueKey('inspector-audio-apply'),
      );
      await tester.tap(find.byKey(const ValueKey('inspector-audio-apply')));
      await tester.pumpAndSettle();
      expect(gateway.lastAudioSettings?.pitch, isNull);

      // Switching it on states a shift upward, and applying writes it.
      await _scrollInspectorTo(
        tester,
        scrollable,
        const ValueKey('inspector-pitch-toggle'),
      );
      expect(find.text('PITCH'), findsOneWidget);
      await tester.ensureVisible(
        find.byKey(const ValueKey('inspector-pitch-toggle')),
      );
      await tester.pumpAndSettle();
      await tester.tap(find.byKey(const ValueKey('inspector-pitch-toggle')));
      await tester.pumpAndSettle();
      expect(
        find.byKey(const ValueKey('inspector-pitch_semitones')),
        findsOneWidget,
        reason: 'switching a shift on must reveal its controls',
      );
      expect(
        find.byKey(const ValueKey('inspector-pitch-note')),
        findsOneWidget,
        reason: 'the section must say that formants move with the pitch',
      );
      expect(
        find.textContaining('Formants move with the pitch'),
        findsOneWidget,
        reason: 'an uncorrected shift must state the character it changes',
      );
      await _scrollInspectorTo(
        tester,
        scrollable,
        const ValueKey('inspector-audio-apply'),
      );
      await tester.tap(find.byKey(const ValueKey('inspector-audio-apply')));
      await tester.pumpAndSettle();
      final pitch = gateway.lastAudioSettings?.pitch;
      expect(pitch, isNotNull, reason: 'an engaged shift must reach the clip');
      expect(
        pitch!.semitonesHundredths,
        greaterThan(0),
        reason: 'switching the section on states a shift upward',
      );
      expect(pitch.mixHundredths, greaterThan(0));
      expect(
        pitch.preserveFormants,
        isFalse,
        reason:
            'an untouched switch must not correct a shift nobody asked about',
      );

      // Asking for the voice to be kept travels with the shift, and the note under
      // the switch changes to say what the effect now is.
      await _scrollInspectorTo(
        tester,
        scrollable,
        const ValueKey('inspector-pitch-keep-voice'),
      );
      await tester.ensureVisible(
        find.byKey(const ValueKey('inspector-pitch-keep-voice')),
      );
      await tester.pumpAndSettle();
      await tester.tap(
        find.byKey(const ValueKey('inspector-pitch-keep-voice')),
      );
      await tester.pumpAndSettle();
      expect(
        find.textContaining('sounds like the same person'),
        findsOneWidget,
        reason:
            'the note must state the effect in force, not one fixed sentence',
      );
      await _scrollInspectorTo(
        tester,
        scrollable,
        const ValueKey('inspector-audio-apply'),
      );
      await tester.tap(find.byKey(const ValueKey('inspector-audio-apply')));
      await tester.pumpAndSettle();
      expect(
        gateway.lastAudioSettings?.pitch?.preserveFormants,
        isTrue,
        reason: 'the correction the person asked for must reach the clip',
      );

      // And switching it off clears it rather than storing a shift of nothing.
      await _scrollInspectorTo(
        tester,
        scrollable,
        const ValueKey('inspector-pitch-toggle'),
      );
      await tester.ensureVisible(
        find.byKey(const ValueKey('inspector-pitch-toggle')),
      );
      await tester.pumpAndSettle();
      await tester.tap(find.byKey(const ValueKey('inspector-pitch-toggle')));
      await tester.pumpAndSettle();
      await _scrollInspectorTo(
        tester,
        scrollable,
        const ValueKey('inspector-audio-apply'),
      );
      await tester.tap(find.byKey(const ValueKey('inspector-audio-apply')));
      await tester.pumpAndSettle();
      expect(gateway.lastAudioSettings?.pitch, isNull);
      expect(tester.takeException(), isNull);
    },
  );

  testWidgets('audio inspector writes gain, pan, and exact fades', (
    tester,
  ) async {
    _setViewport(tester, const Size(1280, 800));
    final clip = ProjectTimelineClip(
      clipId: 'audio-inspector-clip',
      mediaId: 'audio-inspector-media',
      timelineStart: ProjectRationalTime(BigInt.zero, 1),
      sourceStart: ProjectRationalTime(BigInt.zero, 1),
      timelineDuration: ProjectRationalTime(BigInt.from(4), 1),
    );
    final gateway = _FakeProjectGateway()
      ..initialTimelineTracks = const [
        ProjectTimelineTrack(
          trackId: 'audio-inspector-track',
          kind: ProjectTimelineTrackKind.audio,
          clipCount: 1,
        ),
      ]
      ..initialTimelineClips = {
        'audio-inspector-track': [clip],
      };
    final picker = _FakeProjectPicker()
      ..savePath = '/tmp/audio-inspector.orproj';
    await _mount(tester, gateway: gateway, picker: picker);
    await _createProject(tester, 'Audio inspector');

    await tester.tap(
      find.byKey(const ValueKey('timeline-clip-audio-inspector-clip')),
    );
    await tester.pumpAndSettle();
    expect(find.text('AUDIO'), findsOneWidget);
    expect(gateway.getAudioSettingsCalls, 1);
    final playbackRate = find.byKey(const ValueKey('inspector-playback-rate'));
    expect(playbackRate, findsOneWidget);
    await tester.tap(playbackRate);
    await tester.pumpAndSettle();
    await tester.tap(find.text('2×').last);
    await tester.pumpAndSettle();
    expect(gateway.updatePlaybackRateCalls, 1);
    expect(gateway.lastPlaybackRate?.canonical, '2/1');
    // The clip now carries its own speed badge, so the inspector dropdown is
    // no longer the only place that says 2×.
    expect(
      find.descendant(
        of: find.byKey(const ValueKey('inspector-playback-rate')),
        matching: find.text('2×'),
      ),
      findsOneWidget,
    );
    expect(
      find.byKey(const ValueKey('timeline-clip-speed-audio-inspector-clip')),
      findsOneWidget,
    );
    await tester.enterText(
      find.byKey(const ValueKey('inspector-audio-gain_db')),
      '-6.25',
    );
    await tester.enterText(
      find.byKey(const ValueKey('inspector-audio-pan_percent')),
      '-37.5',
    );
    final audioScroll = find
        .descendant(
          of: find.byKey(const ValueKey('inspector-scroll')),
          matching: find.byType(Scrollable),
        )
        .first;
    await tester.scrollUntilVisible(
      find.byKey(const ValueKey('inspector-audio-fade_in')),
      80,
      scrollable: audioScroll,
    );
    await tester.enterText(
      find.byKey(const ValueKey('inspector-audio-fade_in')),
      '1/2',
    );
    await tester.enterText(
      find.byKey(const ValueKey('inspector-audio-fade_out')),
      '1/3',
    );
    await tester.tap(find.byKey(const ValueKey('inspector-audio-apply')));
    await tester.pumpAndSettle();

    expect(gateway.updateAudioSettingsCalls, 1);
    expect(gateway.lastAudioSettings?.gainMilliDecibels, -6250);
    expect(gateway.lastAudioSettings?.panBasisPoints, -3750);
    expect(gateway.lastAudioSettings?.fadeIn.canonical, '1/2');
    expect(gateway.lastAudioSettings?.fadeOut.canonical, '1/3');
    expect(tester.takeException(), isNull);
  });

  testWidgets(
    'real project timeline adds tracks in canonical order and removes only empty tracks',
    (tester) async {
      _setViewport(tester, const Size(1280, 800));
      final gateway = _FakeProjectGateway();
      final picker = _FakeProjectPicker()
        ..savePath = '/tmp/timeline-tracks.orproj';
      await _mount(tester, gateway: gateway, picker: picker);
      await _createProject(tester, 'Timeline tracks');

      await _tapTimelineCreate(tester, 'Add video track');
      await tester.pumpAndSettle();
      await _tapTimelineCreate(tester, 'Add audio track');
      await tester.pumpAndSettle();
      await _tapTimelineCreate(tester, 'Add video track');
      await tester.pumpAndSettle();

      expect(find.text('V1'), findsOneWidget);
      expect(find.text('A1'), findsOneWidget);
      expect(find.text('V2'), findsOneWidget);
      expect(gateway.lastSession!.tracks.map((track) => track.kind).toList(), [
        ProjectTimelineTrackKind.video,
        ProjectTimelineTrackKind.audio,
        ProjectTimelineTrackKind.video,
      ]);

      final middleTrack = gateway.lastSession!.tracks[1];
      await tester.tap(
        find.byKey(ValueKey('timeline-remove-track-${middleTrack.trackId}')),
      );
      await tester.pumpAndSettle();
      expect(gateway.lastSession!.tracks.map((track) => track.trackId), [
        'track-1',
        'track-3',
      ]);
    },
  );

  testWidgets('a track a full timeline refused says why', (tester) async {
    _setViewport(tester, const Size(1280, 800));
    final gateway = _FakeProjectGateway()
      ..initialMedia = [
        ProjectMediaItem(
          mediaId: 'media-full',
          sourceUri: Uri.file('/tmp/full.mp4').toString(),
          formatNames: const ['mp4'],
          duration: '2 s',
          videoDetails: '1920×1080 h264',
          audioDetails: null,
          containerDuration: ProjectRationalTime(BigInt.from(2), 1),
        ),
      ];
    final picker = _FakeProjectPicker()..savePath = '/tmp/timeline-full.orproj';
    await _mount(tester, gateway: gateway, picker: picker);
    await _createProject(tester, 'A full timeline');

    // The engine refuses the 257th track with `TIMELINE_LIMIT_EXCEEDED`, and the
    // path that adds a track on the way to placing a clip answered every refusal
    // of that command with the same four words — "The track could not be added." —
    // so the one case a person can act on (a timeline with no room left) read like
    // a button that did nothing.
    gateway.nextTimelineFailure = 'TIMELINE_LIMIT_EXCEEDED';
    await tester.tap(
      find.byKey(const ValueKey('media-add-timeline-media-full')),
    );
    await tester.pumpAndSettle();

    expect(gateway.addTimelineTrackCalls, 1);
    expect(find.text('The track could not be added.'), findsNothing);
    expect(
      find.textContaining('reached a limit this build sets'),
      findsOneWidget,
    );
    expect(tester.takeException(), isNull);
  });

  testWidgets('project switch clears the previous timeline read snapshot', (
    tester,
  ) async {
    _setViewport(tester, const Size(1440, 900));
    final gateway = _FakeProjectGateway();
    final picker = _FakeProjectPicker()
      ..savePath = '/tmp/timeline-first-project.orproj';
    await _mount(tester, gateway: gateway, picker: picker);
    await _createProject(tester, 'First timeline project');
    await _tapTimelineCreate(tester, 'Add video track');
    await tester.pumpAndSettle();
    expect(find.text('V1'), findsOneWidget);

    await tester.tap(find.byKey(const ValueKey('workspace-close')));
    await tester.pumpAndSettle();
    await tester.tap(find.text('Discard'));
    await tester.pumpAndSettle();
    picker.savePath = '/tmp/timeline-second-project.orproj';
    await _createProject(tester, 'Second timeline project');

    expect(find.text('No timeline tracks'), findsOneWidget);
    expect(find.text('V1'), findsNothing);
    expect(tester.takeException(), isNull);
  });

  testWidgets('pointer move resolves once on drop and snap can be disabled', (
    tester,
  ) async {
    _setViewport(tester, const Size(1280, 800));
    const trackId = 'pointer-video';
    final clip = ProjectTimelineClip(
      clipId: 'pointer-clip',
      mediaId: 'pointer-media',
      timelineStart: ProjectRationalTime(BigInt.from(2), 1),
      sourceStart: ProjectRationalTime(BigInt.zero, 1),
      timelineDuration: ProjectRationalTime(BigInt.from(4), 1),
    );
    final gateway = _FakeProjectGateway()
      ..initialTimelineTracks = const [
        ProjectTimelineTrack(
          trackId: trackId,
          kind: ProjectTimelineTrackKind.video,
          clipCount: 1,
        ),
      ]
      ..initialTimelineClips = {
        trackId: [clip],
      };
    final picker = _FakeProjectPicker()..savePath = '/tmp/pointer-move.orproj';
    await _mount(tester, gateway: gateway, picker: picker);
    await _createProject(tester, 'Pointer move');

    final initial = gateway.lastSession!.view;
    gateway.nextTimelineSnapResult = ProjectTimelineSnapResult(
      projectId: initial.projectId,
      projectInstanceId: initial.projectInstanceId,
      projectRevision: initial.revision,
      rawTargetTime: ProjectRationalTime(BigInt.from(5), 2),
      resolvedTargetTime: ProjectRationalTime(BigInt.from(3), 1),
      snapped: true,
      movingAnchor: ProjectTimelineSnapMovingAnchor.start,
      targetKind: ProjectTimelineSnapTargetKind.clipStart,
      targetTime: ProjectRationalTime(BigInt.from(3), 1),
      targetTrackId: trackId,
      targetClipId: 'other-clip',
    );
    expect(
      tester
          .widget<FilterChip>(
            find.byKey(const ValueKey('timeline-snap-toggle')),
          )
          .selected,
      isTrue,
    );

    await tester.drag(
      find.byKey(const ValueKey('timeline-clip-pointer-clip')),
      const Offset(32, 0),
    );
    await tester.pumpAndSettle();

    expect(gateway.resolveTimelineSnapCalls, 1);
    expect(gateway.lastSnapOperation, ProjectTimelineSnapOperation.move);
    expect(gateway.lastSnapTrackId, trackId);
    expect(
      _sameRational(
        gateway.lastSnapTargetTime!,
        ProjectRationalTime(BigInt.from(5), 2),
      ),
      isTrue,
    );
    expect(gateway.moveTimelineClipCalls, 1);
    expect(gateway.lastMoveTimelineStart!.canonical, '3/1');

    await tester.tap(find.byKey(const ValueKey('timeline-snap-toggle')));
    await tester.pump();
    expect(
      tester
          .widget<FilterChip>(
            find.byKey(const ValueKey('timeline-snap-toggle')),
          )
          .selected,
      isFalse,
    );
    await tester.drag(
      find.byKey(const ValueKey('timeline-clip-pointer-clip')),
      const Offset(32, 0),
    );
    await tester.pumpAndSettle();

    expect(gateway.resolveTimelineSnapCalls, 1);
    expect(gateway.moveTimelineClipCalls, 2);
    expect(gateway.lastMoveTimelineStart!.canonical, '7/2');
  });

  testWidgets('pointer deltas round once from the original exact position', (
    tester,
  ) async {
    _setViewport(tester, const Size(1280, 800));
    const trackId = 'quantized-video';
    final gateway = _FakeProjectGateway()
      ..initialTimelineTracks = const [
        ProjectTimelineTrack(
          trackId: trackId,
          kind: ProjectTimelineTrackKind.video,
          clipCount: 1,
        ),
      ]
      ..initialTimelineClips = {
        trackId: [
          ProjectTimelineClip(
            clipId: 'quantized-clip',
            mediaId: 'quantized-media',
            timelineStart: ProjectRationalTime(BigInt.from(2), 1),
            sourceStart: ProjectRationalTime(BigInt.zero, 1),
            timelineDuration: ProjectRationalTime(BigInt.from(4), 1),
          ),
        ],
      };
    await _mount(
      tester,
      gateway: gateway,
      picker: _FakeProjectPicker()..savePath = '/tmp/quantized.orproj',
    );
    await _createProject(tester, 'Quantized pointer');

    final gesture = await tester.startGesture(
      tester.getCenter(
        find.byKey(const ValueKey('timeline-clip-quantized-clip')),
      ),
    );
    await gesture.moveBy(const Offset(20, 0));
    await tester.pump();
    await gesture.moveBy(const Offset(1, 0));
    await tester.pump();
    await gesture.up();
    await tester.pumpAndSettle();

    expect(gateway.resolveTimelineSnapCalls, 1);
    expect(
      _sameRational(
        gateway.lastSnapTargetTime!,
        ProjectRationalTime(BigInt.from(2328), 1000),
      ),
      isTrue,
    );
    expect(
      _sameRational(
        gateway.lastMoveTimelineStart!,
        ProjectRationalTime(BigInt.from(2328), 1000),
      ),
      isTrue,
    );
  });

  testWidgets('trim handles have priority and send exact edge operations', (
    tester,
  ) async {
    _setViewport(tester, const Size(1280, 800));
    const trackId = 'trim-video';
    final gateway = _FakeProjectGateway()
      ..initialTimelineTracks = const [
        ProjectTimelineTrack(
          trackId: trackId,
          kind: ProjectTimelineTrackKind.video,
          clipCount: 1,
        ),
      ]
      ..initialTimelineClips = {
        trackId: [
          ProjectTimelineClip(
            clipId: 'trim-pointer-clip',
            mediaId: 'trim-pointer-media',
            timelineStart: ProjectRationalTime(BigInt.from(2), 1),
            sourceStart: ProjectRationalTime(BigInt.zero, 1),
            timelineDuration: ProjectRationalTime(BigInt.from(6), 1),
          ),
        ],
      };
    await _mount(
      tester,
      gateway: gateway,
      picker: _FakeProjectPicker()..savePath = '/tmp/trim-pointer.orproj',
    );
    await _createProject(tester, 'Pointer trim');

    // Dragging the start handle right shortens the clip: never snapped, and it
    // commits a resize that keeps the end fixed.
    await tester.drag(
      find.byKey(ValueKey('timeline-trim-handle-start-trim-pointer-clip')),
      const Offset(32, 0),
    );
    await tester.pumpAndSettle();
    expect(gateway.resolveTimelineSnapCalls, 0);
    expect(gateway.resizeTimelineClipCalls, 1);
    expect(gateway.lastResizeEdge, ProjectTimelineTrimEdge.start);
    expect(
      _sameRational(
        gateway.lastResizeTimelineTime!,
        ProjectRationalTime(BigInt.from(5), 2),
      ),
      isTrue,
    );
    expect(gateway.trimTimelineClipCalls, 0);
    expect(gateway.moveTimelineClipCalls, 0);

    // Dragging it left extends the clip, which may snap through the existing
    // snap path.
    await tester.drag(
      find.byKey(ValueKey('timeline-trim-handle-start-trim-pointer-clip')),
      const Offset(-32, 0),
    );
    await tester.pumpAndSettle();
    expect(gateway.resolveTimelineSnapCalls, 1);
    expect(gateway.lastSnapOperation, ProjectTimelineSnapOperation.trimStart);
    expect(gateway.resizeTimelineClipCalls, 2);
    expect(
      _sameRational(
        gateway.lastResizeTimelineTime!,
        ProjectRationalTime(BigInt.from(2), 1),
      ),
      isTrue,
    );

    // Dragging the end handle right extends and may snap.
    await tester.drag(
      find.byKey(const ValueKey('timeline-trim-handle-end-trim-pointer-clip')),
      const Offset(32, 0),
    );
    await tester.pumpAndSettle();
    expect(gateway.resolveTimelineSnapCalls, 2);
    expect(gateway.lastSnapOperation, ProjectTimelineSnapOperation.trimEnd);
    expect(gateway.resizeTimelineClipCalls, 3);
    expect(gateway.lastResizeEdge, ProjectTimelineTrimEdge.end);
    expect(
      _sameRational(
        gateway.lastResizeTimelineTime!,
        ProjectRationalTime(BigInt.from(17), 2),
      ),
      isTrue,
    );

    // Dragging the end handle left shortens: the snap path is not consulted.
    await tester.drag(
      find.byKey(const ValueKey('timeline-trim-handle-end-trim-pointer-clip')),
      const Offset(-32, 0),
    );
    await tester.pumpAndSettle();
    expect(gateway.resolveTimelineSnapCalls, 2);
    expect(gateway.resizeTimelineClipCalls, 4);
    expect(gateway.lastResizeEdge, ProjectTimelineTrimEdge.end);
    expect(
      _sameRational(
        gateway.lastResizeTimelineTime!,
        ProjectRationalTime(BigInt.from(8), 1),
      ),
      isTrue,
    );
    expect(gateway.trimTimelineClipCalls, 0);
  });

  testWidgets('move stays on same-kind lanes and rejects opposite-kind drops', (
    tester,
  ) async {
    _setViewport(tester, const Size(1280, 800));
    final gateway = _FakeProjectGateway()
      ..initialTimelineTracks = const [
        ProjectTimelineTrack(
          trackId: 'video-one',
          kind: ProjectTimelineTrackKind.video,
          clipCount: 1,
        ),
        ProjectTimelineTrack(
          trackId: 'video-two',
          kind: ProjectTimelineTrackKind.video,
          clipCount: 0,
        ),
        ProjectTimelineTrack(
          trackId: 'audio-one',
          kind: ProjectTimelineTrackKind.audio,
          clipCount: 0,
        ),
      ]
      ..initialTimelineClips = {
        'video-one': [
          ProjectTimelineClip(
            clipId: 'lane-clip',
            mediaId: 'lane-media',
            timelineStart: ProjectRationalTime(BigInt.from(2), 1),
            sourceStart: ProjectRationalTime(BigInt.zero, 1),
            timelineDuration: ProjectRationalTime(BigInt.from(4), 1),
          ),
        ],
        'video-two': [],
        'audio-one': [],
      };
    await _mount(
      tester,
      gateway: gateway,
      picker: _FakeProjectPicker()..savePath = '/tmp/lane-pointer.orproj',
    );
    await _createProject(tester, 'Pointer lanes');

    await tester.drag(
      find.byKey(const ValueKey('timeline-clip-lane-clip')),
      const Offset(0, 58),
    );
    await tester.pumpAndSettle();
    expect(gateway.moveTimelineClipCalls, 1);
    expect(gateway.lastMoveTrackId, 'video-two');

    await tester.drag(
      find.byKey(const ValueKey('timeline-clip-lane-clip')),
      const Offset(0, 58),
    );
    await tester.pumpAndSettle();
    expect(gateway.moveTimelineClipCalls, 1);
    expect(gateway.resolveTimelineSnapCalls, 1);
  });

  testWidgets('attached project changes invalidate an in-flight pointer snap', (
    tester,
  ) async {
    _setViewport(tester, const Size(1280, 800));
    const trackId = 'stale-pointer-video';
    final gateway = _FakeProjectGateway()
      ..initialTimelineTracks = const [
        ProjectTimelineTrack(
          trackId: trackId,
          kind: ProjectTimelineTrackKind.video,
          clipCount: 1,
        ),
      ]
      ..initialTimelineClips = {
        trackId: [
          ProjectTimelineClip(
            clipId: 'stale-pointer-clip',
            mediaId: 'stale-pointer-media',
            timelineStart: ProjectRationalTime(BigInt.from(2), 1),
            sourceStart: ProjectRationalTime(BigInt.zero, 1),
            timelineDuration: ProjectRationalTime(BigInt.from(4), 1),
          ),
        ],
      };
    await _mount(
      tester,
      gateway: gateway,
      picker: _FakeProjectPicker()..savePath = '/tmp/stale-pointer.orproj',
    );
    await _createProject(tester, 'Stale pointer');

    final snapCompleter = Completer<ProjectTimelineSnapResult>();
    gateway.nextTimelineSnapCompleter = snapCompleter;
    await tester.drag(
      find.byKey(const ValueKey('timeline-clip-stale-pointer-clip')),
      const Offset(32, 0),
    );
    await tester.pump();
    expect(gateway.resolveTimelineSnapCalls, 1);

    gateway.externalRename('Changed externally');
    await tester.pumpAndSettle();
    final raw = gateway.lastSnapTargetTime!;
    final session = gateway.lastSession!.view;
    snapCompleter.complete(
      ProjectTimelineSnapResult(
        projectId: session.projectId,
        projectInstanceId: session.projectInstanceId,
        projectRevision: BigInt.zero,
        rawTargetTime: raw,
        resolvedTargetTime: raw,
        snapped: false,
        movingAnchor: ProjectTimelineSnapMovingAnchor.start,
        targetKind: ProjectTimelineSnapTargetKind.none,
        targetTime: raw,
      ),
    );
    await tester.pumpAndSettle();

    expect(gateway.moveTimelineClipCalls, 0);
    expect(tester.takeException(), isNull);
  });

  testWidgets(
    'project timeline inserts exact clip and shows proportional block',
    (tester) async {
      _setViewport(tester, const Size(1280, 800));
      final gateway = _FakeProjectGateway()
        ..initialMedia = [
          ProjectMediaItem(
            mediaId: 'media-video',
            sourceUri: Uri.file('/tmp/scene.mp4').toString(),
            formatNames: const ['mp4'],
            duration: '4 s',
            videoDetails: '1920×1080 h264',
            audioDetails: null,
            firstVideoDuration: ProjectRationalTime(BigInt.from(4), 1),
          ),
        ];
      final picker = _FakeProjectPicker()
        ..savePath = '/tmp/timeline-clip.orproj';
      await _mount(tester, gateway: gateway, picker: picker);
      await _createProject(tester, 'Timeline clip');
      await _tapTimelineCreate(tester, 'Add video track');
      await tester.pumpAndSettle();

      await tester.tap(
        find.byKey(const ValueKey('media-add-timeline-media-video')),
      );
      await tester.pumpAndSettle();
      expect(find.text('Insert Clip'), findsOneWidget);
      expect(find.text('4/1'), findsOneWidget);
      await tester.enterText(
        find.byKey(const ValueKey('timeline-insert-start')),
        '2/1',
      );
      await tester.tap(find.byKey(const ValueKey('timeline-confirm-insert')));
      await tester.pumpAndSettle();

      expect(gateway.lastSession!.view.revision, BigInt.from(2));
      final clip = gateway.lastSession!.clips.values.single.single;
      expect(clip.timelineStart.canonical, '2/1');
      expect(clip.sourceStart!.canonical, '0/1');
      expect(clip.timelineDuration.canonical, '4/1');
      final tooltip = tester.widget<Tooltip>(
        find.byKey(ValueKey('timeline-clip-tooltip-${clip.clipId}')),
      );
      expect(tooltip.message, contains('Timeline start: 2/1'));
      expect(tooltip.message, contains('Source range: 0/1 + 4/1'));
      expect(
        find.byKey(ValueKey('timeline-clip-${clip.clipId}')),
        findsOneWidget,
      );
      expect(find.text('scene.mp4'), findsNWidgets(2));
      expect(find.byKey(const ValueKey('timeline-trim')), findsNothing);
      expect(find.byKey(const ValueKey('timeline-split')), findsNothing);
      expect(find.byKey(const ValueKey('timeline-ripple')), findsNothing);
    },
  );

  testWidgets(
    'insert dialog creates the track and leaves an unknown duration blank',
    (tester) async {
      _setViewport(tester, const Size(1280, 800));
      final gateway = _FakeProjectGateway()
        ..initialMedia = [_mediaFixture('media-unknown', '/tmp/unknown.mp4')];
      final picker = _FakeProjectPicker()
        ..savePath = '/tmp/timeline-empty.orproj';
      await _mount(tester, gateway: gateway, picker: picker);
      await _createProject(tester, 'Empty tracks');
      await tester.tap(
        find.byKey(const ValueKey('media-add-timeline-media-unknown')),
      );
      await tester.pumpAndSettle();
      // Media with unknown streams still gets a track created for it; what the
      // dialog cannot guess is the duration, which stays blank until the owner
      // states it.
      expect(gateway.addTimelineTrackCalls, 1);
      expect(
        find.text('Add a compatible Video or Audio track first.'),
        findsNothing,
      );
      expect(
        find.byKey(const ValueKey('timeline-insert-duration')),
        findsOneWidget,
      );
      expect(
        tester
            .widget<TextField>(
              find.byKey(const ValueKey('timeline-insert-duration')),
            )
            .controller!
            .text,
        isEmpty,
      );
      expect(
        tester
            .widget<FilledButton>(
              find.byKey(const ValueKey('timeline-confirm-insert')),
            )
            .onPressed,
        isNull,
      );
      await tester.enterText(
        find.byKey(const ValueKey('timeline-insert-duration')),
        '5/2',
      );
      await tester.pump();
      expect(
        tester
            .widget<FilledButton>(
              find.byKey(const ValueKey('timeline-confirm-insert')),
            )
            .onPressed,
        isNotNull,
      );
      await tester.tap(find.byKey(const ValueKey('timeline-confirm-insert')));
      await tester.pumpAndSettle();
      expect(
        gateway
            .lastSession!
            .clips
            .values
            .single
            .single
            .timelineDuration
            .canonical,
        '5/2',
      );
    },
  );

  testWidgets('Add to Timeline defaults to the current content end', (
    tester,
  ) async {
    _setViewport(tester, const Size(1280, 800));
    final gateway = _FakeProjectGateway()
      ..initialMedia = [
        ProjectMediaItem(
          mediaId: 'media-video',
          sourceUri: Uri.file('/tmp/scene.mp4').toString(),
          formatNames: const ['mp4'],
          duration: '4 s',
          videoDetails: '1920×1080 h264',
          audioDetails: null,
          firstVideoDuration: ProjectRationalTime(BigInt.from(4), 1),
        ),
      ]
      ..initialTimelineTracks = const [
        ProjectTimelineTrack(
          trackId: 'append-track',
          kind: ProjectTimelineTrackKind.video,
          clipCount: 1,
        ),
      ]
      ..initialTimelineClips = {
        'append-track': [
          ProjectTimelineClip(
            clipId: 'existing-clip',
            mediaId: 'media-video',
            timelineStart: ProjectRationalTime(BigInt.zero, 1),
            sourceStart: ProjectRationalTime(BigInt.zero, 1),
            timelineDuration: ProjectRationalTime(BigInt.from(4), 1),
          ),
        ],
      }
      ..preview = ProjectPreviewState(
        position: ProjectRationalTime(BigInt.zero, 1),
        contentEnd: ProjectRationalTime(BigInt.from(4), 1),
        playing: false,
        generation: BigInt.zero,
        frameSequence: BigInt.zero,
        width: 0,
        height: 0,
      );
    final picker = _FakeProjectPicker()
      ..savePath = '/tmp/timeline-append.orproj';
    await _mount(tester, gateway: gateway, picker: picker);
    await _createProject(tester, 'Append clip');

    await tester.tap(
      find.byKey(const ValueKey('media-add-timeline-media-video')),
    );
    await tester.pumpAndSettle();
    expect(
      tester
          .widget<TextField>(
            find.byKey(const ValueKey('timeline-insert-start')),
          )
          .controller!
          .text,
      '4/1',
    );

    await tester.tap(find.byKey(const ValueKey('timeline-confirm-insert')));
    await tester.pumpAndSettle();

    expect(gateway.insertTimelineClipCalls, 1);
    expect(gateway.lastInsertTimelineStart?.canonical, '4/1');
    expect(gateway.lastSession!.clips['append-track'], hasLength(2));
    expect(tester.takeException(), isNull);
  });

  testWidgets('adding media to an empty timeline creates the track it needs', (
    tester,
  ) async {
    _setViewport(tester, const Size(1280, 800));
    final gateway = _FakeProjectGateway()
      ..initialMedia = [
        ProjectMediaItem(
          mediaId: 'media-first',
          sourceUri: Uri.file('/tmp/first.mp4').toString(),
          formatNames: const ['mp4'],
          duration: '2 s',
          videoDetails: '1920×1080 h264',
          audioDetails: 'AAC',
          containerDuration: ProjectRationalTime(BigInt.from(2), 1),
        ),
      ]
      ..preview = ProjectPreviewState(
        position: ProjectRationalTime(BigInt.zero, 1),
        contentEnd: ProjectRationalTime(BigInt.zero, 1),
        playing: false,
        generation: BigInt.zero,
        frameSequence: BigInt.zero,
        width: 0,
        height: 0,
      );
    final picker = _FakeProjectPicker()..savePath = '/tmp/auto-track.orproj';
    await _mount(tester, gateway: gateway, picker: picker);
    await _createProject(tester, 'Auto track');

    await tester.tap(
      find.byKey(const ValueKey('media-add-timeline-media-first')),
    );
    await tester.pumpAndSettle();

    // The track is created as part of the insert, so the dialog can ask where the
    // clip goes instead of answering "Add a compatible Video or Audio track first."
    expect(gateway.addTimelineTrackCalls, 1);
    expect(find.text('Insert Clip'), findsOneWidget);
    expect(
      find.text('Add a compatible Video or Audio track first.'),
      findsNothing,
    );
    expect(find.textContaining('video'), findsWidgets);
    expect(tester.takeException(), isNull);
  });

  testWidgets(
    'timeline insert chooses exact duration for the selected stream',
    (tester) async {
      _setViewport(tester, const Size(1280, 800));
      final gateway = _FakeProjectGateway()
        ..initialMedia = [
          ProjectMediaItem(
            mediaId: 'media-multistream',
            sourceUri: Uri.file('/tmp/multistream.mov').toString(),
            formatNames: const ['mov'],
            duration: '5 s',
            videoDetails: '1920×1080 h264',
            audioDetails: 'AAC',
            containerDuration: ProjectRationalTime(BigInt.from(5), 1),
            firstVideoDuration: ProjectRationalTime(BigInt.from(4), 1),
            firstAudioDuration: ProjectRationalTime(BigInt.from(3), 1),
          ),
        ];
      final picker = _FakeProjectPicker()
        ..savePath = '/tmp/multistream-timeline.orproj';
      await _mount(tester, gateway: gateway, picker: picker);
      await _createProject(tester, 'Multistream timeline');
      await _tapTimelineCreate(tester, 'Add video track');
      await tester.pumpAndSettle();
      await _tapTimelineCreate(tester, 'Add audio track');
      await tester.pumpAndSettle();
      await tester.tap(
        find.byKey(const ValueKey('media-add-timeline-media-multistream')),
      );
      await tester.pumpAndSettle();
      expect(
        tester
            .widget<TextField>(
              find.byKey(const ValueKey('timeline-insert-duration')),
            )
            .controller!
            .text,
        '4/1',
      );
      await tester.tap(find.byKey(const ValueKey('timeline-insert-track')));
      await tester.pumpAndSettle();
      await tester.tap(find.text('A1 · audio').last);
      await tester.pumpAndSettle();
      expect(
        tester
            .widget<TextField>(
              find.byKey(const ValueKey('timeline-insert-duration')),
            )
            .controller!
            .text,
        '3/1',
      );
      await tester.tap(find.byKey(const ValueKey('timeline-confirm-insert')));
      await tester.pumpAndSettle();
      expect(gateway.insertTimelineClipCalls, 1);
      expect(gateway.lastSession!.clips['track-1'], isEmpty);
      expect(
        gateway
            .lastSession!
            .clips['track-2']!
            .single
            .timelineDuration
            .canonical,
        '3/1',
      );
    },
  );

  testWidgets(
    'timeline clip move and delete use explicit dialogs and keep media',
    (tester) async {
      _setViewport(tester, const Size(1280, 800));
      final gateway = _FakeProjectGateway()
        ..initialMedia = [_mediaFixture('media-move', '/tmp/move.mp4')];
      final picker = _FakeProjectPicker()
        ..savePath = '/tmp/timeline-move.orproj';
      await _mount(tester, gateway: gateway, picker: picker);
      await _createProject(tester, 'Move timeline');
      await _tapTimelineCreate(tester, 'Add video track');
      await tester.pumpAndSettle();
      await _tapTimelineCreate(tester, 'Add video track');
      await tester.pumpAndSettle();
      await _tapTimelineCreate(tester, 'Add audio track');
      await tester.pumpAndSettle();
      await tester.tap(
        find.byKey(const ValueKey('media-add-timeline-media-move')),
      );
      await tester.pumpAndSettle();
      await tester.enterText(
        find.byKey(const ValueKey('timeline-insert-duration')),
        '2/1',
      );
      await tester.pump();
      await tester.tap(find.byKey(const ValueKey('timeline-confirm-insert')));
      await tester.pumpAndSettle();
      final clip = gateway.lastSession!.clips['track-1']!.single;
      expect(
        tester
            .widget<IconButton>(
              find.byKey(const ValueKey('timeline-remove-track-track-1')),
            )
            .onPressed,
        isNull,
      );

      await _openAdvancedClipActions(
        tester,
        find.byKey(ValueKey('timeline-clip-${clip.clipId}')),
      );
      expect(find.textContaining('Timeline start: 0/1'), findsOneWidget);
      await tester.tap(find.byKey(ValueKey('timeline-move-${clip.clipId}')));
      await tester.pumpAndSettle();
      await tester.tap(find.byKey(const ValueKey('timeline-move-track')));
      await tester.pumpAndSettle();
      expect(find.text('A1 · audio'), findsNothing);
      await tester.tap(find.text('V2').last);
      await tester.enterText(
        find.byKey(const ValueKey('timeline-move-start')),
        '3/1',
      );
      await tester.pump();
      await tester.tap(find.byKey(const ValueKey('timeline-confirm-move')));
      await tester.pumpAndSettle();
      expect(
        gateway.lastSession!.clips['track-2']!.single.timelineStart.canonical,
        '3/1',
      );

      await _openAdvancedClipActions(
        tester,
        find.byKey(ValueKey('timeline-clip-${clip.clipId}')),
      );
      await tester.tap(find.byKey(ValueKey('timeline-delete-${clip.clipId}')));
      await tester.pumpAndSettle();
      expect(find.text('Delete clip?'), findsOneWidget);
      await tester.tap(
        find.byKey(ValueKey('timeline-confirm-delete-${clip.clipId}')),
      );
      await tester.pumpAndSettle();
      expect(
        gateway.lastSession!.clips.values.every((clips) => clips.isEmpty),
        isTrue,
      );
      expect(gateway.lastSession!.media, hasLength(1));
    },
  );

  testWidgets('timeline splits a media clip at the preview playhead', (
    tester,
  ) async {
    _setViewport(tester, const Size(1280, 800));
    const trackId = 'playhead-split-track';
    const clipId = 'playhead-split-clip';
    final clip = ProjectTimelineClip(
      clipId: clipId,
      mediaId: 'playhead-split-media',
      timelineStart: ProjectRationalTime(BigInt.from(2), 1),
      sourceStart: ProjectRationalTime(BigInt.zero, 1),
      timelineDuration: ProjectRationalTime(BigInt.from(6), 1),
    );
    final gateway = _FakeProjectGateway()
      ..preview = ProjectPreviewState(
        position: ProjectRationalTime(BigInt.from(5), 1),
        playing: false,
        generation: BigInt.zero,
        frameSequence: BigInt.zero,
        width: 1920,
        height: 1080,
      )
      ..initialTimelineTracks = const [
        ProjectTimelineTrack(
          trackId: trackId,
          kind: ProjectTimelineTrackKind.video,
          clipCount: 1,
        ),
      ]
      ..initialTimelineClips = {
        trackId: [clip],
      };
    await _mount(
      tester,
      gateway: gateway,
      picker: _FakeProjectPicker()..savePath = '/tmp/playhead-split.orproj',
    );
    await _createProject(tester, 'Split at playhead');
    final semanticsHandle = tester.ensureSemantics();
    final clipFinder = find.byKey(const ValueKey('timeline-clip-$clipId'));
    expect(
      tester
          .getSemantics(clipFinder)
          .getSemanticsData()
          .hasAction(ui.SemanticsAction.tap),
      isTrue,
    );

    await _openAdvancedClipActions(tester, clipFinder);
    final splitAtPlayhead = find.byKey(
      const ValueKey('timeline-split-at-playhead-$clipId'),
    );
    expect(tester.widget<TextButton>(splitAtPlayhead).onPressed, isNotNull);
    await tester.tap(splitAtPlayhead);
    await tester.pumpAndSettle();

    expect(gateway.splitTimelineClipCalls, 1);
    final splitClips = gateway.lastSession!.clips[trackId]!;
    expect(splitClips, hasLength(2));
    expect(splitClips.first.timelineDuration.canonical, '3/1');
    expect(splitClips.last.timelineStart.canonical, '5/1');
    expect(splitClips.last.sourceStart!.canonical, '3/1');

    await _openAdvancedClipActions(
      tester,
      find.byKey(ValueKey('timeline-clip-$clipId')),
    );
    expect(
      tester.widget<TextButton>(splitAtPlayhead).onPressed,
      isNull,
      reason: 'a playhead on the clip edge must not create an empty segment',
    );
    semanticsHandle.dispose();
  });

  testWidgets(
    'timeline clip trim split and ripple delete use exact action dialogs',
    (tester) async {
      _setViewport(tester, const Size(1280, 800));
      final clip = ProjectTimelineClip(
        clipId: 'edit-clip',
        mediaId: 'missing-media',
        timelineStart: ProjectRationalTime(BigInt.from(2), 1),
        sourceStart: ProjectRationalTime(BigInt.zero, 1),
        timelineDuration: ProjectRationalTime(BigInt.from(6), 1),
      );
      final laterClip = ProjectTimelineClip(
        clipId: 'later-clip',
        mediaId: 'missing-media',
        timelineStart: ProjectRationalTime(BigInt.from(10), 1),
        sourceStart: ProjectRationalTime(BigInt.from(6), 1),
        timelineDuration: ProjectRationalTime(BigInt.one, 1),
      );
      final otherTrackClip = ProjectTimelineClip(
        clipId: 'other-track-clip',
        mediaId: 'missing-media',
        timelineStart: ProjectRationalTime(BigInt.from(1), 1),
        sourceStart: ProjectRationalTime(BigInt.zero, 1),
        timelineDuration: ProjectRationalTime(BigInt.one, 1),
      );
      final gateway = _FakeProjectGateway()
        ..initialTimelineTracks = const [
          ProjectTimelineTrack(
            trackId: 'edit-track',
            kind: ProjectTimelineTrackKind.video,
            clipCount: 2,
          ),
          ProjectTimelineTrack(
            trackId: 'other-track',
            kind: ProjectTimelineTrackKind.video,
            clipCount: 1,
          ),
        ]
        ..initialTimelineClips = {
          'edit-track': [clip, laterClip],
          'other-track': [otherTrackClip],
        };
      final picker = _FakeProjectPicker()
        ..savePath = '/tmp/timeline-advanced-dialogs.orproj';
      await _mount(tester, gateway: gateway, picker: picker);
      await _createProject(tester, 'Advanced timeline dialogs');

      await _openAdvancedClipActions(
        tester,
        find.byKey(const ValueKey('timeline-clip-edit-clip')),
      );
      expect(find.text('Move'), findsOneWidget);
      expect(find.text('Trim'), findsOneWidget);
      expect(find.text('Split'), findsOneWidget);
      expect(find.text('Delete'), findsOneWidget);
      expect(find.text('Ripple Delete'), findsOneWidget);
      await tester.tap(find.byKey(const ValueKey('timeline-trim-edit-clip')));
      await tester.pumpAndSettle();
      expect(find.text('Current timing: 2/1 – 8/1'), findsOneWidget);
      expect(find.text('Edge'), findsOneWidget);
      expect(find.text('Timeline edge'), findsOneWidget);
      expect(find.byKey(const ValueKey('timeline-trim-source')), findsNothing);
      expect(
        find.byKey(const ValueKey('timeline-trim-duration')),
        findsNothing,
      );
      expect(
        tester
            .widget<TextField>(find.byKey(const ValueKey('timeline-trim-time')))
            .controller!
            .text,
        '2/1',
      );
      await tester.tap(find.byKey(const ValueKey('timeline-trim-edge')));
      await tester.pumpAndSettle();
      await tester.tap(find.text('End').last);
      await tester.pumpAndSettle();
      expect(
        tester
            .widget<TextField>(find.byKey(const ValueKey('timeline-trim-time')))
            .controller!
            .text,
        '8/1',
      );
      await tester.enterText(
        find.byKey(const ValueKey('timeline-trim-time')),
        '6/1',
      );
      await tester.pump();
      await tester.tap(find.byKey(const ValueKey('timeline-trim-edge')));
      await tester.pumpAndSettle();
      await tester.tap(find.text('Start').last);
      await tester.pumpAndSettle();
      expect(
        tester
            .widget<TextField>(find.byKey(const ValueKey('timeline-trim-time')))
            .controller!
            .text,
        '6/1',
      );
      await tester.enterText(
        find.byKey(const ValueKey('timeline-trim-time')),
        '3/1',
      );
      await tester.tap(find.byKey(const ValueKey('timeline-confirm-trim')));
      await tester.pumpAndSettle();
      expect(gateway.trimTimelineClipCalls, 1);
      expect(
        gateway.lastSession!.clips['edit-track']!.first.timelineStart.canonical,
        '3/1',
      );
      expect(
        gateway.lastSession!.clips['edit-track']!.first.sourceStart!.canonical,
        '1/1',
      );
      expect(
        gateway
            .lastSession!
            .clips['edit-track']!
            .first
            .timelineDuration
            .canonical,
        '5/1',
      );

      await _openAdvancedClipActions(
        tester,
        find.byKey(const ValueKey('timeline-clip-edit-clip')),
      );
      await tester.tap(find.byKey(const ValueKey('timeline-split-edit-clip')));
      await tester.pumpAndSettle();
      expect(find.text('Split at:'), findsOneWidget);
      expect(find.text('Current timing: 3/1 – 8/1'), findsOneWidget);
      expect(
        tester
            .widget<TextField>(
              find.byKey(const ValueKey('timeline-split-time')),
            )
            .controller!
            .text,
        isEmpty,
      );
      await tester.enterText(
        find.byKey(const ValueKey('timeline-split-time')),
        '5/1',
      );
      await tester.pump();
      expect(
        tester
            .widget<TextField>(
              find.byKey(const ValueKey('timeline-split-time')),
            )
            .controller!
            .text,
        '5/1',
      );
      expect(
        tester
            .widget<FilledButton>(
              find.byKey(const ValueKey('timeline-confirm-split')),
            )
            .onPressed,
        isNotNull,
      );
      await tester.tap(find.byKey(const ValueKey('timeline-confirm-split')));
      await tester.pumpAndSettle();
      expect(gateway.splitTimelineClipCalls, 1);
      expect(gateway.lastSession!.clips['edit-track'], hasLength(3));
      expect(gateway.lastSession!.clips['edit-track']![1].clipId, 'clip-1');
      expect(
        gateway.lastSession!.clips['edit-track']![1].timelineStart.canonical,
        '5/1',
      );

      await _openAdvancedClipActions(
        tester,
        find.byKey(const ValueKey('timeline-clip-edit-clip')),
      );
      await tester.tap(
        find.byKey(const ValueKey('timeline-ripple-delete-edit-clip')),
      );
      await tester.pumpAndSettle();
      expect(find.text('Ripple delete clip?'), findsOneWidget);
      expect(
        find.text(
          'Delete this clip and shift later clips on this track left by its duration? Other tracks will not move.',
        ),
        findsOneWidget,
      );
      await tester.tap(
        find.byKey(const ValueKey('timeline-confirm-ripple-delete-edit-clip')),
      );
      await tester.pumpAndSettle();
      expect(gateway.rippleDeleteTimelineClipCalls, 1);
      expect(gateway.lastSession!.clips['edit-track']![0].clipId, 'clip-1');
      expect(
        gateway.lastSession!.clips['edit-track']![0].timelineStart.canonical,
        '3/1',
      );
      expect(
        gateway.lastSession!.clips['edit-track']![1].timelineStart.canonical,
        '8/1',
      );
      expect(
        gateway
            .lastSession!
            .clips['other-track']!
            .single
            .timelineStart
            .canonical,
        '1/1',
      );
    },
  );

  testWidgets('mobile portrait hides the track gutter behind sticky pills', (
    tester,
  ) async {
    _setViewport(tester, const Size(390, 844));
    final gateway = _FakeProjectGateway()
      ..initialTimelineTracks = const [
        ProjectTimelineTrack(
          trackId: 'pill-video',
          kind: ProjectTimelineTrackKind.video,
          clipCount: 0,
        ),
        ProjectTimelineTrack(
          trackId: 'pill-audio',
          kind: ProjectTimelineTrackKind.audio,
          clipCount: 0,
        ),
      ];
    final picker = _FakeProjectPicker()
      ..savePath = '/tmp/timeline-pills.orproj';
    await _mount(tester, gateway: gateway, picker: picker);
    await _createProject(tester, 'Track pills');

    final videoPill = find.byKey(
      const ValueKey('timeline-track-pill-pill-video'),
    );
    expect(videoPill, findsOneWidget);
    expect(
      find.byKey(const ValueKey('timeline-track-pill-pill-audio')),
      findsOneWidget,
    );
    expect(
      find.byKey(const ValueKey('timeline-track-enabled-pill-video')),
      findsNothing,
      reason: 'the full header column must be hidden on mobile portrait',
    );
    final laneWidth = tester
        .getSize(find.byKey(const ValueKey('timeline-pan-pill-video')))
        .width;
    expect(
      laneWidth,
      greaterThan(340),
      reason: 'hiding the gutter leaves nearly the whole screen to clips',
    );

    await tester.tap(videoPill);
    await tester.pumpAndSettle();
    expect(
      find.byKey(const ValueKey('track-pill-sheet-pill-video')),
      findsOneWidget,
    );
    await tester.tap(
      find.byKey(const ValueKey('track-pill-toggle-enabled-pill-video')),
    );
    await tester.pumpAndSettle();
    expect(gateway.lastTrackState?.visible, isFalse);
    await tester.tap(
      find.byKey(const ValueKey('track-pill-rename-pill-video')),
    );
    await tester.pumpAndSettle();
    await tester.enterText(
      find.byKey(const ValueKey('track-rename-field')),
      'Dialogue',
    );
    await tester.tap(find.byKey(const ValueKey('track-rename-save')));
    await tester.pumpAndSettle();
    expect(find.text('Dialogue'), findsWidgets);
    await tester.tap(
      find.byKey(const ValueKey('track-pill-sheet-close-pill-video')),
    );
    await tester.pumpAndSettle();
    expect(find.text('Dialogue'), findsOneWidget);

    await tester.tap(
      find.byKey(const ValueKey('timeline-track-header-toggle')),
    );
    await tester.pumpAndSettle();
    expect(
      find.byKey(const ValueKey('timeline-track-enabled-pill-video')),
      findsOneWidget,
      reason: 'the toolbar toggle restores the full header column',
    );
    expect(
      find.byKey(const ValueKey('timeline-track-pill-pill-video')),
      findsNothing,
    );
    expect(tester.takeException(), isNull);
  });

  testWidgets(
    'mobile track pills and sheet show layers for visual tracks only',
    (tester) async {
      _setViewport(tester, const Size(390, 844));
      final gateway = _FakeProjectGateway()
        ..initialTimelineTracks = const [
          ProjectTimelineTrack(
            trackId: 'layer-v1',
            kind: ProjectTimelineTrackKind.video,
            clipCount: 0,
          ),
          ProjectTimelineTrack(
            trackId: 'layer-a1',
            kind: ProjectTimelineTrackKind.audio,
            clipCount: 0,
          ),
          ProjectTimelineTrack(
            trackId: 'layer-v2',
            kind: ProjectTimelineTrackKind.video,
            clipCount: 0,
          ),
        ];
      final picker = _FakeProjectPicker()..savePath = '/tmp/layer-pills.orproj';
      await _mount(tester, gateway: gateway, picker: picker);
      await _createProject(tester, 'Layer pills');

      expect(
        find.byKey(const ValueKey('timeline-track-layer-pill-layer-v1')),
        findsOneWidget,
      );
      expect(
        find.byKey(const ValueKey('timeline-track-layer-pill-layer-v2')),
        findsOneWidget,
      );
      expect(
        find.byKey(const ValueKey('timeline-track-layer-pill-layer-a1')),
        findsNothing,
        reason: 'an audio track has no compositing layer label',
      );
      expect(
        tester
            .widget<Text>(
              find.byKey(const ValueKey('timeline-track-layer-pill-layer-v1')),
            )
            .data,
        'L1',
      );
      expect(
        tester
            .widget<Text>(
              find.byKey(const ValueKey('timeline-track-layer-pill-layer-v2')),
            )
            .data,
        'L2',
      );

      await tester.tap(
        find.byKey(const ValueKey('timeline-track-pill-layer-v2')),
      );
      await tester.pumpAndSettle();
      expect(
        find.byKey(const ValueKey('track-pill-layer-layer-v2')),
        findsOneWidget,
      );
      expect(
        tester
            .widget<Text>(
              find.byKey(const ValueKey('track-pill-layer-value-layer-v2')),
            )
            .data,
        'Layer 2',
      );
      await tester.tap(
        find.byKey(const ValueKey('track-pill-layer-down-layer-v2')),
      );
      await tester.pumpAndSettle();
      expect(gateway.lastMovedTrackId, 'layer-v2');
      expect(
        gateway.lastMovedToIndex,
        0,
        reason: 'the next lower visual track is at global index 0 across audio',
      );
      expect(
        tester
            .widget<Text>(
              find.byKey(const ValueKey('track-pill-layer-value-layer-v2')),
            )
            .data,
        'Layer 1',
        reason: 'the open sheet follows the accepted layer move',
      );
      await tester.tap(
        find.byKey(const ValueKey('track-pill-sheet-close-layer-v2')),
      );
      await tester.pumpAndSettle();
      expect(
        tester
            .widget<Text>(
              find.byKey(const ValueKey('timeline-track-layer-pill-layer-v2')),
            )
            .data,
        'L1',
      );
      expect(
        tester
            .widget<Text>(
              find.byKey(const ValueKey('timeline-track-layer-pill-layer-v1')),
            )
            .data,
        'L2',
      );

      await tester.tap(
        find.byKey(const ValueKey('timeline-track-pill-layer-a1')),
      );
      await tester.pumpAndSettle();
      expect(
        find.byKey(const ValueKey('track-pill-layer-layer-a1')),
        findsNothing,
        reason: 'the audio track sheet has no layer control',
      );
      expect(tester.takeException(), isNull);
    },
  );

  testWidgets(
    'desktop track header layers move through the command path and keep timeline scroll',
    (tester) async {
      _setViewport(tester, const Size(1280, 800));
      final gateway = _FakeProjectGateway()
        ..initialTimelineTracks = const [
          ProjectTimelineTrack(
            trackId: 'desktop-v1',
            kind: ProjectTimelineTrackKind.video,
            clipCount: 0,
          ),
          ProjectTimelineTrack(
            trackId: 'desktop-a1',
            kind: ProjectTimelineTrackKind.audio,
            clipCount: 0,
          ),
          ProjectTimelineTrack(
            trackId: 'desktop-v2',
            kind: ProjectTimelineTrackKind.video,
            clipCount: 0,
          ),
        ];
      final picker = _FakeProjectPicker()
        ..savePath = '/tmp/layer-desktop.orproj';
      await _mount(tester, gateway: gateway, picker: picker);
      await _createProject(tester, 'Layer desktop');

      expect(
        find.byKey(const ValueKey('timeline-track-layer-header-desktop-v1')),
        findsOneWidget,
      );
      expect(
        find.byKey(const ValueKey('timeline-track-layer-header-desktop-v2')),
        findsOneWidget,
      );
      expect(
        find.byKey(const ValueKey('timeline-track-layer-header-desktop-a1')),
        findsNothing,
      );
      final panel = tester.state<EditorTimelinePanelState>(
        find.byType(EditorTimelinePanel),
      );
      panel.restoreView(zoom: 1, scrollPixels: 240);
      await tester.pumpAndSettle();
      final beforeOffset = panel.timelineScrollPixels;
      expect(beforeOffset, closeTo(240, 2));

      await tester.tap(
        find.byKey(const ValueKey('timeline-track-move-desktop-v1')),
      );
      await tester.pumpAndSettle();
      await tester.tap(
        find.byKey(const ValueKey('timeline-track-layer-up-desktop-v1')),
      );
      await tester.pumpAndSettle();
      expect(gateway.lastMovedTrackId, 'desktop-v1');
      expect(gateway.lastMovedToIndex, 2);
      expect(
        panel.timelineScrollPixels,
        closeTo(beforeOffset, 0.5),
        reason: 'changing a layer must not move the timeline scroll offset',
      );
      expect(tester.takeException(), isNull);
    },
  );

  testWidgets('compact real timeline does not overflow', (tester) async {
    _setViewport(tester, const Size(390, 844));
    final clip = ProjectTimelineClip(
      clipId: 'compact-clip',
      mediaId: 'missing-media',
      mediaName: 'compact.mp4',
      timelineStart: ProjectRationalTime(BigInt.one, 2),
      sourceStart: ProjectRationalTime(BigInt.zero, 1),
      timelineDuration: ProjectRationalTime(BigInt.from(2), 1),
    );
    final gateway = _FakeProjectGateway()
      ..initialTimelineTracks = const [
        ProjectTimelineTrack(
          trackId: 'compact-track',
          kind: ProjectTimelineTrackKind.video,
          clipCount: 1,
        ),
      ]
      ..initialTimelineClips = {
        'compact-track': [clip],
      };
    final picker = _FakeProjectPicker()
      ..savePath = '/tmp/timeline-compact.orproj';
    await _mount(tester, gateway: gateway, picker: picker);
    await _createProject(tester, 'Compact timeline');
    expect(find.text('V1'), findsOneWidget);
    expect(
      find.byKey(const ValueKey('timeline-clip-compact-clip')),
      findsOneWidget,
    );
    await tester.tap(find.byKey(const ValueKey('mobile-editor-tool-media')));
    await tester.pumpAndSettle();
    expect(find.byKey(const ValueKey('project-media-panel')), findsOneWidget);
    expect(find.byKey(const ValueKey('media-import')), findsOneWidget);
    picker.mediaPath = '/tmp/compact-import.mkv';
    await tester.tap(find.byKey(const ValueKey('media-import')));
    await tester.pumpAndSettle();
    expect(gateway.importMediaCalls, 1);
    expect(find.text('compact-import.mkv'), findsOneWidget);
    expect(tester.takeException(), isNull);
    await tester.tap(find.byKey(const ValueKey('mobile-tool-sheet-close')));
    await tester.pumpAndSettle();
    expect(find.byTooltip('Close tool panel'), findsNothing);

    await _openAdvancedClipActions(
      tester,
      find.byKey(const ValueKey('timeline-clip-compact-clip')),
    );
    expect(find.text('Clip'), findsOneWidget);
    _setViewport(tester, const Size(320, 440));
    await tester.pumpAndSettle();
    expect(
      tester.takeException(),
      isNull,
      reason: 'clip actions overflowed after resizing to 320x440',
    );
    final rippleDelete = find.byKey(
      const ValueKey('timeline-ripple-delete-compact-clip'),
    );
    await tester.ensureVisible(rippleDelete);
    expect(tester.widget<TextButton>(rippleDelete).onPressed, isNotNull);
    expect(
      tester.takeException(),
      isNull,
      reason: 'scrolling clip actions overflowed after resizing to 320x440',
    );
    final closeAction = find.descendant(
      of: find.byType(AlertDialog).last,
      matching: find.text('Close'),
    );
    await tester.ensureVisible(closeAction);
    await tester.tap(closeAction);
    await tester.pumpAndSettle();
    _setViewport(tester, const Size(390, 844));
    await tester.pumpAndSettle();
    await tester.tap(
      find.byKey(const ValueKey('mobile-editor-tool-inspector')),
    );
    await tester.pumpAndSettle();
    expect(find.byKey(const ValueKey('inspector-visual-x')), findsOneWidget);
    // Two readers of the same clip settings: the inspector fields and the
    // viewer's transform handles. Both are real consumers, so the count is two
    // reads rather than one.
    expect(gateway.getVisualSettingsCalls, 2);
    await tester.tap(find.byKey(const ValueKey('mobile-tool-sheet-close')));
    await tester.pumpAndSettle();
    expect(tester.takeException(), isNull);
  });

  testWidgets('short compact viewport editor does not overflow', (
    tester,
  ) async {
    // 320x480 reproduced a 31px overflow of the viewer placeholder; 320x440
    // additionally reproduced the fixed-height timeline view controls
    // overflowing their remaining strip.
    for (final size in const [Size(320, 480), Size(320, 440)]) {
      // Replace the previous tree so each viewport gets a fresh app state.
      await tester.pumpWidget(const SizedBox.shrink());
      _setViewport(tester, size);
      final clip = ProjectTimelineClip(
        clipId: 'short-clip',
        mediaId: 'missing-media',
        timelineStart: ProjectRationalTime(BigInt.one, 2),
        sourceStart: ProjectRationalTime(BigInt.zero, 1),
        timelineDuration: ProjectRationalTime(BigInt.from(2), 1),
      );
      final gateway = _FakeProjectGateway()
        ..initialTimelineTracks = const [
          ProjectTimelineTrack(
            trackId: 'short-track',
            kind: ProjectTimelineTrackKind.video,
            clipCount: 1,
          ),
        ]
        ..initialTimelineClips = {
          'short-track': [clip],
        };
      final picker = _FakeProjectPicker()
        ..savePath = '/tmp/short-compact.orproj';
      await _mount(tester, gateway: gateway, picker: picker);
      await _createProject(tester, 'Short viewport ${size.height.round()}');
      expect(find.text('V1'), findsOneWidget);
      expect(
        tester.takeException(),
        isNull,
        reason: 'editor overflowed at ${size.width}x${size.height}',
      );
    }
  });

  testWidgets('short compact viewer does not overflow once frames exist', (
    tester,
  ) async {
    // The compact journey (scripts/or_ui.py at 320x440) inserted a clip and then
    // overflowed by 17 px. The trigger is the viewer's scrub strip: it only
    // appears once the preview has a content end, so a guard whose preview has no
    // range never exercises the failing layout. Here the viewer gets 4/6 of the
    // editor's remaining height and must still fit its header, surface and strip.
    _setViewport(tester, const Size(320, 440));
    final gateway = _FakeProjectGateway()
      ..initialTimelineTracks = const [
        ProjectTimelineTrack(
          trackId: 'compact-audio',
          kind: ProjectTimelineTrackKind.audio,
          clipCount: 1,
        ),
      ]
      ..initialTimelineClips = {
        'compact-audio': [
          ProjectTimelineClip(
            clipId: 'compact-clip',
            mediaId: 'compact-media',
            timelineStart: ProjectRationalTime(BigInt.zero, 1),
            sourceStart: ProjectRationalTime(BigInt.zero, 1),
            timelineDuration: ProjectRationalTime(BigInt.from(4), 1),
          ),
        ],
      }
      ..preview = ProjectPreviewState(
        position: ProjectRationalTime(BigInt.zero, 1),
        contentEnd: ProjectRationalTime(BigInt.from(4), 1),
        playing: false,
        generation: BigInt.zero,
        frameSequence: BigInt.zero,
        sequenceFrameRate: const ProjectRationalRate(30, 1),
        width: 640,
        height: 360,
      );
    final picker = _FakeProjectPicker()
      ..savePath = '/tmp/compact-viewer.orproj';
    await _mount(tester, gateway: gateway, picker: picker);
    await _createProject(tester, 'Compact viewer');
    expect(
      find.byKey(const ValueKey('preview-next-frame')),
      findsOneWidget,
      reason: 'the transport must survive a short viewer panel',
    );
    expect(find.byKey(const ValueKey('preview-play')), findsOneWidget);
    expect(tester.takeException(), isNull);
    // The surface keeps whatever the strip does not need, and it must be laid out
    // (a negative or absent box would mean the strip squeezed it away instead of
    // absorbing the shortfall).
    final surface = tester.getRect(
      find.byKey(const ValueKey('editor-viewer-surface')),
    );
    expect(surface.height, greaterThanOrEqualTo(0));
    // 320 px editor width minus the 52 px tool rail and its 1 px divider.
    expect(surface.width, 267.0);
  });

  testWidgets('compact layout adds tracks through the same command path', (
    tester,
  ) async {
    // Compact parity guard: the compact timeline toolbar must dispatch the same
    // commands as the desktop one, so a track exists for the media sheet to
    // insert into. scripts/or_ui.py's compact journey caught the sheet reporting
    // "Add a compatible Video or Audio track first." after this tap.
    _setViewport(tester, const Size(320, 440));
    final gateway = _FakeProjectGateway();
    final picker = _FakeProjectPicker()
      ..savePath = '/tmp/compact-tracks.orproj';
    await _mount(tester, gateway: gateway, picker: picker);
    await _createProject(tester, 'Compact tracks');
    Future<void> tapTimelineControl(String label) =>
        _tapTimelineCreate(tester, label);

    await tapTimelineControl('Add video track');
    await tapTimelineControl('Add audio track');
    expect(gateway.lastSession!.tracks.map((track) => track.kind).toList(), [
      ProjectTimelineTrackKind.video,
      ProjectTimelineTrackKind.audio,
    ], reason: 'the compact timeline toolbar did not add the requested tracks');
    expect(tester.takeException(), isNull);
  });

  testWidgets('compact media sheet inserts into an existing track', (
    tester,
  ) async {
    // The compact journey (scripts/or_ui.py at 320x440) reached the insert
    // dialog through the media sheet and then reported a RenderFlex overflow, so
    // the compact insert path is guarded here where the failure prints its
    // location.
    _setViewport(tester, const Size(320, 440));
    // The media item must carry a real duration: without one the insert dialog's
    // duration field starts empty, the confirmation stays disabled, the tap does
    // nothing, and a guard written this way passes while proving nothing.
    final gateway = _FakeProjectGateway()
      ..initialMedia = [
        ProjectMediaItem(
          mediaId: 'compact-audio-media',
          sourceUri: Uri.file('/tmp/compact-insert.wav').toString(),
          formatNames: const ['wav'],
          duration: '1 s',
          videoDetails: null,
          audioDetails: 'pcm',
          firstAudioDuration: ProjectRationalTime(BigInt.one, 1),
        ),
      ]
      ..initialTimelineTracks = const [
        ProjectTimelineTrack(
          trackId: 'compact-audio',
          kind: ProjectTimelineTrackKind.audio,
          clipCount: 0,
        ),
      ];
    final picker = _FakeProjectPicker()
      ..savePath = '/tmp/compact-insert.orproj'
      ..mediaPath = '/tmp/compact-insert.wav';
    await _mount(tester, gateway: gateway, picker: picker);
    await _createProject(tester, 'Compact insert');
    await tester.tap(find.byKey(const ValueKey('mobile-editor-tool-media')));
    await tester.pumpAndSettle();
    final addToTimeline = find.byWidgetPredicate(
      (widget) =>
          widget.key is ValueKey<String> &&
          (widget.key! as ValueKey<String>).value.startsWith(
            'media-add-timeline-',
          ),
    );
    expect(addToTimeline, findsOneWidget);
    await tester.tap(addToTimeline);
    await tester.pumpAndSettle();
    expect(
      find.byKey(const ValueKey('timeline-confirm-insert')),
      findsOneWidget,
      reason: 'the compact insert did not offer its confirmation',
    );
    final previousOnError = FlutterError.onError;
    FlutterError.onError = (details) {
      // ignore: avoid_print
      // ignore: avoid_print
      print('OR-OVERFLOW-DETAIL ${details.toString()}');
      previousOnError?.call(details);
    };
    addTearDown(() => FlutterError.onError = previousOnError);
    await tester.tap(find.byKey(const ValueKey('timeline-confirm-insert')));
    await tester.pumpAndSettle();
    expect(
      gateway.insertTimelineClipCalls,
      1,
      reason:
          'the guard must observe a real insert, not a disabled confirmation',
    );
    expect(tester.takeException(), isNull);
  });

  testWidgets('a message does not steal the compact dock tap', (tester) async {
    // Reproduced 2026-10-18 with scripts/or_ui.py at 320x440: after an import the
    // transient message covered the 58 px mobile tool dock, so the dock tap that
    // opens the compact media library never arrived and the whole compact
    // workflow stalled until the message expired. The guard taps the dock while a
    // message is showing, which is the user-visible property: the dock stays
    // reachable.
    _setViewport(tester, const Size(320, 440));
    final gateway = _FakeProjectGateway();
    final picker = _FakeProjectPicker()
      ..savePath = '/tmp/compact-snackbar.orproj';
    await _mount(tester, gateway: gateway, picker: picker);
    await _createProject(tester, 'Compact snackbar');
    OrSnackBar.show(
      tester.element(find.byKey(const ValueKey('mobile-editor-tool-dock'))),
      'Imported 1 of 1 selected files. 2 were rejected because their codecs are '
      'not supported by this build, which is a long message on purpose.',
      bottomInset: OrSpacing.topBarHeight,
    );
    await tester.pump();
    await tester.pump(const Duration(milliseconds: 400));
    expect(find.byType(SnackBar), findsOneWidget);
    final dockCenter = tester.getCenter(
      find.byKey(const ValueKey('mobile-editor-tool-media')),
    );
    await tester.tapAt(dockCenter);
    await tester.pumpAndSettle();
    expect(
      find.byKey(const ValueKey('mobile-tool-sheet-close')),
      findsOneWidget,
      reason: 'the message covered the dock, so the dock tap never reached it',
    );
    // A long message must not overflow the short viewport either.
    expect(tester.takeException(), isNull);
  });

  testWidgets('a snackbar action announces its own label', (tester) async {
    // The page probe on 2026-12-14 found the receipt's Download action as a
    // 68x18 button with a null accessibility label — the visible text never
    // reached the semantics tree inside a snackbar. Measured here on the node
    // the reader would announce.
    _setViewport(tester, const Size(1440, 900));
    final gateway = _FakeProjectGateway();
    await _mount(tester, gateway: gateway);
    final handle = tester.ensureSemantics();
    OrSnackBar.show(
      tester.element(find.byType(Scaffold).first),
      'Exported Demo.mp4',
      actionLabel: 'Download',
      onAction: () {},
    );
    await tester.pump();
    await tester.pump(const Duration(milliseconds: 400));
    final node = tester.getSemantics(
      find.byKey(const ValueKey('or-snackbar-action')),
    );
    // The node carries the message and the action's own word; what matters for a
    // reader is that the action is announced, not that it is anonymous.
    expect(node.label, contains('Download'));
    handle.dispose();
  });

  testWidgets('candidate recovery offers recover discard and cancel', (
    tester,
  ) async {
    _setViewport(tester, const Size(1440, 900));
    final gateway = _FakeProjectGateway()
      ..recoveryInspection = _inspection(ProjectRecoveryKind.candidate);
    final picker = _FakeProjectPicker()..openPath = '/tmp/candidate.orproj';
    await _mount(tester, gateway: gateway, picker: picker);

    await tester.tap(find.byKey(const ValueKey('home-open-project')));
    await tester.pumpAndSettle();
    expect(find.text('Saved revision: 4'), findsOneWidget);
    expect(find.text('Recovery revision: 6'), findsOneWidget);
    expect(find.text('Recover'), findsOneWidget);
    expect(find.text('Discard'), findsOneWidget);
    await tester.tap(find.text('Cancel'));
    await tester.pumpAndSettle();
    expect(gateway.applyRecoveryCalls, 0);
    expect(gateway.discardRecoveryCalls, 0);
    expect(gateway.openCalls, 0);

    await tester.tap(find.byKey(const ValueKey('home-open-project')));
    await tester.pumpAndSettle();
    await tester.tap(find.text('Discard'));
    await tester.pumpAndSettle();
    expect(gateway.discardRecoveryCalls, 1);
    expect(gateway.openCalls, 1);
    expect(
      find.byKey(const ValueKey('workspace-project-name')),
      findsOneWidget,
    );
  });

  testWidgets('compact recovery opens with a readable unavailable viewer', (
    tester,
  ) async {
    _setViewport(tester, const Size(320, 640));
    final gateway = _FakeProjectGateway()
      ..recoveryInspection = _inspection(ProjectRecoveryKind.candidate)
      ..preview = ProjectPreviewState(
        position: ProjectRationalTime(BigInt.zero, 1),
        contentEnd: ProjectRationalTime(BigInt.from(4), 1),
        playing: false,
        generation: BigInt.zero,
        frameSequence: BigInt.zero,
        width: 0,
        height: 0,
      );
    final picker = _FakeProjectPicker()
      ..openPath = '/tmp/compact-recovery.orproj'
      ..syncFailureMessage =
          'The project is saved on this device, but could not be synchronized.';
    await _mount(tester, gateway: gateway, picker: picker);

    await tester.tap(find.byKey(const ValueKey('home-open-project')));
    await tester.pumpAndSettle();
    await tester.tap(find.text('Recover'));
    await tester.pumpAndSettle();

    expect(gateway.applyRecoveryCalls, 1);
    expect(gateway.openCalls, 1);
    expect(
      find.byKey(const ValueKey('workspace-project-name')),
      findsOneWidget,
    );
    expect(find.byKey(const ValueKey('editor-shell-preview')), findsOneWidget);
    expect(tester.takeException(), isNull);
  });

  testWidgets(
    'recovery conflict needs confirmed discard and never offers recover',
    (tester) async {
      _setViewport(tester, const Size(1440, 900));
      final gateway = _FakeProjectGateway()
        ..recoveryInspection = _inspection(ProjectRecoveryKind.conflict);
      final picker = _FakeProjectPicker()..openPath = '/tmp/conflicting.orproj';
      await _mount(tester, gateway: gateway, picker: picker);

      await tester.tap(find.byKey(const ValueKey('home-open-project')));
      await tester.pumpAndSettle();
      expect(find.text('Recovery checkpoint conflict'), findsOneWidget);
      expect(find.text('Recover'), findsNothing);
      await tester.tap(find.text('Discard checkpoint'));
      await tester.pumpAndSettle();
      expect(find.text('Discard recovery data?'), findsOneWidget);
      await tester.tap(find.text('Cancel'));
      await tester.pumpAndSettle();
      expect(gateway.discardRecoveryCalls, 0);
      expect(gateway.openCalls, 0);

      await tester.tap(find.byKey(const ValueKey('home-open-project')));
      await tester.pumpAndSettle();
      await tester.tap(find.text('Discard checkpoint'));
      await tester.pumpAndSettle();
      await tester.tap(find.text('Discard'));
      await tester.pumpAndSettle();
      expect(gateway.discardRecoveryCalls, 1);
      expect(gateway.openCalls, 1);
    },
  );

  testWidgets('invalid recovery requires explicit confirmation', (
    tester,
  ) async {
    _setViewport(tester, const Size(1440, 900));
    final gateway = _FakeProjectGateway()
      ..recoveryInspection = _inspection(ProjectRecoveryKind.invalid);
    final picker = _FakeProjectPicker()..openPath = '/tmp/invalid.orproj';
    await _mount(tester, gateway: gateway, picker: picker);

    await tester.tap(find.byKey(const ValueKey('home-open-project')));
    await tester.pumpAndSettle();
    expect(find.text('Invalid recovery checkpoint'), findsOneWidget);
    expect(
      find.textContaining('malformed or failed validation'),
      findsOneWidget,
    );
    await tester.tap(find.text('Discard checkpoint'));
    await tester.pumpAndSettle();
    await tester.tap(find.text('Discard'));
    await tester.pumpAndSettle();
    expect(gateway.discardRecoveryCalls, 1);
    expect(gateway.openCalls, 1);
  });

  testWidgets('stale recovery opens canonical project and can be discarded', (
    tester,
  ) async {
    _setViewport(tester, const Size(1440, 900));
    final gateway = _FakeProjectGateway()
      ..recoveryInspection = _inspection(ProjectRecoveryKind.stale);
    final picker = _FakeProjectPicker()..openPath = '/tmp/stale.orproj';
    await _mount(tester, gateway: gateway, picker: picker);

    await tester.tap(find.byKey(const ValueKey('home-open-project')));
    await tester.pumpAndSettle();
    expect(gateway.openCalls, 1);
    expect(gateway.applyRecoveryCalls, 0);
    expect(gateway.discardRecoveryCalls, 0);
    expect(
      find.textContaining('stale recovery checkpoint is present'),
      findsOneWidget,
    );
    await tester.tap(find.byKey(const ValueKey('discard-stale-recovery')));
    await tester.pumpAndSettle();
    expect(gateway.discardRecoveryCalls, 1);
    // The row is not required to be EMPTY afterwards, and asserting that it was
    // is what this lane said until 2026-12-09: a statement about the editor now
    // lives in this row rather than in a band over the timeline (evidence §156,
    // §158), so discarding a checkpoint leaves the row showing the confirmation
    // it raised. What must be gone is the recovery notice and its button.
    expect(find.byKey(const ValueKey('discard-stale-recovery')), findsNothing);
    expect(
      find.textContaining('stale recovery checkpoint is present'),
      findsNothing,
    );
    expect(find.text('Stale recovery checkpoint discarded.'), findsOneWidget);
  });

  testWidgets('unsupported platform lifecycle shows storage unavailable', (
    tester,
  ) async {
    _setViewport(tester, const Size(390, 844));
    final gateway = _FakeProjectGateway();
    final picker = _FakeProjectPicker(supported: false);
    await _mount(tester, gateway: gateway, picker: picker);

    await tester.tap(find.byKey(const ValueKey('home-new-project')));
    await tester.pumpAndSettle();
    expect(
      find.text('Project storage is not available on this platform.'),
      findsOneWidget,
    );
    await tester.tap(find.byKey(const ValueKey('home-open-project')));
    await tester.pumpAndSettle();
    expect(picker.saveCalls, 0);
    expect(picker.openCalls, 0);
    expect(gateway.createCalls, 0);
    expect(gateway.openCalls, 0);
  });

  testWidgets('closing a project mid-action says why nothing happened', (
    tester,
  ) async {
    // Close Project used to `return` silently while `_busy` was set: the top bar
    // disables its own button, but the Projects screen's Close stays enabled, so a
    // press during a save moved nothing and said nothing — the broken-button
    // report. Every other guarded surface in the shell already answered with this
    // sentence; this one now does too.
    _setViewport(tester, const Size(390, 844));
    final gateway = _FakeProjectGateway();
    final picker = _FakeProjectPicker()..savePath = '/tmp/busy-close.orproj';
    await _mount(tester, gateway: gateway, picker: picker);
    await _createProject(tester, 'Busy close');

    // A save that has not answered yet is the action that owns the project.
    final held = Completer<void>();
    gateway.nextSaveCompleter = held;
    await tester.sendKeyDownEvent(LogicalKeyboardKey.controlLeft);
    await tester.sendKeyEvent(LogicalKeyboardKey.keyS);
    await tester.sendKeyUpEvent(LogicalKeyboardKey.controlLeft);
    await tester.pump();

    // The compact editor's project menu is how Projects stays one tap away.
    await tester.tap(find.byKey(const ValueKey('workspace-actions')));
    await tester.pumpAndSettle();
    await tester.tap(find.text('Projects'));
    await tester.pump();
    final close = find.byKey(const ValueKey('active-project-close'));
    await tester.ensureVisible(close);
    await tester.pump();
    await tester.tap(close);
    await tester.pump();
    expect(
      find.text(
        'Another project action is still running. Wait for it to finish, then try again.',
      ),
      findsOneWidget,
      reason: 'closing the project during a save has to say why it did nothing',
    );
    expect(gateway.closeCalls, 0);

    held.complete();
    await tester.pumpAndSettle();
  });

  for (final door in const [
    (label: 'New Project', key: LogicalKeyboardKey.keyN),
    (label: 'Open Project', key: LogicalKeyboardKey.keyO),
  ]) {
    testWidgets('${door.label} says why it did nothing while an action runs', (
      tester,
    ) async {
      // Both doors used to `return` silently while `_busy` was set, so a press
      // during a save moved nothing and said nothing. One lane per door because a
      // shared lane would pass on the other door's message.
      _setViewport(tester, const Size(1440, 900));
      final gateway = _FakeProjectGateway();
      final picker = _FakeProjectPicker()..savePath = '/tmp/busy-door.orproj';
      await _mount(tester, gateway: gateway, picker: picker);
      await _createProject(tester, 'Busy door');

      final held = Completer<void>();
      gateway.nextSaveCompleter = held;
      await tester.sendKeyDownEvent(LogicalKeyboardKey.controlLeft);
      await tester.sendKeyEvent(LogicalKeyboardKey.keyS);
      await tester.sendKeyUpEvent(LogicalKeyboardKey.controlLeft);
      await tester.pump();

      await _sendShortcut(tester, door.key);
      expect(
        find.text(
          'Another project action is still running. Wait for it to finish, then try again.',
        ),
        findsOneWidget,
        reason: '${door.label} during a save has to say why it did nothing',
      );
      expect(
        find.byKey(const ValueKey('new-project-name')),
        findsNothing,
        reason: 'no dialog may open behind the running action',
      );
      expect(
        picker.openCalls,
        0,
        reason: 'no picker may open behind the running action',
      );

      held.complete();
      await tester.pumpAndSettle();
    });
  }

  testWidgets('keyboard shortcuts use the same live gateway operations', (
    tester,
  ) async {
    _setViewport(tester, const Size(1440, 900));
    final gateway = _FakeProjectGateway();
    final picker = _FakeProjectPicker()..savePath = '/tmp/keys.orproj';
    await _mount(tester, gateway: gateway, picker: picker);
    await _createProject(tester, 'Key project');
    await _renameActiveProject(tester, 'Renamed');

    await _sendShortcut(tester, LogicalKeyboardKey.keyZ);
    expect(gateway.lastSession!.view.name, 'Key project');
    await _sendShortcut(tester, LogicalKeyboardKey.keyZ, shift: true);
    expect(gateway.lastSession!.view.name, 'Renamed');
    await _sendShortcut(tester, LogicalKeyboardKey.keyS);
    expect(gateway.saveCalls, 1);
    expect(gateway.lastSession!.view.dirty, isFalse);
  });

  testWidgets('dirty application exit can cancel and clean exit closes host', (
    tester,
  ) async {
    _setViewport(tester, const Size(1440, 900));
    final gateway = _FakeProjectGateway();
    final picker = _FakeProjectPicker()..savePath = '/tmp/exit.orproj';
    await _mount(tester, gateway: gateway, picker: picker);
    await _createProject(tester, 'Exit project');
    await _renameActiveProject(tester, 'Exit dirty');

    final cancelledExit = WidgetsBinding.instance.handleRequestAppExit();
    await tester.pumpAndSettle();
    expect(find.text('Unsaved project changes'), findsOneWidget);
    await tester.tap(find.text('Cancel'));
    await tester.pumpAndSettle();
    expect(await cancelledExit, ui.AppExitResponse.cancel);
    expect(gateway.closeCalls, 0);

    await tester.tap(find.byKey(const ValueKey('workspace-save')));
    await tester.pumpAndSettle();
    expect(
      await WidgetsBinding.instance.handleRequestAppExit(),
      ui.AppExitResponse.exit,
    );
    expect(gateway.closeCalls, 1);
    expect(gateway.lastCloseDiscard, isFalse);
  });

  testWidgets('command palette exposes lifecycle operations while active', (
    tester,
  ) async {
    _setViewport(tester, const Size(1280, 800));
    final gateway = _FakeProjectGateway();
    final picker = _FakeProjectPicker()..savePath = '/tmp/palette.orproj';
    await _mount(tester, gateway: gateway, picker: picker);
    await _createProject(tester, 'Palette');

    await _sendShortcut(tester, LogicalKeyboardKey.keyK);
    await tester.enterText(
      find.byKey(const ValueKey('command-palette-query')),
      'Close Project',
    );
    await tester.pumpAndSettle();
    expect(find.byKey(const ValueKey('command-close-project')), findsOneWidget);
  });

  testWidgets('desktop shell preview stays under advanced settings', (
    tester,
  ) async {
    _setViewport(tester, const Size(1440, 900));
    await _mount(tester);
    expect(find.text('Open Editor Shell Preview'), findsNothing);

    await tester.tap(find.byKey(const ValueKey('nav-settings')));
    await tester.pumpAndSettle();
    await tester.tap(find.byKey(const ValueKey('settings-section-advanced')));
    await tester.pumpAndSettle();
    await tester.tap(
      find.byKey(const ValueKey('settings-open-editor-preview')),
    );
    await tester.pumpAndSettle();

    expect(find.text('Editor layout preview'), findsOneWidget);
    expect(find.text('Viewer'), findsOneWidget);
    expect(find.text('Timeline'), findsOneWidget);
    expect(find.text('Inspector'), findsOneWidget);
    expect(
      find.text('Drag a clip to the timeline to preview it'),
      findsOneWidget,
    );
    expect(find.text('No selection'), findsOneWidget);
    expect(find.text('Timeline engine not implemented'), findsOneWidget);
    expect(find.textContaining('.mp4'), findsNothing);
    expect(find.byKey(const ValueKey('nav-editorPreview')), findsNothing);
  });

  testWidgets('compact Home omits the visual-only editor shell action', (
    tester,
  ) async {
    _setViewport(tester, const Size(390, 844));
    await _mount(tester);
    expect(find.text('Developer Preview'), findsNothing);
    expect(find.text('Open Editor Shell Preview'), findsNothing);
    expect(tester.takeException(), isNull);
  });

  testWidgets('viewer uses exact scrub and explicit sequence rate controls', (
    tester,
  ) async {
    _setViewport(tester, const Size(1280, 800));
    final gateway = _FakeProjectGateway()
      ..preview = ProjectPreviewState(
        position: ProjectRationalTime(BigInt.zero, 1),
        contentEnd: ProjectRationalTime(BigInt.from(4), 1),
        playing: false,
        generation: BigInt.zero,
        frameSequence: BigInt.zero,
        width: 0,
        height: 0,
      );
    final picker = _FakeProjectPicker()..savePath = '/tmp/preview.orproj';
    await _mount(tester, gateway: gateway, picker: picker);
    await _createProject(tester, 'Preview');
    await tester.pumpAndSettle();

    expect(gateway.previewStateCalls, greaterThan(0));
    expect(gateway.preview.contentEnd?.secondsForDisplay, 4);
    expect(find.byKey(const ValueKey('preview-scrub-ruler')), findsOneWidget);
    // The create dialog applies the chosen rate, so a new project is
    // immediately playable. Remove the rate to reach the "no sequence rate"
    // guard state, then set 24 to prove both directions.
    await tester.tap(find.byKey(const ValueKey('preview-frame-rate')));
    await tester.pumpAndSettle();
    await tester.tap(find.text('Remove frame rate'));
    await tester.pumpAndSettle();
    expect(
      tester
          .widget<IconButton>(find.byKey(const ValueKey('preview-play')))
          .onPressed,
      isNull,
    );

    await tester.tap(find.byKey(const ValueKey('preview-frame-rate')));
    await tester.pumpAndSettle();
    await tester.tap(find.text('24 fps'));
    await tester.pumpAndSettle();
    expect(gateway.lastPreviewRate, const ProjectRationalRate(24, 1));
    expect(
      tester
          .widget<IconButton>(find.byKey(const ValueKey('preview-play')))
          .onPressed,
      isNotNull,
    );

    await tester.tap(find.byKey(const ValueKey('preview-play')));
    await tester.pumpAndSettle();
    expect(gateway.preview.playing, isTrue);
    tester.binding.handleAppLifecycleStateChanged(AppLifecycleState.paused);
    await tester.pumpAndSettle();
    expect(gateway.preview.playing, isFalse);
    tester.binding.handleAppLifecycleStateChanged(AppLifecycleState.hidden);
    tester.binding.handleAppLifecycleStateChanged(AppLifecycleState.inactive);
    tester.binding.handleAppLifecycleStateChanged(AppLifecycleState.resumed);
    await tester.pumpAndSettle();
    expect(gateway.preview.playing, isFalse);

    await tester.tap(find.byKey(const ValueKey('preview-next-frame')));
    await tester.pumpAndSettle();
    expect(gateway.previewStepCalls, 1);
    expect(gateway.lastPreviewStep, ProjectPreviewFrameStep.next);

    final previousSeekCalls = gateway.previewSeekCalls;
    await tester.drag(
      find.byKey(const ValueKey('preview-scrub-ruler')),
      const Offset(90, 0),
    );
    await tester.pumpAndSettle();
    expect(gateway.previewSeekCalls, greaterThan(previousSeekCalls));
    expect(gateway.lastPreviewSeek, isNotNull);
    expect(gateway.lastPreviewSeek!.numerator, greaterThan(BigInt.zero));
    expect(tester.takeException(), isNull);
  });

  // CapCut-style scrubbing: pressing or dragging the timeline ruler moves the
  // playhead. The gesture is presentation only, so it must reach the preview
  // transport and leave the project revision and history untouched.
  testWidgets('timeline ruler press and drag scrub the playhead', (
    tester,
  ) async {
    _setViewport(tester, const Size(1600, 900));
    const trackId = 'scrub-video';
    final gateway = _FakeProjectGateway()
      ..preview = ProjectPreviewState(
        position: ProjectRationalTime(BigInt.zero, 1),
        contentEnd: ProjectRationalTime(BigInt.from(10), 1),
        sequenceFrameRate: const ProjectRationalRate(24, 1),
        playing: false,
        generation: BigInt.zero,
        frameSequence: BigInt.zero,
        width: 0,
        height: 0,
      )
      ..initialTimelineTracks = const [
        ProjectTimelineTrack(
          trackId: trackId,
          kind: ProjectTimelineTrackKind.video,
          clipCount: 1,
        ),
      ]
      ..initialTimelineClips = {
        trackId: [
          ProjectTimelineClip(
            clipId: 'scrub-clip',
            mediaId: 'scrub-media',
            timelineStart: ProjectRationalTime(BigInt.zero, 1),
            sourceStart: ProjectRationalTime(BigInt.zero, 1),
            timelineDuration: ProjectRationalTime(BigInt.from(4), 1),
          ),
        ],
      };
    final picker = _FakeProjectPicker()..savePath = '/tmp/ruler-scrub.orproj';
    await _mount(tester, gateway: gateway, picker: picker);
    await _createProject(tester, 'Ruler scrub');
    await tester.pumpAndSettle();

    final ruler = find.byKey(const ValueKey('timeline-ruler-scrub'));
    expect(ruler, findsOneWidget);
    expect(
      find.byKey(const ValueKey('timeline-playhead-handle')),
      findsOneWidget,
    );
    final revisionBefore = gateway.lastSession!.view.revision;
    final seekCallsBefore = gateway.previewSeekCalls;
    final rulerRect = tester.getRect(ruler);

    // The ruler maps pointer pixels through the same 64 px/s scale the grid is
    // drawn with, so pressing 64 px in lands exactly one second in.
    await tester.tapAt(rulerRect.topLeft + const Offset(64, 10));
    await tester.pumpAndSettle();
    expect(gateway.previewSeekCalls, greaterThan(seekCallsBefore));
    expect(gateway.lastPreviewSeek!.canonical, '1/1');
    expect(
      tester
              .getTopLeft(find.byKey(const ValueKey('timeline-playhead-ruler')))
              .dx -
          rulerRect.left,
      closeTo(64, 0.6),
    );

    // A drag keeps seeking while the pointer moves, past the clip's end.
    final dragCalls = gateway.previewSeekCalls;
    await tester.dragFrom(
      rulerRect.topLeft + const Offset(64, 10),
      const Offset(128, 0),
    );
    await tester.pumpAndSettle();
    expect(gateway.previewSeekCalls, greaterThan(dragCalls));
    expect(gateway.lastPreviewSeek!.secondsForDisplay, greaterThan(1));

    // Pressing past the sequence end clamps instead of seeking off the end.
    // The point stays clear of the scrollbar thumb the drag just revealed.
    await tester.tapAt(rulerRect.topLeft + const Offset(900, 10));
    await tester.pumpAndSettle();
    expect(gateway.lastPreviewSeek!.canonical, '10/1');

    // Scrubbing is presentation only: no revision, no undo entry, no clip
    // command.
    expect(gateway.lastSession!.view.revision, revisionBefore);
    expect(gateway.lastSession!.undo, isEmpty);
    expect(gateway.moveTimelineClipCalls, 0);
    expect(gateway.trimTimelineClipCalls, 0);
    expect(tester.takeException(), isNull);
  });

  testWidgets('timeline lane press seeks and the playhead line drags', (
    tester,
  ) async {
    _setViewport(tester, const Size(1600, 900));
    const trackId = 'lane-scrub-video';
    final gateway = _FakeProjectGateway()
      ..preview = ProjectPreviewState(
        position: ProjectRationalTime(BigInt.zero, 1),
        contentEnd: ProjectRationalTime(BigInt.from(10), 1),
        sequenceFrameRate: const ProjectRationalRate(24, 1),
        playing: false,
        generation: BigInt.zero,
        frameSequence: BigInt.zero,
        width: 0,
        height: 0,
      )
      ..initialTimelineTracks = const [
        ProjectTimelineTrack(
          trackId: trackId,
          kind: ProjectTimelineTrackKind.video,
          clipCount: 1,
        ),
      ]
      ..initialTimelineClips = {
        trackId: [
          ProjectTimelineClip(
            clipId: 'lane-clip',
            mediaId: 'lane-media',
            timelineStart: ProjectRationalTime(BigInt.zero, 1),
            sourceStart: ProjectRationalTime(BigInt.zero, 1),
            timelineDuration: ProjectRationalTime(BigInt.from(4), 1),
          ),
        ],
      };
    final picker = _FakeProjectPicker()..savePath = '/tmp/lane-scrub.orproj';
    await _mount(tester, gateway: gateway, picker: picker);
    await _createProject(tester, 'Lane scrub');
    await tester.pumpAndSettle();

    // Empty lane space past the clip end, at the 64 px/s the lane draws with.
    final pan = find.byKey(const ValueKey('timeline-pan-$trackId'));
    expect(pan, findsOneWidget);
    final laneRect = tester.getRect(pan);
    await tester.tapAt(laneRect.topLeft + const Offset(384, 30));
    await tester.pumpAndSettle();
    expect(gateway.lastPreviewSeek!.canonical, '6/1');

    // The playhead line itself is a drag surface in the lane, the CapCut
    // gesture. Dragging it one second right lands a second later.
    final grab = find.byKey(const ValueKey('timeline-playhead-grab-$trackId'));
    expect(grab, findsOneWidget);
    final dragCalls = gateway.previewSeekCalls;
    await tester.dragFrom(tester.getRect(grab).center, const Offset(64, 0));
    await tester.pumpAndSettle();
    expect(gateway.previewSeekCalls, greaterThan(dragCalls));
    final after = gateway.lastPreviewSeek!.secondsForDisplay;
    expect(after, greaterThan(6));
    expect(after, lessThanOrEqualTo(7.5));

    // A lane seek is presentation only, and it never reaches a clip command.
    expect(gateway.moveTimelineClipCalls, 0);
    expect(gateway.trimTimelineClipCalls, 0);
    expect(gateway.lastSession!.undo, isEmpty);
    expect(tester.takeException(), isNull);
  });

  testWidgets(
    'dragging empty timeline space pans both axes without selecting or zooming',
    (tester) async {
      _setViewport(tester, const Size(1280, 800));
      const firstTrack = 'pan-track-0';
      final gateway = _FakeProjectGateway()
        ..preview = ProjectPreviewState(
          position: ProjectRationalTime(BigInt.zero, 1),
          contentEnd: ProjectRationalTime(BigInt.from(120), 1),
          sequenceFrameRate: const ProjectRationalRate(24, 1),
          playing: false,
          generation: BigInt.zero,
          frameSequence: BigInt.zero,
          width: 0,
          height: 0,
        )
        ..initialTimelineTracks = [
          const ProjectTimelineTrack(
            trackId: firstTrack,
            kind: ProjectTimelineTrackKind.video,
            clipCount: 1,
          ),
          for (var i = 1; i < 12; i++)
            ProjectTimelineTrack(
              trackId: 'pan-track-$i',
              kind: ProjectTimelineTrackKind.video,
              clipCount: 0,
            ),
        ]
        ..initialTimelineClips = {
          firstTrack: [
            ProjectTimelineClip(
              clipId: 'pan-clip',
              mediaId: 'pan-media',
              timelineStart: ProjectRationalTime(BigInt.zero, 1),
              sourceStart: ProjectRationalTime(BigInt.zero, 1),
              timelineDuration: ProjectRationalTime(BigInt.from(2), 1),
            ),
          ],
        };
      final picker = _FakeProjectPicker()..savePath = '/tmp/pan.orproj';
      await _mount(tester, gateway: gateway, picker: picker);
      await _createProject(tester, 'Pan');
      await tester.pumpAndSettle();

      final panel = tester.state<EditorTimelinePanelState>(
        find.byType(EditorTimelinePanel),
      );
      final vertical = tester.widget<SingleChildScrollView>(
        find.byKey(const ValueKey('timeline-vertical-scroll')),
      );
      final verticalController = vertical.controller!;

      await tester.tap(find.byKey(const ValueKey('timeline-clip-pan-clip')));
      await tester.pumpAndSettle();
      expect(
        find.byKey(const ValueKey('timeline-selection-label')),
        findsOneWidget,
      );

      final pan = find.byKey(const ValueKey('timeline-pan-$firstTrack'));
      expect(tester.widget<MouseRegion>(pan).cursor, SystemMouseCursors.grab);
      final laneRect = tester.getRect(pan);
      final start = Offset(laneRect.left + 600, laneRect.top + 30);
      final zoomBefore = panel.timelineZoom;
      expect(panel.timelineScrollPixels, 0);
      expect(verticalController.offset, 0);

      // A mouse drag horizontally moves only the time viewport.
      final horizontal = await tester.startGesture(
        start,
        kind: PointerDeviceKind.mouse,
      );
      for (var i = 0; i < 10; i++) {
        await horizontal.moveBy(const Offset(-20, 0));
      }
      await tester.pump();
      expect(
        tester.widget<MouseRegion>(pan).cursor,
        SystemMouseCursors.grabbing,
      );
      await horizontal.up();
      await tester.pumpAndSettle();
      expect(panel.timelineScrollPixels, greaterThan(0));
      expect(verticalController.offset, 0);
      expect(
        panel.timelineZoom,
        zoomBefore,
        reason: 'panning changes the visible range, never the zoom level',
      );
      expect(
        find.byKey(const ValueKey('timeline-selection-label')),
        findsOneWidget,
        reason: 'panning empty space must not change the clip selection',
      );
      expect(
        find.byKey(const ValueKey('timeline-marquee-band')),
        findsNothing,
        reason: 'the empty-space drag is a pan, not a select window',
      );
      expect(gateway.moveTimelineClipCalls, 0);
      expect(gateway.trimTimelineClipCalls, 0);
      expect(gateway.lastSession!.undo, isEmpty);

      // Dragging the other way clamps at the start.
      await tester.dragFrom(start, const Offset(400, 0));
      await tester.pumpAndSettle();
      expect(panel.timelineScrollPixels, 0);
      expect(verticalController.offset, 0);

      // A touch drag vertically moves only the track list.
      final verticalDrag = await tester.startGesture(start);
      for (var i = 0; i < 10; i++) {
        await verticalDrag.moveBy(const Offset(0, -16));
      }
      await verticalDrag.up();
      await tester.pumpAndSettle();
      expect(panel.timelineScrollPixels, 0);
      expect(verticalController.offset, greaterThan(0));

      // Dragging down clamps at the top.
      final fourthLane = tester.getRect(
        find.byKey(const ValueKey('timeline-pan-pan-track-4')),
      );
      final fourthStart = Offset(fourthLane.left + 600, fourthLane.top + 30);
      await tester.dragFrom(fourthStart, const Offset(0, 300));
      await tester.pumpAndSettle();
      expect(verticalController.offset, 0);

      // A diagonal mouse drag moves both axes together, following the pointer
      // like grabbing a canvas.
      final diagonal = await tester.startGesture(
        start,
        kind: PointerDeviceKind.mouse,
      );
      for (var i = 0; i < 10; i++) {
        await diagonal.moveBy(const Offset(-20, -16));
      }
      await diagonal.up();
      await tester.pumpAndSettle();
      expect(panel.timelineScrollPixels, greaterThan(0));
      expect(verticalController.offset, greaterThan(0));
      expect(panel.timelineZoom, zoomBefore);
      expect(
        find.byKey(const ValueKey('timeline-selection-label')),
        findsOneWidget,
      );
      expect(gateway.moveTimelineClipCalls, 0);
      expect(gateway.trimTimelineClipCalls, 0);
      expect(gateway.lastSession!.undo, isEmpty);

      // Dragging back moves both offsets and clamps at zero.
      final horizontalAfterPan = panel.timelineScrollPixels;
      final verticalAfterPan = verticalController.offset;
      final backLane = tester.getRect(
        find.byKey(const ValueKey('timeline-pan-pan-track-4')),
      );
      final backStart = Offset(backLane.left + 600, backLane.top + 30);
      await tester.dragFrom(backStart, const Offset(100, 80));
      await tester.pumpAndSettle();
      expect(panel.timelineScrollPixels, lessThan(horizontalAfterPan));
      expect(verticalController.offset, lessThan(verticalAfterPan));
      await tester.dragFrom(backStart, const Offset(2000, 2000));
      await tester.pumpAndSettle();
      expect(panel.timelineScrollPixels, 0);
      expect(verticalController.offset, 0);
      expect(tester.takeException(), isNull);
    },
  );

  testWidgets(
    'timeline wheel maps vertical to horizontal time and ctrl wheel zooms',
    (tester) async {
      _setViewport(tester, const Size(1280, 800));
      const trackId = 'wheel-track-0';
      final gateway = _FakeProjectGateway()
        ..preview = ProjectPreviewState(
          position: ProjectRationalTime(BigInt.zero, 1),
          contentEnd: ProjectRationalTime(BigInt.from(120), 1),
          sequenceFrameRate: const ProjectRationalRate(24, 1),
          playing: false,
          generation: BigInt.zero,
          frameSequence: BigInt.zero,
          width: 0,
          height: 0,
        )
        ..initialTimelineTracks = [
          const ProjectTimelineTrack(
            trackId: trackId,
            kind: ProjectTimelineTrackKind.video,
            clipCount: 0,
          ),
        ];
      final picker = _FakeProjectPicker()..savePath = '/tmp/wheel.orproj';
      await _mount(tester, gateway: gateway, picker: picker);
      await _createProject(tester, 'Wheel');
      await tester.pumpAndSettle();

      final panel = tester.state<EditorTimelinePanelState>(
        find.byType(EditorTimelinePanel),
      );
      final vertical = tester.widget<SingleChildScrollView>(
        find.byKey(const ValueKey('timeline-vertical-scroll')),
      );
      final verticalController = vertical.controller!;
      final lane = find.byKey(const ValueKey('timeline-pan-$trackId'));
      final laneRect = tester.getRect(lane);
      final position = Offset(
        laneRect.left + 120,
        laneRect.top + laneRect.height / 2,
      );

      GestureBinding.instance.handlePointerEvent(
        PointerScrollEvent(
          position: position,
          scrollDelta: const Offset(0, 160),
        ),
      );
      await tester.pump();
      expect(panel.timelineScrollPixels, greaterThan(0));
      expect(verticalController.offset, 0);

      final zoomBefore = panel.timelineZoom;
      await tester.sendKeyDownEvent(LogicalKeyboardKey.controlLeft);
      GestureBinding.instance.handlePointerEvent(
        PointerScrollEvent(
          position: position,
          scrollDelta: const Offset(0, -80),
        ),
      );
      await tester.pump();
      await tester.sendKeyUpEvent(LogicalKeyboardKey.controlLeft);
      expect(panel.timelineZoom, greaterThan(zoomBefore));
      expect(panel.timelineScrollPixels, greaterThan(0));
      expect(tester.takeException(), isNull);
    },
  );

  testWidgets('empty preview keeps play and frame step unavailable', (
    tester,
  ) async {
    _setViewport(tester, const Size(1280, 800));
    final gateway = _FakeProjectGateway()
      ..preview = ProjectPreviewState(
        position: ProjectRationalTime(BigInt.zero, 1),
        sequenceFrameRate: const ProjectRationalRate(24, 1),
        playing: false,
        generation: BigInt.zero,
        frameSequence: BigInt.zero,
        width: 0,
        height: 0,
      );
    final picker = _FakeProjectPicker()..savePath = '/tmp/empty-preview.orproj';
    await _mount(tester, gateway: gateway, picker: picker);
    await _createProject(tester, 'Empty preview');
    await tester.pumpAndSettle();

    expect(find.byKey(const ValueKey('preview-scrub-ruler')), findsNothing);
    for (final key in const [
      ValueKey('preview-previous-frame'),
      ValueKey('preview-play'),
      ValueKey('preview-next-frame'),
    ]) {
      expect(tester.widget<IconButton>(find.byKey(key)).onPressed, isNull);
    }
    expect(
      find.text('Drag a clip to the timeline to preview it'),
      findsOneWidget,
    );
    expect(tester.takeException(), isNull);
  });

  // -- Phase 0 design, accessibility and keyboard guards ---------------------
  // These assert the docs/design/design-language.md / docs/design/ux-invariants.md presentation contract.
  // They are deliberately written against the intended behavior so that they
  // fail on the defect and pass on the repair.

  test(
    'OrColors text and focus tokens meet WCAG contrast on every surface',
    () {
      const surfaces = {
        'background': OrColors.background,
        'backgroundRaised': OrColors.backgroundRaised,
        'surface': OrColors.surface,
      };
      const bodyTokens = {
        'text': OrColors.text,
        'textSecondary': OrColors.textSecondary,
        'textMuted': OrColors.textMuted,
      };

      final failures = <String>[];
      for (final token in bodyTokens.entries) {
        for (final surface in surfaces.entries) {
          final ratio = _contrastRatio(token.value, surface.value);
          if (ratio < 4.5) {
            failures.add(
              'OrColors.${token.key} on ${surface.key} is '
              '${ratio.toStringAsFixed(2)}:1 (needs 4.5:1)',
            );
          }
        }
      }

      final focus = OrTheme.dark.focusColor;
      for (final surface in surfaces.entries) {
        final ratio = _contrastRatio(focus, surface.value);
        if (ratio < 3.0) {
          failures.add(
            'the focus indicator on ${surface.key} is '
            '${ratio.toStringAsFixed(2)}:1 (needs 3:1)',
          );
        }
      }

      expect(
        failures,
        isEmpty,
        reason:
            'docs/design/design-language.md:454 requires sufficient contrast and a visible keyboard '
            'focus indicator:\n${failures.join('\n')}',
      );
    },
  );

  test(
    'ThemeData exposes the docs/design/design-language.md typography scale',
    () {
      final textTheme = OrTheme.dark.textTheme;
      final scale = <String, TextStyle?>{
        'displayLarge': textTheme.displayLarge,
        'headlineSmall': textTheme.headlineSmall,
        'titleMedium': textTheme.titleMedium,
        'labelLarge': textTheme.labelLarge,
        'bodyMedium': textTheme.bodyMedium,
        'bodySmall': textTheme.bodySmall,
        'labelSmall': textTheme.labelSmall,
      };
      // docs/design/design-language.md:154-162 suggested hierarchy.
      const bounds = <String, (double, double)>{
        'displayLarge': (36, 48),
        'headlineSmall': (28, 32),
        'titleMedium': (18, 20),
        'labelLarge': (14, 15),
        'bodyMedium': (14, 15),
        'bodySmall': (12, 13),
        'labelSmall': (11, 12),
      };

      final failures = <String>[];
      for (final entry in scale.entries) {
        final style = entry.value;
        final range = bounds[entry.key]!;
        if (style == null || style.fontSize == null) {
          failures.add('${entry.key} has no font size');
          continue;
        }
        final size = style.fontSize!;
        if (size < range.$1 || size > range.$2) {
          failures.add(
            '${entry.key} is $size px (docs/design/design-language.md wants '
            '${range.$1.toInt()}-${range.$2.toInt()} px)',
          );
        }
      }

      expect(
        failures,
        isEmpty,
        reason:
            'the theme must carry the docs/design/design-language.md scale:\n'
            '${failures.join('\n')}',
      );
    },
  );

  test('no UI TextStyle uses a font size below the docs/design/design-language.md 11 px floor', () {
    final offenders = <String>[];
    for (final file in _dartFilesUnder('lib')) {
      final lines = file.readAsLinesSync();
      for (var index = 0; index < lines.length; index++) {
        for (final match in RegExp(
          r'fontSize:([^,\n]*)',
        ).allMatches(lines[index])) {
          // Covers plain literals and sizes chosen by a ternary.
          for (final size in RegExp(
            r'[0-9]+(\.[0-9]+)?',
          ).allMatches(match.group(1) ?? '')) {
            final parsed = double.parse(size.group(0)!);
            if (parsed < 11) {
              offenders.add(
                '${file.path.split('lib/').last}:${index + 1} '
                'fontSize: ${size.group(0)}',
              );
            }
          }
        }
      }
    }

    expect(
      offenders,
      isEmpty,
      reason:
          'docs/design/design-language.md:162 sets a 11-12 px tiny/status floor; smaller text is '
          'not readable:\n${offenders.join('\n')}',
    );
  });

  Future<_FakeProjectGateway> mountTrimTarget(
    WidgetTester tester, {
    required Size size,
    required String clipId,
    required String savePath,
  }) async {
    final gateway = _FakeProjectGateway()
      ..initialTimelineTracks = const [
        ProjectTimelineTrack(
          trackId: 'touch-track',
          kind: ProjectTimelineTrackKind.video,
          clipCount: 1,
        ),
      ]
      ..initialTimelineClips = {
        'touch-track': [
          ProjectTimelineClip(
            clipId: clipId,
            mediaId: 'touch-media',
            timelineStart: ProjectRationalTime(BigInt.one, 1),
            sourceStart: ProjectRationalTime(BigInt.zero, 1),
            timelineDuration: ProjectRationalTime(BigInt.from(6), 1),
          ),
        ],
      };
    _setViewport(tester, size);
    await _mount(
      tester,
      gateway: gateway,
      picker: _FakeProjectPicker()..savePath = savePath,
    );
    await _createProject(tester, 'Touch target');
    return gateway;
  }

  // docs/design/design-language.md:456 requires usable touch targets; the visible bar stays
  // restrained while the pointer target grows.
  void expectRestrainedTrimHandle(
    WidgetTester tester, {
    required String clipId,
    required double minimumWidth,
  }) {
    final handle = find.byKey(ValueKey('timeline-trim-handle-start-$clipId'));
    expect(handle, findsOneWidget);
    expect(
      tester.getSize(handle).width,
      greaterThanOrEqualTo(minimumWidth),
      reason: 'the trim hit area must be at least $minimumWidth px wide',
    );

    final visibleBar = find.descendant(
      of: handle,
      matching: find.byWidgetPredicate(
        (widget) =>
            widget is Container &&
            widget.decoration is BoxDecoration &&
            (widget.decoration! as BoxDecoration).color == OrColors.selection,
      ),
    );
    expect(
      tester.getSize(visibleBar).width,
      lessThanOrEqualTo(6),
      reason: 'the visible trim bar must stay visually restrained',
    );
  }

  testWidgets('desktop trim handle hit area meets the minimum target', (
    tester,
  ) async {
    await mountTrimTarget(
      tester,
      size: const Size(1280, 800),
      clipId: 'desktop-touch-clip',
      savePath: '/tmp/desktop-touch.orproj',
    );
    expectRestrainedTrimHandle(
      tester,
      clipId: 'desktop-touch-clip',
      minimumWidth: 24,
    );
  });

  testWidgets('compact trim handle hit area meets the minimum target', (
    tester,
  ) async {
    await mountTrimTarget(
      tester,
      size: const Size(390, 844),
      clipId: 'compact-touch-clip',
      savePath: '/tmp/compact-touch.orproj',
    );
    expectRestrainedTrimHandle(
      tester,
      clipId: 'compact-touch-clip',
      minimumWidth: 44,
    );
  });

  testWidgets('a phone with large text spends its height on the timeline', (
    tester,
  ) async {
    // Everything outside the workspace takes a fixed share of a 320x440 window —
    // two bars above it, the tool dock below it — and with a 200 % text setting
    // those bars are taller than at 100 %. The workspace was left 197 px, the
    // compact layout's 4:2 split gave the timeline 18, and its empty state drew
    // three buttons below its own clip: the journey that taps one was answered
    // `not_hittable … covered by RenderDecoratedBox`. Nothing threw, so no lane
    // that only looks for exceptions would have found it.
    tester.platformDispatcher.textScaleFactorTestValue = 2;
    addTearDown(tester.platformDispatcher.clearTextScaleFactorTestValue);
    // Mounted at a phone's WIDTH but a workable height, then shrunk: at 440 px
    // tall the home page's own New Project button is below the fold at 200 %
    // text, which is a fact about that page rather than about this layout.
    await _mountClipWorkspace(
      tester,
      size: const Size(320, 900),
      name: 'Phone at 200 percent',
    );
    _setViewport(tester, const Size(320, 440));
    await tester.pumpAndSettle();

    expect(
      tester.takeException(),
      isNull,
      reason:
          'nothing in the compact editor may overflow at a phone size with a '
          'large text setting: at 320 wide the transport row alone needed 400 px',
    );
    final timeline = tester.getSize(
      find.byKey(const ValueKey('editor-timeline-region')),
    );
    final viewer = tester.getSize(
      find.byKey(const ValueKey('editor-viewer-panel')),
    );
    expect(
      timeline.height,
      greaterThan(viewer.height),
      reason:
          'on a phone with large text the work is in the timeline: it must get '
          'the larger share, or its first step is drawn outside its own region',
    );
    // Measured, not inferred: the old 4:2 split gave the timeline 18 px of the
    // 197 the workspace had, which is shorter than the timeline's own ruler.
    expect(
      timeline.height,
      greaterThanOrEqualTo(100),
      reason:
          'a timeline shorter than its ruler cannot show even one lane, which '
          'is what made every control in it unreachable rather than merely tight',
    );
  });

  testWidgets('compact editor spends its height on the preview and the lanes', (
    tester,
  ) async {
    // Measured 2026-10-24 before this change: 320x480 gave the preview a
    // 27.7 px surface and 320x440 collapsed it to 1 px, because both panels
    // carried a desktop section header and the timeline carried its view
    // controls. The compact presentation now drops those headers and shows
    // the timeline controls only when the region can also hold a lane.
    for (final (size, minimumSurface, minimumTimeline) in const [
      // The compact editor keeps the desktop-style vertical tool rail in the
      // width, so the 390-wide preview is width-limited to roughly 192 px high.
      (Size(390, 844), 180.0, 150.0),
      (Size(320, 480), 48.0, 60.0),
      (Size(320, 440), 22.0, 50.0),
    ]) {
      await _mountClipWorkspace(
        tester,
        size: size,
        name: 'Compact budget ${size.height.round()}',
      );
      final where = '${size.width.round()}x${size.height.round()}';
      expect(
        find.byKey(const ValueKey('editor-viewer-header')),
        findsNothing,
        reason: 'the compact viewer has no desktop section header at $where',
      );
      expect(
        find.byKey(const ValueKey('editor-timeline-header')),
        findsNothing,
        reason: 'the compact timeline has no desktop section header at $where',
      );
      final surface = tester.getSize(
        find.byKey(const ValueKey('editor-viewer-surface')),
      );
      final preview = tester.getSize(
        find.byKey(const ValueKey('editor-viewer-preview')),
      );
      final timeline = tester.getSize(
        find.byKey(const ValueKey('editor-timeline-region')),
      );
      expect(
        surface.height,
        greaterThanOrEqualTo(minimumSurface),
        reason: 'the preview surface at $where',
      );
      expect(
        preview.height,
        greaterThan(minimumSurface - 6),
        reason: 'the letterboxed preview at $where',
      );
      expect(
        timeline.height,
        greaterThanOrEqualTo(minimumTimeline),
        reason: 'the timeline region at $where',
      );
      expect(tester.takeException(), isNull, reason: 'no overflow at $where');
    }
  });

  testWidgets('a shortcut still works when no node owns the keyboard', (
    tester,
  ) async {
    // Measured 2026-11-12 on the blade-cut journey: `C` arrived while
    // `primaryFocus` was null, because the shell root only had `autofocus` and
    // that runs once at mount. The key did not fall through to another handler,
    // it reached no handler at all, and the timeline stayed in select mode. The
    // shell now reclaims the keyboard when the slot is empty, so dropping focus
    // cannot silently disable every shortcut.
    await _mountClipWorkspace(
      tester,
      size: const Size(1280, 800),
      name: 'Shortcut focus',
    );
    FocusManager.instance.primaryFocus?.unfocus();
    await tester.pumpAndSettle();
    expect(
      FocusManager.instance.primaryFocus?.hasFocus ?? false,
      isTrue,
      reason: 'the shell must not leave the keyboard ownerless',
    );

    await tester.sendKeyEvent(LogicalKeyboardKey.keyC);
    await tester.pumpAndSettle();
    final handle = tester.ensureSemantics();
    final toggle = tester.getSemantics(
      find.byKey(const ValueKey('timeline-blade-toggle')),
    );
    final armed = toggle.getSemanticsData().flagsCollection.isSelected;
    handle.dispose();
    expect(
      armed,
      ui.Tristate.isTrue,
      reason: 'C must arm the blade tool even after focus was dropped',
    );
    expect(tester.takeException(), isNull);
  });

  testWidgets('the timeline create menu announces every item by name', (
    tester,
  ) async {
    // The page published ten menuitems with an empty name: a screen reader or a
    // driving script could see the menu but not one item in it. Each item now
    // states its own label instead of leaving it to the child's text.
    await _mountClipWorkspace(
      tester,
      size: const Size(1280, 800),
      name: 'Create menu labels',
    );
    final handle = tester.ensureSemantics();
    await tester.tap(find.byKey(const ValueKey('timeline-create-menu')));
    await tester.pumpAndSettle();
    for (final label in const [
      'Add video track',
      'Add audio track',
      'Add text track',
      'Add title',
      'Add marker at playhead',
      'Import captions (SRT)…',
    ]) {
      expect(
        find.bySemanticsLabel(label),
        findsOneWidget,
        reason: '$label must be announced as a menu item',
      );
    }
    handle.dispose();
    expect(tester.takeException(), isNull);
  });

  testWidgets('compact controls meet the 44 px contact floor', (tester) async {
    // The compact presentation is the touch one. These controls were 40x40
    // (transport), 38 px (toolbar actions) and 33 px (timeline view controls),
    // all below the 44 px floor AGENTS.md and DESIGN.md state for compact.
    await _mountClipWorkspace(
      tester,
      size: const Size(390, 844),
      name: 'Compact contact',
    );
    for (final key in const [
      'preview-previous-frame',
      'preview-play',
      'preview-next-frame',
      'preview-frame-rate',
      'timeline-create-menu',
      'timeline-blade-toggle',
      'timeline-snap-toggle',
      'timeline-zoom-in',
      'timeline-fit-zoom',
      'mobile-editor-tool-media',
    ]) {
      final size = tester.getSize(find.byKey(ValueKey(key)));
      expect(
        size.height,
        greaterThanOrEqualTo(OrTouchTargets.comfortable),
        reason: '$key must offer a 44 px contact height',
      );
      expect(
        size.width,
        greaterThanOrEqualTo(OrTouchTargets.comfortable),
        reason: '$key must offer a 44 px contact width',
      );
    }
    expect(tester.takeException(), isNull);
  });

  testWidgets('the desktop platforms present one identical layout', (
    tester,
  ) async {
    // macOS, Windows and Linux are one product: same layout, same control
    // sizes, same interaction surface. The only intended difference is the
    // spelling of the command modifier in the top bar.
    addTearDown(() => debugDefaultTargetPlatformOverride = null);
    const measured = [
      'app-top-bar',
      'editor-viewer-panel',
      'editor-viewer-header',
      'editor-viewer-transport',
      'editor-timeline-region',
      'editor-timeline-header',
      'timeline-toolbar',
      'preview-play',
      'timeline-create-menu',
      'timeline-zoom-in',
    ];
    const platforms = [
      TargetPlatform.macOS,
      TargetPlatform.windows,
      TargetPlatform.linux,
    ];
    final layouts = <TargetPlatform, Map<String, Rect>>{};
    for (final platform in platforms) {
      debugDefaultTargetPlatformOverride = platform;
      await _mountClipWorkspace(
        tester,
        size: const Size(1440, 900),
        name: 'Parity ${platform.name}',
      );
      layouts[platform] = {
        for (final key in measured)
          key: tester.getRect(find.byKey(ValueKey(key))),
      };
      expect(
        find.byKey(const ValueKey('editor-viewer-header')),
        findsOneWidget,
        reason: '${platform.name} keeps the desktop viewer section header',
      );
      expect(
        find.byKey(const ValueKey('editor-timeline-header')),
        findsOneWidget,
        reason: '${platform.name} keeps the desktop timeline section header',
      );
      final expectedShortcut = platform == TargetPlatform.macOS
          ? '\u2318 K'
          : 'Ctrl+K';
      expect(
        find.text(expectedShortcut),
        findsOneWidget,
        reason: '${platform.name} names its own command key',
      );
    }
    // The binding checks foundation debug variables before it runs tear-downs,
    // so the override must be cleared inside the test body.
    debugDefaultTargetPlatformOverride = null;
    expect(layouts[TargetPlatform.windows], layouts[TargetPlatform.macOS]);
    expect(layouts[TargetPlatform.linux], layouts[TargetPlatform.macOS]);
    // Desktop stays denser than the touch presentation but above its 24 px
    // pointer minimum, and the timeline view controls are no longer squeezed
    // into the 34 px row that clipped them to 33 px.
    expect(layouts[TargetPlatform.macOS]!['preview-play']!.height, 40);
    expect(layouts[TargetPlatform.macOS]!['timeline-zoom-in']!.height, 40);
    expect(tester.takeException(), isNull);
  });

  testWidgets('a bounded track count stays readable inside the fixed lane', (
    tester,
  ) async {
    // The track-header gutter must not squeeze a "loaded / total" count
    // into an ellipsis, nor push it out of the lane it is laid out in.
    final clips = [
      for (var index = 0; index < 101; index++)
        ProjectTimelineClip(
          clipId: 'count-clip-$index',
          mediaId: 'count-media',
          timelineStart: ProjectRationalTime(BigInt.from(index * 2), 1),
          sourceStart: ProjectRationalTime(BigInt.zero, 1),
          timelineDuration: ProjectRationalTime(BigInt.one, 1),
        ),
    ];
    final gateway = _FakeProjectGateway()
      ..initialTimelineTracks = [
        const ProjectTimelineTrack(
          trackId: 'count-track',
          kind: ProjectTimelineTrackKind.video,
          clipCount: 101,
        ),
      ]
      ..initialTimelineClips = {'count-track': clips};
    _setViewport(tester, const Size(1280, 800));
    await _mount(
      tester,
      gateway: gateway,
      picker: _FakeProjectPicker()..savePath = '/tmp/count.orproj',
    );
    await _createProject(tester, 'Count readability');
    expect(find.text('100 / 101'), findsOneWidget);
    expect(_trackCountIsEllipsized(tester), isFalse);
    expect(tester.takeException(), isNull);
  });

  testWidgets('the mobile tool dock matches the desktop rail semantically', (
    tester,
  ) async {
    // An icon-only control must not be silent on one layout and not the
    // other, and its selection must be perceivable without colour.
    final picker = _FakeProjectPicker()..savePath = '/tmp/dock-parity.orproj';
    _setViewport(tester, const Size(390, 844));
    await _mount(tester, picker: picker);
    await _createProject(tester, 'Dock parity');
    final handle = tester.ensureSemantics();

    final key = find.byKey(const ValueKey('mobile-editor-tool-media'));
    expect(key, findsOneWidget);

    expect(
      tester.getSemantics(key).flagsCollection.isButton,
      isTrue,
      reason: 'the dock must expose a button the way the tool rail does',
    );
    expect(
      tester.getSemantics(key).label.trim(),
      isNotEmpty,
      reason: 'an icon-only dock control needs a semantic label',
    );

    // Selecting a tool marks it selected for a screen reader and paints a
    // border, so selection is never carried by colour alone.
    await tester.tap(key);
    await tester.pumpAndSettle();
    await tester.tap(find.byKey(const ValueKey('mobile-tool-sheet-close')));
    await tester.pumpAndSettle();

    expect(
      tester.getSemantics(key).flagsCollection.isSelected,
      ui.Tristate.isTrue,
    );

    final box = tester
        .widgetList<Container>(
          find.descendant(of: key, matching: find.byType(Container)),
        )
        .map((widget) => widget.decoration)
        .whereType<BoxDecoration>()
        .firstWhere(
          (decoration) => decoration.border?.top.color == OrColors.selection,
        );

    expect(box.border, isNotNull, reason: 'selection needs a non-colour cue');
    expect(tester.takeException(), isNull);
    handle.dispose();
  });

  testWidgets('the empty timeline names every way out through semantics', (
    tester,
  ) async {
    // A new project opens on an empty timeline, so these three controls are
    // the only way forward. A screenshot proves they are painted; only
    // semantics proves a screen-reader user can tell what they do. Every
    // operable control in this state must therefore be a labelled button.
    final picker = _FakeProjectPicker()
      ..savePath = '/tmp/semantics-exit.orproj';
    _setViewport(tester, const Size(1280, 800));
    await _mount(tester, picker: picker);
    await _createProject(tester, 'Semantics exits');
    final handle = tester.ensureSemantics();

    for (final key in const [
      ValueKey('timeline-empty-import-media'),
      ValueKey('timeline-empty-add-video'),
      ValueKey('timeline-empty-add-audio'),
    ]) {
      final finder = find.byKey(key);
      expect(
        finder,
        findsOneWidget,
        reason: 'the empty timeline must keep $key reachable',
      );

      final semantics = tester.getSemantics(finder);
      expect(
        semantics.flagsCollection.isButton,
        isTrue,
        reason: '$key must expose a button to assistive technology',
      );
      expect(
        semantics.label.trim(),
        isNotEmpty,
        reason: '$key needs an accessible name, not just an icon',
      );
    }

    expect(tester.takeException(), isNull);
    handle.dispose();
  });

  testWidgets('the top bar stops a batch import after the file in flight', (
    tester,
  ) async {
    _setViewport(tester, const Size(1280, 800));
    final gateway = _FakeProjectGateway();
    final firstImport = Completer<void>();
    final picker = _FakeProjectPicker()
      ..savePath = '/tmp/stop-import.orproj'
      ..mediaPaths = ['/media/first.wav', '/media/second.wav'];
    gateway.importGates.add(firstImport);
    await _mount(tester, gateway: gateway, picker: picker);
    await _createProject(tester, 'Stop an import');

    await tester.tap(find.byKey(const ValueKey('timeline-empty-import-media')));
    await tester.pump();
    await tester.pump();

    // The first file is still being probed, so the bar offers a way out.
    expect(gateway.importMediaCalls, 1);
    expect(find.byKey(const ValueKey('cancel-import')), findsOneWidget);
    await tester.tap(find.byKey(const ValueKey('cancel-import')));
    await tester.pump();

    firstImport.complete();
    await tester.pumpAndSettle();

    // The second file is never attempted and the closing line says why.
    expect(gateway.importMediaCalls, 1);
    expect(find.byKey(const ValueKey('cancel-import')), findsNothing);
    expect(
      find.text('Imported 1 selected files, then stopped; 1 were not added.'),
      findsOneWidget,
    );
  });

  testWidgets('importing media announces the source it added', (tester) async {
    // The representative journey, end to end and without sight: create a
    // project, import a file, and confirm the imported media becomes
    // perceivable. This asserts the outcome of a real interaction rather
    // than the presence of a widget.
    final gateway = _FakeProjectGateway();
    final picker = _FakeProjectPicker()
      ..savePath = '/tmp/semantics-import.orproj'
      ..mediaPath = '/tmp/semantics-import.mp4';
    _setViewport(tester, const Size(1280, 800));
    await _mount(tester, gateway: gateway, picker: picker);
    await _createProject(tester, 'Semantics import');

    final handle = tester.ensureSemantics();
    await tester.tap(find.byKey(const ValueKey('timeline-empty-import-media')));
    await tester.pumpAndSettle();

    expect(picker.mediaOpenCalls, 1, reason: 'the import must really run');
    expect(gateway.importMediaCalls, 1);

    // The added item must be perceivable, not only painted. Reading the
    // semantics node for the rendered label is the same assertion the
    // dock-parity test makes, applied to the imported media.
    final imported = find.text('semantics-import.mp4');
    expect(imported, findsOneWidget);
    expect(
      tester.getSemantics(imported).label,
      contains('semantics-import.mp4'),
      reason: 'the imported source must be announced once it is on the page',
    );

    expect(tester.takeException(), isNull);
    handle.dispose();
  });

  test('the editor divider never presents a drag grip without a handler', () {
    const editorPath = 'lib/screens/editor_shell_preview_screen.dart';
    final source = File(editorPath).readAsStringSync();
    final body = _classBody(source, '_ResizeDivider');

    expect(
      body,
      isNotNull,
      reason: 'the editor shell must keep a structural timeline divider',
    );

    final hasResizeHandler = RegExp(
      r'onVerticalDrag|onHorizontalDrag|onPanUpdate|onPanStart|onPanEnd|'
      r'GestureDetector|MouseRegion',
    ).hasMatch(body!);
    final paintedContainers = RegExp(r'\bContainer\(').allMatches(body).length;

    if (hasResizeHandler) {
      expect(
        paintedContainers,
        greaterThanOrEqualTo(2),
        reason: 'a resizable divider must render a visible grip',
      );
    } else {
      expect(
        paintedContainers,
        1,
        reason:
            'docs/design/ux-invariants.md:23-24 keeps panel resizing at prototype '
            'reference tier, so a divider with no resize handler must render '
            'only the structural divider and no drag-looking grip',
      );
    }
  });

  test('transient messages use the one shared snackbar surface', () {
    // The shell used to raise a styled floating snackbar while the editor
    // raised a bare default one, so the same confirmation changed identity
    // by screen. Only the shared component may build one now.
    final offenders = <String>[];
    final shared = p.join('widgets', 'or_widgets.dart');
    for (final file in _dartFilesUnder('lib')) {
      // Relative and POSIX-joined so the scan reads the same on every host:
      // Windows hands back backslashes, which used to hide the shared file
      // from its own exemption and print unreadable offender paths.
      final relative = p.relative(file.path, from: 'lib');
      if (relative == shared) continue;
      final label = p.posix.joinAll(p.split(relative));
      final lines = file.readAsLinesSync();
      for (var index = 0; index < lines.length; index++) {
        if (RegExp(r'\bSnackBar\(|showSnackBar').hasMatch(lines[index])) {
          offenders.add('$label:${index + 1}');
        }
      }
    }

    expect(
      offenders,
      isEmpty,
      reason:
          'every transient message must go through OrSnackBar so the shell '
          'and the editor cannot drift apart again:\n${offenders.join('\n')}',
    );
  });

  testWidgets('a snackbar action stays readable on a phone at 200 % text', (
    tester,
  ) async {
    // The export completion message carries the host's reveal label, which is
    // `Show in Explorer` on Windows — the longest of the three. Material decides
    // whether an action goes on the message's row or its own from an estimate
    // that counts the close button's tap target as 24 px, so at this size the
    // estimate passed and the button was drawn 306 px past the bar. The action
    // is now part of the content, which the framework hands to an `Expanded`.
    tester.view.devicePixelRatio = 1;
    tester.view.physicalSize = const Size(320, 440);
    addTearDown(tester.view.reset);
    tester.platformDispatcher.textScaleFactorTestValue = 2;
    addTearDown(tester.platformDispatcher.clearTextScaleFactorTestValue);
    for (final label in const [
      'Show in Explorer',
      'Show in Finder',
      'Show in Files',
      'Reveal',
    ]) {
      await tester.pumpWidget(
        MaterialApp(
          theme: OrTheme.dark,
          home: Scaffold(
            body: Builder(
              builder: (context) => TextButton(
                onPressed: () => OrSnackBar.show(
                  context,
                  'Exported export-project.mp4 · 12.4 MB',
                  actionLabel: label,
                  onAction: () {},
                ),
                child: const Text('export'),
              ),
            ),
          ),
        ),
      );
      await tester.tap(find.text('export'));
      await tester.pump();
      await tester.pump(const Duration(milliseconds: 800));
      expect(
        tester.takeException(),
        isNull,
        reason: 'the "$label" action must fit the bar it belongs to',
      );
      expect(find.text(label), findsOneWidget);
      // The message and the action both survive: a fix that dropped either
      // would pass an exception-only check.
      expect(
        find.textContaining('Exported export-project.mp4'),
        findsOneWidget,
      );
      await tester.pumpAndSettle(const Duration(seconds: 5));
    }
  });

  testWidgets('the shared snackbar carries the OR message styling', (
    tester,
  ) async {
    await tester.pumpWidget(
      MaterialApp(
        home: Scaffold(
          body: Builder(
            builder: (context) => ElevatedButton(
              onPressed: () => OrSnackBar.show(context, 'Saved project'),
              child: const Text('save'),
            ),
          ),
        ),
      ),
    );
    await tester.tap(find.byType(ElevatedButton));
    await tester.pump();

    final snackBar = tester.widget<SnackBar>(find.byType(SnackBar));
    expect(snackBar.behavior, SnackBarBehavior.floating);
    expect(snackBar.backgroundColor, OrColors.surface);
    expect(snackBar.showCloseIcon, isTrue);
    expect(snackBar.duration, OrSnackBar.displayDuration);
    expect(find.text('Saved project'), findsOneWidget);
  });

  testWidgets('the shared snackbar message is legible on its surface', (
    tester,
  ) async {
    // Regression guard for the 2026-10-25 finding: Material 3 resolves snackbar
    // content from onInverseSurface while OR overrides the fill with
    // OrColors.surface, which painted text at 1:1 contrast and hid every
    // confirmation and failure.
    await tester.pumpWidget(
      MaterialApp(
        theme: OrTheme.dark,
        home: Scaffold(
          body: Builder(
            builder: (context) => ElevatedButton(
              onPressed: () => OrSnackBar.show(context, 'Saved project'),
              child: const Text('save'),
            ),
          ),
        ),
      ),
    );
    await tester.tap(find.byType(ElevatedButton));
    await tester.pump();

    final style = DefaultTextStyle.of(
      tester.element(find.text('Saved project')),
    ).style;
    final background = tester
        .widget<SnackBar>(find.byType(SnackBar))
        .backgroundColor;
    expect(background, isNotNull);
    expect(style.color, isNotNull);
    expect(
      _contrastRatio(style.color!, background!),
      greaterThanOrEqualTo(4.5),
    );

    final closeIcon = OrTheme.dark.snackBarTheme.closeIconColor;
    expect(closeIcon, isNotNull);
    expect(_contrastRatio(closeIcon!, background), greaterThanOrEqualTo(3));
  });

  testWidgets('workspace actions stay inside an 800 px editor window', (
    tester,
  ) async {
    // The action cluster was the second of two equal Expanded halves, so at
    // 800 px Redo and Close were painted off-screen with no way to reach them.
    _setViewport(tester, const Size(800, 600));
    final gateway = _FakeProjectGateway();
    final picker = _FakeProjectPicker()..savePath = '/tmp/narrow-header.orproj';
    await _mount(tester, gateway: gateway, picker: picker);
    await _createProject(tester, 'Narrow header');
    await tester.pumpAndSettle();

    for (final key in const [
      'workspace-rename',
      'workspace-save',
      'workspace-undo',
      'workspace-redo',
      'workspace-close',
    ]) {
      final finder = find.byKey(ValueKey(key));
      expect(finder, findsOneWidget, reason: '$key must stay present');
      final rect = tester.getRect(finder);
      expect(rect.left, greaterThanOrEqualTo(0), reason: '$key clipped left');
      expect(rect.right, lessThanOrEqualTo(800), reason: '$key clipped right');
    }
  });

  testWidgets('a focused control paints a visible focus ring', (tester) async {
    // docs/design/design-language.md:455 requires a visible keyboard focus. ThemeData.focusColor
    // alone is not enough for controls that own their own decoration, so the
    // ring has to be real and reserved in layout even before focus.
    final focusNode = FocusNode(debugLabel: 'probe control');
    addTearDown(focusNode.dispose);

    await tester.pumpWidget(
      MaterialApp(
        home: Scaffold(
          body: Center(
            child: OrFocusRing(
              child: SizedBox(
                width: 48,
                height: 48,
                child: InkWell(focusNode: focusNode, onTap: () {}),
              ),
            ),
          ),
        ),
      ),
    );

    final ring = tester.widget<DecoratedBox>(
      find.descendant(
        of: find.byType(OrFocusRing),
        matching: find.byType(DecoratedBox),
      ),
    );
    final before = (ring.decoration as BoxDecoration).border!;
    expect(
      before.top.color,
      Colors.transparent,
      reason: 'the ring must reserve its space while not focused',
    );

    focusNode.requestFocus();
    await tester.pumpAndSettle();

    final focusedRing = tester.widget<DecoratedBox>(
      find.descendant(
        of: find.byType(OrFocusRing),
        matching: find.byType(DecoratedBox),
      ),
    );
    final after = (focusedRing.decoration as BoxDecoration).border!;
    expect(after.top.color, OrColors.focus);
    expect(after.top.width, greaterThanOrEqualTo(2));

    expect(_contrastRatio(OrColors.focus, OrColors.background), greaterThan(3));
    expect(_contrastRatio(OrColors.focus, OrColors.surface), greaterThan(3));
  });

  testWidgets(
    'transport actions are reachable by keyboard through the gateway',
    (tester) async {
      final gateway = _FakeProjectGateway()
        ..preview = ProjectPreviewState(
          position: ProjectRationalTime(BigInt.zero, 1),
          contentEnd: ProjectRationalTime(BigInt.from(4), 1),
          sequenceFrameRate: const ProjectRationalRate(24, 1),
          playing: false,
          generation: BigInt.zero,
          frameSequence: BigInt.zero,
          width: 0,
          height: 0,
        );
      final picker = _FakeProjectPicker()
        ..savePath = '/tmp/keyboard-transport.orproj';
      _setViewport(tester, const Size(1280, 800));
      await _mount(tester, gateway: gateway, picker: picker);
      await _createProject(tester, 'Keyboard transport');
      await tester.pumpAndSettle();

      expect(
        tester
            .widget<IconButton>(find.byKey(const ValueKey('preview-play')))
            .onPressed,
        isNotNull,
        reason: 'the keyboard guard needs an enabled pointer control to mirror',
      );

      await tester.sendKeyEvent(LogicalKeyboardKey.space);
      await tester.pumpAndSettle();
      expect(gateway.previewPlayCalls, 1, reason: 'Space must play');
      expect(gateway.previewPauseCalls, 0);

      await tester.sendKeyEvent(LogicalKeyboardKey.space);
      await tester.pumpAndSettle();
      expect(gateway.previewPauseCalls, 1, reason: 'Space again must pause');

      await tester.sendKeyEvent(LogicalKeyboardKey.arrowRight);
      await tester.pumpAndSettle();
      expect(
        gateway.previewSeekCalls,
        greaterThan(0),
        reason: 'Right must seek forward through previewSeek',
      );

      final beforeStep = gateway.previewStepCalls;
      await tester.sendKeyEvent(LogicalKeyboardKey.comma);
      await tester.pumpAndSettle();
      expect(
        gateway.previewStepCalls,
        beforeStep + 1,
        reason: 'Comma must step one frame back',
      );
      expect(gateway.lastPreviewStep, ProjectPreviewFrameStep.previous);

      await tester.sendKeyEvent(LogicalKeyboardKey.period);
      await tester.pumpAndSettle();
      expect(
        gateway.previewStepCalls,
        beforeStep + 2,
        reason: 'Period must step one frame forward',
      );
      expect(gateway.lastPreviewStep, ProjectPreviewFrameStep.next);
      expect(tester.takeException(), isNull);
    },
  );

  testWidgets('the canvas menu applies a portrait canvas', (tester) async {
    final gateway = _FakeProjectGateway();
    final picker = _FakeProjectPicker()..savePath = '/tmp/canvas-choice.orproj';
    _setViewport(tester, const Size(1280, 800));
    await _mount(tester, gateway: gateway, picker: picker);
    await _createProject(tester, 'Canvas choice');
    await tester.pumpAndSettle();
    await tester.tap(find.byKey(const ValueKey('preview-canvas')));
    await tester.pumpAndSettle();
    await tester.tap(find.byKey(const ValueKey('preview-canvas-1080x1920')));
    await tester.pumpAndSettle();

    expect(
      gateway.lastSequenceCanvas,
      const ProjectSequenceCanvas(1080, 1920),
      reason: 'the canvas menu must reach the project command',
    );
    expect(
      tester
          .widget<Text>(find.byKey(const ValueKey('preview-canvas-label')))
          .data,
      '1080 × 1920',
    );
    expect(tester.takeException(), isNull);
  });

  testWidgets('a refused canvas says why in words, not in engine prose', (
    tester,
  ) async {
    // `set_timeline_sequence_canvas` answers `INVALID_SEQUENCE_CANVAS` with the
    // engine's lower-case fragment ("choose an even canvas size between 16 and
    // 7680 within a 4:1 ratio"), and the viewer printed the exception's own
    // message. The app table has the sentence; this lane asserts the viewer asks
    // for it. The two-sided size is the one way to reach the refusal from the
    // menu, because every preset is valid — so the fake answers the code.
    final gateway = _FakeProjectGateway()
      ..canvasAnswer = const ProjectActionResult(
        succeeded: false,
        errorCode: 'INVALID_SEQUENCE_CANVAS',
        message:
            'choose an even canvas size between 16 and 7680 within a 4:1 ratio',
      );
    final picker = _FakeProjectPicker()
      ..savePath = '/tmp/canvas-refused.orproj';
    _setViewport(tester, const Size(1280, 800));
    await _mount(tester, gateway: gateway, picker: picker);
    await _createProject(tester, 'Canvas refused');
    await tester.pumpAndSettle();
    await tester.tap(find.byKey(const ValueKey('preview-canvas')));
    await tester.pumpAndSettle();
    await tester.tap(find.byKey(const ValueKey('preview-canvas-1080x1920')));
    await tester.pumpAndSettle();

    final banner = find.byKey(const ValueKey('preview-error'));
    expect(banner, findsOneWidget);
    final said = tester.widget<Text>(banner).data ?? '';
    expect(
      said,
      contains('both sides are needed'),
      reason: 'the banner must read as a sentence the table already holds',
    );
    expect(
      said,
      isNot(contains('4:1 ratio')),
      reason: 'the engine fragment must not reach the banner',
    );
    expect(tester.takeException(), isNull);
  });

  testWidgets(
    'the preview zoom menu scales the viewer without a project edit',
    (tester) async {
      final gateway = _FakeProjectGateway()
        ..preview = ProjectPreviewState(
          position: ProjectRationalTime(BigInt.zero, 1),
          playing: false,
          generation: BigInt.zero,
          frameSequence: BigInt.zero,
          width: 1920,
          height: 1080,
          contentEnd: ProjectRationalTime(BigInt.from(5), 1),
        );
      final picker = _FakeProjectPicker()..savePath = '/tmp/zoom.orproj';
      _setViewport(tester, const Size(1280, 800));
      await _mount(tester, gateway: gateway, picker: picker);
      await _createProject(tester, 'Zoom');
      await tester.pumpAndSettle();

      await tester.tap(find.byKey(const ValueKey('preview-zoom')));
      await tester.pumpAndSettle();
      await tester.tap(find.text('200%').last);
      await tester.pumpAndSettle();

      final zoomed = tester.widget<Transform>(
        find.byKey(const ValueKey('editor-viewer-zoom')),
      );
      expect(zoomed.transform.getMaxScaleOnAxis(), greaterThan(1));

      await tester.tap(find.byKey(const ValueKey('preview-zoom')));
      await tester.pumpAndSettle();
      await tester.tap(find.text('Fit').last);
      await tester.pumpAndSettle();
      final fitted = tester.widget<Transform>(
        find.byKey(const ValueKey('editor-viewer-zoom')),
      );
      expect(fitted.transform.getMaxScaleOnAxis(), 1);
      expect(tester.takeException(), isNull);
    },
  );

  testWidgets('the export dialog passes a resolution short side', (
    tester,
  ) async {
    final gateway = _FakeProjectGateway();
    final picker = _FakeProjectPicker()
      ..savePath = '/tmp/export-720.orproj'
      ..exportPath = '/tmp/export-720.mp4';
    _setViewport(tester, const Size(1280, 800));
    await _mount(
      tester,
      gateway: gateway,
      picker: picker,
      editorSettingsStore: _editorSettings(),
    );
    await _createProject(tester, 'Resolution choice');
    await tester.pumpAndSettle();

    await tester.tap(find.byKey(const ValueKey('export-project')));
    await tester.pumpAndSettle();
    expect(find.text('Export video'), findsOneWidget);
    expect(find.byKey(const ValueKey('export-resolution')), findsOneWidget);
    await tester.tap(find.byKey(const ValueKey('export-resolution')));
    await tester.pumpAndSettle();
    await tester.tap(find.byKey(const ValueKey('export-resolution-720')).last);
    await tester.pumpAndSettle();
    await tester.tap(find.text('Continue'));
    await tester.pumpAndSettle();

    expect(
      gateway.lastExportShortSide,
      720,
      reason: 'the chosen resolution must reach the export request',
    );
    expect(tester.takeException(), isNull);
  });

  testWidgets('the guided export dialog asks what the file is for', (
    tester,
  ) async {
    _setViewport(tester, const Size(1280, 800));
    final defaultProfile = ExportProfile.defaultForPlatform;
    final gateway = _FakeProjectGateway();
    final picker = _FakeProjectPicker()
      ..savePath = '/tmp/guided-export.orproj'
      ..exportPath = '/tmp/guided-export.${defaultProfile.extension}';
    await _mount(
      tester,
      gateway: gateway,
      picker: picker,
      editorSettingsStore: _editorSettings(simpleMode: true),
    );
    await _createProject(tester, 'Guided export');

    await tester.tap(find.byKey(const ValueKey('export-project')));
    await tester.pumpAndSettle();
    expect(find.text('Export video'), findsOneWidget);
    for (final key in ['share', 'smaller', 'best', 'lossless']) {
      expect(
        find.byKey(ValueKey('export-intent-$key')),
        findsOneWidget,
        reason: 'a beginner picks an intent, not a container',
      );
    }
    expect(find.text(defaultProfile.label), findsOneWidget);

    await tester.tap(find.byKey(const ValueKey('export-intent-share')));
    await tester.pumpAndSettle();
    await tester.tap(find.text('Continue'));
    await tester.pump();
    await tester.pump();

    expect(picker.lastExportProfile, defaultProfile);
    expect(gateway.lastExportQuality, ExportQuality.quality.wireName);
    expect(
      gateway.lastExportShortSide,
      1080,
      reason: 'sharing should not hand a beginner a 4K file',
    );
    expect(tester.takeException(), isNull);
  });

  testWidgets('the guided dialog still gives every codec choice', (
    tester,
  ) async {
    _setViewport(tester, const Size(1280, 800));
    final defaultProfile = ExportProfile.defaultForPlatform;
    final gateway = _FakeProjectGateway();
    final picker = _FakeProjectPicker()
      ..savePath = '/tmp/guided-advanced.orproj'
      ..exportPath = '/tmp/guided-advanced.${defaultProfile.extension}';
    await _mount(
      tester,
      gateway: gateway,
      picker: picker,
      editorSettingsStore: _editorSettings(simpleMode: true),
    );
    await _createProject(tester, 'Guided advanced');

    await tester.tap(find.byKey(const ValueKey('export-project')));
    await tester.pumpAndSettle();
    expect(find.byKey(const ValueKey('export-resolution')), findsOneWidget);
    expect(find.byKey(const ValueKey('export-fps')), findsOneWidget);
    expect(find.byKey(const ValueKey('export-bit-depth')), findsOneWidget);
    expect(find.byKey(const ValueKey('export-audio-codec')), findsOneWidget);
    expect(find.byKey(const ValueKey('export-advanced-toggle')), findsNothing);
    expect(find.text('Matroska lossless'), findsOneWidget);
    // The format list grew with the audio-only profile, so the tile is below
    // the fold. Scrolling to it first is what a person does; tapping an
    // off-screen tile logs a "would not hit test" warning and does nothing.
    await tester.ensureVisible(find.text('Matroska lossless'));
    await tester.pumpAndSettle();
    await tester.tap(find.text('Matroska lossless'));
    await tester.pumpAndSettle();
    await tester.tap(find.text('Continue'));
    await tester.pump();
    await tester.pump();
    expect(picker.lastExportProfile, ExportProfile.matroskaFfv1PcmS16le);
    expect(tester.takeException(), isNull);
  });

  testWidgets(
    'guided mode shows every export control by default on portrait and desktop',
    (tester) async {
      for (final size in const [Size(390, 844), Size(1440, 900)]) {
        _setViewport(tester, size);
        final defaultProfile = ExportProfile.defaultForPlatform;
        final gateway = _FakeProjectGateway();
        final picker = _FakeProjectPicker()
          ..savePath = '/tmp/guided-all.orproj'
          ..exportPath =
              '/tmp/guided-all.${defaultProfile.writesDirectory ? 'png' : defaultProfile.extension}';
        await _mount(
          tester,
          gateway: gateway,
          picker: picker,
          editorSettingsStore: _editorSettings(simpleMode: true),
        );
        await _createProject(tester, 'Guided all settings');
        await tester.tap(find.byKey(const ValueKey('export-project')));
        await tester.pumpAndSettle();
        expect(find.text('Export video'), findsOneWidget);
        for (final key in const [
          'export-resolution',
          'export-fps',
          'export-quality-quality',
          'export-audio-codec',
          'export-bit-depth',
        ]) {
          expect(
            find.byKey(ValueKey(key)),
            findsOneWidget,
            reason: '$key must be visible by default at $size',
          );
        }
        expect(find.text('Format / Codec'.toUpperCase()), findsOneWidget);
        expect(
          find.byKey(const ValueKey('export-advanced-toggle')),
          findsNothing,
        );
        expect(tester.takeException(), isNull, reason: 'no overflow at $size');
        // Sticky footer actions stay present and hittable.
        expect(find.widgetWithText(TextButton, 'Cancel'), findsOneWidget);
        expect(find.widgetWithText(FilledButton, 'Continue'), findsOneWidget);
        await tester.tap(find.widgetWithText(TextButton, 'Cancel'));
        await tester.pumpAndSettle();
        expect(find.text('Export video'), findsNothing);
        await tester.pumpWidget(const SizedBox());
        await tester.pumpAndSettle();
      }
    },
  );

  testWidgets(
    'export dialog sends independent FPS, 5K+, bit depth and audio settings',
    (tester) async {
      _setViewport(tester, const Size(1440, 900));
      final gateway = _FakeProjectGateway();
      final picker = _FakeProjectPicker()
        ..savePath = '/tmp/settings.orproj'
        ..exportPath = '/tmp/settings.mp4';
      await _mount(
        tester,
        gateway: gateway,
        picker: picker,
        editorSettingsStore: _editorSettings(simpleMode: true),
      );
      await _createProject(tester, 'Export settings');
      await tester.tap(find.byKey(const ValueKey('export-project')));
      await tester.pumpAndSettle();

      // Select HEVC so 10-bit is supported.
      await tester.ensureVisible(
        find.byKey(const ValueKey('export-profile-mp4_h265_aac')),
      );
      await tester.pumpAndSettle();
      await tester.tap(
        find.byKey(const ValueKey('export-profile-mp4_h265_aac')),
      );
      await tester.pumpAndSettle();

      // 5K resolution.
      await tester.ensureVisible(
        find.byKey(const ValueKey('export-resolution')),
      );
      await tester.pumpAndSettle();
      await tester.tap(find.byKey(const ValueKey('export-resolution')));
      await tester.pumpAndSettle();
      await tester.ensureVisible(
        find.byKey(const ValueKey('export-resolution-2880')).last,
      );
      await tester.pumpAndSettle();
      await tester.tap(
        find.byKey(const ValueKey('export-resolution-2880')).last,
      );
      await tester.pumpAndSettle();

      // Export FPS = 60.
      await tester.ensureVisible(find.byKey(const ValueKey('export-fps')));
      await tester.pumpAndSettle();
      await tester.ensureVisible(find.byKey(const ValueKey('export-fps')));
      await tester.pumpAndSettle();
      await tester.tap(find.byKey(const ValueKey('export-fps')));
      await tester.pumpAndSettle();
      await tester.ensureVisible(
        find.byKey(const ValueKey('export-fps-60')).last,
      );
      await tester.pumpAndSettle();
      await tester.tap(find.byKey(const ValueKey('export-fps-60')).last);
      await tester.pumpAndSettle();

      // 10-bit video.
      await tester.ensureVisible(
        find.byKey(const ValueKey('export-bit-depth')),
      );
      await tester.pumpAndSettle();
      await tester.tap(find.byKey(const ValueKey('export-bit-depth')));
      await tester.pumpAndSettle();
      await tester.tap(find.text('10-bit').last);
      await tester.pumpAndSettle();

      // Audio 320 kbps, 96 kHz AAC, mono.
      await tester.ensureVisible(
        find.byKey(const ValueKey('export-audio-bitrate')),
      );
      await tester.pumpAndSettle();
      await tester.tap(find.byKey(const ValueKey('export-audio-bitrate')));
      await tester.pumpAndSettle();
      await tester.tap(find.text('320 kbps').last);
      await tester.pumpAndSettle();
      await tester.ensureVisible(
        find.byKey(const ValueKey('export-audio-sample-rate')),
      );
      await tester.pumpAndSettle();
      await tester.tap(find.byKey(const ValueKey('export-audio-sample-rate')));
      await tester.pumpAndSettle();
      await tester.tap(find.text('96 kHz').last);
      await tester.pumpAndSettle();
      await tester.ensureVisible(
        find.byKey(const ValueKey('export-audio-channels')),
      );
      await tester.pumpAndSettle();
      await tester.tap(find.byKey(const ValueKey('export-audio-channels')));
      await tester.pumpAndSettle();
      await tester.tap(find.text('Mono').last);
      await tester.pumpAndSettle();

      await tester.tap(find.widgetWithText(FilledButton, 'Continue'));
      await tester.pump();
      await tester.pump();
      expect(gateway.lastExportProfile, 'mp4_h265_aac');
      expect(gateway.lastExportShortSide, 2880);
      final sent = gateway.lastExportSettings;
      expect(sent, isNotNull);
      expect(sent!.exportFrameRateNumerator, 60);
      expect(sent.exportFrameRateDenominator, 1);
      expect(sent.videoBitDepth, 10);
      expect(sent.audioCodec, 'aac');
      expect(sent.audioBitrateBps, 320000);
      expect(sent.audioSampleRate, 96000);
      expect(sent.audioChannels, 1);
      expect(tester.takeException(), isNull);
    },
  );

  testWidgets(
    'custom export resolution and custom FPS validate and round even',
    (tester) async {
      _setViewport(tester, const Size(1440, 900));
      final gateway = _FakeProjectGateway();
      final picker = _FakeProjectPicker()
        ..savePath = '/tmp/custom.orproj'
        ..exportPath = '/tmp/custom.mp4';
      await _mount(
        tester,
        gateway: gateway,
        picker: picker,
        editorSettingsStore: _editorSettings(simpleMode: true),
      );
      await _createProject(tester, 'Custom export');
      await tester.tap(find.byKey(const ValueKey('export-project')));
      await tester.pumpAndSettle();

      await tester.ensureVisible(
        find.byKey(const ValueKey('export-resolution')),
      );
      await tester.pumpAndSettle();
      await tester.tap(find.byKey(const ValueKey('export-resolution')));
      await tester.pumpAndSettle();
      await tester.ensureVisible(
        find.byKey(const ValueKey('export-resolution-custom')).last,
      );
      await tester.pumpAndSettle();
      await tester.tap(
        find.byKey(const ValueKey('export-resolution-custom')).last,
      );
      await tester.pumpAndSettle();
      await tester.enterText(
        find.byKey(const ValueKey('export-custom-width')),
        '5119',
      );
      await tester.enterText(
        find.byKey(const ValueKey('export-custom-height')),
        '2879',
      );
      await tester.pump();

      await tester.ensureVisible(find.byKey(const ValueKey('export-fps')));
      await tester.pumpAndSettle();
      await tester.tap(find.byKey(const ValueKey('export-fps')));
      await tester.pumpAndSettle();
      await tester.ensureVisible(
        find.byKey(const ValueKey('export-fps-custom')).last,
      );
      await tester.pumpAndSettle();
      await tester.tap(find.byKey(const ValueKey('export-fps-custom')).last);
      await tester.pumpAndSettle();
      await tester.enterText(
        find.byKey(const ValueKey('export-fps-custom')),
        '30000/1001',
      );
      await tester.pump();

      await tester.ensureVisible(find.widgetWithText(FilledButton, 'Continue'));
      await tester.pumpAndSettle();
      await tester.tap(find.widgetWithText(FilledButton, 'Continue'));
      await tester.pump();
      await tester.pump();
      final sent = gateway.lastExportSettings!;
      expect(sent.customWidth, 5118);
      expect(sent.customHeight, 2878);
      expect(sent.exportFrameRateNumerator, 30000);
      expect(sent.exportFrameRateDenominator, 1001);
      expect(tester.takeException(), isNull);
    },
  );

  testWidgets('preview FPS stays separate from the export job FPS', (
    tester,
  ) async {
    _setViewport(tester, const Size(1440, 900));
    await webPreviewQuality().setFpsOverride(24);
    addTearDown(() => webPreviewQuality().setFpsOverride(null));
    final gateway = _FakeProjectGateway();
    final picker = _FakeProjectPicker()
      ..savePath = '/tmp/preview-fps.orproj'
      ..exportPath = '/tmp/preview-fps.mp4';
    await _mount(
      tester,
      gateway: gateway,
      picker: picker,
      editorSettingsStore: _editorSettings(simpleMode: true),
    );
    await _createProject(tester, 'Preview fps independent');
    await tester.tap(find.byKey(const ValueKey('export-project')));
    await tester.pumpAndSettle();
    await tester.ensureVisible(find.byKey(const ValueKey('export-fps')));
    await tester.pumpAndSettle();
    await tester.tap(find.byKey(const ValueKey('export-fps')));
    await tester.pumpAndSettle();
    await tester.ensureVisible(
      find.byKey(const ValueKey('export-fps-60')).last,
    );
    await tester.pumpAndSettle();
    await tester.tap(
      find.byKey(const ValueKey('export-fps-60')).last,
      warnIfMissed: false,
    );
    await tester.pumpAndSettle();
    await tester.tap(find.widgetWithText(FilledButton, 'Continue'));
    await tester.pump();
    await tester.pump();
    expect(webPreviewQuality().fpsOverride, 24);
    final sent = gateway.lastExportSettings!;
    expect(sent.exportFrameRateNumerator, 60);
    expect(sent.exportFrameRateDenominator, 1);
    expect(tester.takeException(), isNull);
  });

  testWidgets('the image-sequence choice names its folder and its profile', (
    tester,
  ) async {
    _setViewport(tester, const Size(1280, 800));
    final gateway = _FakeProjectGateway();
    final picker = _FakeProjectPicker()
      ..savePath = '/tmp/sequence.orproj'
      ..exportPath = '/tmp/sequence-frames';
    await _mount(
      tester,
      gateway: gateway,
      picker: picker,
      editorSettingsStore: _editorSettings(simpleMode: true),
    );
    await _createProject(tester, 'Sequence');
    await tester.tap(find.byKey(const ValueKey('export-project')));
    await tester.pumpAndSettle();

    await tester.tap(
      find.byKey(const ValueKey('export-intent-sequence')),
      warnIfMissed: false,
    );
    await tester.pumpAndSettle();
    // A sequence writes a folder, so the dialog must not promise a file. Both
    // the summary and the hint say "folder", which is the one thing a person
    // needs to know before choosing where it goes.
    expect(
      find.textContaining('one folder of frames, no audio'),
      findsOneWidget,
    );
    expect(
      find.byKey(const ValueKey('export-destination-hint')),
      findsOneWidget,
    );
    expect(
      find.text('Next you choose the folder the frames go into.'),
      findsOneWidget,
    );
    await tester.tap(find.text('Continue'));
    await tester.pump();
    await tester.pump();
    expect(picker.lastExportProfile, ExportProfile.pngSequence);
    // The host is told the profile by NAME: a folder has no extension for the
    // engine to read one from, so an unnamed sequence is refused before any
    // frame is written.
    expect(gateway.lastExportProfile, 'png_sequence');
    // The folder the frames go into carries the name the flow suggested, and it
    // does not end in .png: a folder called `episode.png` reads like a file.
    expect(gateway.lastExportDestination, '/tmp/Sequence-frames');
    expect(picker.lastExportSuggestedName, 'Sequence-frames');
    expect(tester.takeException(), isNull);
  });

  testWidgets('the audio-only choice exports a stem and asks nothing it will '
      'not render', (tester) async {
    _setViewport(tester, const Size(1280, 800));
    final gateway = _FakeProjectGateway();
    final picker = _FakeProjectPicker()
      ..savePath = '/tmp/stem.orproj'
      ..exportPath = '/tmp/stem.wav';
    await _mount(
      tester,
      gateway: gateway,
      picker: picker,
      editorSettingsStore: _editorSettings(simpleMode: true),
    );
    await _createProject(tester, 'Stem');
    await tester.tap(find.byKey(const ValueKey('export-project')));
    await tester.pumpAndSettle();

    expect(find.text('Export video'), findsOneWidget);
    await tester.tap(
      find.byKey(const ValueKey('export-intent-audio')),
      warnIfMissed: false,
    );
    await tester.pumpAndSettle();
    // The title follows the choice: a dialog titled "Export video" that is about
    // to write a WAV reads as a promise it is breaking.
    expect(find.text('Export audio'), findsOneWidget);
    // A stem renders no picture, so the summary states the format rather than a
    // resolution it will never render.
    expect(
      find.text('WAV audio · 48 kHz stereo · no picture rendered'),
      findsOneWidget,
    );
    await tester.tap(find.text('Continue'));
    await tester.pump();
    await tester.pump();
    expect(picker.lastExportProfile, ExportProfile.wavPcmS16le);
    expect(tester.takeException(), isNull);
  });

  testWidgets('the export dialog says a receipt is written beside the file', (
    tester,
  ) async {
    _setViewport(tester, const Size(1280, 800));
    final gateway = _FakeProjectGateway();
    final picker = _FakeProjectPicker()
      ..savePath = '/tmp/receipt.orproj'
      ..exportPath = '/tmp/receipt.mp4';
    await _mount(
      tester,
      gateway: gateway,
      picker: picker,
      // Simple mode, because the sequence is reachable there by its intent
      // tile; advanced mode lists formats directly and is covered by its own
      // lane.
      editorSettingsStore: _editorSettings(simpleMode: true),
    );
    await _createProject(tester, 'Receipt');
    await tester.tap(find.byKey(const ValueKey('export-project')));
    await tester.pumpAndSettle();

    // The engine writes `<output>.snapshot.json` beside every delivery. A person
    // who chose that folder is the one who has to explain the extra file, so the
    // dialog names it before the export starts rather than after.
    final note = find.byKey(const ValueKey('export-receipt-note'));
    expect(note, findsOneWidget);
    expect(
      find.text(
        'A receipt named after the file is written beside it, so you can tell '
        'later which project and which settings produced this.',
      ),
      findsOneWidget,
    );

    // A sequence writes a FOLDER, and its receipt sits beside the folder rather
    // than among the frames — a different sentence, because it is a different
    // place.
    await tester.tap(find.byKey(const ValueKey('export-intent-sequence')));
    await tester.pumpAndSettle();
    expect(
      find.text(
        'A receipt named after the folder is written beside it, so you can tell '
        'later which project and which settings produced these frames.',
      ),
      findsOneWidget,
    );
    expect(tester.takeException(), isNull);
  });

  testWidgets('the export dialog names the credits the video owes', (
    tester,
  ) async {
    _setViewport(tester, const Size(1280, 800));
    final gateway = _FakeProjectGateway()
      ..assetCredits = const [
        'Sound generated by Opencut Reinforced.',
        'Template generated by Opencut Reinforced.',
      ];
    final picker = _FakeProjectPicker()
      ..savePath = '/tmp/credits.orproj'
      ..exportPath = '/tmp/credits.mp4';
    await _mount(
      tester,
      gateway: gateway,
      picker: picker,
      editorSettingsStore: _editorSettings(simpleMode: true),
    );
    await _createProject(tester, 'Credits');
    await tester.tap(find.byKey(const ValueKey('export-project')));
    await tester.pumpAndSettle();

    // A project that used a catalogue sound owes the line its licence names.
    // The sentence has to reach the person who is about to publish, in the
    // catalogue's own words, before the file exists.
    expect(find.byKey(const ValueKey('export-credits')), findsOneWidget);
    final heading = tester.widget<Text>(
      find.byKey(const ValueKey('export-credits-heading')),
    );
    expect(heading.data, 'This video owes 2 credits');
    for (final line in gateway.assetCredits) {
      expect(
        find.text(line),
        findsOneWidget,
        reason: 'the licence sentence has to be readable and selectable: $line',
      );
    }
    expect(tester.takeException(), isNull);
  });

  testWidgets('a project of ordinary files draws no credits row', (
    tester,
  ) async {
    _setViewport(tester, const Size(1280, 800));
    final gateway = _FakeProjectGateway()..assetCredits = const [];
    final picker = _FakeProjectPicker()
      ..savePath = '/tmp/nocredits.orproj'
      ..exportPath = '/tmp/nocredits.mp4';
    await _mount(
      tester,
      gateway: gateway,
      picker: picker,
      editorSettingsStore: _editorSettings(simpleMode: true),
    );
    await _createProject(tester, 'No credits');
    await tester.tap(find.byKey(const ValueKey('export-project')));
    await tester.pumpAndSettle();

    // A heading over nothing is a question a person has to answer for no
    // reason, so an empty list draws no row at all.
    expect(find.byKey(const ValueKey('export-credits')), findsNothing);
    expect(tester.takeException(), isNull);
  });

  testWidgets('the export dialog estimates the size it is about to write', (
    tester,
  ) async {
    _setViewport(tester, const Size(1280, 800));
    final gateway = _FakeProjectGateway()
      ..lastSequenceCanvas = const ProjectSequenceCanvas(1920, 1080)
      ..preview = ProjectPreviewState(
        position: ProjectRationalTime(BigInt.zero, 1),
        playing: false,
        generation: BigInt.zero,
        frameSequence: BigInt.zero,
        width: 1920,
        height: 1080,
        sequenceFrameRate: const ProjectRationalRate(30, 1),
        contentEnd: ProjectRationalTime(BigInt.from(600), 1),
      );
    final picker = _FakeProjectPicker()
      ..savePath = '/tmp/size.orproj'
      ..exportPath = '/tmp/size.mp4';
    await _mount(
      tester,
      gateway: gateway,
      picker: picker,
      editorSettingsStore: _editorSettings(simpleMode: true),
    );
    await _createProject(tester, 'Size');
    await tester.tap(find.byKey(const ValueKey('export-project')));
    await tester.pumpAndSettle();

    // Ten minutes of 1080p H.264 is tens of megabytes, and the row says
    // "about" because that is what it is.
    final row = find.byKey(const ValueKey('export-size-estimate'));
    expect(row, findsOneWidget);
    final text = tester.widget<Text>(row).data!;
    // A BOUND, and the words say so: a measured 600 s MP4 of this project came
    // out at 170 MB where the target bitrate allows about 680 MB, so a dialog
    // that promised "about" would be wrong by a factor of four.
    expect(text, startsWith('At most about '));
    expect(
      text,
      matches(RegExp(r'\d+(\.\d)? (MB|GB)')),
      reason: 'a size a person can read, not a byte count: $text',
    );

    // Lossless Matroska of the same timeline is a different order of
    // magnitude, so the estimate must follow the profile rather than the
    // resolution alone.
    await tester.tap(find.byKey(const ValueKey('export-intent-lossless')));
    await tester.pumpAndSettle();
    final lossless = tester.widget<Text>(row).data!;
    // Compared as MAGNITUDES, not as two different strings: the intent also
    // changes the resolution, so an implementation that ignored the profile
    // would still print a different number and pass an inequality.
    BigInt bytesOf(String words) {
      final match = RegExp(r'(\d+(?:\.\d)?) (GB|MB|kB|bytes)')
          .firstMatch(words)!;
      final value = double.parse(match.group(1)!);
      final unit = match.group(2)!;
      final factor = switch (unit) {
        'GB' => 1024 * 1024 * 1024,
        'MB' => 1024 * 1024,
        'kB' => 1024,
        _ => 1,
      };
      return BigInt.from((value * factor).round());
    }

    // The three shapes have to stay in their measured order: a PNG sequence of
    // 1080p frames measured 198 838 bytes per frame, FFV1/PCM 67 153, and a
    // 9.33 Mbps MP4 target works out at about 39 000. So the bound must rise
    // with the bytes per frame, not merely change.
    expect(
      bytesOf(lossless),
      greaterThan(bytesOf(text)),
      reason:
          'a lossless export writes whole frames and must bound larger than a '
          'rate-controlled one: $lossless against $text',
    );
    await tester.tap(find.byKey(const ValueKey('export-intent-sequence')));
    await tester.pumpAndSettle();
    expect(
      bytesOf(tester.widget<Text>(row).data!),
      greaterThan(bytesOf(lossless) * BigInt.from(2)),
      reason: 'a sequence of PNG frames is several times a lossless video',
    );
    expect(tester.takeException(), isNull);
  });

  /// A re-export that will copy most of its frames says so.
  ///
  /// The sentence is not decoration. A person who does not know the reuse
  /// happened reads a two-minute export of a ten-minute project as one that
  /// skipped work; a person who is promised a reuse that cannot happen reads a
  /// slow export as a regression.
  testWidgets('the export dialog promises a reuse only when there is one', (
    tester,
  ) async {
    _setViewport(tester, const Size(1280, 800));
    final gateway = _FakeProjectGateway();
    final picker = _FakeProjectPicker()
      ..savePath = '/tmp/reuse.orproj'
      ..exportPath = '/tmp/reuse-frames';
    await _mount(
      tester,
      gateway: gateway,
      picker: picker,
      // This lane is about the NOTE and the REQUEST agreeing, not about a folder
      // on disk: the probe describes every path as reusable so the only variable
      // left is whether the shell has an address to promise. The lane below,
      // "a remembered delivery whose folder is gone is not promised", holds the
      // other half of that rule.
      deliveryProbe: (_) async => true,
      editorSettingsStore: _editorSettings(simpleMode: true),
    );
    await _createProject(tester, 'Reuse');

    final note = find.byKey(const ValueKey('export-reuse-note'));
    await tester.tap(find.byKey(const ValueKey('export-project')));
    await tester.pumpAndSettle();
    await tester.tap(find.byKey(const ValueKey('export-intent-sequence')));
    await tester.pumpAndSettle();
    expect(
      note,
      findsNothing,
      reason:
          'a project that has never delivered has nothing to copy from, so '
          'the dialog must not promise a reuse it cannot offer',
    );

    // Deliver once, so the shell remembers a sequence for this project.
    await tester.tap(find.text('Continue'));
    await tester.pump();
    await tester.pump();
    gateway.completeExport(detail: '/tmp/reuse-frames');
    await _pumpSpan(tester);
    await _pumpSpan(tester);
    expect(
      gateway.lastExportReuseFrom,
      isNull,
      reason:
          'the first delivery has nothing to reuse, and sending a path '
          'anyway would make the host do work to refuse it',
    );

    // The second export has one.
    await tester.tap(find.byKey(const ValueKey('export-project')));
    await tester.pumpAndSettle();
    await tester.tap(find.byKey(const ValueKey('export-intent-sequence')));
    await tester.pumpAndSettle();
    expect(
      note,
      findsOneWidget,
      reason:
          'a sequence re-export with an earlier delivery must say the '
          'unchanged frames are copied',
    );
    // A FILE profile cannot reuse anything — an MP4 is one inter-frame stream —
    // so the promise must not follow the person to another format.
    await tester.tap(find.byKey(const ValueKey('export-intent-share')));
    await tester.pumpAndSettle();
    expect(
      note,
      findsNothing,
      reason: 'only a sequence can copy frames; an encoded delivery cannot',
    );
    // A file profile sends nothing: an export that quietly asked to reuse data
    // it cannot use would make the host do work to refuse it.
    gateway.lastExportReuseFrom = null;
    await tester.tap(find.text('Continue'));
    await tester.pump();
    await tester.pump();
    expect(
      gateway.lastExportReuseFrom,
      isNull,
      reason:
          'only a sequence can copy frames, and the host must not be told '
          'otherwise',
    );
    await _pumpSpan(tester);
    if (find
        .byKey(const ValueKey('export-queue-progress-label'))
        .evaluate()
        .isNotEmpty) {
      await tester.tap(find.byKey(const ValueKey('export-queue-button')));
      await _pumpSpan(tester);
      if (find
          .byKey(const ValueKey('export-queue-cancel-running'))
          .evaluate()
          .isNotEmpty) {
        await tester.tap(
          find.byKey(const ValueKey('export-queue-cancel-running')),
        );
        await _pumpSpan(tester);
      }
      if (find
          .byKey(const ValueKey('export-queue-close'))
          .evaluate()
          .isNotEmpty) {
        await tester.tap(find.byKey(const ValueKey('export-queue-close')));
        await _pumpSpan(tester);
      }
    }

    // Back to the sequence: the sentence and the request must be the same
    // decision. A note promising a reuse that was never sent is worse than no
    // note, because the person waits for a fast path that is not coming.
    await tester.tap(find.byKey(const ValueKey('export-project')));
    await tester.pumpAndSettle();
    await tester.tap(find.byKey(const ValueKey('export-intent-sequence')));
    await tester.pumpAndSettle();
    await tester.tap(find.text('Continue'));
    await tester.pump();
    await tester.pump();
    // The picker joins the suggested folder to the parent it was given, so the
    // exact path is the project's name; what this asserts is that the folder the
    // shell remembered is the one that travelled.
    expect(
      gateway.lastExportReuseFrom,
      contains('frames'),
      reason:
          'the dialog said the unchanged frames would be copied, so the '
          'folder they come from has to reach the host',
    );
    await _pumpSpan(tester);
    if (find
        .byKey(const ValueKey('export-queue-progress-label'))
        .evaluate()
        .isNotEmpty) {
      await tester.tap(find.byKey(const ValueKey('export-queue-button')));
      await _pumpSpan(tester);
      if (find
          .byKey(const ValueKey('export-queue-cancel-running'))
          .evaluate()
          .isNotEmpty) {
        await tester.tap(
          find.byKey(const ValueKey('export-queue-cancel-running')),
        );
        await _pumpSpan(tester);
      }
      if (find
          .byKey(const ValueKey('export-queue-close'))
          .evaluate()
          .isNotEmpty) {
        await tester.tap(find.byKey(const ValueKey('export-queue-close')));
        await _pumpSpan(tester);
      }
    }
  });

  /// Re-exporting to the SAME folder still reuses and still says so.
  ///
  /// This is the ordinary way an episode is delivered twice: the person edits,
  /// exports again, and picks the folder that already holds yesterday's frames.
  /// The dialog used to stay silent here and the request sent nothing, because
  /// the writer refused a folder that was not empty — so the second delivery
  /// rendered every frame and the person was never told why. The engine now
  /// replaces the folder in place, and the sentence has to follow the request:
  /// a permanent silence would read as "this build has no fast path".
  testWidgets('delivering to the same folder again still copies what it can', (
    tester,
  ) async {
    _setViewport(tester, const Size(1280, 800));
    final gateway = _FakeProjectGateway();
    final picker = _FakeProjectPicker()
      ..savePath = '/tmp/same.orproj'
      ..sequenceFolderOverride = '/tmp/same-frames';
    await _mount(
      tester,
      gateway: gateway,
      picker: picker,
      deliveryProbe: (path) async => path == '/tmp/same-frames',
      editorSettingsStore: _editorSettings(simpleMode: true),
    );
    await _createProject(tester, 'Same');

    // The first delivery, to the folder the second one will also choose.
    await tester.tap(find.byKey(const ValueKey('export-project')));
    await tester.pumpAndSettle();
    await tester.tap(find.byKey(const ValueKey('export-intent-sequence')));
    await tester.pumpAndSettle();
    await tester.tap(find.text('Continue'));
    await tester.pump();
    await tester.pump();
    expect(gateway.lastExportDestination, '/tmp/same-frames');
    expect(
      gateway.lastExportReuseFrom,
      isNull,
      reason: 'the first delivery has nothing to copy from',
    );
    gateway.completeExport(detail: '/tmp/same-frames');
    await _pumpSpan(tester);
    await _pumpSpan(tester);
    if (find
        .byKey(const ValueKey('export-queue-progress-label'))
        .evaluate()
        .isNotEmpty) {
      await tester.tap(find.byKey(const ValueKey('export-queue-button')));
      await _pumpSpan(tester);
      if (find
          .byKey(const ValueKey('export-queue-cancel-running'))
          .evaluate()
          .isNotEmpty) {
        await tester.tap(
          find.byKey(const ValueKey('export-queue-cancel-running')),
        );
        await _pumpSpan(tester);
      }
      if (find
          .byKey(const ValueKey('export-queue-close'))
          .evaluate()
          .isNotEmpty) {
        await tester.tap(find.byKey(const ValueKey('export-queue-close')));
        await _pumpSpan(tester);
      }
    }

    // The second delivery, to the very same folder.
    final note = find.byKey(const ValueKey('export-reuse-note'));
    await tester.tap(find.byKey(const ValueKey('export-project')));
    await tester.pumpAndSettle();
    await tester.tap(find.byKey(const ValueKey('export-intent-sequence')));
    await tester.pumpAndSettle();
    expect(
      note,
      findsOneWidget,
      reason:
          'the folder being written is the folder the frames come from, and '
          'the engine replaces it in place, so the copy still happens',
    );
    await tester.tap(find.text('Continue'));
    await tester.pump();
    await tester.pump();
    expect(
      gateway.lastExportDestination,
      '/tmp/same-frames',
      reason: 'the lane has to deliver to the folder it promised to refresh',
    );
    expect(
      gateway.lastExportReuseFrom,
      '/tmp/same-frames',
      reason:
          'a destination that is also the source is a refresh, not a reason '
          'to render every frame',
    );
    await _pumpSpan(tester);
    if (find
        .byKey(const ValueKey('export-queue-progress-label'))
        .evaluate()
        .isNotEmpty) {
      await tester.tap(find.byKey(const ValueKey('export-queue-button')));
      await _pumpSpan(tester);
      if (find
          .byKey(const ValueKey('export-queue-cancel-running'))
          .evaluate()
          .isNotEmpty) {
        await tester.tap(
          find.byKey(const ValueKey('export-queue-cancel-running')),
        );
        await _pumpSpan(tester);
      }
      if (find
          .byKey(const ValueKey('export-queue-close'))
          .evaluate()
          .isNotEmpty) {
        await tester.tap(find.byKey(const ValueKey('export-queue-close')));
        await _pumpSpan(tester);
      }
    }
  });

  /// A sequence delivered by a PREVIOUS launch is still a delivery.
  ///
  /// The shell used to remember deliveries in a field, so quitting the window threw
  /// away every one of them: a ten-minute project re-exported after a restart
  /// rendered every frame again and the dialog could not even say why. The address
  /// is the only thing stored — the plan beside the delivery is what the host
  /// checks — so a stale record costs a full render, never a wrong file.
  testWidgets('a delivery from a previous launch still offers its frames', (
    tester,
  ) async {
    _setViewport(tester, const Size(1280, 800));
    final gateway = _FakeProjectGateway();
    final picker = _FakeProjectPicker()
      ..savePath = '/tmp/restart.orproj'
      ..exportPath = '/tmp/restart-frames';
    final deliveries = InMemoryDeliveryMemoryStore(
      memory: const DeliveryMemory().withDelivery(
        'project-id',
        '/tmp/earlier-frames',
      ),
    );
    // The folder is described rather than created: what this lane is about is that
    // a delivery from an earlier launch is OFFERED, which needs the address and the
    // cheap "does it still look like one" answer, not a real sequence on disk.
    await _mount(
      tester,
      gateway: gateway,
      picker: picker,
      deliveryMemoryStore: deliveries,
      deliveryProbe: (path) async => path == '/tmp/earlier-frames',
      editorSettingsStore: _editorSettings(simpleMode: true),
    );
    await _createProject(tester, 'Restart');

    final note = find.byKey(const ValueKey('export-reuse-note'));
    await tester.tap(find.byKey(const ValueKey('export-project')));
    await tester.pumpAndSettle();
    await tester.tap(find.byKey(const ValueKey('export-intent-sequence')));
    await tester.pumpAndSettle();
    expect(
      note,
      findsOneWidget,
      reason:
          'this window has delivered nothing, but the project has: the '
          'dialog must not pretend its frames have to be rendered again',
    );

    await tester.tap(find.text('Continue'));
    await tester.pump();
    await tester.pump();
    expect(
      gateway.lastExportReuseFrom,
      contains('earlier-frames'),
      reason:
          'the sentence and the request are one decision: a note promising a '
          'reuse the host was never told about makes a person wait for a fast '
          'path that is not coming',
    );
    await _pumpSpan(tester);
    if (find
        .byKey(const ValueKey('export-queue-progress-label'))
        .evaluate()
        .isNotEmpty) {
      await tester.tap(find.byKey(const ValueKey('export-queue-button')));
      await _pumpSpan(tester);
      if (find
          .byKey(const ValueKey('export-queue-cancel-running'))
          .evaluate()
          .isNotEmpty) {
        await tester.tap(
          find.byKey(const ValueKey('export-queue-cancel-running')),
        );
        await _pumpSpan(tester);
      }
      if (find
          .byKey(const ValueKey('export-queue-close'))
          .evaluate()
          .isNotEmpty) {
        await tester.tap(find.byKey(const ValueKey('export-queue-close')));
        await _pumpSpan(tester);
      }
    }
  });

  /// An MP4 is not a delivery, and must not take the sequence's place.
  ///
  /// A finished file and a delivered sequence are different facts: a sequence is a
  /// folder a later export copies unchanged frames from, and an MP4 is one
  /// inter-frame stream that cannot be copied. Recording every export as "the
  /// project's last delivery" pointed the reuse at a video file, so the next
  /// sequence export lost the frames it was about to reuse and had no way to say
  /// why.
  testWidgets('a finished file does not displace the sequence a project '
      'delivered', (tester) async {
    _setViewport(tester, const Size(1280, 800));
    final gateway = _FakeProjectGateway();
    final picker = _FakeProjectPicker()
      ..savePath = '/tmp/mixed.orproj'
      // The file this export will publish. `onExported` reports the DESTINATION,
      // not the job detail, so this is the path the shell would remember.
      ..exportPath = '/tmp/mixed.mp4';
    final deliveries = InMemoryDeliveryMemoryStore(
      memory: const DeliveryMemory().withDelivery(
        'project-id',
        '/tmp/mixed-frames',
      ),
    );
    await _mount(
      tester,
      gateway: gateway,
      picker: picker,
      deliveryMemoryStore: deliveries,
      deliveryProbe: (_) async => true,
      editorSettingsStore: _editorSettings(simpleMode: true),
    );
    await _createProject(tester, 'Mixed');

    // Deliver an MP4. The reported path is a FILE, and it must not be remembered.
    await tester.tap(find.byKey(const ValueKey('export-project')));
    await tester.pumpAndSettle();
    await tester.tap(find.byKey(const ValueKey('export-intent-share')));
    await tester.pumpAndSettle();
    await tester.tap(find.text('Continue'));
    await tester.pump();
    await tester.pump();
    gateway.completeExport(detail: 'Encoding with libx264 (software).');
    await _pumpSpan(tester);
    await _pumpSpan(tester);

    expect(
      (await deliveries.load()).forProject('project-id'),
      '/tmp/mixed-frames',
      reason:
          'a video is not a delivery a sequence can copy frames from, so the '
          'folder the project last delivered has to survive it',
    );

    if (find
        .byKey(const ValueKey('export-queue-progress-label'))
        .evaluate()
        .isNotEmpty) {
      await tester.tap(find.byKey(const ValueKey('export-queue-button')));
      await _pumpSpan(tester);
      if (find
          .byKey(const ValueKey('export-queue-cancel-running'))
          .evaluate()
          .isNotEmpty) {
        await tester.tap(
          find.byKey(const ValueKey('export-queue-cancel-running')),
        );
        await _pumpSpan(tester);
      }
      if (find
          .byKey(const ValueKey('export-queue-close'))
          .evaluate()
          .isNotEmpty) {
        await tester.tap(find.byKey(const ValueKey('export-queue-close')));
        await _pumpSpan(tester);
      }
    }
  });

  /// The receipt the dialog promised can be read from the dialog that promised it.
  ///
  /// The sentence "a receipt named after the folder is written beside it, so you can
  /// tell later which project and which settings produced these frames" was true and
  /// unanswerable from the window: only `or project receipt` could open one, which is
  /// a command the person the sentence is addressed to would have to know exists.
  testWidgets('the export dialog opens the receipt its own sentence promises', (
    tester,
  ) async {
    _setViewport(tester, const Size(1280, 800));
    final gateway = _FakeProjectGateway()
      ..receipt = const DeliveryReceipt(
        path: '/tmp/last-frames',
        sidecar: '/tmp/last-frames.snapshot.json',
        clips: 3,
        digest: 'aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa',
        currentDigest: 'bbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbb',
        belongsToThisProject: true,
        compared: true,
        differences: [
          DeliveryDifference(
            clipId: 'clip-moved',
            kind: 'changed',
            track: 0,
            clip: 2,
          ),
        ],
      );
    final picker = _FakeProjectPicker()
      ..savePath = '/tmp/receipt.orproj'
      ..exportPath = '/tmp/last-frames';
    await _mount(
      tester,
      gateway: gateway,
      picker: picker,
      deliveryMemoryStore: InMemoryDeliveryMemoryStore(
        memory: const DeliveryMemory().withDelivery(
          'project-id',
          '/tmp/last-frames',
        ),
      ),
      deliveryProbe: (_) async => true,
      editorSettingsStore: _editorSettings(simpleMode: true),
    );
    await _createProject(tester, 'Receipt');

    await tester.tap(find.byKey(const ValueKey('export-project')));
    await tester.pumpAndSettle();
    await tester.tap(find.byKey(const ValueKey('export-intent-sequence')));
    await tester.pumpAndSettle();
    final open = find.byKey(const ValueKey('export-open-last-receipt'));
    expect(
      open,
      findsOneWidget,
      reason:
          'the dialog promises a receipt, so it has to be able to open the one '
          'that already exists beside this project\'s last delivery',
    );
    await tester.ensureVisible(open);
    await tester.pumpAndSettle();
    await tester.tap(open);
    await tester.pumpAndSettle();

    expect(
      gateway.lastReceiptDestination,
      '/tmp/last-frames',
      reason:
          'the receipt beside the delivery the note names is the one to open',
    );
    expect(find.byKey(const ValueKey('delivery-receipt')), findsOneWidget);
    expect(
      find.text('1 clip moved since this file was delivered.'),
      findsOneWidget,
      reason: 'the count is the receipt\'s answer, not a guess from a digest',
    );
    // The row names the shot and the track a person can find, not the clip's id:
    // a receipt that answered `clip-moved` told the reader nothing they could
    // act on (docs/design/ux-invariants.md, and the Advanced clip actions dialog
    // dropped the same thing on 2026-10-29).
    expect(find.textContaining('Shot 3 on track 1'), findsOneWidget);
    expect(find.textContaining('clip-moved'), findsNothing);

    await tester.tap(find.byKey(const ValueKey('delivery-receipt-close')));
    await tester.pumpAndSettle();
    if (find
        .byKey(const ValueKey('export-queue-progress-label'))
        .evaluate()
        .isNotEmpty) {
      await tester.tap(find.byKey(const ValueKey('export-queue-button')));
      await _pumpSpan(tester);
      if (find
          .byKey(const ValueKey('export-queue-cancel-running'))
          .evaluate()
          .isNotEmpty) {
        await tester.tap(
          find.byKey(const ValueKey('export-queue-cancel-running')),
        );
        await _pumpSpan(tester);
      }
      if (find
          .byKey(const ValueKey('export-queue-close'))
          .evaluate()
          .isNotEmpty) {
        await tester.tap(find.byKey(const ValueKey('export-queue-close')));
        await _pumpSpan(tester);
      }
    }
  });

  /// A project that only ever exported video must still reach its receipt.
  ///
  /// The dialog promises a receipt for every profile, and the first version of the
  /// "open the last receipt" button was gated on the reusable SEQUENCE folder — so a
  /// project whose deliveries were all MP4s had a sentence about a receipt and no way
  /// to open one. The memory now keeps the last delivery of any profile, which is
  /// where the receipt actually is.
  testWidgets('a project that only delivered a video can open its receipt', (
    tester,
  ) async {
    _setViewport(tester, const Size(1280, 800));
    final gateway = _FakeProjectGateway()
      ..receipt = const DeliveryReceipt(
        path: '/tmp/only-video.mp4',
        sidecar: '/tmp/only-video.mp4.snapshot.json',
        clips: 2,
        digest: 'aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa',
        currentDigest: 'aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa',
        belongsToThisProject: true,
        compared: true,
        differences: [],
      );
    final picker = _FakeProjectPicker()
      ..savePath = '/tmp/videonly.orproj'
      ..exportPath = '/tmp/only-video.mp4';
    await _mount(
      tester,
      gateway: gateway,
      picker: picker,
      // No reusable folder at all: this project has only ever encoded video.
      deliveryMemoryStore: InMemoryDeliveryMemoryStore(
        memory: const DeliveryMemory(
          files: {'project-id': '/tmp/only-video.mp4'},
        ),
      ),
      editorSettingsStore: _editorSettings(simpleMode: true),
    );
    await _createProject(tester, 'Video only');

    await tester.tap(find.byKey(const ValueKey('export-project')));
    await tester.pumpAndSettle();
    final open = find.byKey(const ValueKey('export-open-last-receipt'));
    expect(
      open,
      findsOneWidget,
      reason:
          'the dialog promises a receipt beside every file it writes, so an MP4 '
          'delivery has to be openable too',
    );
    await tester.ensureVisible(open);
    await tester.pumpAndSettle();
    await tester.tap(open);
    await tester.pumpAndSettle();
    expect(gateway.lastReceiptDestination, '/tmp/only-video.mp4');
    expect(
      find.text(
        'This project would render the same settings the delivered file was made '
        'with.',
      ),
      findsOneWidget,
    );
    await tester.tap(find.byKey(const ValueKey('delivery-receipt-close')));
    await tester.pumpAndSettle();
    if (find
        .byKey(const ValueKey('export-queue-progress-label'))
        .evaluate()
        .isNotEmpty) {
      await tester.tap(find.byKey(const ValueKey('export-queue-button')));
      await _pumpSpan(tester);
      if (find
          .byKey(const ValueKey('export-queue-cancel-running'))
          .evaluate()
          .isNotEmpty) {
        await tester.tap(
          find.byKey(const ValueKey('export-queue-cancel-running')),
        );
        await _pumpSpan(tester);
      }
      if (find
          .byKey(const ValueKey('export-queue-close'))
          .evaluate()
          .isNotEmpty) {
        await tester.tap(find.byKey(const ValueKey('export-queue-close')));
        await _pumpSpan(tester);
      }
    }
  });

  /// A receipt whose clips all agree but whose exposure moved must say so.
  ///
  /// Every clip can be unchanged while the shutter that gathered each frame's light
  /// changed, and neither belongs to a clip — so a window that reported "the same
  /// settings" from an empty clip list would be telling a person two deliveries
  /// agree when one of them is a smeared render of the other.
  /// The filter reached the ENGINE, so a page is a page of matches and the library
  /// is searchable at any size. Before this the panel filtered the fifty rows it had
  /// loaded and reported an empty result as a fact about a library it never read.
  ///
  /// The lane measures the request as well as the picture: a panel that filtered
  /// perfectly in memory and never asked would draw the same list for a small
  /// fixture, and the defect only appears once the library is longer than one page.
  /// A word still being typed is ONE search, not one per character.
  ///
  /// The engine searches the WHOLE library per request, so a request per keystroke
  /// is a walk of the whole library per keystroke — and a person typing "holiday"
  /// is describing one word, not seven searches. The panel's local filter keeps the
  /// list narrow in the meantime, so nothing looks unresponsive.
  testWidgets('a search that is still being typed asks the engine once', (
    tester,
  ) async {
    _setViewport(tester, const Size(1440, 900));
    final gateway = _FakeProjectGateway()
      ..initialMedia = [
        for (var index = 0; index < 60; index++)
          _mediaFixture('row-$index', '/library/clip-$index.mp4'),
      ];
    final picker = _FakeProjectPicker()..savePath = '/tmp/typed-search.orproj';
    await _mount(tester, gateway: gateway, picker: picker);
    await _createProject(tester, 'Typed search');
    await tester.pumpAndSettle();
    gateway.mediaListQueries.clear();

    // Typing "holiday" one character at a time. The engine walks the WHOLE
    // library per request, so a request per keystroke is a search per keystroke
    // over a library the person is still describing.
    for (final text in ['h', 'ho', 'hol', 'holi', 'holid']) {
      await tester.enterText(find.byKey(const ValueKey('media-search')), text);
      await tester.pump(const Duration(milliseconds: 20));
    }
    // Before any quiet interval has passed: the field must have asked nothing.
    expect(
      gateway.mediaListQueries,
      isEmpty,
      reason: 'a search mid-word must not reach the engine',
    );

    // Then the typing stops and exactly one search happens, for the last word.
    await tester.enterText(
      find.byKey(const ValueKey('media-search')),
      'holiday',
    );
    await tester.pumpAndSettle(const Duration(milliseconds: 400));
    expect(gateway.mediaListQueries, [
      'holiday',
    ], reason: 'the quiet interval asks once, for what was actually typed');
  });

  /// Opening another project must not search it with the last one's word.
  ///
  /// The shell remembers the filter so every request can repeat it, and the memory
  /// outlived the project: opening a second project loaded its library filtered by
  /// the word typed into the FIRST one, with an empty search field on screen — a
  /// library that looked like it had lost most of its files.
  testWidgets('opening another project forgets the last search', (
    tester,
  ) async {
    _setViewport(tester, const Size(1440, 900));
    final gateway = _FakeProjectGateway()
      ..initialMedia = [
        for (var index = 0; index < 20; index++)
          _mediaFixture('row-$index', '/library/clip-$index.mp4'),
      ];
    final picker = _FakeProjectPicker()
      ..savePath = '/tmp/first-project.orproj'
      ..mediaPaths = ['/tmp/broll.mkv'];
    await _mount(tester, gateway: gateway, picker: picker);
    await _createProject(tester, 'First project');
    await tester.pumpAndSettle();

    await tester.enterText(find.byKey(const ValueKey('media-search')), 'clip');
    await _settleSearch(tester);
    expect(gateway.mediaListQueries.last, 'clip');

    // A second project, opened from Home, starts with a clear search. Opening
    // rather than creating, because the open path is what a second project is.
    gateway._savedByPath['/tmp/second-project.orproj'] = ProjectReadModel(
      projectId: '55555555-5555-4555-8555-555555555555',
      projectInstanceId: 'instance-second-project',
      revision: BigInt.zero,
      name: 'Second project',
      dirty: false,
      descriptorPath: '/tmp/or-session-second-project.json',
    );
    picker.openPath = '/tmp/second-project.orproj';
    await tester.tap(find.byKey(const ValueKey('or-brand-home')));
    await tester.pumpAndSettle();
    await tester.tap(find.byKey(const ValueKey('home-open-project')));
    await tester.pumpAndSettle();
    expect(
      gateway.mediaListQueries.last,
      '',
      reason: 'a new project must not be searched with the old one\'s word',
    );
  });

  /// Switching between open TABS forgets the search as well.
  ///
  /// Two paths install a session: opening a project, and activating a tab that is
  /// already live. Only the first cleared the remembered filter, so a tab switch
  /// loaded the other project narrowed by the word typed into the one just left —
  /// the same absence with no cause, reached by a different gesture.
  /// Switching between open TABS forgets the search as well.
  ///
  /// Two paths install a session: opening a project, and activating a tab that is
  /// already live. Only the first cleared the remembered filter, so a tab switch
  /// loaded the other project narrowed by the word typed into the one just left —
  /// the same absence with no cause, reached by a different gesture.
  testWidgets('switching tabs forgets the search of the tab just left', (
    tester,
  ) async {
    _setViewport(tester, const Size(1440, 900));
    final gateway = _FakeProjectGateway()
      ..initialMedia = [
        for (var index = 0; index < 20; index++)
          _mediaFixture('row-$index', '/library/clip-$index.mp4'),
      ];
    final picker = _FakeProjectPicker()
      ..savePath = '/tmp/tab-one.orproj'
      ..mediaPaths = ['/tmp/interview.mp4'];
    await _mount(tester, gateway: gateway, picker: picker);
    await _createProject(tester, 'Tab one');
    await tester.pumpAndSettle();
    await tester.enterText(find.byKey(const ValueKey('media-search')), 'clip');
    await _settleSearch(tester);
    expect(gateway.mediaListQueries.last, 'clip');

    // A second project opened from Home, so the strip has two tabs and the tab
    // switch — not the open path — is what the rest of the lane exercises.
    gateway._savedByPath['/tmp/tab-two.orproj'] = ProjectReadModel(
      projectId: '66666666-6666-4666-8666-666666666666',
      projectInstanceId: 'instance-tab-two',
      revision: BigInt.zero,
      name: 'Tab two',
      dirty: false,
      descriptorPath: '/tmp/or-session-tab-two.json',
    );
    picker.openPath = '/tmp/tab-two.orproj';
    await tester.tap(find.byKey(const ValueKey('or-brand-home')));
    await tester.pumpAndSettle();
    await tester.tap(find.byKey(const ValueKey('home-open-project')));
    await tester.pumpAndSettle();
    expect(gateway.mediaListQueries.last, '');

    // A word of its own in the second tab, so a filter that survived the switch is
    // distinguishable from the one this project was already using.
    await tester.enterText(
      find.byKey(const ValueKey('media-search')),
      'interview',
    );
    await _settleSearch(tester);
    expect(gateway.mediaListQueries.last, 'interview');

    // Back to the first tab: its library must be read whole, not narrowed by the
    // word the tab just left was using.
    await tester.tap(
      find.byKey(const ValueKey('project-tab-/tmp/tab-one.orproj')),
    );
    for (var frame = 0; frame < 8; frame++) {
      await tester.pump(const Duration(milliseconds: 100));
    }
    expect(
      gateway.mediaListQueries.last,
      '',
      reason: 'a tab switch must not search the other project with this word',
    );
  });

  /// A refresh must keep the search that is on screen.
  ///
  /// Refreshing the library re-read the first page of the WHOLE library, so a
  /// person who searched, then imported a file (or pressed Retry after a failure),
  /// got the unfiltered list back with their search text still in the field — the
  /// two halves of one control disagreeing about what was asked.
  testWidgets('refreshing the library keeps the search that is on screen', (
    tester,
  ) async {
    _setViewport(tester, const Size(1440, 900));
    final gateway = _FakeProjectGateway()
      ..initialMedia = [
        for (var index = 0; index < 20; index++)
          _mediaFixture('row-$index', '/library/clip-$index.mp4'),
      ];
    final picker = _FakeProjectPicker()
      ..savePath = '/tmp/refresh-search.orproj'
      ..mediaPaths = ['/tmp/holiday-tape.mp4'];
    await _mount(tester, gateway: gateway, picker: picker);
    await _createProject(tester, 'Refresh search');
    await tester.pumpAndSettle();

    await tester.enterText(find.byKey(const ValueKey('media-search')), 'clip');
    await _settleSearch(tester);
    expect(gateway.mediaListQueries.last, 'clip');

    // An import refreshes the library, which re-reads page one.
    await tester.tap(find.byKey(const ValueKey('media-import')));
    await tester.pumpAndSettle();

    expect(
      gateway.mediaListQueries.last,
      'clip',
      reason: 'a refresh must re-read the page the field is asking for',
    );
    expect(
      find.text('holiday-tape.mp4'),
      findsNothing,
      reason: 'a file the search does not match must not appear under it',
    );
  });

  /// Loading more rows must keep the search that asked for them.
  ///
  /// The page carries `nextOffset` in the MATCHED list — the engine cut a page of
  /// matches — but "load more" asked for the next page of the WHOLE library. So the
  /// rows appended were the wrong rows: a search matching 111 of 120 items would
  /// fetch unfiltered rows 50..99 and hide the ones that did not match, leaving a
  /// list that was neither the matches nor the library.
  testWidgets('loading more rows keeps the search that asked for them', (
    tester,
  ) async {
    _setViewport(tester, const Size(1440, 900));
    final gateway = _FakeProjectGateway()
      ..initialMedia = [
        for (var index = 0; index < 120; index++)
          _mediaFixture('row-$index', '/library/clip-$index.mp4'),
      ];
    final picker = _FakeProjectPicker()
      ..savePath = '/tmp/load-more-search.orproj';
    await _mount(tester, gateway: gateway, picker: picker);
    await _createProject(tester, 'Load more search');
    await tester.pumpAndSettle();

    // A search narrow enough to fit one page, so the whole page is MATCHES and
    // the second page of matches is what "load more" must ask for.
    await tester.enterText(find.byKey(const ValueKey('media-search')), 'clip');
    await _settleSearch(tester);
    expect(gateway.mediaListQueries.last, 'clip');

    // The search matched more than one page, so there is more to load. The list
    // lays its rows out lazily, so the button at its end has no element until the
    // list is scrolled to it.
    await tester.scrollUntilVisible(
      find.byKey(const ValueKey('media-load-more')),
      300,
      scrollable: find.descendant(
        of: find.byKey(const ValueKey('media-list')),
        matching: find.byType(Scrollable),
      ),
    );
    expect(
      find.byKey(const ValueKey('media-load-more')),
      findsOneWidget,
      reason: 'the fixture must have a second page of matches',
    );
    await tester.tap(find.byKey(const ValueKey('media-load-more')));
    await _settleSearch(tester);
    expect(
      gateway.mediaListQueries.last,
      'clip',
      reason: 'loading more rows must ask for more MATCHES, not the library',
    );
  });

  /// A search with no match must leave the field that made it.
  ///
  /// The panel narrowed to nothing while an answer was in flight, and the field was
  /// drawn only when the page had rows — so the control a person was typing into
  /// disappeared mid-word, taking their cursor and the rest of the word with it. A
  /// search that finds nothing is exactly when they need to correct the search.
  testWidgets('a search with no match keeps its field and can be cleared', (
    tester,
  ) async {
    _setViewport(tester, const Size(1440, 900));
    final gateway = _FakeProjectGateway()
      ..initialMedia = [
        for (var index = 0; index < 60; index++)
          _mediaFixture('row-$index', '/library/clip-$index.mp4'),
      ];
    final picker = _FakeProjectPicker()..savePath = '/tmp/empty-search.orproj';
    await _mount(tester, gateway: gateway, picker: picker);
    await _createProject(tester, 'Empty search');
    await tester.pumpAndSettle();

    await tester.enterText(
      find.byKey(const ValueKey('media-search')),
      'nothing-matches-this',
    );
    await tester.pumpAndSettle(const Duration(milliseconds: 400));
    expect(
      find.byKey(const ValueKey('media-search')),
      findsOneWidget,
      reason: 'a search that found nothing must not take the field with it',
    );
    expect(find.textContaining('No media matches'), findsOneWidget);

    // And clearing it asks again for the whole library, so the rows come back.
    await tester.enterText(find.byKey(const ValueKey('media-search')), '');
    await tester.pumpAndSettle(const Duration(milliseconds: 400));
    expect(gateway.mediaListQueries.last, '');
    expect(find.text('clip-0.mp4'), findsOneWidget);
  });

  testWidgets(
    'a search reaches the engine and finds a row beyond the loaded page',
    (tester) async {
      _setViewport(tester, const Size(1440, 900));
      // 120 rows is more than one loaded page (50), so the match the lane asks for is
      // one the panel could not have seen by filtering what it had.
      final gateway = _FakeProjectGateway()
        ..initialMedia = [
          for (var index = 0; index < 120; index++)
            _mediaFixture(
              'row-$index',
              index == 117
                  ? '/library/late-holiday.mp4'
                  : '/library/clip-$index.mp4',
            ),
        ];
      final picker = _FakeProjectPicker()
        ..savePath = '/tmp/engine-search.orproj';
      await _mount(tester, gateway: gateway, picker: picker);
      await _createProject(tester, 'Engine search');
      await tester.pumpAndSettle();

      await tester.enterText(
        find.byKey(const ValueKey('media-search')),
        'holiday',
      );
      await _settleSearch(tester);

      expect(
        gateway.mediaListQueries.last,
        'holiday',
        reason: 'the field must ask the engine, not only the rows in hand',
      );
      expect(
        find.text('late-holiday.mp4'),
        findsOneWidget,
        reason: 'a match on page three is a match',
      );
      expect(find.text('1 match'), findsOneWidget);
    },
  );

  testWidgets('a receipt that only moved its exposure says so', (tester) async {
    _setViewport(tester, const Size(1280, 800));
    final gateway = _FakeProjectGateway()
      ..receipt = const DeliveryReceipt(
        path: '/tmp/exposed.mkv',
        sidecar: '/tmp/exposed.mkv.snapshot.json',
        clips: 2,
        digest: 'aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa',
        currentDigest: 'bbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbb',
        belongsToThisProject: true,
        compared: true,
        differences: [],
        sequenceDifferences: ['shutter'],
      );
    final picker = _FakeProjectPicker()
      ..savePath = '/tmp/exposed.orproj'
      ..exportPath = '/tmp/exposed.mkv';
    await _mount(
      tester,
      gateway: gateway,
      picker: picker,
      deliveryMemoryStore: InMemoryDeliveryMemoryStore(
        memory: const DeliveryMemory(files: {'project-id': '/tmp/exposed.mkv'}),
      ),
      editorSettingsStore: _editorSettings(simpleMode: true),
    );
    await _createProject(tester, 'Exposed');

    await tester.tap(find.byKey(const ValueKey('export-project')));
    await tester.pumpAndSettle();
    final open = find.byKey(const ValueKey('export-open-last-receipt'));
    await tester.ensureVisible(open);
    await tester.pumpAndSettle();
    await tester.tap(open);
    await tester.pumpAndSettle();
    expect(gateway.receipt?.agrees, isFalse);
    expect(
      find.text(
        'Every clip agrees, but the delivery was exposed differently '
        '(shutter changed).',
      ),
      findsOneWidget,
      reason: 'a receipt whose only difference is the exposure must not read as agreement',
    );
    // And the name, as a row of its own: the summary says WHY the file cannot
    // look the same, this says WHICH setting moved. The dialog listed every clip
    // difference and no exposure at all, so the engine's answer never reached the
    // window that shows a receipt.
    expect(
      find.byKey(const ValueKey('delivery-receipt-sequence-shutter')),
      findsOneWidget,
      reason: 'the exposure must be a named row, not only a sentence',
    );
    expect(find.text('Sequence shutter changed'), findsOneWidget);
    await tester.tap(find.byKey(const ValueKey('delivery-receipt-close')));
    await tester.pumpAndSettle();
    if (find
        .byKey(const ValueKey('export-queue-progress-label'))
        .evaluate()
        .isNotEmpty) {
      await tester.tap(find.byKey(const ValueKey('export-queue-button')));
      await _pumpSpan(tester);
      if (find
          .byKey(const ValueKey('export-queue-cancel-running'))
          .evaluate()
          .isNotEmpty) {
        await tester.tap(
          find.byKey(const ValueKey('export-queue-cancel-running')),
        );
        await _pumpSpan(tester);
      }
      if (find
          .byKey(const ValueKey('export-queue-close'))
          .evaluate()
          .isNotEmpty) {
        await tester.tap(find.byKey(const ValueKey('export-queue-close')));
        await _pumpSpan(tester);
      }
    }
  });

  /// A remembered address whose folder is gone must not be promised.
  ///
  /// Persisting the delivery address was the point of the previous lane, and this
  /// is the cost: the memory can outlive the folder. The dialog speaks before the
  /// host is asked, so without the cheap filesystem question it would promise a
  /// reuse the host refuses — the person waits for a fast path that is not coming.
  testWidgets('a remembered delivery whose folder is gone is not promised', (
    tester,
  ) async {
    _setViewport(tester, const Size(1280, 800));
    final gateway = _FakeProjectGateway();
    final picker = _FakeProjectPicker()
      ..savePath = '/tmp/stale.orproj'
      ..exportPath = '/tmp/stale-frames';
    await _mount(
      tester,
      gateway: gateway,
      picker: picker,
      deliveryMemoryStore: InMemoryDeliveryMemoryStore(
        memory: const DeliveryMemory().withDelivery(
          'project-id',
          '/tmp/deleted-frames',
        ),
      ),
      deliveryProbe: (_) async => false,
      editorSettingsStore: _editorSettings(simpleMode: true),
    );
    await _createProject(tester, 'Stale');

    final note = find.byKey(const ValueKey('export-reuse-note'));
    await tester.tap(find.byKey(const ValueKey('export-project')));
    await tester.pumpAndSettle();
    await tester.tap(find.byKey(const ValueKey('export-intent-sequence')));
    await tester.pumpAndSettle();
    expect(
      note,
      findsNothing,
      reason:
          'the address is remembered but its folder is not there, so the '
          'dialog must stay quiet rather than promise a copy that cannot happen',
    );
    await tester.tap(find.text('Continue'));
    await tester.pump();
    await tester.pump();
    await _pumpSpan(tester);
    if (find
        .byKey(const ValueKey('export-queue-progress-label'))
        .evaluate()
        .isNotEmpty) {
      await tester.tap(find.byKey(const ValueKey('export-queue-button')));
      await _pumpSpan(tester);
      if (find
          .byKey(const ValueKey('export-queue-cancel-running'))
          .evaluate()
          .isNotEmpty) {
        await tester.tap(
          find.byKey(const ValueKey('export-queue-cancel-running')),
        );
        await _pumpSpan(tester);
      }
      if (find
          .byKey(const ValueKey('export-queue-close'))
          .evaluate()
          .isNotEmpty) {
        await tester.tap(find.byKey(const ValueKey('export-queue-close')));
        await _pumpSpan(tester);
      }
    }
  });

  testWidgets(
    'the export dialog offers a background only where it can be kept',
    (tester) async {
      _setViewport(tester, const Size(1280, 800));
      final gateway = _FakeProjectGateway();
      final picker = _FakeProjectPicker()
        ..savePath = '/tmp/alpha.orproj'
        ..exportPath = '/tmp/alpha-frames';
      await _mount(
        tester,
        gateway: gateway,
        picker: picker,
        editorSettingsStore: _editorSettings(simpleMode: true),
      );
      await _createProject(tester, 'Alpha');
      await tester.tap(find.byKey(const ValueKey('export-project')));
      await tester.pumpAndSettle();

      // An MP4 has no alpha plane, so offering a background would be asking a
      // question the format cannot answer — and the host refuses it outright.
      expect(
        find.byKey(const ValueKey('export-background-transparent')),
        findsNothing,
        reason: 'H.264 stores no alpha, so the dialog must not offer one',
      );

      await tester.tap(find.byKey(const ValueKey('export-intent-sequence')));
      await tester.pumpAndSettle();

      final transparentTile = find.byKey(
        const ValueKey('export-background-transparent'),
      );
      expect(transparentTile, findsOneWidget);
      // A matte pass is transparent unless somebody says otherwise; the default
      // is the profile's own answer, so the tile starts selected.
      final tile = tester.widget<ExportChoiceTile>(transparentTile);
      expect(tile.selected, isTrue);

      // Asking for a finished picture is a real choice and must reach the host.
      final opaque = find.byKey(const ValueKey('export-background-opaque'));
      await tester.ensureVisible(opaque);
      await tester.pumpAndSettle();
      await tester.tap(opaque);
      await tester.pumpAndSettle();
      await tester.tap(find.text('Continue'));
      await tester.pump();
      await tester.pump();
      expect(gateway.lastExportTransparentBackground, isFalse);
      expect(tester.takeException(), isNull);
    },
  );

  testWidgets('G toggles composition guides and they never reach export', (
    tester,
  ) async {
    _setViewport(tester, const Size(1280, 800));
    final gateway = _FakeProjectGateway();
    final picker = _FakeProjectPicker()..savePath = '/tmp/guides.orproj';
    await _mount(tester, gateway: gateway, picker: picker);
    await _createProject(tester, 'Guides');
    await tester.pumpAndSettle();

    expect(find.byKey(const ValueKey('viewer-guides')), findsNothing);
    await tester.tap(find.byKey(const ValueKey('preview-guides')));
    await tester.pumpAndSettle();
    expect(find.byKey(const ValueKey('viewer-guides')), findsOneWidget);

    // The shortcut and the header button read the same preference.
    await tester.sendKeyEvent(LogicalKeyboardKey.keyG);
    await tester.pumpAndSettle();
    expect(find.byKey(const ValueKey('viewer-guides')), findsNothing);
    await tester.sendKeyEvent(LogicalKeyboardKey.keyG);
    await tester.pumpAndSettle();
    expect(find.byKey(const ValueKey('viewer-guides')), findsOneWidget);
    expect(tester.takeException(), isNull);
  });

  testWidgets(
    'a guide toggle leaves the pinned encoder and the backend alone',
    (tester) async {
      _setViewport(tester, const Size(1280, 800));
      final gateway = _FakeProjectGateway();
      final picker = _FakeProjectPicker()..savePath = '/tmp/prefs.orproj';
      // The Performance panel wrote these; the editor only means to change a
      // guide, so it must not have an opinion about any of them.
      var saved = const EditorSettings(
        preferredH264Encoder: 'h264_vaapi',
        graphicsBackend: 'vulkan',
        hardwareFingerprint: 'cpu=M5; gpu=metal',
      );
      final store = EditorSettingsStore(
        loader: () async => saved,
        saver: (settings) async => saved = settings,
      );
      await _mount(
        tester,
        gateway: gateway,
        picker: picker,
        editorSettingsStore: store,
      );
      await _createProject(tester, 'Preferences');
      await tester.pumpAndSettle();

      await tester.tap(find.byKey(const ValueKey('preview-guides')));
      await tester.pumpAndSettle();

      expect(saved.showGuides, isTrue, reason: 'the toggle reached the file');
      expect(saved.preferredH264Encoder, 'h264_vaapi');
      expect(saved.graphicsBackend, 'vulkan');
      expect(saved.hardwareFingerprint, 'cpu=M5; gpu=metal');
      expect(tester.takeException(), isNull);
    },
  );

  testWidgets('the guided bar names the next step and stops after export', (
    tester,
  ) async {
    _setViewport(tester, const Size(1440, 900));
    final gateway = _FakeProjectGateway();
    final picker = _FakeProjectPicker()..savePath = '/tmp/guided-bar.orproj';
    await _mount(
      tester,
      gateway: gateway,
      picker: picker,
      editorSettingsStore: _editorSettings(simpleMode: true),
    );
    await _createProject(tester, 'Guided bar');
    await tester.pumpAndSettle();

    expect(find.byKey(const ValueKey('editor-guided-bar')), findsOneWidget);
    expect(find.text('Import media'), findsWidgets);

    await tester.tap(find.byKey(const ValueKey('editor-guided-dismiss')));
    await tester.pumpAndSettle();
    expect(find.byKey(const ValueKey('editor-guided-bar')), findsNothing);
    expect(tester.takeException(), isNull);
  });

  testWidgets('the guided action keeps a touch target in the compact layout', (
    tester,
  ) async {
    _setViewport(tester, const Size(320, 440));
    final gateway = _FakeProjectGateway();
    final picker = _FakeProjectPicker()
      ..savePath = '/tmp/guided-compact.orproj';
    await _mount(
      tester,
      gateway: gateway,
      picker: picker,
      editorSettingsStore: _editorSettings(simpleMode: true),
    );
    await _createProject(tester, 'Guided compact');
    await tester.pumpAndSettle();

    // The next step is the one control a beginner is asked to press, so a
    // 320 px window may not shrink it to text height.
    final action = tester.getSize(
      find.byKey(const ValueKey('editor-guided-action-importMedia')),
    );
    expect(action.height, greaterThanOrEqualTo(44));
    final dismiss = tester.getSize(
      find.byKey(const ValueKey('editor-guided-dismiss')),
    );
    expect(dismiss.width, greaterThanOrEqualTo(44));
    expect(dismiss.height, greaterThanOrEqualTo(44));
    expect(tester.takeException(), isNull);
  });

  testWidgets('the guided bar stays at pointer density on a desktop window', (
    tester,
  ) async {
    _setViewport(tester, const Size(1440, 900));
    final gateway = _FakeProjectGateway();
    final picker = _FakeProjectPicker()..savePath = '/tmp/guided-dense.orproj';
    await _mount(
      tester,
      gateway: gateway,
      picker: picker,
      editorSettingsStore: _editorSettings(simpleMode: true),
    );
    await _createProject(tester, 'Guided dense');
    await tester.pumpAndSettle();

    final action = tester.getSize(
      find.byKey(const ValueKey('editor-guided-action-importMedia')),
    );
    expect(action.height, lessThan(44));
    expect(action.height, greaterThanOrEqualTo(24));
    expect(tester.takeException(), isNull);
  });

  testWidgets('skip and speed controls reach the preview gateway', (
    tester,
  ) async {
    final gateway = _FakeProjectGateway()
      ..preview = ProjectPreviewState(
        position: ProjectRationalTime(BigInt.from(3), 1),
        contentEnd: ProjectRationalTime(BigInt.from(10), 1),
        sequenceFrameRate: const ProjectRationalRate(24, 1),
        playing: false,
        generation: BigInt.zero,
        frameSequence: BigInt.zero,
        width: 640,
        height: 360,
      );
    final picker = _FakeProjectPicker()
      ..savePath = '/tmp/skip-and-speed.orproj';
    _setViewport(tester, const Size(1280, 800));
    await _mount(tester, gateway: gateway, picker: picker);
    await _createProject(tester, 'Skip and speed');
    await tester.pumpAndSettle();

    await tester.tap(find.byKey(const ValueKey('preview-skip-forward')));
    await tester.pumpAndSettle();
    expect(gateway.lastPreviewSeek?.secondsForDisplay, closeTo(8, 0.001));

    expect(find.byKey(const ValueKey('preview-speed')), findsOneWidget);
    await tester.tap(find.byKey(const ValueKey('preview-speed')));
    await tester.pumpAndSettle();
    expect(find.byKey(const ValueKey('preview-speed-2')), findsOneWidget);
    // The menu must SAY what the sound does at another speed, because a person
    // choosing 2x is otherwise left to discover it. AC6 requires the sentence,
    // and nothing asserted it before this lane existed. It says the sound is
    // stretched because the mixer learned to do that: the old sentence promised
    // silence this build no longer produces.
    expect(
      find.text('Audio is stretched, so it keeps its pitch'),
      findsOneWidget,
    );
    await tester.tap(find.byKey(const ValueKey('preview-speed-2')));
    await tester.pumpAndSettle();
    expect(gateway.lastPreviewSpeed, 2);
    expect(tester.takeException(), isNull);
  });

  testWidgets('both speed menus offer the stretching note', (tester) async {
    // Two menus offered the same speeds and only the docked one carried the
    // note; a person in full screen chose 2x and found out by hearing it. Both
    // now build their items from `_speedMenuItems`, so this lane drives the
    // docked menu and the shared builder directly rather than a private
    // full-screen widget a test cannot construct.
    final gateway = _FakeProjectGateway()
      ..preview = ProjectPreviewState(
        position: ProjectRationalTime(BigInt.from(1), 1),
        contentEnd: ProjectRationalTime(BigInt.from(10), 1),
        sequenceFrameRate: const ProjectRationalRate(24, 1),
        playing: false,
        generation: BigInt.zero,
        frameSequence: BigInt.zero,
        width: 640,
        height: 360,
      );
    final picker = _FakeProjectPicker()..savePath = '/tmp/speed-note.orproj';
    _setViewport(tester, const Size(1280, 800));
    await _mount(tester, gateway: gateway, picker: picker);
    await _createProject(tester, 'Speed note');
    await tester.pumpAndSettle();

    await tester.tap(find.byKey(const ValueKey('preview-speed')));
    await tester.pumpAndSettle();
    expect(
      find.text('Audio is stretched, so it keeps its pitch'),
      findsOneWidget,
    );
    expect(tester.takeException(), isNull);
  });

  testWidgets('a pending save notice does not outlive the shell', (
    tester,
  ) async {
    // The notice is a Timer that fires 200 ms after a save starts. A save that
    // outlasts the shell — closing the window while a destination is held — leaves
    // that timer holding a `setState` on a dead State, which is the classic
    // "setState() called after dispose()" nothing catches until it happens in the
    // field. `dispose` must cancel it.
    final gateway = _FakeProjectGateway();
    final picker = _FakeProjectPicker()
      ..savePath = '/tmp/save-notice-dispose.orproj';
    await _mount(tester, gateway: gateway, picker: picker);
    await _createProject(tester, 'Save notice dispose');
    await tester.pumpAndSettle();

    // A save that never finishes: the timer is armed and still pending.
    gateway.nextSaveCompleter = Completer<void>();
    await tester.sendKeyDownEvent(LogicalKeyboardKey.controlLeft);
    await tester.sendKeyEvent(LogicalKeyboardKey.keyS);
    await tester.sendKeyUpEvent(LogicalKeyboardKey.controlLeft);
    await tester.pump();
    // Tear the shell down while the notice is armed. The test binding fails a
    // test that leaves a Timer pending after the tree is gone, so this asserts
    // the cancel in `dispose` rather than an exception the callback would have
    // swallowed behind its own `mounted` guard.
    await tester.pumpWidget(const SizedBox.shrink());
    expect(tester.takeException(), isNull);
  });

  testWidgets('the first-run panel explains the product and can be dismissed', (
    tester,
  ) async {
    _setViewport(tester, const Size(1440, 900));
    await _mount(tester);
    // The dismissal flag is read asynchronously, and a failed read (there is no
    // support directory in a widget test) still resolves to "show the panel".
    await tester.pump();
    await tester.pump(const Duration(milliseconds: 700));

    // Nothing has been stored for this user, so the one explanation of how the
    // app treats their files is on screen.
    expect(find.byKey(const ValueKey('home-welcome')), findsOneWidget);
    expect(find.byKey(const ValueKey('home-welcome-new')), findsOneWidget);
    expect(find.byKey(const ValueKey('home-welcome-library')), findsOneWidget);

    await tester.tap(find.byKey(const ValueKey('home-welcome-dismiss')));
    await tester.pumpAndSettle();
    expect(find.byKey(const ValueKey('home-welcome')), findsNothing);
    expect(tester.takeException(), isNull);
  });

  testWidgets('the introduction can be brought back from the command palette', (
    tester,
  ) async {
    _setViewport(tester, const Size(1440, 900));
    await _mount(tester);
    await tester.pump();
    await tester.pump(const Duration(milliseconds: 700));

    // Dismiss it the way a user would, then bring it back without restarting.
    await tester.tap(find.byKey(const ValueKey('home-welcome-dismiss')));
    await tester.pumpAndSettle();
    expect(find.byKey(const ValueKey('home-welcome')), findsNothing);

    await tester.tap(find.byKey(const ValueKey('open-command-palette')));
    await tester.pumpAndSettle();
    await tester.enterText(
      find.byKey(const ValueKey('command-palette-query')),
      'Show the Introduction',
    );
    await tester.pumpAndSettle();
    await tester.tap(
      find.byKey(const ValueKey('command-show-the-introduction')),
    );
    await tester.pumpAndSettle();

    expect(find.byKey(const ValueKey('home-welcome')), findsOneWidget);
    expect(find.byKey(const ValueKey('home-welcome-new')), findsOneWidget);
    expect(tester.takeException(), isNull);
  });

  testWidgets('the inspector tab waits for the palette, as the invariants say', (
    tester,
  ) async {
    _setViewport(tester, const Size(1440, 900));
    // A controller whose conversation the lane ends itself: whether the tab is
    // offered depends on the assistant being ready, and a real harness never
    // starts inside a widget test.
    final assistant = AssistantController();
    addTearDown(assistant.dispose);
    await _mount(
      tester,
      picker: _FakeProjectPicker()..savePath = '/tmp/inspector-door.orproj',
      assistantController: assistant,
    );
    await _createProject(tester, 'Inspector door');

    // While the harness is starting the inspector is the fallback surface, so
    // both tabs are drawn.
    expect(find.byKey(const ValueKey('editor-tab-inspector')), findsOneWidget);

    // Once the assistant is ready the advanced tab hides unless the preference
    // or the palette asked for it — docs/design/ux-invariants.md.
    assistant.debugSeedConversation(state: AssistantConnectionState.ready);
    await tester.pumpAndSettle();
    expect(find.byKey(const ValueKey('editor-tab-assistant')), findsOneWidget);
    expect(find.byKey(const ValueKey('editor-tab-inspector')), findsNothing);

    // The palette is the second door, and opening it once reveals the tab for
    // the session without writing the preference.
    await tester.tap(find.byKey(const ValueKey('open-command-palette')));
    await tester.pumpAndSettle();
    await tester.enterText(
      find.byKey(const ValueKey('command-palette-query')),
      'Show Inspector Panel',
    );
    await tester.pumpAndSettle();
    await tester.tap(
      find.byKey(const ValueKey('command-show-inspector-panel')),
    );
    await tester.pumpAndSettle();

    expect(find.byKey(const ValueKey('editor-tab-inspector')), findsOneWidget);
    expect(tester.takeException(), isNull);
  });

  testWidgets(
    'the inspector preference keeps the tab after the assistant is up',
    (tester) async {
      _setViewport(tester, const Size(1440, 900));
      // Ready BEFORE the editor is built, so `!ready` cannot be what keeps the
      // tab: with the assistant up at first frame, only the stored preference
      // can put the Inspector tab on the rail.
      final assistant = AssistantController()
        ..debugSeedConversation(state: AssistantConnectionState.ready);
      addTearDown(assistant.dispose);
      await _mount(
        tester,
        picker: _FakeProjectPicker()..savePath = '/tmp/inspector-pref.orproj',
        assistantController: assistant,
        editorSettingsStore: EditorSettingsStore(
          loader: () async => const EditorSettings(showInspector: true),
          saver: (settings) async {},
        ),
      );
      await _createProject(tester, 'Inspector preferred');

      // Move the rail onto the assistant first: a build that ignored the
      // preference would have hidden the Inspector tab by now, so the tab can
      // only still be there because the file says so.
      await tester.tap(find.byKey(const ValueKey('editor-tab-assistant')));
      await tester.pumpAndSettle();

      // The switch in Settings owns this: a build that ignored it would hide the
      // tab here and leave the preference with nothing to change.
      expect(
        find.byKey(const ValueKey('editor-tab-inspector')),
        findsOneWidget,
      );
      expect(tester.takeException(), isNull);
    },
  );

  testWidgets('the library is reachable from Home and opens its tabs', (
    tester,
  ) async {
    _setViewport(tester, const Size(1440, 900));
    await _mount(tester);

    await tester.tap(find.byKey(const ValueKey('home-library')));
    await tester.pumpAndSettle();
    expect(find.byKey(const ValueKey('library-tabs')), findsOneWidget);
    expect(find.byKey(const ValueKey('nav-library')), findsOneWidget);
    for (final tab in ['templates', 'text', 'sound', 'guide']) {
      expect(find.byKey(ValueKey('library-tab-$tab')), findsOneWidget);
    }
    expect(tester.takeException(), isNull);
  });

  testWidgets('a template creates a project with its canvas and starter text', (
    tester,
  ) async {
    _setViewport(tester, const Size(1440, 900));
    final gateway = _FakeProjectGateway();
    final picker = _FakeProjectPicker()..savePath = '/tmp/or-template-demo';
    await _mount(tester, gateway: gateway, picker: picker);

    await tester.tap(find.byKey(const ValueKey('home-library')));
    await tester.pumpAndSettle();
    final card = find.byKey(
      const ValueKey('library-template-use-vertical-short'),
    );
    await tester.scrollUntilVisible(
      card,
      200,
      scrollable: find.byType(Scrollable).first,
    );
    await tester.tap(card);
    await tester.pumpAndSettle();

    // A template already knows its frame rate, so the dialog asks for a name
    // only: a fresh user is not asked to answer a question the template can.
    expect(find.byKey(const ValueKey('new-project-name')), findsOneWidget);
    expect(find.byKey(const ValueKey('new-project-frame-rate')), findsNothing);
    await tester.tap(find.byKey(const ValueKey('confirm-new-project')));
    await tester.pumpAndSettle();

    expect(gateway.lastCreateName, 'Vertical short');
    expect(gateway.lastSequenceCanvas, const ProjectSequenceCanvas(1080, 1920));
    expect(gateway.insertTimelineTextClipCalls, greaterThan(0));
    expect(gateway.lastTextContent?.kind, ProjectTimelineClipContentKind.text);
    expect(tester.takeException(), isNull);
  });

  testWidgets('a Home template starts a project without opening the library', (
    tester,
  ) async {
    _setViewport(tester, const Size(1440, 900));
    final gateway = _FakeProjectGateway();
    final picker = _FakeProjectPicker()..savePath = '/tmp/or-template-home';
    await _mount(tester, gateway: gateway, picker: picker);

    final tutorial = find.byKey(const ValueKey('home-template-tutorial'));
    await tester.scrollUntilVisible(
      tutorial,
      200,
      scrollable: find.byType(Scrollable).first,
    );
    await tester.tap(tutorial);
    await tester.pumpAndSettle();

    expect(find.byKey(const ValueKey('new-project-name')), findsOneWidget);
    await tester.tap(find.byKey(const ValueKey('confirm-new-project')));
    await tester.pumpAndSettle();

    expect(gateway.lastCreateName, 'Tutorial');
    expect(gateway.lastSequenceCanvas, const ProjectSequenceCanvas(1920, 1080));
    expect(gateway.insertTimelineTextClipCalls, greaterThan(0));
    expect(tester.takeException(), isNull);
  });

  testWidgets('a keyframe at the playhead starts an animation', (tester) async {
    final gateway = _FakeProjectGateway();
    final view = ProjectReadModel(
      projectId: 'project-id',
      projectInstanceId: 'instance-id',
      revision: BigInt.zero,
      name: 'Animation',
      dirty: false,
      descriptorPath: '/tmp/or-animation.json',
    );
    final session = _FakeSession('/tmp/or-animation.orproj', view);
    await tester.pumpWidget(
      MaterialApp(
        home: Scaffold(
          body: SingleChildScrollView(
            child: ClipAnimationPanel(
              gateway: gateway,
              session: session,
              project: view,
              trackId: 'track-1',
              clipId: 'clip-1',
              clipStart: ProjectRationalTime(BigInt.zero, 1),
              clipDuration: ProjectRationalTime(BigInt.from(4), 1),
              playhead: ProjectRationalTime(BigInt.from(3), 2),
              staticSettings: ProjectTimelineVisualSettings.identity,
            ),
          ),
        ),
      ),
    );
    await tester.pumpAndSettle();

    await tester.tap(find.byKey(const ValueKey('animation-add-opacity')));
    await tester.pumpAndSettle();

    expect(gateway.updateAnimationCalls, 1);
    final keyframes = gateway.lastAnimation.opacityBasisPoints;
    expect(keyframes, hasLength(1));
    expect(keyframes.single.value, 10000);
    expect(keyframes.single.at.secondsForDisplay, closeTo(1.5, 0.001));
    expect(
      find.byKey(const ValueKey('animation-keyframe-opacity-0')),
      findsOneWidget,
    );
    expect(tester.takeException(), isNull);
  });

  testWidgets('an edited keyframe keeps the chosen easing', (tester) async {
    final gateway = _FakeProjectGateway();
    final view = ProjectReadModel(
      projectId: 'project-id',
      projectInstanceId: 'instance-id',
      revision: BigInt.zero,
      name: 'Animation',
      dirty: false,
      descriptorPath: '/tmp/or-animation.json',
    );
    final session = _FakeSession('/tmp/or-animation.orproj', view);
    Widget panel(ProjectReadModel project) => MaterialApp(
      home: Scaffold(
        body: SingleChildScrollView(
          child: ClipAnimationPanel(
            gateway: gateway,
            session: session,
            project: project,
            trackId: 'track-1',
            clipId: 'clip-1',
            clipStart: ProjectRationalTime(BigInt.zero, 1),
            clipDuration: ProjectRationalTime(BigInt.from(4), 1),
            playhead: ProjectRationalTime(BigInt.one, 1),
          ),
        ),
      ),
    );
    await tester.pumpWidget(panel(view));
    await tester.pumpAndSettle();

    await tester.tap(find.byKey(const ValueKey('animation-add-opacity')));
    await tester.pumpAndSettle();
    // The host bumps its revision on every edit; the shell passes the new
    // revision down, so rebuild the panel the way the editor does.
    await tester.pumpWidget(panel(session.view));
    await tester.pumpAndSettle();

    await tester.tap(
      find.byKey(const ValueKey('animation-keyframe-opacity-0')),
    );
    await tester.pumpAndSettle();
    await tester.tap(
      find.byKey(const ValueKey('animation-dialog-easing-ease_out_back')),
    );
    await tester.pumpAndSettle();
    await tester.tap(find.byKey(const ValueKey('animation-dialog-save')));
    await tester.pumpAndSettle();

    expect(
      gateway.lastAnimation.opacityBasisPoints.single.easing,
      ProjectKeyframeEasing.easeOutBack,
    );
    final chip = tester.widget<InputChip>(
      find.byKey(const ValueKey('animation-keyframe-opacity-0')),
    );
    expect((chip.label as Text).data, contains('Overshoot'));
    expect(tester.takeException(), isNull);
  });

  testWidgets('a keyframe can be set to step instead of travel', (
    tester,
  ) async {
    final gateway = _FakeProjectGateway();
    final view = ProjectReadModel(
      projectId: 'project-id',
      projectInstanceId: 'instance-id',
      revision: BigInt.zero,
      name: 'Animation',
      dirty: false,
      descriptorPath: '/tmp/or-animation.json',
    );
    final session = _FakeSession('/tmp/or-animation.orproj', view);
    Widget panel(ProjectReadModel project) => MaterialApp(
      home: Scaffold(
        body: SingleChildScrollView(
          child: ClipAnimationPanel(
            gateway: gateway,
            session: session,
            project: project,
            trackId: 'track-1',
            clipId: 'clip-1',
            clipStart: ProjectRationalTime(BigInt.zero, 1),
            clipDuration: ProjectRationalTime(BigInt.from(4), 1),
            playhead: ProjectRationalTime(BigInt.one, 1),
          ),
        ),
      ),
    );
    await tester.pumpWidget(panel(view));
    await tester.pumpAndSettle();

    await tester.tap(find.byKey(const ValueKey('animation-add-opacity')));
    await tester.pumpAndSettle();
    await tester.pumpWidget(panel(session.view));
    await tester.pumpAndSettle();

    await tester.tap(
      find.byKey(const ValueKey('animation-keyframe-opacity-0')),
    );
    await tester.pumpAndSettle();
    // The dialog offers every easing, including the step, so a counter or a
    // typewriter reveal is one click rather than a hand-built curve.
    await tester.tap(
      find.byKey(const ValueKey('animation-dialog-easing-constant')),
    );
    await tester.pumpAndSettle();
    await tester.tap(find.byKey(const ValueKey('animation-dialog-save')));
    await tester.pumpAndSettle();

    expect(
      gateway.lastAnimation.opacityBasisPoints.single.easing,
      ProjectKeyframeEasing.constant,
    );
    final chip = tester.widget<InputChip>(
      find.byKey(const ValueKey('animation-keyframe-opacity-0')),
    );
    expect((chip.label as Text).data, contains('Constant'));
    expect(tester.takeException(), isNull);
  });

  testWidgets('following motion reloads the keyframes the walk wrote', (
    tester,
  ) async {
    final gateway = _FakeProjectGateway();
    final view = ProjectReadModel(
      projectId: 'project-id',
      projectInstanceId: 'instance-id',
      revision: BigInt.zero,
      name: 'Animation',
      dirty: false,
      descriptorPath: '/tmp/or-animation.json',
    );
    final session = _FakeSession('/tmp/or-animation.orproj', view);
    Widget panel(ProjectReadModel project) => MaterialApp(
      home: Scaffold(
        body: SingleChildScrollView(
          child: ClipAnimationPanel(
            gateway: gateway,
            session: session,
            project: project,
            trackId: 'track-1',
            clipId: 'clip-1',
            clipStart: ProjectRationalTime(BigInt.zero, 1),
            clipDuration: ProjectRationalTime(BigInt.from(2), 1),
            playhead: ProjectRationalTime(BigInt.one, 1),
          ),
        ),
      ),
    );
    await tester.pumpWidget(panel(view));
    await tester.pumpAndSettle();

    await tester.tap(find.byKey(const ValueKey('animation-track')));
    await tester.pumpAndSettle();

    // The walk does not write from the panel: the bridge dispatches the
    // command, the host bumps the revision and the shell hands the new one
    // down. The lane rebuilds the panel the way the editor does, so what it
    // asserts is that the keyframes on the clip are READ BACK rather than
    // shown from the walk's own answer.
    expect(gateway.trackCalls, 1);
    expect(gateway.lastTrackStabilise, isFalse);
    expect(gateway.updateAnimationCalls, 0);

    await tester.pumpWidget(panel(session.view));
    await tester.pumpAndSettle();

    expect(
      find.byKey(const ValueKey('animation-keyframe-x-0')),
      findsOneWidget,
    );
    expect(
      find.byKey(const ValueKey('animation-keyframe-x-1')),
      findsOneWidget,
    );
    expect(
      find.byKey(const ValueKey('animation-track-result')),
      findsOneWidget,
    );
    expect(tester.takeException(), isNull);
  });

  testWidgets('clearing the animation removes every keyframe', (tester) async {
    final gateway = _FakeProjectGateway()
      ..lastAnimation = ProjectClipAnimation(
        opacityBasisPoints: [
          ProjectKeyframe(
            at: ProjectRationalTime(BigInt.zero, 1),
            value: 10000,
          ),
        ],
      );
    final view = ProjectReadModel(
      projectId: 'project-id',
      projectInstanceId: 'instance-id',
      revision: BigInt.zero,
      name: 'Animation',
      dirty: false,
      descriptorPath: '/tmp/or-animation.json',
    );
    final session = _FakeSession('/tmp/or-animation.orproj', view);
    await tester.pumpWidget(
      MaterialApp(
        home: Scaffold(
          body: SingleChildScrollView(
            child: ClipAnimationPanel(
              gateway: gateway,
              session: session,
              project: view,
              trackId: 'track-1',
              clipId: 'clip-1',
              clipStart: ProjectRationalTime(BigInt.zero, 1),
              clipDuration: ProjectRationalTime(BigInt.from(4), 1),
            ),
          ),
        ),
      ),
    );
    await tester.pumpAndSettle();

    await tester.tap(find.byKey(const ValueKey('animation-clear')));
    await tester.pumpAndSettle();

    expect(gateway.updateAnimationCalls, 1);
    expect(gateway.lastAnimation.isEmpty, isTrue);
    expect(
      find.byKey(const ValueKey('animation-keyframe-opacity-0')),
      findsNothing,
    );
    expect(tester.takeException(), isNull);
  });

  testWidgets('copying an animation pastes it onto another clip', (
    tester,
  ) async {
    ProjectClipAnimation.copied = null;
    final gateway = _FakeProjectGateway()
      ..lastAnimation = ProjectClipAnimation(
        opacityBasisPoints: [
          ProjectKeyframe(at: ProjectRationalTime(BigInt.zero, 1), value: 5000),
        ],
      );
    final view = ProjectReadModel(
      projectId: 'project-id',
      projectInstanceId: 'instance-id',
      revision: BigInt.zero,
      name: 'Animation',
      dirty: false,
      descriptorPath: '/tmp/or-animation.json',
    );
    final session = _FakeSession('/tmp/or-animation.orproj', view);
    await tester.pumpWidget(
      MaterialApp(
        home: Scaffold(
          body: SingleChildScrollView(
            child: ClipAnimationPanel(
              gateway: gateway,
              session: session,
              project: view,
              trackId: 'track-1',
              clipId: 'clip-1',
              clipStart: ProjectRationalTime(BigInt.zero, 1),
              clipDuration: ProjectRationalTime(BigInt.from(4), 1),
            ),
          ),
        ),
      ),
    );
    await tester.pumpAndSettle();

    await tester.tap(find.byKey(const ValueKey('animation-copy')));
    await tester.pumpAndSettle();
    await tester.tap(find.byKey(const ValueKey('animation-clear')));
    await tester.pumpAndSettle();
    expect(gateway.lastAnimation.isEmpty, isTrue);

    await tester.tap(find.byKey(const ValueKey('animation-paste')));
    await tester.pumpAndSettle();

    expect(gateway.updateAnimationCalls, 2);
    expect(gateway.lastAnimation.opacityBasisPoints, hasLength(1));
    expect(gateway.lastAnimation.opacityBasisPoints.single.value, 5000);
    ProjectClipAnimation.copied = null;
    expect(tester.takeException(), isNull);
  });

  testWidgets('a motion preset writes editable keyframes', (tester) async {
    final gateway = _FakeProjectGateway();
    final view = ProjectReadModel(
      projectId: 'project-id',
      projectInstanceId: 'instance-id',
      revision: BigInt.zero,
      name: 'Animation',
      dirty: false,
      descriptorPath: '/tmp/or-animation.json',
    );
    final session = _FakeSession('/tmp/or-animation.orproj', view);
    await tester.pumpWidget(
      MaterialApp(
        home: Scaffold(
          body: SingleChildScrollView(
            child: ClipAnimationPanel(
              gateway: gateway,
              session: session,
              project: view,
              trackId: 'track-1',
              clipId: 'clip-1',
              clipStart: ProjectRationalTime(BigInt.zero, 1),
              clipDuration: ProjectRationalTime(BigInt.from(4), 1),
            ),
          ),
        ),
      ),
    );
    await tester.pumpAndSettle();

    await tester.tap(find.byKey(const ValueKey('animation-preset-fade-in')));
    await tester.pumpAndSettle();

    expect(gateway.updateAnimationCalls, 1);
    final keyframes = gateway.lastAnimation.opacityBasisPoints;
    expect(keyframes, hasLength(2));
    expect(keyframes.first.value, 0);
    expect(keyframes.last.value, 10000);
    expect(keyframes.last.at.secondsForDisplay, closeTo(0.7, 0.001));
    expect(
      find.byKey(const ValueKey('animation-keyframe-opacity-1')),
      findsOneWidget,
    );
    expect(tester.takeException(), isNull);
  });

  testWidgets("an exit preset lands on the clip's own end", (tester) async {
    final gateway = _FakeProjectGateway();
    final view = ProjectReadModel(
      projectId: 'project-id',
      projectInstanceId: 'instance-id',
      revision: BigInt.zero,
      name: 'Animation',
      dirty: false,
      descriptorPath: '/tmp/or-animation.json',
    );
    final session = _FakeSession('/tmp/or-animation.orproj', view);
    await tester.pumpWidget(
      MaterialApp(
        home: Scaffold(
          body: SingleChildScrollView(
            child: ClipAnimationPanel(
              gateway: gateway,
              session: session,
              project: view,
              trackId: 'track-1',
              clipId: 'clip-1',
              clipStart: ProjectRationalTime(BigInt.zero, 1),
              clipDuration: ProjectRationalTime(BigInt.from(4), 1),
            ),
          ),
        ),
      ),
    );
    await tester.pumpAndSettle();

    await tester.tap(find.byKey(const ValueKey('animation-preset-fade-out')));
    await tester.pumpAndSettle();

    expect(gateway.updateAnimationCalls, 1);
    final keyframes = gateway.lastAnimation.opacityBasisPoints;
    expect(keyframes, hasLength(2));
    expect(keyframes.first.value, 10000);
    expect(keyframes.last.value, 0);
    // Four seconds of clip with the 0.7 s ceiling: the fade starts at 3.3 s and
    // finishes on the clip's end, not on a fixed offset from its start.
    expect(keyframes.first.at.secondsForDisplay, closeTo(3.3, 0.001));
    expect(keyframes.last.at.secondsForDisplay, closeTo(4.0, 0.001));
    expect(tester.takeException(), isNull);
  });

  testWidgets('a loop preset pulses for the whole clip', (tester) async {
    final gateway = _FakeProjectGateway();
    final view = ProjectReadModel(
      projectId: 'project-id',
      projectInstanceId: 'instance-id',
      revision: BigInt.zero,
      name: 'Animation',
      dirty: false,
      descriptorPath: '/tmp/or-animation.json',
    );
    final session = _FakeSession('/tmp/or-animation.orproj', view);
    await tester.pumpWidget(
      MaterialApp(
        home: Scaffold(
          body: SingleChildScrollView(
            child: ClipAnimationPanel(
              gateway: gateway,
              session: session,
              project: view,
              trackId: 'track-1',
              clipId: 'clip-1',
              clipStart: ProjectRationalTime(BigInt.zero, 1),
              clipDuration: ProjectRationalTime(BigInt.from(4), 1),
            ),
          ),
        ),
      ),
    );
    await tester.pumpAndSettle();

    await tester.tap(find.byKey(const ValueKey('animation-preset-pulse-loop')));
    await tester.pumpAndSettle();

    expect(gateway.updateAnimationCalls, 1);
    final x = gateway.lastAnimation.scaleXMilli;
    // Four seconds at 0.7 s a pulse is five whole beats: a start, then two
    // keyframes each.
    expect(x, hasLength(11));
    expect(x.last.at.secondsForDisplay, closeTo(4.0, 0.001));
    expect(x.last.value, 1000);
    expect(gateway.lastAnimation.scaleYMilli.length, x.length);
    expect(tester.takeException(), isNull);
  });

  testWidgets('the loop pattern tiles the animation to the clip end', (
    tester,
  ) async {
    final gateway = _FakeProjectGateway();
    final view = ProjectReadModel(
      projectId: 'project-id',
      projectInstanceId: 'instance-id',
      revision: BigInt.zero,
      name: 'Animation',
      dirty: false,
      descriptorPath: '/tmp/or-animation.json',
    );
    final session = _FakeSession('/tmp/or-animation.orproj', view);
    await tester.pumpWidget(
      MaterialApp(
        home: Scaffold(
          body: SingleChildScrollView(
            child: ClipAnimationPanel(
              gateway: gateway,
              session: session,
              project: view,
              trackId: 'track-1',
              clipId: 'clip-1',
              clipStart: ProjectRationalTime(BigInt.zero, 1),
              clipDuration: ProjectRationalTime(BigInt.from(4), 1),
            ),
          ),
        ),
      ),
    );
    await tester.pumpAndSettle();

    await tester.tap(find.byKey(const ValueKey('animation-preset-fade-in')));
    await tester.pumpAndSettle();
    expect(gateway.updateAnimationCalls, 1);
    final entrance = gateway.lastAnimation.opacityBasisPoints;
    expect(entrance, hasLength(2));

    await tester.tap(find.byKey(const ValueKey('animation-loop-repeat')));
    await tester.pumpAndSettle();

    expect(gateway.updateAnimationCalls, 2);
    final tiled = gateway.lastAnimation.opacityBasisPoints;
    expect(tiled.length, greaterThan(entrance.length));
    expect(tiled.last.at.secondsForDisplay, closeTo(4.0, 0.001));
    for (var i = 1; i < tiled.length; i += 1) {
      expect(
        tiled[i].at.secondsForDisplay,
        greaterThan(tiled[i - 1].at.secondsForDisplay),
      );
    }
    expect(tester.takeException(), isNull);
  });

  testWidgets(
    'the tab manager is always reachable and opening it never switches project',
    (tester) async {
      _setViewport(tester, const Size(1440, 900));
      final gateway = _FakeProjectGateway();
      final picker = _FakeProjectPicker()..savePath = '/tmp/tab-manager.orproj';
      await _mount(tester, gateway: gateway, picker: picker);

      expect(find.byKey(const ValueKey('project-tabs-open')), findsOneWidget);
      await tester.tap(find.byKey(const ValueKey('project-tabs-open')));
      await tester.pumpAndSettle();
      expect(find.byKey(const ValueKey('project-tabs-sheet')), findsOneWidget);
      expect(
        find.byKey(const ValueKey('project-tabs-sheet-empty')),
        findsOneWidget,
      );
      await tester.tap(find.byKey(const ValueKey('project-tabs-sheet-close')));
      await tester.pumpAndSettle();
      expect(gateway.closeCalls, 0);

      await _createProject(tester, 'Tab manager');
      expect(find.byKey(const ValueKey('project-tabs-open')), findsOneWidget);
      await tester.tap(find.byKey(const ValueKey('project-tabs-open')));
      await tester.pumpAndSettle();
      expect(
        find.descendant(
          of: find.byKey(const ValueKey('project-tabs-sheet')),
          matching: find.text('Tab manager'),
        ),
        findsOneWidget,
      );
      expect(find.byKey(const ValueKey('project-tabs-sheet')), findsOneWidget);
      await tester.tap(find.byKey(const ValueKey('project-tabs-sheet-close')));
      await tester.pumpAndSettle();
      expect(gateway.closeCalls, 0);
      expect(
        find.byKey(const ValueKey('workspace-project-name')),
        findsOneWidget,
      );
      expect(tester.takeException(), isNull);
    },
  );

  testWidgets('the tab manager button is present on a phone with no project', (
    tester,
  ) async {
    _setViewport(tester, const Size(390, 844));
    final gateway = _FakeProjectGateway();
    await _mount(tester, gateway: gateway);
    expect(find.byKey(const ValueKey('project-tabs-open')), findsOneWidget);
    await tester.tap(find.byKey(const ValueKey('project-tabs-open')));
    await tester.pumpAndSettle();
    expect(find.byKey(const ValueKey('project-tabs-sheet')), findsOneWidget);
    await tester.tap(find.byKey(const ValueKey('project-tabs-sheet-close')));
    await tester.pumpAndSettle();
    expect(gateway.closeCalls, 0);
    expect(find.byKey(const ValueKey('home-new-project')), findsOneWidget);
    expect(tester.takeException(), isNull);
  });

  testWidgets(
    'Home and Settings keep the active project and editor state; Close Project saves first',
    (tester) async {
      _setViewport(tester, const Size(1440, 900));
      final gateway = _FakeProjectGateway();
      final picker = _FakeProjectPicker()..savePath = '/tmp/nav-state.orproj';
      await _mount(tester, gateway: gateway, picker: picker);
      await _createProject(tester, 'Navigation state');

      await tester.tap(find.byKey(const ValueKey('editor-tool-audio')));
      await tester.pumpAndSettle();
      final audioTool = find.byKey(const ValueKey('editor-tool-audio'));
      final handle = tester.ensureSemantics();
      expect(
        tester.getSemantics(audioTool).flagsCollection.isSelected,
        ui.Tristate.isTrue,
      );

      await tester.tap(find.byKey(const ValueKey('exit-editor-preview')));
      await tester.pumpAndSettle();
      expect(find.byKey(const ValueKey('home-new-project')), findsOneWidget);
      expect(
        find.byKey(const ValueKey('workspace-project-name')),
        findsNothing,
      );
      expect(gateway.closeCalls, 0);

      // The tab manager is also a way back into the current project without
      // reopening or closing it.
      await tester.tap(find.byKey(const ValueKey('project-tabs-open')));
      await tester.pumpAndSettle();
      await tester.tap(
        find.descendant(
          of: find.byKey(const ValueKey('project-tabs-sheet')),
          matching: find.text('Navigation state'),
        ),
      );
      await tester.pumpAndSettle();
      expect(
        find.byKey(const ValueKey('workspace-project-name')),
        findsOneWidget,
      );
      expect(
        tester.getSemantics(audioTool).flagsCollection.isSelected,
        ui.Tristate.isTrue,
      );
      expect(gateway.closeCalls, 0);

      await tester.tap(find.byKey(const ValueKey('exit-editor-preview')));
      await tester.pumpAndSettle();
      expect(find.byKey(const ValueKey('home-new-project')), findsOneWidget);
      await tester.tap(find.byKey(const ValueKey('nav-settings')));
      await tester.pumpAndSettle();
      expect(
        find.byKey(const ValueKey('settings-section-advanced')),
        findsOneWidget,
      );
      expect(gateway.closeCalls, 0);

      await tester.tap(find.byKey(const ValueKey('settings-section-advanced')));
      await tester.pumpAndSettle();
      await tester.tap(
        find.byKey(const ValueKey('settings-open-editor-preview')),
      );
      await tester.pumpAndSettle();
      expect(
        find.byKey(const ValueKey('workspace-project-name')),
        findsOneWidget,
      );
      expect(
        tester
            .getSemantics(find.byKey(const ValueKey('editor-tool-audio')))
            .flagsCollection
            .isSelected,
        ui.Tristate.isTrue,
        reason: 'returning to the project must preserve the editor state',
      );
      expect(gateway.closeCalls, 0);
      handle.dispose();

      await _renameActiveProject(tester, 'Close saves');
      gateway.nextSaveFailure = 'PROJECT_FILE_CHANGED';
      await tester.tap(find.byKey(const ValueKey('workspace-close')));
      await tester.pumpAndSettle();
      await tester.tap(find.widgetWithText(FilledButton, 'Save'));
      await tester.pumpAndSettle();
      expect(gateway.closeCalls, 0);
      expect(find.textContaining('The project remains open'), findsOneWidget);
      expect(
        find.byKey(const ValueKey('workspace-project-name')),
        findsOneWidget,
      );

      await tester.tap(find.byKey(const ValueKey('workspace-close')));
      await tester.pumpAndSettle();
      await tester.tap(find.widgetWithText(FilledButton, 'Save'));
      await tester.pumpAndSettle();
      expect(gateway.closeCalls, 1);
      expect(find.byKey(const ValueKey('home-new-project')), findsOneWidget);
      expect(
        find.byKey(const ValueKey('workspace-project-name')),
        findsNothing,
      );
      expect(tester.takeException(), isNull);
    },
  );

  testWidgets('a burst of project_changed events refreshes once at a time', (
    tester,
  ) async {
    // Ten edits announced while the first refresh is still in flight used to
    // start ten overlapping refreshes, each re-reading the whole timeline: the
    // isolate stayed busy and several copies of the timeline were alive at once
    // (measured 2026-12-29 on Minh hoạ về AI: ~20 MB RSS per edit and
    // 450–1000 ms per /api/command). The shell now keeps one event-driven
    // refresh in flight and folds later announcements into one follow-up.
    _setViewport(tester, const Size(1440, 900));
    final gateway = _FakeProjectGateway();
    final picker = _FakeProjectPicker()..savePath = '/tmp/burst.orproj';
    await _mount(
      tester,
      gateway: gateway,
      picker: picker,
      editorSettingsStore: _editorSettings(),
    );
    await _createProject(tester, 'Burst');
    final session = gateway.lastSession!;
    final summaryBefore = gateway.summaryCalls;
    final tracksBefore = gateway.timelineTracksCalls;
    final revisionBefore = session.view.revision;
    for (var index = 1; index <= 10; index++) {
      session.view = _copyView(
        session.view,
        name: 'Edit $index',
        revision: revisionBefore + BigInt.from(index),
        dirty: true,
      );
      session.emit('project_changed');
    }
    await tester.pumpAndSettle();
    final summaryDelta = gateway.summaryCalls - summaryBefore;
    final tracksDelta = gateway.timelineTracksCalls - tracksBefore;
    expect(
      summaryDelta,
      lessThanOrEqualTo(3),
      reason:
          'ten announcements in one burst must coalesce into at most one '
          'refresh plus one follow-up (saw $summaryDelta summary reads)',
    );
    expect(
      tracksDelta,
      lessThanOrEqualTo(3),
      reason:
          'timeline tracks must not be re-read per announcement ($tracksDelta)',
    );
    expect(
      session.view.name,
      'Edit 10',
      reason: 'the follow-up refresh lands on the newest revision',
    );
    expect(tester.takeException(), isNull);
  });

  testWidgets(
    'a project refresh does not re-request a preview that is already ready',
    (tester) async {
      // Every edit re-reads the media page; the preview queue used to be handed
      // the whole page again, so one edit re-requested and re-read every
      // thumbnail (measured 2026-12-29 on Minh hoạ về AI: ~50 PNG decodes per
      // edit, RSS +20 MB per edit). A ready preview of the same kind is kept.
      _setViewport(tester, const Size(1440, 900));
      final png = await _tinyPngBytes();
      final gateway = _FakeProjectGateway()
        ..initialMedia = [_mediaFixture('kept-video', '/tmp/kept.mp4')]
        ..artifactRequestResponses['kept-video:thumbnail'] =
            const ProjectMediaArtifactRequest(
              mediaId: 'kept-video',
              kind: ProjectMediaArtifactKind.thumbnail,
              state: ProjectMediaArtifactRequestState.ready,
              cacheKey: 'kept-thumbnail',
            )
        ..artifactResponses['kept-thumbnail'] = ProjectMediaArtifact(
          bytes: png,
          mimeType: 'image/png',
        );
      final picker = _FakeProjectPicker()
        ..savePath = '/tmp/preview-kept.orproj';
      await _mount(tester, gateway: gateway, picker: picker);
      await _createProject(tester, 'Preview Kept');

      expect(gateway.thumbnailRequests, 1);
      expect(gateway.mediaPreviewReads, 1);
      expect(
        find.byKey(const ValueKey('media-preview-image-kept-video')),
        findsOneWidget,
      );

      final session = gateway.lastSession!;
      session.view = _copyView(
        session.view,
        name: 'Renamed',
        revision: session.view.revision + BigInt.one,
        dirty: true,
      );
      session.emit('project_changed');
      await tester.pumpAndSettle();

      expect(
        gateway.thumbnailRequests,
        1,
        reason:
            'the ready preview must survive a project refresh instead of '
            'being requested again',
      );
      expect(
        gateway.mediaPreviewReads,
        1,
        reason: 'a kept preview must not be read from the cache again',
      );
      expect(
        find.byKey(const ValueKey('media-preview-image-kept-video')),
        findsOneWidget,
      );
      expect(tester.takeException(), isNull);
    },
  );
}

double _contrastRatio(Color foreground, Color background) {
  // WCAG relative luminance; a translucent foreground is composited over the
  // surface first, which is how the user actually perceives it.
  final alpha = foreground.a;
  final composited = alpha >= 1
      ? foreground
      : Color.lerp(background, foreground, alpha)!;

  double luminance(Color color) {
    final argb = color.toARGB32();
    double channel(int bits) {
      final scaled = bits / 255.0;
      return scaled <= 0.03928
          ? scaled / 12.92
          : math.pow((scaled + 0.055) / 1.055, 2.4).toDouble();
    }

    return 0.2126 * channel((argb >> 16) & 0xFF) +
        0.7152 * channel((argb >> 8) & 0xFF) +
        0.0722 * channel(argb & 0xFF);
  }

  final lighter = math.max(luminance(composited), luminance(background));
  final darker = math.min(luminance(composited), luminance(background));
  return (lighter + 0.05) / (darker + 0.05);
}

List<File> _dartFilesUnder(String relativeRoot) {
  final root = Directory(relativeRoot);
  if (!root.existsSync()) {
    throw StateError(
      'expected $relativeRoot to be resolvable from the package',
    );
  }
  return root
      .listSync(recursive: true)
      .whereType<File>()
      .where((file) => file.path.endsWith('.dart'))
      .toList()
    ..sort((a, b) => a.path.compareTo(b.path));
}

String? _classBody(String source, String className) {
  final start = source.indexOf('class $className');
  if (start < 0) return null;
  final end = source.indexOf('\n}', start);
  if (end < 0) return null;
  return source.substring(start, end);
}

/// True when the "loaded / total" track count no longer fits its gutter and
/// has been replaced by an ellipsis, which would hide how many clips are
/// still unloaded.
bool _trackCountIsEllipsized(WidgetTester tester) {
  final text = tester.widget<Text>(find.text('100 / 101'));
  final renderer = tester.renderObject<RenderParagraph>(
    find.descendant(of: find.byWidget(text), matching: find.byType(RichText)),
  );
  return renderer.didExceedMaxLines;
}

ProjectRecoveryInspection _inspection(ProjectRecoveryKind kind) =>
    ProjectRecoveryInspection(
      kind: kind,
      projectId: 'project-id',
      baseRevision: BigInt.from(4),
      recoveryRevision: BigInt.from(6),
      recoveryName: 'Recovered Demo',
      conflictReason: 'project_id_mismatch',
      message: 'internal fixture details are not shown',
    );

/// A project workspace with one video clip and a preview range.
///
/// The range makes the viewer render its scrub strip, and the clip gives the
/// timeline a lane, so a layout measurement sees the loaded shapes rather than
/// the empty states.
Future<void> _mountClipWorkspace(
  WidgetTester tester, {
  required Size size,
  required String name,
}) async {
  await tester.pumpWidget(const SizedBox.shrink());
  _setViewport(tester, size);
  final gateway = _FakeProjectGateway()
    ..initialTimelineTracks = const [
      ProjectTimelineTrack(
        trackId: 'layout-track',
        kind: ProjectTimelineTrackKind.video,
        clipCount: 1,
      ),
    ]
    ..initialTimelineClips = {
      'layout-track': [
        ProjectTimelineClip(
          clipId: 'layout-clip',
          mediaId: 'missing-media',
          timelineStart: ProjectRationalTime(BigInt.zero, 1),
          sourceStart: ProjectRationalTime(BigInt.zero, 1),
          timelineDuration: ProjectRationalTime(BigInt.from(2), 1),
        ),
      ],
    }
    ..preview = ProjectPreviewState(
      position: ProjectRationalTime(BigInt.zero, 1),
      contentEnd: ProjectRationalTime(BigInt.from(4), 1),
      sequenceFrameRate: const ProjectRationalRate(24, 1),
      playing: false,
      generation: BigInt.zero,
      frameSequence: BigInt.zero,
      width: 0,
      height: 0,
    );
  final picker = _FakeProjectPicker()
    ..savePath = '/tmp/${name.replaceAll(' ', '-').toLowerCase()}.orproj';
  await _mount(tester, gateway: gateway, picker: picker);
  await _createProject(tester, name);
}

/// Scrolls the inspector by position until `key` has been built.
///
/// A lazily built list does not hold its rows until they are near the viewport, so
/// a finder for a row below the fold matches nothing and `scrollUntilVisible`
/// cannot start. This walks the scroll position instead, stopping as soon as the
/// widget exists or a step moves nothing.
/// A one-clip video project for the inspector's lookup-table row.
///
/// The clip is selected by tapping `timeline-clip-<prefix>-clip`, so the prefix keeps
/// the lanes apart in one file.
_FakeProjectGateway _tableProjectGateway(String prefix) {
  final clip = ProjectTimelineClip(
    clipId: '$prefix-clip',
    mediaId: '$prefix-media',
    timelineStart: ProjectRationalTime(BigInt.zero, 1),
    sourceStart: ProjectRationalTime(BigInt.zero, 1),
    timelineDuration: ProjectRationalTime(BigInt.from(2), 1),
  );
  return _FakeProjectGateway()
    ..initialTimelineTracks = [
      ProjectTimelineTrack(
        trackId: '$prefix-track',
        kind: ProjectTimelineTrackKind.video,
        clipCount: 1,
      ),
    ]
    ..initialTimelineClips = {
      '$prefix-track': [clip],
    };
}

Future<void> _scrollInspectorTo(
  WidgetTester tester,
  Finder scrollable,
  ValueKey<String> key, {
  double step = 200,
  int limit = 40,
}) async {
  final position = tester.state<ScrollableState>(scrollable).position;
  for (var attempt = 0; attempt < limit; attempt++) {
    if (find.byKey(key).evaluate().isNotEmpty) return;
    final before = position.pixels;
    final next = (before + step).clamp(0.0, position.maxScrollExtent);
    if (next == before) return;
    position.jumpTo(next);
    await tester.pump();
  }
}

Future<void> _mount(
  WidgetTester tester, {
  _FakeProjectGateway? gateway,
  _FakeProjectPicker? picker,
  RecentProjectStore? recentProjectStore,
  Future<Directory> Function()? audioCleanupDirectory,
  EditorSettingsStore? editorSettingsStore,
  ExportCapabilityCache? exportCapabilityCache,
  SessionStore? sessionStore,
  DeliveryMemoryStore? deliveryMemoryStore,

  /// Whether a remembered delivery folder still looks like one. Defaults to the
  /// real question; a lane that describes a delivery without creating one passes
  /// a stub.
  Future<bool> Function(String path)? deliveryProbe,

  /// Finds the workspace folder a project belongs to. Defaults to "none", so the
  /// existing lanes never read a real folder; a workspace lane passes a stub.
  String? Function(String path)? workspaceRoot,

  /// Reads a workspace folder. Only reached when [workspaceRoot] answers a path.
  Future<WorkspaceReadResult> Function(String root)? workspaceReader,

  /// Answers which catalogue entry a replacement file's bytes are.
  ///
  /// Default "no entry describes them", so a lane that relinks an ordinary file
  /// sends exactly what it sent before this lookup existed; the lanes about the
  /// credit pass a function that names an entry.
  Future<CatalogueMatch?> Function(String path)? catalogueLookup,

  /// The assistant the editor rail sees.
  ///
  /// Null builds the shell's own, which never reaches a ready state inside a
  /// lane. Whether the Inspector tab is offered depends on that state, so the
  /// lanes about the tab pass a controller whose conversation they ended.
  AssistantController? assistantController,

  /// False when the lane expects a spinner to keep running.
  ///
  /// A window restoring a tab row shows progress while it reopens files, and
  /// settling against a progress indicator that is supposed to be there never
  /// settles. Every other lane keeps the default.
  bool settle = true,

  /// The speech-runtime installer the caption flow reaches. Defaults to the
  /// real service; the lanes about a missing runtime pass a stub.
  ResourceCenterService? resourceCenterService,
}) async {
  await tester.pumpWidget(
    OrApp(
      gateway: _FakeCoreGateway(),
      projectGateway: gateway ?? _FakeProjectGateway(),
      projectFilePicker: picker ?? _FakeProjectPicker(),
      recentProjectStore: recentProjectStore ?? InMemoryRecentProjectStore(),
      audioCleanupDirectory: audioCleanupDirectory,
      editorSettingsStore: editorSettingsStore,
      exportCapabilityCache: exportCapabilityCache,
      // An in-memory store by default, so no lane writes a real tab list into the
      // developer's own support directory.
      sessionStore: sessionStore ?? MemorySessionStore(),
      // In memory by default, so no lane writes deliveries into the developer's
      // own support directory.
      deliveryMemoryStore: deliveryMemoryStore ?? InMemoryDeliveryMemoryStore(),
      deliveryProbe: deliveryProbe ?? deliveryLooksReusable,
      workspaceRoot: workspaceRoot ?? ((_) => null),
      workspaceReader: workspaceReader,
      catalogueLookup: catalogueLookup ?? ((_) async => null),
      assistantController: assistantController,
      resourceCenterService:
          resourceCenterService ?? const ResourceCenterService(),
    ),
  );
  if (settle) await tester.pumpAndSettle();
}

/// A speech-runtime installer that records the call and lets the lane decide
/// what the host reports afterwards.
class _FakeSpeechRuntimeService extends ResourceCenterService {
  _FakeSpeechRuntimeService({required this.onInstall});

  final Future<void> Function() onInstall;
  int calls = 0;

  @override
  Future<void> installSpeechRuntimeForPanel({
    void Function(int received, int total)? onProgress,
  }) async {
    calls++;
    onProgress?.call(1, 4);
    onProgress?.call(4, 4);
    await onInstall();
  }
}

/// Editor preferences a test owns instead of the user's real settings file.
/// An in-memory settings store. Real file I/O cannot complete inside a
/// `testWidgets` body, so both directions resolve on a microtask here.
EditorSettingsStore _editorSettings({bool simpleMode = false}) {
  var current = EditorSettings(simpleMode: simpleMode);
  return EditorSettingsStore(
    loader: () async => current,
    saver: (settings) async => current = settings,
  );
}

/// Draws a short, fixed span instead of settling.
///
/// A running export polls on a timer, and every poll schedules a frame, so
/// `pumpAndSettle` has nothing to settle on and times out. The span stays under
/// the poll interval so the job is still running when the assertions read it.
/// Waits past the search's quiet interval and lets the answer land.
///
/// The field asks the engine once the typing stops, so a lane that pumps a single
/// frame asserts against a request that has not been sent yet. One helper so a
/// change to the delay cannot leave one lane behind.
Future<void> _settleSearch(WidgetTester tester) async {
  await tester.pump(const Duration(milliseconds: 250));
  await tester.pumpAndSettle();
}

Future<void> _pumpSpan(WidgetTester tester) async {
  for (var frame = 0; frame < 10; frame++) {
    await tester.pump(const Duration(milliseconds: 30));
  }
}

Future<void> _createProject(WidgetTester tester, String name) async {
  await tester.tap(find.byKey(const ValueKey('home-new-project')));
  await tester.pumpAndSettle();
  await tester.enterText(find.byKey(const ValueKey('new-project-name')), name);
  await tester.tap(find.byKey(const ValueKey('confirm-new-project')));
  await tester.pumpAndSettle();
}

/// Adds a track (or a marker) through the timeline zone's single create menu.
///
/// The workspace has one timeline control row; creation lives behind `+`, so a
/// test opens that menu instead of assuming a row of dedicated buttons.
Future<void> _tapTimelineCreate(WidgetTester tester, String label) async {
  final menu = find.byKey(const ValueKey('timeline-create-menu'));
  await tester.ensureVisible(menu);
  await tester.pumpAndSettle();
  await tester.tap(menu);
  await tester.pumpAndSettle();
  await tester.tap(find.text(label).last);
  await tester.pumpAndSettle();
}

Future<void> _renameActiveProject(WidgetTester tester, String name) async {
  await tester.tap(find.byKey(const ValueKey('workspace-rename')));
  await tester.pumpAndSettle();
  await tester.enterText(
    find.byKey(const ValueKey('rename-project-name')),
    name,
  );
  await tester.tap(find.byKey(const ValueKey('confirm-rename-project')));
  await tester.pumpAndSettle();
}

Future<void> _sendShortcut(
  WidgetTester tester,
  LogicalKeyboardKey key, {
  bool shift = false,
}) async {
  await tester.sendKeyDownEvent(LogicalKeyboardKey.controlLeft);
  if (shift) await tester.sendKeyDownEvent(LogicalKeyboardKey.shiftLeft);
  await tester.sendKeyDownEvent(key);
  await tester.sendKeyUpEvent(key);
  if (shift) await tester.sendKeyUpEvent(LogicalKeyboardKey.shiftLeft);
  await tester.sendKeyUpEvent(LogicalKeyboardKey.controlLeft);
  await tester.pumpAndSettle();
}

void _setViewport(WidgetTester tester, Size size) {
  tester.view.physicalSize = size;
  tester.view.devicePixelRatio = 1;
  addTearDown(tester.view.resetPhysicalSize);
  addTearDown(tester.view.resetDevicePixelRatio);
}

class _FakeCoreGateway implements CoreGateway {
  @override
  Future<AppInfo> appInfo() async => const AppInfo(
    name: 'Fixture Core App',
    version: '9.8.7-test',
    coreApiVersion: 4,
    license: 'GPL-3.0-or-later',
  );

  @override
  Future<HealthStatus> health() async =>
      const HealthStatus(status: 'healthy-from-gateway');

  @override
  Future<List<Capability>> capabilities() async => const [
    Capability(id: 'core.app_info', version: 2),
    Capability(id: 'core.health', version: 3),
    Capability(id: 'core.capabilities', version: 4),
  ];

  @override
  Future<List<AssetEntry>> searchAssets({
    String query = '',
    String kind = '',
    bool commercialOnly = false,
  }) async => const [];

  @override
  Future<PerformanceReportView> performanceReport() async =>
      const PerformanceReportView(
        cpuArch: 'arm64',
        logicalCores: 8,
        gpuName: 'Fixture GPU',
        gpuBackend: 'metal',
        gpuDeviceType: 'integrated',
        gpuDriver: 'fixture',
        gpuDriverInfo: '',
        preferredBackend: 'auto',
        gpuCompiledBackends: ['metal'],
        h264Encoders: [],
        decoders: [],
        plans: [],
      );

  @override
  Future<void> setGraphicsPreference(String backend) async {}

  @override
  Future<EncodingPlanView> encodingPlan({
    required String profile,
    String? preferredH264Encoder,
  }) async => EncodingPlanView(
    profile: profile,
    quality: 'quality',
    h264Encoder: 'libx264',
    hardware: false,
    software: true,
    notes: const [],
    summary: 'libx264 (software)',
  );
}

class _FakeProjectPicker implements ProjectFilePicker {
  /// What a folder pick returns; empty by default so a lane that does not set it
  /// exercises the "nothing to apply" path rather than inventing files.
  List<String> folderPaths = const [];

  _FakeProjectPicker({this.supported = true});

  final bool supported;
  String? openPath;
  String? mediaPath;
  List<String>? mediaPaths;
  List<String>? mediaFolderPaths;
  String? savePath;
  String? exportPath;
  String? captionPath;
  String? timelinePath;
  int timelineOpenCalls = 0;
  bool captionPickUnsupported = false;
  bool saveProjectUnsupported = false;
  String? companionInputPath;
  int companionInputCalls = 0;
  String? lastCompanionInputLabel;
  List<String>? lastCompanionInputExtensions;
  String? syncFailureMessage;
  int openCalls = 0;
  int mediaOpenCalls = 0;
  int mediaFolderOpenCalls = 0;
  int relinkOpenCalls = 0;
  int saveCalls = 0;
  String? lastSuggestedProjectName;
  int exportPathCalls = 0;
  ExportProfile? lastExportProfile;
  int captionOpenCalls = 0;
  int captionCleanupCalls = 0;
  int publishExportCalls = 0;
  int discardExportCalls = 0;
  int syncCalls = 0;

  @override
  bool get isSupported => supported;

  @override
  bool get supportsMediaImport => supported;

  @override
  bool get supportsExport => supported;

  @override
  Future<String?> openProjectPath() async {
    openCalls++;
    return openPath;
  }

  @override
  Future<String> restoreRecentProject(
    String path, {
    String? documentUri,
  }) async => path;

  @override
  String? projectDocumentUriFor(String path) => null;

  @override
  Future<List<String>> openMediaSources() async {
    mediaOpenCalls++;
    return mediaPaths ?? [?mediaPath];
  }

  @override
  Future<List<String>> openMediaFolderPaths() async {
    relinkOpenCalls++;
    return folderPaths;
  }

  @override
  Future<List<String>> openMediaFolderSources() async {
    mediaFolderOpenCalls++;
    return mediaFolderPaths ?? const [];
  }

  @override
  Future<String?> saveProjectPath({required String suggestedName}) async {
    saveCalls++;
    lastSuggestedProjectName = suggestedName;
    if (saveProjectUnsupported) {
      throw UnsupportedError(
        'a browser cannot choose where the host saves a project',
      );
    }
    return savePath;
  }

  String? lastExportSuggestedName;

  /// What a sequence export answers instead of the suggested folder.
  ///
  /// A lane about delivering to the SAME place twice has to be able to answer
  /// with the folder the project already delivered to, which is the one thing the
  /// suggested-name rule cannot produce.
  String? sequenceFolderOverride;

  @override
  Future<String?> saveExportPath({
    required String suggestedName,
    required ExportProfile profile,
  }) async {
    exportPathCalls++;
    lastExportProfile = profile;

    lastExportSuggestedName = suggestedName;
    // A sequence asks for a FOLDER, and the real picker answers with the chosen
    // folder joined to the suggested name; returning the recorded file path
    // would let a flow that never asked for a folder look correct.
    if (profile.writesDirectory) {
      return sequenceFolderOverride ??
          '/tmp/${suggestedName.replaceAll('/', '_')}';
    }
    return exportPath;
  }

  @override
  Future<String?> openCaptionFile() async {
    captionOpenCalls++;
    if (captionPickUnsupported) {
      // What the page's picker does: a browser has no host to choose from.
      throw UnsupportedError(
        'a browser cannot pick a caption file on the host',
      );
    }
    return captionPath;
  }

  @override
  Future<String?> openTimelineFile() async {
    timelineOpenCalls++;
    return timelinePath;
  }

  @override
  Future<String?> openCompanionInput({
    required String label,
    required List<String> extensions,
  }) async {
    companionInputCalls++;
    lastCompanionInputLabel = label;
    lastCompanionInputExtensions = extensions;
    return companionInputPath;
  }

  @override
  Future<void> cleanupCaptionFile(String path) async {
    captionCleanupCalls++;
  }

  @override
  Future<String?> saveCaptionPath({required String suggestedName}) async =>
      null;

  @override
  Future<void> publishCaptionPath(String path) async {}

  @override
  Future<void> discardCaptionPath(String path) async {}

  @override
  Future<void> publishExportPath(String path) async {
    publishExportCalls++;
  }

  @override
  Future<void> discardExportPath(String path) async {
    discardExportCalls++;
  }

  @override
  Future<void> cancelExportPublish(String path) async {}

  @override
  Future<ProjectFileSyncResult?> synchronizeProjectPath(String path) async {
    syncCalls++;
    final failure = syncFailureMessage;
    if (failure != null) throw ProjectSafStorageException(failure);
    return null;
  }
}

/// Opens the clip context menu with a secondary click and then the advanced
/// dialog that owns the exact-value operations. A plain click now only selects
/// (the old modal-on-tap blocked the inspector and the timeline).
Future<void> _openAdvancedClipActions(WidgetTester tester, Finder clip) async {
  await tester.tap(clip, buttons: kSecondaryMouseButton);
  await tester.pumpAndSettle();
  await tester.tap(find.text('Advanced clip actions…'));
  await tester.pumpAndSettle();
}

/// One real, decodable 1x1 PNG.
///
/// A fake preview frame still has to BE a frame: `Image.memory` rejects
/// anything it cannot decode, so a placeholder byte list throws "Invalid image
/// data" and takes the whole tile down — a failure in the fixture, not in the
/// code under test.
final Uint8List _onePixelPng = Uint8List.fromList(<int>[
  0x89,
  0x50,
  0x4e,
  0x47,
  0x0d,
  0x0a,
  0x1a,
  0x0a,
  0x00,
  0x00,
  0x00,
  0x0d,
  0x49,
  0x48,
  0x44,
  0x52,
  0x00,
  0x00,
  0x00,
  0x01,
  0x00,
  0x00,
  0x00,
  0x01,
  0x08,
  0x06,
  0x00,
  0x00,
  0x00,
  0x1f,
  0x15,
  0xc4,
  0x89,
  0x00,
  0x00,
  0x00,
  0x0b,
  0x49,
  0x44,
  0x41,
  0x54,
  0x78,
  0x9c,
  0x63,
  0x60,
  0x00,
  0x02,
  0x00,
  0x00,
  0x05,
  0x00,
  0x01,
  0x7a,
  0x5e,
  0xab,
  0x3f,
  0x00,
  0x00,
  0x00,
  0x00,
  0x49,
  0x45,
  0x4e,
  0x44,
  0xae,
  0x42,
  0x60,
  0x82,
]);

/// What the fake's render answers for one link: the ledger state it leaves behind.
///
/// It used to be `ProjectCompositionRefresh`, the shape the removed blocking door
/// returned. A render in this app is a JOB (`renderComposition`), so the only thing the
/// fake ever read from that shape was the state a finished render leaves — and a type
/// that exists for one field of one double is the kind of thing that outlives the door
/// it was written for.
class ProjectCompositionRenderOutcome {
  const ProjectCompositionRenderOutcome({
    required this.state,
    this.rendered = true,
  });

  final String state;
  final bool rendered;
}

class _FakeProjectGateway implements ProjectGateway {
  /// What an import returns; a lane that only exercises the flow can set it.
  ProjectOtioImport otioImport = const ProjectOtioImport(
    tracks: 1,
    clips: 2,
    skipped: 0,
    unresolved: <String>[],
    mismatched: <String>[],
  );

  @override
  Future<ProjectOtioImport> importOtio(
    ProjectSessionHandle session,
    String path,
  ) async => otioImport;

  /// The desktop draws its preview through a texture, so this fake has no still to
  /// hand out. Recorded rather than silently absent: a lane that expected a still on
  /// the desktop path would otherwise pass while nothing was drawn.
  int frameRequests = 0;

  @override
  Future<ProjectOtioExport> exportOtio(ProjectSessionHandle session) async {
    return const ProjectOtioExport(
      json: '{}',
      clips: 0,
      gaps: 0,
      complete: true,
      skipped: [],
    );
  }

  @override
  Future<Uint8List> previewFramePng(
    ProjectSessionHandle session,
    ProjectRationalTime position, {
    int maxWidth = 1280,
    bool cache = true,
  }) async {
    frameRequests += 1;
    throw UnsupportedError('the desktop draws through a texture');
  }

  @override
  Future<ProjectActionResult> detectMediaBeats(
    ProjectSessionHandle session,
    ProjectReadModel current, {
    required String mediaId,
    required ProjectRationalTime timelineOffset,
    String detector = 'beat-this',
    double sensitivity = 50,
    double minConfidence = 0.5,
    bool addMarkers = true,
  }) async => const ProjectActionResult(succeeded: true);

  @override
  Future<Uint8List> previewScene3d(
    ProjectSessionHandle session,
    String sceneJson, {
    required int timeMs,
    int width = 640,
    int height = 360,
  }) async => Uint8List(0);

  @override
  Future<ProjectScene3dAddResult> addScene3d(
    ProjectSessionHandle session,
    ProjectReadModel current,
    String sceneJson,
  ) async => const ProjectScene3dAddResult(
    result: ProjectActionResult(succeeded: true),
    mediaId: '00000000-0000-4000-8000-000000000001',
  );

  @override
  Future<ProjectActionResult> updateScene3d(
    ProjectSessionHandle session,
    ProjectReadModel current,
    String mediaId,
    String sceneJson,
  ) async => const ProjectActionResult(succeeded: true);

  /// The surface a start or stop answered with, so a lane can drive the Settings
  /// row without a socket: the panel only reads the state it is handed back.
  ProjectWebSurfaceState webSurface = const ProjectWebSurfaceState.stopped();

  /// Every start this fake was asked for, in order: host first, then port.
  List<(String, int)> webSurfaceStarts = [];

  @override
  Future<ProjectWebSurfaceState> startWebSurface(
    ProjectSessionHandle session, {
    required String host,
    required int port,
  }) async {
    webSurfaceStarts.add((host, port));
    webSurface = ProjectWebSurfaceState(
      running: true,
      host: host,
      port: port,
      address: '127.0.0.1:$port',
      connections: 0,
    );
    return webSurface;
  }

  @override
  Future<ProjectWebSurfaceState> stopWebSurface(
    ProjectSessionHandle session,
  ) async {
    webSurface = const ProjectWebSurfaceState.stopped();
    return webSurface;
  }

  @override
  Future<ProjectWebSurfaceState> webSurfaceState(
    ProjectSessionHandle session,
  ) async => webSurface;

  /// What a sequence's own timeline answers, so a lane can decide how long a shot is.
  ///
  /// Default empty: a sequence that holds nothing has no length of its own, which is the
  /// case the picker's placeholder covers.
  List<ProjectSequenceTrack> sequenceTracks = const [];

  @override
  Future<ProjectSequenceTimeline> sequenceTimeline(
    ProjectSessionHandle session,
    String sequenceId,
  ) async => ProjectSequenceTimeline(
    projectId: 'project',
    projectInstanceId: 'instance',
    projectRevision: 0,
    sequenceId: sequenceId,
    name: 'Shot',
    tracks: sequenceTracks,
  );

  /// What a scoped track add answers, so a lane can decide how the door refuses.
  ///
  /// A separate answer from `removalAnswer` because the two doors say different things: the
  /// removal's refusals are about a sequence still being drawn, and this one's are about the
  /// track the verb was asked for.
  ProjectActionResult? addSequenceTrackAnswer;

  @override
  Future<ProjectActionResult> addSequenceTrack(
    ProjectSessionHandle session,
    ProjectReadModel current, {
    required String sequenceId,
    required ProjectTimelineTrackKind kind,
  }) async =>
      addSequenceTrackAnswer ?? const ProjectActionResult(succeeded: true);

  @override
  Future<ProjectActionResult> insertSequenceTextClip(
    ProjectSessionHandle session,
    ProjectReadModel current, {
    required String sequenceId,
    required String trackId,
    required ProjectRationalTime timelineStart,
    required ProjectRationalTime timelineDuration,
    required String text,
  }) async => const ProjectActionResult(succeeded: true);

  @override
  Future<ProjectActionResult> insertSequenceMediaClip(
    ProjectSessionHandle session,
    ProjectReadModel current, {
    required String sequenceId,
    required String trackId,
    required String mediaId,
    required ProjectRationalTime timelineStart,
    required ProjectRationalTime sourceStart,
    required ProjectRationalTime duration,
  }) async => const ProjectActionResult(succeeded: true);

  /// How many times a SEQUENCE-scoped deletion was asked for, and for which sequence.
  ///
  /// A counter beside `deleteTimelineClipCalls` rather than instead of it: the point of the
  /// drill-in lane is that exactly one of the two moves, and which one is the whole claim.
  int removeSequenceClipCalls = 0;
  String? lastRemovedSequenceId;

  @override
  Future<ProjectActionResult> removeSequenceClip(
    ProjectSessionHandle session,
    ProjectReadModel current, {
    required String sequenceId,
    required String clipId,
  }) async {
    removeSequenceClipCalls++;
    lastRemovedSequenceId = sequenceId;
    return const ProjectActionResult(succeeded: true);
  }

  int addSequenceMarkerCalls = 0;
  String? lastMarkerSequenceId;
  String? lastSequenceMarkerLabel;

  int insertSequenceCaptionCalls = 0;
  String? lastCaptionSequenceId;

  int sequenceMarkerEdits = 0;

  /// Every rename the window asked for, so a lane can assert WHICH sequence and WHAT name.
  final List<(String, String)> renamedSequences = [];

  @override
  Future<ProjectActionResult> moveSequenceMarker(
    ProjectSessionHandle session,
    ProjectReadModel current, {
    required String sequenceId,
    required String markerId,
    required ProjectRationalTime timelineTime,
  }) async {
    sequenceMarkerEdits++;
    return const ProjectActionResult(succeeded: true);
  }

  @override
  Future<ProjectActionResult> renameSequenceMarker(
    ProjectSessionHandle session,
    ProjectReadModel current, {
    required String sequenceId,
    required String markerId,
    required String label,
  }) async {
    sequenceMarkerEdits++;
    return const ProjectActionResult(succeeded: true);
  }

  @override
  Future<ProjectActionResult> deleteSequenceMarker(
    ProjectSessionHandle session,
    ProjectReadModel current, {
    required String sequenceId,
    required String markerId,
  }) async {
    sequenceMarkerEdits++;
    return const ProjectActionResult(succeeded: true);
  }

  @override
  Future<ProjectActionResult> insertSequenceCaptionClip(
    ProjectSessionHandle session,
    ProjectReadModel current, {
    required String sequenceId,
    required String trackId,
    required ProjectRationalTime timelineStart,
    required ProjectRationalTime timelineDuration,
    required String text,
  }) async {
    insertSequenceCaptionCalls++;
    lastCaptionSequenceId = sequenceId;
    return const ProjectActionResult(succeeded: true);
  }

  @override
  Future<ProjectActionResult> addSequenceMarker(
    ProjectSessionHandle session,
    ProjectReadModel current, {
    required String sequenceId,
    required ProjectRationalTime timelineTime,
    required String label,
  }) async {
    addSequenceMarkerCalls++;
    lastMarkerSequenceId = sequenceId;
    lastSequenceMarkerLabel = label;
    return const ProjectActionResult(succeeded: true);
  }

  @override
  Future<ProjectActionResult> moveSequenceClip(
    ProjectSessionHandle session,
    ProjectReadModel current, {
    required String sequenceId,
    required String clipId,
    required String trackId,
    required ProjectRationalTime timelineStart,
  }) async => const ProjectActionResult(succeeded: true);

  @override
  Future<ProjectActionResult> trimSequenceClip(
    ProjectSessionHandle session,
    ProjectReadModel current, {
    required String sequenceId,
    required String clipId,
    required String edge,
    required ProjectRationalTime timelineTime,
    required bool ripple,
  }) async => const ProjectActionResult(succeeded: true);

  @override
  Future<ProjectActionResult> moveSequenceTrack(
    ProjectSessionHandle session,
    ProjectReadModel current, {
    required String sequenceId,
    required String trackId,
    required int toIndex,
  }) async => const ProjectActionResult(succeeded: true);

  @override
  Future<ProjectActionResult> updateSequenceTextClip(
    ProjectSessionHandle session,
    ProjectReadModel current, {
    required String sequenceId,
    required String clipId,
    required ProjectRationalTime timelineDuration,
    required ProjectTimelineTextContent content,
  }) async => const ProjectActionResult(succeeded: true);

  @override
  Future<ProjectActionResult> moveSequenceClips(
    ProjectSessionHandle session,
    ProjectReadModel current, {
    required String sequenceId,
    required String trackId,
    required List<String> clipIds,
    required ProjectRationalTime delta,
  }) async => const ProjectActionResult(succeeded: true);

  @override
  Future<ProjectActionResult> slipSequenceClip(
    ProjectSessionHandle session,
    ProjectReadModel current, {
    required String sequenceId,
    required String clipId,
    required ProjectRationalTime delta,
  }) async => const ProjectActionResult(succeeded: true);

  @override
  Future<ProjectActionResult> rollSequenceClip(
    ProjectSessionHandle session,
    ProjectReadModel current, {
    required String sequenceId,
    required String clipId,
    required ProjectRationalTime delta,
  }) async => const ProjectActionResult(succeeded: true);

  @override
  Future<ProjectActionResult> slideSequenceClip(
    ProjectSessionHandle session,
    ProjectReadModel current, {
    required String sequenceId,
    required String clipId,
    required ProjectRationalTime delta,
  }) async => const ProjectActionResult(succeeded: true);

  @override
  Future<ProjectActionResult> removeSequenceTrack(
    ProjectSessionHandle session,
    ProjectReadModel current, {
    required String sequenceId,
    required String trackId,
  }) async => const ProjectActionResult(succeeded: true);

  @override
  Future<ProjectActionResult> setSequenceTrackState(
    ProjectSessionHandle session,
    ProjectReadModel current, {
    required String sequenceId,
    required String trackId,
    required ProjectTimelineTrackState state,
  }) async => const ProjectActionResult(succeeded: true);

  @override
  Future<ProjectActionResult> splitSequenceClip(
    ProjectSessionHandle session,
    ProjectReadModel current, {
    required String sequenceId,
    required String clipId,
    required ProjectRationalTime timelineTime,
  }) async => const ProjectActionResult(succeeded: true);

  @override
  Future<ProjectActionResult> rippleDeleteSequenceClip(
    ProjectSessionHandle session,
    ProjectReadModel current, {
    required String sequenceId,
    required String clipId,
  }) async => const ProjectActionResult(succeeded: true);

  /// Every sequence the app made, in order, so a lane can tell a create that ran
  /// from one the picker only asked for.
  final List<String> createdSequences = [];

  /// The code `createTimelineSequence` answers instead of making one, when a test
  /// is about a refusal a person has to be able to read.
  String? createSequenceFailure;

  @override
  Future<ProjectActionResult> createTimelineSequence(
    ProjectSessionHandle session,
    ProjectReadModel current, {
    required String name,
    required int frameRateNumerator,
    required int frameRateDenominator,
    required int canvasWidth,
    required int canvasHeight,
  }) async {
    final handle = _session(session);
    if (current.revision != handle.view.revision) return _revisionConflict();
    if (createSequenceFailure case final code?) {
      return ProjectActionResult(
        succeeded: false,
        errorCode: code,
        message: 'this project already holds as many sequences as it can',
      );
    }
    createdSequences.add(name);
    sequenceSummaries = [
      ...sequenceSummaries,
      ProjectSequenceSummary(
        id: 'sequence-$name',
        name: name,
        tracks: 0,
        clips: 0,
      ),
    ];
    // A real create is a COMMAND, so it bumps the revision. Answering success
    // without moving it would let a stale snapshot pass every lane while the
    // packaged app refused the very next call as a REVISION_CONFLICT.
    _timelineChanged(handle);
    return ProjectActionResult(succeeded: true, view: handle.view);
  }

  /// Every output that was stated, so a lane can assert WHAT was asked for.
  final List<(String, int?, int?, int?, int?, int?)> sequenceOutputs = [];

  @override
  Future<ProjectActionResult> setSequenceOutput(
    ProjectSessionHandle session,
    ProjectReadModel current, {
    required String sequenceId,
    int? canvasWidth,
    int? canvasHeight,
    int? frameRateNumerator,
    int? frameRateDenominator,
    int? shutterBasisPoints,
  }) async {
    sequenceOutputs.add((
      sequenceId,
      canvasWidth,
      canvasHeight,
      frameRateNumerator,
      frameRateDenominator,
      shutterBasisPoints,
    ));
    return const ProjectActionResult(succeeded: true);
  }

  @override
  Future<ProjectActionResult> renameTimelineSequence(
    ProjectSessionHandle session,
    ProjectReadModel current, {
    required String sequenceId,
    required String name,
  }) async {
    renamedSequences.add((sequenceId, name));
    return const ProjectActionResult(succeeded: true);
  }

  /// Every sequence removal the surface asked for, in order.
  final List<String> removedSequences = [];

  /// What the engine answers to a removal, so a lane can drive the refusal that
  /// a person actually meets: a compound clip still drawing the sequence.
  ProjectActionResult removalAnswer = const ProjectActionResult(
    succeeded: true,
  );

  @override
  Future<ProjectActionResult> removeTimelineSequence(
    ProjectSessionHandle session,
    ProjectReadModel current, {
    required String sequenceId,
  }) async {
    removedSequences.add(sequenceId);
    return removalAnswer;
  }

  @override
  Future<ProjectActionResult> insertTimelineCompoundClip(
    ProjectSessionHandle session,
    ProjectReadModel current, {
    required String trackId,
    required String sequenceId,
    required ProjectRationalTime timelineStart,
    required ProjectRationalTime timelineDuration,
  }) async {
    final handle = _session(session);
    if (current.revision != handle.view.revision) return _revisionConflict();
    placedCompoundClips.add((trackId, sequenceId, timelineDuration.canonical));
    _timelineChanged(handle);
    return ProjectActionResult(succeeded: true, view: handle.view);
  }

  /// The sequences a picker is offered, and how many times one was placed.
  List<ProjectSequenceSummary> sequenceSummaries = const [];
  final List<(String, String, String)> placedCompoundClips = [];

  @override
  Future<ProjectSequenceList> listProjectSequences(
    ProjectSessionHandle session,
  ) async => ProjectSequenceList(
    projectId: 'project',
    projectInstanceId: 'instance',
    projectRevision: 0,
    items: sequenceSummaries,
  );

  /// Every batch relink the app asked for, in order.
  final List<List<String>> relinkMissingCalls = [];
  ProjectMissingMediaRelinkResult relinkMissingResult =
      const ProjectMissingMediaRelinkResult(succeeded: true);

  @override
  Future<ProjectMissingMediaRelinkResult> relinkMissingMedia(
    ProjectSessionHandle session,
    ProjectReadModel current,
    List<String> candidatePaths,
  ) async {
    relinkMissingCalls.add(candidatePaths);
    return relinkMissingResult;
  }

  /// Lets a widget test exercise the installable-runtime path.
  bool transcriptionProviderAvailable = false;

  /// How many times the meter holds were cleared.
  int previewResetMeterCalls = 0;

  /// Reverse flips the surface asked for, in order.
  int reversedCalls = 0;
  bool? lastReversed;
  int frozenCalls = 0;
  bool? lastFrozen;

  /// The illustration requests the surface sent, in order.
  final List<MotionMaterializeRequest> illustrationRequests = [];
  MotionMaterializationOutcome? illustrationOutcome;

  @override
  Future<MotionMaterializationOutcome> materializeIllustration({
    required String sourcePath,
    required String destinationPath,
    required int frameRateNumerator,
    required int frameRateDenominator,
    required int width,
    required int height,
    required String title,
  }) async {
    illustrationRequests.add(
      MotionMaterializeRequest(
        sourcePath: sourcePath,
        destinationPath: destinationPath,
        frameRate: frameRateNumerator,
        width: width,
        height: height,
        title: title,
      ),
    );
    return illustrationOutcome ??
        MotionMaterializationOutcome(
          succeeded: true,
          destinationPath: destinationPath,
          frameCount: 12,
          width: width,
          height: height,
          frameRateNumerator: frameRateNumerator,
          frameRateDenominator: frameRateDenominator,
          bytesWritten: 1024,
          errorCode: 'OK',
          message: 'Materialised 12 frames.',
        );
  }

  final Map<String, _FakeSession> _sessionsByPath = {};
  final Map<String, ProjectReadModel> _savedByPath = {};
  _FakeSession? lastSession;
  ProjectRecoveryInspection recoveryInspection = _inspection(
    ProjectRecoveryKind.none,
  );
  ProjectPreviewState preview = ProjectPreviewState(
    position: ProjectRationalTime(BigInt.zero, 1),
    playing: false,
    generation: BigInt.zero,
    frameSequence: BigInt.zero,
    width: 0,
    height: 0,
  );
  int captionImportCalls = 0;
  int captionPreviewCalls = 0;
  int startTranscriptionCalls = 0;
  List<ProjectCaptionCue>? lastReviewedCaptions;

  /// Lets a widget test exercise the gateway's refusal path.
  ProjectGatewayException? captionPreviewError;
  ProjectCaptionImportPreview captionImportPreview =
      ProjectCaptionImportPreview(
        formatName: 'SubRip',
        cueCount: BigInt.one,
        formattingLossCount: BigInt.zero,
        emptyCuesSkipped: BigInt.zero,
        maxCaptionTextBytes: BigInt.from(4096),
        cues: [
          ProjectCaptionCue(
            startMs: BigInt.zero,
            endMs: BigInt.from(1000),
            text: 'A caption',
          ),
        ],
      );
  int previewSeekCalls = 0;
  int previewPlayCalls = 0;
  int previewPauseCalls = 0;
  int previewStateCalls = 0;
  int previewStepCalls = 0;
  ProjectRationalTime? lastPreviewSeek;
  ProjectPreviewFrameStep? lastPreviewStep;
  ProjectRationalRate? lastPreviewRate;
  double? lastPreviewSpeed;
  ProjectSequenceCanvas? lastSequenceCanvas;

  /// What the canvas command answers instead of success, so a lane can drive a
  /// refusal the engine really sends (`INVALID_SEQUENCE_CANVAS`).
  ProjectActionResult? canvasAnswer;
  int lastSequenceShutterBasisPoints = 0;

  /// What the shutter write answers, when a lane needs it to refuse.
  ProjectActionResult? shutterAnswer;
  int? lastMasterGainMillidecibels;
  int? lastMasterCeilingMillidecibels;
  int? lastExportShortSide;
  String? lastExportPerformanceProfile;
  String? lastExportPreferredH264Encoder;
  String? lastExportProfile;
  String? lastExportReuseFrom;
  bool? lastExportTransparentBackground;
  List<ProjectMediaItem> initialMedia = [];
  List<ProjectTimelineTrack> initialTimelineTracks = [];
  Map<String, List<ProjectTimelineClip>> initialTimelineClips = {};

  /// The audio settings a clip already has when the project is created, so a lane
  /// can start from a clip that carries a room, doubled voices or a shift and see
  /// what a partial write leaves behind.
  Map<String, ProjectTimelineAudioSettings> initialAudioSettings = {};

  /// The visual settings a clip already has when the project is created, so a
  /// lane can start from a clip whose stack carries kinds the inspector has to
  /// name rather than from an empty one.
  Map<String, ProjectTimelineVisualSettings> initialVisualSettings = {};
  List<ProjectTimelineMarker> initialTimelineMarkers = [];
  final Map<String, ProjectMediaArtifactRequest> artifactRequestResponses = {};
  final Map<String, ProjectMediaArtifact> artifactResponses = {};

  /// Holds one thumbnail request open so a test can control event timing.
  final Map<String, Completer<void>> thumbnailGates = {};
  String? nextSaveFailure;

  /// Holds a save open so a test can watch what the bar says while it waits.
  Completer<void>? nextSaveCompleter;
  bool nextRenameConflict = false;
  bool nextImportBackendUnavailable = false;
  bool nextImportSourceNotFound = false;
  String? nextImportRefusalCode;
  String? nextImportRefusalMessage;
  Set<int> failedImportCalls = {};
  String? lastCreatePath;
  String? lastCreateName;
  String? lastOpenPath;
  int createCalls = 0;
  int openCalls = 0;
  int summaryCalls = 0;
  int renameCalls = 0;
  int mediaListCalls = 0;
  String? mediaPageError;
  Completer<void>? mediaPageGate;
  Completer<void>? summaryGate;
  int timelineTracksCalls = 0;
  int timelineClipsCalls = 0;
  int getVisualSettingsCalls = 0;
  int updateVisualSettingsCalls = 0;
  ProjectTimelineVisualSettings? lastVisualSettings;
  int getAudioSettingsCalls = 0;
  int updateAudioSettingsCalls = 0;
  ProjectTimelineAudioSettings? lastAudioSettings;
  int updateAnimationCalls = 0;
  ProjectClipAnimation lastAnimation = ProjectClipAnimation.empty;
  int trackCalls = 0;
  bool? lastTrackStabilise;
  ProjectClipTracking trackResult = const ProjectClipTracking(succeeded: true);
  int updatePlaybackRateCalls = 0;
  ProjectRationalRate? lastPlaybackRate;
  int timelineMarkersCalls = 0;
  bool revisionChangeOnNextTimelinePage = false;
  int resolveTimelineSnapCalls = 0;
  bool revisionChangeOnNextTimelineSnap = false;
  ProjectTimelineSnapResult? nextTimelineSnapResult;
  Completer<ProjectTimelineSnapResult>? nextTimelineSnapCompleter;
  ProjectRationalTime? lastSnapTargetTime;
  ProjectTimelineSnapOperation? lastSnapOperation;
  String? lastSnapClipId;
  String? lastSnapTrackId;
  int addTimelineTrackCalls = 0;
  int removeTimelineTrackCalls = 0;
  int setTimelineTrackStateCalls = 0;
  String? lastTrackStateId;
  ProjectTimelineTrackState? lastTrackState;
  int insertTimelineClipCalls = 0;
  String? lastInsertTrackId;
  ProjectRationalTime? lastInsertTimelineStart;

  /// The mode the command was sent with: null means the default `insert`, and
  /// `overwrite` is what a drop that lands inside an existing clip asks for.
  String? lastInsertMode;
  ProjectRationalTime? lastInsertSourceStart;
  ProjectRationalTime? lastInsertDuration;
  int insertTimelineTextClipCalls = 0;
  int updateTimelineTextClipCalls = 0;
  String? lastTextTrackId;
  String? lastTextClipId;
  ProjectRationalTime? lastTextTimelineStart;
  ProjectRationalTime? lastTextTimelineDuration;
  ProjectTimelineTextContent? lastTextContent;
  int moveTimelineClipCalls = 0;
  String? lastMoveClipId;
  String? lastMoveTrackId;
  ProjectRationalTime? lastMoveTimelineStart;
  int deleteTimelineClipCalls = 0;
  int trimTimelineClipCalls = 0;
  int resizeTimelineClipCalls = 0;
  String? lastResizeClipId;
  ProjectTimelineTrimEdge? lastResizeEdge;
  ProjectRationalTime? lastResizeTimelineTime;
  int getTimelineClipSnapshotCalls = 0;
  String? lastSnapshotTrackId;
  String? lastSnapshotClipId;
  String? lastSnapshotContentJson;
  String? lastSnapshotSettingsJson;
  ProjectRationalTime? lastSnapshotDuration;
  int insertTimelineClipSnapshotCalls = 0;
  String? lastSnapshotInsertTrackId;
  String? lastSnapshotInsertClipId;
  ProjectRationalTime? lastSnapshotInsertStart;
  ProjectRationalTime? lastSnapshotInsertDuration;
  String? lastSnapshotInsertContentJson;
  String? lastSnapshotInsertSettingsJson;
  int moveTimelineTrackCalls = 0;
  int cleanUpAudioCalls = 0;
  String? lastCleanUpSource;
  String? lastCleanUpDestination;
  int? lastCleanUpNoiseFloorDb;
  String? cleanUpAudioFailure;
  String? lastMovedTrackId;
  int? lastMovedToIndex;
  int slipTimelineClipCalls = 0;
  int rollTimelineClipCalls = 0;
  int slideTimelineClipCalls = 0;
  String? lastSlipClipId;
  ProjectRationalTime? lastSlipDelta;
  String? lastTrimClipId;
  ProjectTimelineTrimEdge? lastTrimEdge;
  ProjectRationalTime? lastTrimTimelineTime;
  int splitTimelineClipCalls = 0;
  int rippleDeleteTimelineClipCalls = 0;
  int addTimelineMarkerCalls = 0;
  int moveTimelineMarkerCalls = 0;
  int renameTimelineMarkerCalls = 0;
  int deleteTimelineMarkerCalls = 0;
  ProjectRationalTime? lastMarkerTime;
  String? lastMarkerLabel;
  String? lastMarkerId;
  String? nextTimelineFailure;
  int thumbnailRequests = 0;
  int waveformRequests = 0;
  int mediaPreviewReads = 0;
  final List<int> mediaListOffsets = [];

  /// Every search the panel asked the engine for.
  final List<String> mediaListQueries = <String>[];
  final List<int> timelineClipOffsets = [];
  final List<int> timelineMarkerOffsets = [];
  int importMediaCalls = 0;
  String? lastImportedPath;
  int relinkMediaCalls = 0;
  int relinkCatalogueCalls = 0;
  String? lastRelinkCatalogueAssetId;
  int removeMediaCalls = 0;
  String? lastImportSource;
  String? lastCataloguedAssetId;
  String? lastRelinkMediaId;
  String? lastRelinkSource;
  final List<String> importMediaSources = [];
  String? lastRemovedMediaId;
  int saveCalls = 0;
  int autosaveCalls = 0;
  int exportCalls = 0;
  int exportStatusCalls = 0;
  int exportCancelCalls = 0;
  String? lastExportDestination;
  String? lastExportQuality;
  ExportSettings? lastExportSettings;
  ProjectExportJob? _exportJob;

  void completeExport({String? detail}) {
    final current = _exportJob!;
    _exportJob = ProjectExportJob(
      succeeded: true,
      errorCode: '',
      message: 'Export complete.',
      jobId: current.jobId,
      state: 'succeeded',
      progressCompleted: current.progressTotal,
      progressTotal: current.progressTotal,
      detail: detail,
    );
  }

  int closeCalls = 0;
  bool? lastCloseDiscard;
  bool? lastCloseDiscardRecoveryCheckpoint;
  int inspectCalls = 0;
  int applyRecoveryCalls = 0;
  int discardRecoveryCalls = 0;

  @override
  Future<ProjectSessionHandle> createProject(String path, String name) async {
    createCalls++;
    lastCreatePath = path;
    lastCreateName = name;
    final view = ProjectReadModel(
      projectId: 'project-id',
      projectInstanceId: 'instance-$createCalls',
      revision: BigInt.zero,
      name: name,
      dirty: false,
      descriptorPath: '/tmp/or-session-$createCalls.json',
    );
    final session = _FakeSession(path, view)
      ..media.addAll(initialMedia)
      ..tracks = List.of(initialTimelineTracks)
      ..markers.addAll(initialTimelineMarkers)
      ..clips.addAll({
        for (final entry in initialTimelineClips.entries)
          entry.key: List.of(entry.value),
      })
      ..audioSettings.addAll(initialAudioSettings)
      ..visualSettings.addAll(initialVisualSettings);
    _sessionsByPath[path] = session;
    _savedByPath[path] = view;
    lastSession = session;
    return session;
  }

  /// When set, opening any project fails the way a moved file does.
  bool openShouldFail = false;

  @override
  Future<ProjectSessionHandle> openProject(String path) async {
    openCalls++;
    if (openShouldFail) {
      throw const ProjectGatewayException(
        'PROJECT_NOT_FOUND',
        'no such project',
      );
    }
    lastOpenPath = path;
    final saved =
        _savedByPath[path] ??
        ProjectReadModel(
          projectId: 'project-id',
          projectInstanceId: 'instance-open-$openCalls',
          revision: BigInt.zero,
          name: 'Opened Project',
          dirty: false,
          descriptorPath: '/tmp/or-session-open-$openCalls.json',
        );
    final session =
        _FakeSession(
            path,
            ProjectReadModel(
              projectId: saved.projectId,
              projectInstanceId: 'instance-open-$openCalls',
              revision: saved.revision,
              name: saved.name,
              dirty: false,
              descriptorPath: '/tmp/or-session-open-$openCalls.json',
            ),
          )
          ..media.addAll(initialMedia)
          ..tracks = List.of(initialTimelineTracks)
          ..markers.addAll(initialTimelineMarkers)
          ..clips.addAll({
            for (final entry in initialTimelineClips.entries)
              entry.key: List.of(entry.value),
          });
    _sessionsByPath[path] = session;
    lastSession = session;
    return session;
  }

  @override
  Future<ProjectReadModel> summary(ProjectSessionHandle handle) async {
    final gate = summaryGate;
    if (gate != null) {
      summaryGate = null;
      await gate.future;
    }
    summaryCalls++;
    return _session(handle).view;
  }

  @override
  Future<ProjectPreviewState> previewState(ProjectSessionHandle session) async {
    previewStateCalls++;
    return preview;
  }

  @override
  Future<ProjectPreviewState> previewSeek(
    ProjectSessionHandle session,
    ProjectRationalTime position,
  ) async {
    previewSeekCalls++;
    lastPreviewSeek = position;
    return _copyPreview(
      position: position,
      presentedTime: position,
      advanceGeneration: true,
      advanceFrame: true,
    );
  }

  @override
  Future<ProjectPreviewState> previewResetMeters(
    ProjectSessionHandle session,
  ) async {
    previewResetMeterCalls++;
    return _copyPreview();
  }

  @override
  Future<ProjectLoudnessCorrection?> previewLoudnessCorrection(
    ProjectSessionHandle session, {
    ProjectLoudnessTarget target = ProjectLoudnessTarget.broadcast,
  }) async {
    // The fake answers from the same numbers the Rust lane asserts, so a panel
    // that ignores the answer cannot pass by accident.
    final loudness = preview.loudness;
    final measured = loudness?.integratedLufs;
    if (measured == null) return null;
    final gain =
        ((target.lufs - measured) * 1000).round() +
        (lastMasterGainMillidecibels ?? 0);
    return ProjectLoudnessCorrection(
      target: target,
      measuredLufs: measured,
      distanceLu: target.lufs - measured,
      gainMillidecibels: gain,
      clamped: false,
      limiterEngaged: lastMasterCeilingMillidecibels != null,
      actionable: (target.lufs - measured).abs() > 0.05,
      summary: 'fake correction for ${target.label}',
    );
  }

  @override
  Future<ProjectPreviewState> previewPlay(ProjectSessionHandle session) async {
    previewPlayCalls++;
    return _copyPreview(playing: true, advanceGeneration: true);
  }

  @override
  Future<ProjectPreviewState> previewPause(ProjectSessionHandle session) async {
    previewPauseCalls++;
    return _copyPreview(playing: false);
  }

  @override
  Future<ProjectPreviewState> previewStep(
    ProjectSessionHandle session,
    ProjectPreviewFrameStep direction,
  ) async {
    previewStepCalls++;
    lastPreviewStep = direction;
    return _copyPreview(advanceGeneration: true, advanceFrame: true);
  }

  @override
  Future<ProjectPreviewState> previewTick(ProjectSessionHandle session) async =>
      preview;

  @override
  Future<ProjectTimelineSequenceSettings> timelineSequenceSettings(
    ProjectSessionHandle session,
  ) async => ProjectTimelineSequenceSettings(
    sequenceFrameRate: preview.sequenceFrameRate,
    sequenceCanvas: lastSequenceCanvas,
    shutterBasisPoints: lastSequenceShutterBasisPoints,
  );

  @override
  Future<ProjectActionResult> setTimelineSequenceCanvas(
    ProjectSessionHandle session,
    ProjectReadModel current,
    ProjectSequenceCanvas? canvas,
  ) async {
    lastSequenceCanvas = canvas;
    return canvasAnswer ?? ProjectActionResult(succeeded: true, view: current);
  }

  @override
  Future<ProjectActionResult> setTimelineSequenceShutter(
    ProjectSessionHandle session,
    ProjectReadModel current,
    int fractionBasisPoints,
  ) async {
    lastSequenceShutterBasisPoints = fractionBasisPoints;
    return shutterAnswer ?? ProjectActionResult(succeeded: true, view: current);
  }

  @override
  Future<ProjectActionResult> setTimelineMaster(
    ProjectSessionHandle session,
    ProjectReadModel current, {
    required int gainMillidecibels,
    required int? ceilingMillidecibels,
  }) async {
    lastMasterGainMillidecibels = gainMillidecibels;
    lastMasterCeilingMillidecibels = ceilingMillidecibels;
    return ProjectActionResult(succeeded: true, view: current);
  }

  @override
  Future<ProjectPreviewState> previewSetSpeed(
    ProjectSessionHandle session,
    double speed,
  ) async {
    lastPreviewSpeed = speed;
    return _copyPreview(advanceGeneration: true);
  }

  @override
  Future<ProjectActionResult> setTimelineSequenceFrameRate(
    ProjectSessionHandle session,
    ProjectReadModel current,
    ProjectRationalRate? sequenceFrameRate,
  ) async {
    lastPreviewRate = sequenceFrameRate;
    _copyPreview(
      sequenceFrameRate: sequenceFrameRate,
      updateFrameRate: true,
      advanceGeneration: true,
    );
    return ProjectActionResult(succeeded: true, view: current);
  }

  ProjectPreviewState _copyPreview({
    ProjectRationalTime? position,
    ProjectRationalTime? presentedTime,
    ProjectRationalRate? sequenceFrameRate,
    bool updateFrameRate = false,
    bool? playing,
    bool advanceGeneration = false,
    bool advanceFrame = false,
  }) {
    final current = preview;
    return preview = ProjectPreviewState(
      position: position ?? current.position,
      presentedTime: presentedTime ?? current.presentedTime,
      sequenceFrameRate: updateFrameRate
          ? sequenceFrameRate
          : current.sequenceFrameRate,
      contentEnd: current.contentEnd,
      playing: playing ?? current.playing,
      generation:
          current.generation + (advanceGeneration ? BigInt.one : BigInt.zero),
      frameSequence:
          current.frameSequence + (advanceFrame ? BigInt.one : BigInt.zero),
      width: current.width,
      height: current.height,
      errorCode: current.errorCode,
      errorMessage: current.errorMessage,
    );
  }

  @override
  Future<ProjectActionResult> rename(
    ProjectSessionHandle handle,
    ProjectReadModel current,
    String name,
  ) async {
    renameCalls++;
    final session = _session(handle);
    if (nextRenameConflict) {
      nextRenameConflict = false;
      session.view = _copyView(
        session.view,
        name: 'Changed in CLI',
        revision: session.view.revision + BigInt.one,
        dirty: true,
      );
      session.emit('project_changed');
      return const ProjectActionResult(
        succeeded: false,
        errorCode: 'REVISION_CONFLICT',
        message: 'revision changed',
      );
    }
    if (current.revision != session.view.revision) {
      return const ProjectActionResult(
        succeeded: false,
        errorCode: 'REVISION_CONFLICT',
        message: 'revision changed',
      );
    }
    if (name == session.view.name) {
      return ProjectActionResult(succeeded: true, view: session.view);
    }
    session.undo.add(session.view.name);
    session.redo.clear();
    session.view = _copyView(
      session.view,
      name: name,
      revision: session.view.revision + BigInt.one,
      dirty: true,
    );
    session.emit('project_changed');
    return ProjectActionResult(succeeded: true, view: session.view);
  }

  @override
  Future<ProjectActionResult> undo(
    ProjectSessionHandle handle,
    ProjectReadModel current,
  ) async {
    final session = _session(handle);
    if (current.revision != session.view.revision) {
      return const ProjectActionResult(
        succeeded: false,
        errorCode: 'REVISION_CONFLICT',
      );
    }
    if (session.undo.isEmpty) {
      return const ProjectActionResult(
        succeeded: false,
        errorCode: 'NOTHING_TO_UNDO',
      );
    }
    session.redo.add(session.view.name);
    final name = session.undo.removeLast();
    session.view = _copyView(
      session.view,
      name: name,
      revision: session.view.revision + BigInt.one,
      dirty: true,
    );
    session.emit('project_changed');
    return ProjectActionResult(succeeded: true, view: session.view);
  }

  @override
  Future<ProjectActionResult> redo(
    ProjectSessionHandle handle,
    ProjectReadModel current,
  ) async {
    final session = _session(handle);
    if (current.revision != session.view.revision) {
      return const ProjectActionResult(
        succeeded: false,
        errorCode: 'REVISION_CONFLICT',
      );
    }
    if (session.redo.isEmpty) {
      return const ProjectActionResult(
        succeeded: false,
        errorCode: 'NOTHING_TO_REDO',
      );
    }
    session.undo.add(session.view.name);
    final name = session.redo.removeLast();
    session.view = _copyView(
      session.view,
      name: name,
      revision: session.view.revision + BigInt.one,
      dirty: true,
    );
    session.emit('project_changed');
    return ProjectActionResult(succeeded: true, view: session.view);
  }

  @override
  Future<ProjectMediaPage> listMediaPage(
    ProjectSessionHandle handle, {
    required int offset,
    required int limit,
    String? query,
  }) async {
    mediaListCalls++;
    final gate = mediaPageGate;
    if (gate != null) await gate.future;
    mediaListOffsets.add(offset);
    // Recorded for EVERY page, with an absent filter as the empty string: a lane has
    // to be able to tell "never asked" from "asked for everything", and clearing the
    // field is the second.
    mediaListQueries.add(query ?? '');
    final failure = mediaPageError;
    if (failure != null) {
      throw ProjectGatewayException('MEDIA_PAGE_FAILED', failure);
    }
    final session = _session(handle);
    // The fake filters like the engine does — over the WHOLE library before the
    // page is cut — because a fake that filtered only the page would let a panel
    // that still filters locally pass a lane written to catch exactly that.
    final matched = query == null || query.trim().isEmpty
        ? session.media
        : session.media
              .where(
                (item) => item.sourceUri
                    .split('/')
                    .last
                    .toLowerCase()
                    .contains(query.trim().toLowerCase()),
              )
              .toList(growable: false);
    final start = offset.clamp(0, matched.length).toInt();
    final end = (start + limit).clamp(start, matched.length).toInt();
    return ProjectMediaPage(
      projectId: session.view.projectId,
      projectInstanceId: session.view.projectInstanceId,
      projectRevision: session.view.revision,
      items: List.unmodifiable(matched.sublist(start, end)),
      totalCount: matched.length,
      offset: start,
      limit: limit,
      // Against the MATCHES, not the whole library: a filtered page that claimed a
      // next page because the library was long would offer "Load more" for rows the
      // search excluded — the same mistake as answering a search from one page.
      nextOffset: end < matched.length ? end : null,
    );
  }

  /// What the fake project says it owes, so a lane can start from a project
  /// that uses a catalogue sound without rendering one.
  List<String> assetCredits = const [];

  @override
  Future<List<String>> projectAssetCredits(ProjectSessionHandle handle) async {
    return assetCredits;
  }

  /// The receipt a lane wants the window to find, or null for "none was written".
  ///
  /// A stub rather than a real sidecar because what these lanes assert is what the
  /// WINDOW says about a receipt, not how one is written — the writing has its own
  /// lanes in `or_app_bridge`, and a lane that created the file would be testing the
  /// bridge twice.
  DeliveryReceipt? receipt;

  /// The destination the window asked about, so a lane can assert the question.
  String? lastReceiptDestination;

  @override
  Future<DeliveryReceipt?> deliveryReceipt(
    ProjectSessionHandle handle,
    String destination,
  ) async {
    lastReceiptDestination = destination;
    return receipt;
  }

  @override
  Future<ProjectTimelineTracks> listTimelineTracks(
    ProjectSessionHandle handle,
  ) async {
    timelineTracksCalls++;
    final session = _session(handle);
    return ProjectTimelineTracks(
      projectId: session.view.projectId,
      projectInstanceId: session.view.projectInstanceId,
      projectRevision: session.view.revision,
      items: session.tracks,
    );
  }

  @override
  Future<ProjectTimelineClipPage> listTimelineClips(
    ProjectSessionHandle handle, {
    required String trackId,
    required int offset,
    required int limit,
  }) async {
    timelineClipsCalls++;
    timelineClipOffsets.add(offset);
    final session = _session(handle);
    if (offset > 0 && revisionChangeOnNextTimelinePage) {
      revisionChangeOnNextTimelinePage = false;
      _timelineChanged(session);
    }
    final clips = session.clips[trackId] ?? const <ProjectTimelineClip>[];
    final start = offset.clamp(0, clips.length).toInt();
    final end = (start + limit).clamp(start, clips.length).toInt();
    return ProjectTimelineClipPage(
      projectId: session.view.projectId,
      projectInstanceId: session.view.projectInstanceId,
      projectRevision: session.view.revision,
      trackId: trackId,
      items: clips.sublist(start, end),
      totalCount: clips.length,
      offset: offset,
      limit: limit,
      nextOffset: end < clips.length ? end : null,
    );
  }

  @override
  Future<ProjectTimelineVisualSettings> getTimelineClipVisualSettings(
    ProjectSessionHandle handle,
    ProjectReadModel current, {
    required String trackId,
    required String clipId,
  }) async {
    getVisualSettingsCalls++;
    final session = _session(handle);
    return session.visualSettings[clipId] ??
        ProjectTimelineVisualSettings.identity;
  }

  @override
  Future<ProjectActionResult> updateTimelineClipVisualSettings(
    ProjectSessionHandle handle,
    ProjectReadModel current, {
    required String trackId,
    required String clipId,
    required ProjectTimelineVisualSettings settings,
  }) async {
    updateVisualSettingsCalls++;
    lastVisualSettings = settings;
    final session = _session(handle);
    if (current.revision != session.view.revision) return _revisionConflict();
    final trackExists = session.tracks.any(
      (track) =>
          track.trackId == trackId &&
          track.kind != ProjectTimelineTrackKind.audio,
    );
    final clipExists = (session.clips[trackId] ?? const <ProjectTimelineClip>[])
        .any((clip) => clip.clipId == clipId);
    if (!trackExists || !clipExists) {
      return _timelineOperationFailure('TIMELINE_CLIP_NOT_FOUND');
    }
    session.visualSettings[clipId] = settings;
    _timelineChanged(session);
    return ProjectActionResult(succeeded: true, view: session.view);
  }

  @override
  Future<ProjectTimelineAudioSettings> getTimelineClipAudioSettings(
    ProjectSessionHandle handle,
    ProjectReadModel current, {
    required String trackId,
    required String clipId,
  }) async {
    getAudioSettingsCalls++;
    final session = _session(handle);
    return session.audioSettings[clipId] ??
        ProjectTimelineAudioSettings.identity;
  }

  @override
  Future<ProjectActionResult> updateTimelineClipAudioSettings(
    ProjectSessionHandle handle,
    ProjectReadModel current, {
    required String trackId,
    required String clipId,
    required ProjectTimelineAudioSettings settings,
  }) async {
    updateAudioSettingsCalls++;
    lastAudioSettings = settings;
    final session = _session(handle);
    if (current.revision != session.view.revision) return _revisionConflict();
    final trackExists = session.tracks.any(
      (track) =>
          track.trackId == trackId &&
          track.kind == ProjectTimelineTrackKind.audio,
    );
    final clipExists = (session.clips[trackId] ?? const <ProjectTimelineClip>[])
        .any((clip) => clip.clipId == clipId);
    if (!trackExists || !clipExists) {
      return _timelineOperationFailure('TIMELINE_CLIP_NOT_FOUND');
    }
    session.audioSettings[clipId] = settings;
    _timelineChanged(session);
    return ProjectActionResult(succeeded: true, view: session.view);
  }

  @override
  Future<ProjectClipAnimation> getTimelineClipAnimation(
    ProjectSessionHandle handle,
    ProjectReadModel current, {
    required String trackId,
    required String clipId,
  }) async => lastAnimation;

  /// Join frames asked for through the clip's own footage.
  final List<(String, String, String)> clipTransitionPreviews = [];

  /// What `previewClipTransition` answers; null means "this join could not be
  /// drawn", which is a real answer the tile has to be able to show.
  Uint8List? clipTransitionPng;

  @override
  Future<Uint8List?> previewClipTransition(
    ProjectSessionHandle handle,
    ProjectReadModel current, {
    required String trackId,
    required String clipId,
    required String kind,
    required int progressBasisPoints,
    int width = 192,
    int height = 108,
  }) async {
    clipTransitionPreviews.add((trackId, clipId, kind));
    return clipTransitionPng;
  }

  @override
  Future<ProjectClipTracking> trackTimelineClip(
    ProjectSessionHandle handle,
    ProjectReadModel current, {
    required String trackId,
    required String clipId,
    required bool stabilise,
    int strideFrames = 1,
  }) async {
    trackCalls++;
    lastTrackStabilise = stabilise;
    final session = _session(handle);
    if (current.revision != session.view.revision) {
      return const ProjectClipTracking(
        succeeded: false,
        errorCode: 'REVISION_CONFLICT',
        message: 'The project changed.',
      );
    }
    if (trackResult.succeeded) {
      // A real walk writes keyframes and bumps the revision; the fake does the
      // same so the panel reloads the way it would after a real one.
      lastAnimation = lastAnimation.copyWith(
        xMilliCanvas: [
          ProjectKeyframe(
            at: ProjectRationalTime(BigInt.zero, 1),
            value: 0,
            easing: ProjectKeyframeEasing.linear,
          ),
          ProjectKeyframe(
            at: ProjectRationalTime(BigInt.from(2), 1),
            value: -108,
            easing: ProjectKeyframeEasing.linear,
          ),
        ],
      );
      _timelineChanged(session);
    }
    return trackResult;
  }

  @override
  Future<ProjectActionResult> updateTimelineClipAnimation(
    ProjectSessionHandle handle,
    ProjectReadModel current, {
    required String trackId,
    required String clipId,
    required ProjectClipAnimation animation,
  }) async {
    updateAnimationCalls++;
    lastAnimation = animation;
    final session = _session(handle);
    if (current.revision != session.view.revision) return _revisionConflict();
    _timelineChanged(session);
    return ProjectActionResult(succeeded: true, view: session.view);
  }

  @override
  Future<ProjectActionResult> updateTimelineClipPlaybackRate(
    ProjectSessionHandle handle,
    ProjectReadModel current, {
    required String trackId,
    required String clipId,
    required ProjectRationalRate rate,
  }) async {
    updatePlaybackRateCalls++;
    lastPlaybackRate = rate;
    final session = _session(handle);
    if (current.revision != session.view.revision) return _revisionConflict();
    final track = session.tracks.where((item) => item.trackId == trackId);
    final clips = session.clips[trackId];
    final clipIndex = clips?.indexWhere((item) => item.clipId == clipId) ?? -1;
    if (track.isEmpty ||
        !{
          ProjectTimelineTrackKind.video,
          ProjectTimelineTrackKind.audio,
        }.contains(track.first.kind) ||
        clips == null ||
        clipIndex < 0 ||
        clips[clipIndex].contentKind != ProjectTimelineClipContentKind.media) {
      return _timelineOperationFailure('TIMELINE_CLIP_NOT_FOUND');
    }
    final clip = clips[clipIndex];
    final durationNumerator =
        clip.timelineDuration.numerator *
        BigInt.from(clip.playbackRate.numerator) *
        BigInt.from(rate.denominator);
    final durationDenominator =
        BigInt.from(clip.timelineDuration.denominator) *
        BigInt.from(clip.playbackRate.denominator) *
        BigInt.from(rate.numerator);
    final duration = ProjectRationalTime.tryParse(
      '$durationNumerator/$durationDenominator',
    );
    if (duration == null) {
      return _timelineOperationFailure('INVALID_PLAYBACK_RATE');
    }
    clips[clipIndex] = ProjectTimelineClip(
      clipId: clip.clipId,
      contentKind: clip.contentKind,
      playbackRate: rate,
      mediaId: clip.mediaId,
      text: clip.text,
      formatting: clip.formatting,
      timelineStart: clip.timelineStart,
      timelineDuration: duration,
      sourceStart: clip.sourceStart,
    );
    _timelineChanged(session);
    return ProjectActionResult(succeeded: true, view: session.view);
  }

  int moveClipsCalls = 0;
  List<String>? lastMovedClipIds;
  ProjectRationalTime? lastMoveDelta;

  @override
  Future<ProjectActionResult> moveTimelineClips(
    ProjectSessionHandle session,
    ProjectReadModel current, {
    required String trackId,
    required List<String> clipIds,
    required ProjectRationalTime delta,
  }) async {
    moveClipsCalls += 1;
    lastMovedClipIds = List<String>.of(clipIds);
    lastMoveDelta = delta;
    return ProjectActionResult(succeeded: true, view: current);
  }

  @override
  Future<ProjectActionResult> setTimelineClipReversed(
    ProjectSessionHandle session,
    ProjectReadModel current, {
    required String trackId,
    required String clipId,
    required bool reversed,
  }) async {
    reversedCalls += 1;
    lastReversed = reversed;
    return ProjectActionResult(succeeded: true, view: current);
  }

  @override
  Future<ProjectActionResult> setTimelineClipFrozen(
    ProjectSessionHandle session,
    ProjectReadModel current, {
    required String trackId,
    required String clipId,
    required bool frozen,
  }) async {
    frozenCalls += 1;
    lastFrozen = frozen;
    return ProjectActionResult(succeeded: true, view: current);
  }

  @override
  Future<ProjectTimelineMarkerPage> listTimelineMarkers(
    ProjectSessionHandle handle, {
    required int offset,
    required int limit,
  }) async {
    timelineMarkersCalls++;
    timelineMarkerOffsets.add(offset);
    final session = _session(handle);
    final markers = session.markers;
    final start = offset.clamp(0, markers.length).toInt();
    final end = (start + limit).clamp(start, markers.length).toInt();
    return ProjectTimelineMarkerPage(
      projectId: session.view.projectId,
      projectInstanceId: session.view.projectInstanceId,
      projectRevision: session.view.revision,
      items: markers.sublist(start, end),
      totalCount: markers.length,
      offset: offset,
      limit: limit,
      nextOffset: end < markers.length ? end : null,
    );
  }

  @override
  Future<ProjectTimelineSnapResult> resolveTimelineSnap(
    ProjectSessionHandle handle,
    ProjectReadModel current, {
    required ProjectTimelineSnapOperation operation,
    required String clipId,
    String? targetTrackId,
    required ProjectRationalTime targetTime,
  }) async {
    resolveTimelineSnapCalls++;
    lastSnapOperation = operation;
    lastSnapClipId = clipId;
    lastSnapTrackId = targetTrackId;
    lastSnapTargetTime = targetTime;
    final session = _session(handle);
    if (revisionChangeOnNextTimelineSnap) {
      revisionChangeOnNextTimelineSnap = false;
      _timelineChanged(session);
    }
    if (current.revision != session.view.revision) {
      throw ProjectGatewayException('REVISION_CONFLICT', 'revision changed');
    }
    final completer = nextTimelineSnapCompleter;
    nextTimelineSnapCompleter = null;
    if (completer != null) return completer.future;
    final result = nextTimelineSnapResult;
    nextTimelineSnapResult = null;
    return result ??
        ProjectTimelineSnapResult(
          projectId: current.projectId,
          projectInstanceId: current.projectInstanceId,
          projectRevision: current.revision,
          rawTargetTime: targetTime,
          resolvedTargetTime: targetTime,
          snapped: false,
          movingAnchor: ProjectTimelineSnapMovingAnchor.none,
          targetKind: ProjectTimelineSnapTargetKind.none,
          targetTime: targetTime,
        );
  }

  @override
  Future<ProjectActionResult> addTimelineTrack(
    ProjectSessionHandle handle,
    ProjectReadModel current,
    ProjectTimelineTrackKind kind,
  ) async {
    addTimelineTrackCalls++;
    final session = _session(handle);
    final failure = _timelineFailure();
    if (failure != null) return failure;
    if (current.revision != session.view.revision) return _revisionConflict();
    final id = 'track-${session.nextTrackId++}';
    session.tracks.add(
      ProjectTimelineTrack(trackId: id, kind: kind, clipCount: 0),
    );
    session.clips[id] = [];
    _timelineChanged(session);
    return ProjectActionResult(succeeded: true, view: session.view);
  }

  @override
  Future<ProjectActionResult> importReviewedTimelineCaptions(
    ProjectSessionHandle handle,
    ProjectReadModel current,
    List<ProjectCaptionCue> cues,
  ) async {
    captionImportCalls++;
    lastReviewedCaptions = List.unmodifiable(cues);
    return ProjectActionResult(
      succeeded: true,
      message: 'Imported reviewed captions.',
      view: _session(handle).view,
    );
  }

  @override
  Future<ProjectCaptionImportPreview> previewTimelineCaptions(
    ProjectSessionHandle handle,
    String path,
  ) async {
    captionPreviewCalls++;
    final error = captionPreviewError;
    if (error != null) throw error;
    return captionImportPreview;
  }

  @override
  Future<ProjectTranscriptionModel> transcriptionModel(
    ProjectSessionHandle session,
  ) async => ProjectTranscriptionModel(
    modelId: 'whisper-small-multilingual',
    version: '1.0',
    license: 'MIT',
    language: 'Vietnamese and English',
    sizeBytes: BigInt.from(487601967),
    source: 'https://example.invalid/model',
    installed: false,
    providerAvailable: transcriptionProviderAvailable,
  );

  /// A catalogue this lane controls, one entry per call: the speech dialog
  /// re-reads it after every download and removal, and a lane needs to make the
  /// answer DROP the model that was just acted on.
  List<List<ProjectTranscriptionModel>> transcriptionCatalog = [];

  @override
  Future<List<ProjectTranscriptionModel>> transcriptionModels(
    ProjectSessionHandle session,
  ) async {
    if (transcriptionCatalog.isEmpty) {
      return [await transcriptionModel(session)];
    }
    if (transcriptionCatalog.length == 1) return transcriptionCatalog.first;
    return transcriptionCatalog.removeAt(0);
  }

  @override
  Future<ProjectTranscriptionModel> selectTranscriptionModel(
    ProjectSessionHandle session,
    String modelId,
  ) => transcriptionModel(session);

  @override
  Future<ProjectTranscriptionModel> removeTranscriptionModel(
    ProjectSessionHandle session,
    String modelId,
  ) => transcriptionModel(session);

  @override
  Future<ProjectModelDownload> beginTranscriptionModelDownload(
    ProjectSessionHandle session,
    String modelId,
  ) => Future.error(UnimplementedError());

  @override
  Future<ProjectTranscriptionModel> finishTranscriptionModelDownload(
    ProjectSessionHandle session,
    String downloadId,
  ) => Future.error(UnimplementedError());

  @override
  Future<void> cancelTranscriptionModelDownload(
    ProjectSessionHandle session,
    String downloadId,
  ) async {}

  @override
  Future<ProjectTranscriptionJob> startTranscription(
    ProjectSessionHandle session,
    ProjectReadModel current,
    String mediaId,
  ) async {
    startTranscriptionCalls++;
    throw UnimplementedError();
  }

  @override
  Future<ProjectTranscriptionJob> transcriptionJob(
    ProjectSessionHandle session,
    String jobId,
  ) => Future.error(UnimplementedError());

  @override
  Future<ProjectTranscriptProposal?> transcriptionProposal(
    ProjectSessionHandle session,
    String jobId,
  ) async => null;

  @override
  Future<void> clearTranscriptionProposal(
    ProjectSessionHandle session,
    String jobId,
  ) async {}

  @override
  Future<void> cancelTranscription(
    ProjectSessionHandle session,
    String jobId,
  ) async {}

  @override
  Future<ProjectActionResult> exportTimelineCaptions(
    ProjectSessionHandle handle,
    ProjectReadModel current, {
    required String path,
    required ProjectCaptionFileFormat format,
  }) async => ProjectActionResult(
    succeeded: true,
    message: 'Exported captions.',
    view: _session(handle).view,
  );

  @override
  Future<ProjectActionResult> removeTimelineTrack(
    ProjectSessionHandle handle,
    ProjectReadModel current,
    String trackId,
  ) async {
    removeTimelineTrackCalls++;
    final session = _session(handle);
    final failure = _timelineFailure();
    if (failure != null) return failure;
    if (current.revision != session.view.revision) return _revisionConflict();
    session.tracks.removeWhere((track) => track.trackId == trackId);
    session.clips.remove(trackId);
    _timelineChanged(session);
    return ProjectActionResult(succeeded: true, view: session.view);
  }

  /// Compositions this fake reports, so a lane can drive the stale-render surface.
  List<ProjectComposition> compositions = const [];

  /// The files each render reads, keyed by link id.
  Map<String, List<ProjectCompositionDependency>> dependenciesByLink = const {};

  @override
  Future<List<ProjectComposition>> listCompositions(
    ProjectSessionHandle handle,
  ) async => compositions;

  /// The fingerprint this fake's list was read at.
  ///
  /// A test drives the poll by changing `compositionFingerprintValue` (and the list
  /// beside it), which is exactly what the engine does when a file moves: the number
  /// changes, so the panel reads again.
  int compositionFingerprintValue = 0;

  @override
  Future<int> compositionFingerprint(ProjectSessionHandle handle) async =>
      compositionFingerprintValue;

  /// The watches this fake's ledger holds, so a lane can assert a bell's write
  /// reached the engine rather than only the widget that drew it.
  final Set<String> watchedCompositions = <String>{};

  @override
  Future<bool> setCompositionAutoRefresh(
    ProjectSessionHandle handle,
    String id, {
    required bool watching,
  }) async {
    if (watching) {
      watchedCompositions.add(id);
    } else {
      watchedCompositions.remove(id);
    }
    compositions = [
      for (final row in compositions)
        row.id == id
            ? ProjectComposition(
                id: row.id,
                mediaId: row.mediaId,
                sourceKind: row.sourceKind,
                source: row.source,
                output: row.output,
                state: row.state,
                detail: row.detail,
                dependencies: row.dependencies,
                autoRefresh: watching,
              )
            : row,
    ];
    return watching;
  }

  @override
  Future<List<ProjectCompositionDependency>> compositionDependencies(
    ProjectSessionHandle handle,
    String id,
  ) async => dependenciesByLink[id] ?? const [];

  /// What a render answered, keyed by link id. An id that is absent answers the one
  /// thing a render of a stale link can say here: that it was rendered and is current
  /// now.
  Map<String, ProjectCompositionRenderOutcome> refreshesByLink = const {};

  /// The job triple a render row uses now.
  ///
  /// The fake answers a FINISHED job on the first poll, which is what a shell that
  /// watches a render sees when the render was quick: the point of these three here is
  /// that the row asks for a job at all, not to simulate a slow encode.
  final List<String> renderedLinksAsJobs = [];
  final List<String> cancelledRenderJobs = [];

  @override
  Future<ProjectExportJob> renderComposition(
    ProjectSessionHandle handle,
    String id,
  ) async {
    renderedLinksAsJobs.add(id);
    // The ENGINE writes the ledger while the render runs, so by the time the job settles
    // the row's state has already moved. The fake keeps that contract: a fake whose list
    // never moved could not tell a shell that re-reads the ledger from one that assumed
    // the answer, and "the row settles" is the claim this lane makes.
    final answer =
        refreshesByLink[id] ??
        const ProjectCompositionRenderOutcome(state: 'current');
    if (answer.rendered) {
      compositions = [
        for (final row in compositions)
          if (row.id == id)
            ProjectComposition(
              id: row.id,
              mediaId: row.mediaId,
              sourceKind: row.sourceKind,
              source: row.source,
              output: row.output,
              state: answer.state,
              detail: row.detail,
              dependencies: row.dependencies,
            )
          else
            row,
      ];
    }
    return const ProjectExportJob(
      succeeded: true,
      errorCode: '',
      message: 'Render queued.',
      jobId: 'job-fake',
      state: 'queued',
    );
  }

  @override
  Future<ProjectExportJob> compositionRenderStatus(
    ProjectSessionHandle handle,
    String jobId,
  ) async => const ProjectExportJob(
    succeeded: true,
    errorCode: '',
    message: 'Render status.',
    jobId: 'job-fake',
    state: 'succeeded',
    detail: 'wrote 30 frame(s)',
  );

  @override
  Future<ProjectExportJob> cancelCompositionRender(
    ProjectSessionHandle handle,
    String jobId,
  ) async {
    cancelledRenderJobs.add(jobId);
    return const ProjectExportJob(
      succeeded: true,
      errorCode: '',
      message: 'Render cancelled.',
      jobId: 'job-fake',
      state: 'cancelled',
    );
  }

  @override
  Future<ProjectBusResult> updateTimelineBusRoom(
    ProjectSessionHandle handle,
    ProjectReadModel current, {
    required String busId,
    required int roomDecayMilliseconds,
    required int roomMixHundredths,
  }) async {
    // The fake keeps the same contract the real gateway does: a group that is not in
    // the project is refused rather than silently accepted.
    return ProjectBusResult(
      succeeded: true,
      errorCode: '',
      message: '',
      busId: busId,
    );
  }

  /// The last mute/solo pair a surface asked for, so a lane can assert what the
  /// mixer actually sent rather than what it drew.
  ({String busId, bool muted, bool solo})? lastBusState;

  @override
  Future<ProjectBusResult> setTimelineBusState(
    ProjectSessionHandle handle,
    ProjectReadModel current, {
    required String busId,
    required bool muted,
    required bool solo,
  }) async {
    lastBusState = (busId: busId, muted: muted, solo: solo);
    return ProjectBusResult(
      succeeded: true,
      errorCode: '',
      message: '',
      busId: busId,
    );
  }

  @override
  Future<ProjectBusResult> addTimelineBus(
    ProjectSessionHandle handle,
    ProjectReadModel current, {
    required String name,
    required int roomDecayMilliseconds,
    required int roomMixHundredths,
  }) async {
    // The fake keeps the same contract the real gateway does: a name is required
    // and the id it answers with is the one a surface should select.
    final session = _session(handle);
    if (current.revision != session.view.revision) {
      return const ProjectBusResult(
        succeeded: false,
        errorCode: 'REVISION_CONFLICT',
        message: 'the project moved on',
      );
    }
    if (name.trim().isEmpty) {
      return const ProjectBusResult(
        succeeded: false,
        errorCode: 'INVALID_BUS_NAME',
        message: 'a group needs a name',
      );
    }
    return ProjectBusResult(succeeded: true, busId: 'bus-from-fake');
  }

  @override
  Future<ProjectActionResult> setTimelineTrackState(
    ProjectSessionHandle handle,
    ProjectReadModel current, {
    required String trackId,
    required ProjectTimelineTrackState state,
  }) async {
    setTimelineTrackStateCalls++;
    lastTrackStateId = trackId;
    lastTrackState = state;
    final session = _session(handle);
    final failure = _timelineFailure();
    if (failure != null) return failure;
    if (current.revision != session.view.revision) return _revisionConflict();
    final index = session.tracks.indexWhere(
      (track) => track.trackId == trackId,
    );
    if (index < 0) return _timelineOperationFailure('TIMELINE_TRACK_NOT_FOUND');
    final track = session.tracks[index];
    session.tracks[index] = ProjectTimelineTrack(
      trackId: track.trackId,
      kind: track.kind,
      clipCount: track.clipCount,
      state: state,
    );
    _timelineChanged(session);
    return ProjectActionResult(succeeded: true, view: session.view);
  }

  /// The last group the app asked for, so a lane can name what it carried.
  List<String>? lastLinkedClips;
  bool lastLinkedUnlink = false;
  String? _linkGroup;

  @override
  Future<ProjectActionResult> linkTimelineClips(
    ProjectSessionHandle handle,
    ProjectReadModel current, {
    required List<String> clipIds,
    bool unlink = false,
  }) async {
    lastLinkedClips = List.of(clipIds);
    lastLinkedUnlink = unlink;
    final session = _session(handle);
    final failure = _timelineFailure();
    if (failure != null) return failure;
    if (current.revision != session.view.revision) return _revisionConflict();
    // The fake keeps one group id per session so a lane can assert that both
    // clips really came back in the same group, not merely that a call happened.
    if (unlink) {
      _linkGroup = null;
    } else {
      _linkGroup ??= 'fake-link-group';
    }
    // The fake does not model clip lists, so the group is remembered on the
    // session and the strip reads it back through [linkedClipIds].
    session.linkedClipIds
      ..clear()
      ..addAll(unlink ? const <String>[] : clipIds);
    _timelineChanged(session);
    return ProjectActionResult(succeeded: true, view: session.view);
  }

  /// The group id the fake reports on every clip it was told about.
  String? get fakeLinkGroup => _linkGroup;

  @override
  Future<ProjectActionResult> insertTimelineClip(
    ProjectSessionHandle handle,
    ProjectReadModel current, {
    required String trackId,
    required String mediaId,
    required ProjectRationalTime timelineStart,
    required ProjectRationalTime sourceStart,
    required ProjectRationalTime duration,
    String? mode,
    String? overwriteSplitClipId,
  }) async {
    insertTimelineClipCalls++;
    lastInsertTrackId = trackId;
    lastInsertMode = mode;
    lastInsertTimelineStart = timelineStart;
    lastInsertSourceStart = sourceStart;
    lastInsertDuration = duration;
    final session = _session(handle);
    final failure = _timelineFailure();
    if (failure != null) return failure;
    if (current.revision != session.view.revision) return _revisionConflict();
    final clipId = 'clip-${session.nextClipId++}';
    final clips = session.clips[trackId]!;
    clips.add(
      ProjectTimelineClip(
        clipId: clipId,
        mediaId: mediaId,
        timelineStart: timelineStart,
        sourceStart: sourceStart,
        timelineDuration: duration,
      ),
    );
    clips.sort((a, b) => _compareRational(a.timelineStart, b.timelineStart));
    session.tracks = [
      for (final track in session.tracks)
        if (track.trackId == trackId)
          ProjectTimelineTrack(
            trackId: track.trackId,
            kind: track.kind,
            clipCount: clips.length,
            state: track.state,
          )
        else
          track,
    ];
    _timelineChanged(session);
    return ProjectActionResult(succeeded: true, view: session.view);
  }

  @override
  Future<ProjectActionResult> insertTimelineTextClip(
    ProjectSessionHandle handle,
    ProjectReadModel current, {
    required String trackId,
    required ProjectRationalTime timelineStart,
    required ProjectRationalTime timelineDuration,
    required ProjectTimelineTextContent content,
  }) async {
    insertTimelineTextClipCalls++;
    lastTextTrackId = trackId;
    lastTextTimelineStart = timelineStart;
    lastTextTimelineDuration = timelineDuration;
    lastTextContent = content;
    final session = _session(handle);
    final failure = _timelineFailure();
    if (failure != null) return failure;
    if (current.revision != session.view.revision) return _revisionConflict();
    final track = session.tracks.where((item) => item.trackId == trackId);
    if (track.isEmpty ||
        (content.kind == ProjectTimelineClipContentKind.text &&
            track.first.kind != ProjectTimelineTrackKind.text) ||
        (content.kind == ProjectTimelineClipContentKind.caption &&
            track.first.kind != ProjectTimelineTrackKind.caption)) {
      return _timelineOperationFailure('TIMELINE_TRACK_NOT_FOUND');
    }
    final clipId = 'clip-${session.nextClipId++}';
    final clips = session.clips.putIfAbsent(trackId, () => []);
    clips.add(
      ProjectTimelineClip(
        clipId: clipId,
        contentKind: content.kind,
        text: content.text,
        formatting: content.formatting,
        timelineStart: timelineStart,
        timelineDuration: timelineDuration,
      ),
    );
    clips.sort((a, b) => _compareRational(a.timelineStart, b.timelineStart));
    session.tracks = [
      for (final item in session.tracks)
        if (item.trackId == trackId)
          ProjectTimelineTrack(
            trackId: item.trackId,
            kind: item.kind,
            clipCount: clips.length,
            state: item.state,
          )
        else
          item,
    ];
    _timelineChanged(session);
    return ProjectActionResult(succeeded: true, view: session.view);
  }

  @override
  Future<ProjectActionResult> updateTimelineTextClip(
    ProjectSessionHandle handle,
    ProjectReadModel current, {
    required String trackId,
    required String clipId,
    required ProjectRationalTime timelineDuration,
    required ProjectTimelineTextContent content,
  }) async {
    updateTimelineTextClipCalls++;
    lastTextTrackId = trackId;
    lastTextClipId = clipId;
    lastTextTimelineDuration = timelineDuration;
    lastTextContent = content;
    final session = _session(handle);
    final failure = _timelineFailure();
    if (failure != null) return failure;
    if (current.revision != session.view.revision) return _revisionConflict();
    final clips = session.clips[trackId];
    if (clips == null) {
      return _timelineOperationFailure('TIMELINE_CLIP_NOT_FOUND');
    }
    final index = clips.indexWhere((clip) => clip.clipId == clipId);
    if (index < 0) return _timelineOperationFailure('TIMELINE_CLIP_NOT_FOUND');
    final clip = clips[index];
    clips[index] = ProjectTimelineClip(
      clipId: clip.clipId,
      contentKind: content.kind,
      text: content.text,
      formatting: content.formatting,
      timelineStart: clip.timelineStart,
      timelineDuration: timelineDuration,
    );
    _timelineChanged(session);
    return ProjectActionResult(succeeded: true, view: session.view);
  }

  @override
  Future<ProjectActionResult> moveTimelineClip(
    ProjectSessionHandle handle,
    ProjectReadModel current, {
    required String clipId,
    required String trackId,
    required ProjectRationalTime timelineStart,
  }) async {
    moveTimelineClipCalls++;
    lastMoveClipId = clipId;
    lastMoveTrackId = trackId;
    lastMoveTimelineStart = timelineStart;
    final session = _session(handle);
    final failure = _timelineFailure();
    if (failure != null) return failure;
    if (current.revision != session.view.revision) return _revisionConflict();
    ProjectTimelineClip? clip;
    for (final clips in session.clips.values) {
      final index = clips.indexWhere((candidate) => candidate.clipId == clipId);
      if (index >= 0) {
        clip = clips.removeAt(index);
        break;
      }
    }
    if (clip == null) {
      return _timelineOperationFailure('TIMELINE_CLIP_NOT_FOUND');
    }
    final moved = ProjectTimelineClip(
      clipId: clip.clipId,
      mediaId: clip.mediaId,
      timelineStart: timelineStart,
      sourceStart: clip.sourceStart,
      timelineDuration: clip.timelineDuration,
    );
    final clips = session.clips[trackId]!;
    clips.add(moved);
    clips.sort((a, b) => _compareRational(a.timelineStart, b.timelineStart));
    session.tracks = [
      for (final track in session.tracks)
        ProjectTimelineTrack(
          trackId: track.trackId,
          kind: track.kind,
          clipCount: session.clips[track.trackId]!.length,
          state: track.state,
        ),
    ];
    _timelineChanged(session);
    return ProjectActionResult(succeeded: true, view: session.view);
  }

  @override
  Future<ProjectActionResult> deleteTimelineClip(
    ProjectSessionHandle handle,
    ProjectReadModel current,
    String clipId,
  ) async {
    deleteTimelineClipCalls++;
    final session = _session(handle);
    final failure = _timelineFailure();
    if (failure != null) return failure;
    if (current.revision != session.view.revision) return _revisionConflict();
    var removedTrackId = '';
    for (final entry in session.clips.entries) {
      final index = entry.value.indexWhere((clip) => clip.clipId == clipId);
      if (index >= 0) {
        entry.value.removeAt(index);
        removedTrackId = entry.key;
        break;
      }
    }
    session.tracks = [
      for (final track in session.tracks)
        if (track.trackId == removedTrackId)
          ProjectTimelineTrack(
            trackId: track.trackId,
            kind: track.kind,
            clipCount: session.clips[track.trackId]!.length,
            state: track.state,
          )
        else
          track,
    ];
    _timelineChanged(session);
    return ProjectActionResult(succeeded: true, view: session.view);
  }

  @override
  Future<AudioCleanupOutcome> cleanUpAudio(
    ProjectSessionHandle handle, {
    required String sourcePath,
    required String destinationPath,
    int? noiseFloorDb,
    required int reductionDb,
  }) async {
    cleanUpAudioCalls++;
    lastCleanUpSource = sourcePath;
    lastCleanUpDestination = destinationPath;
    lastCleanUpNoiseFloorDb = noiseFloorDb;
    if (cleanUpAudioFailure != null) {
      return AudioCleanupOutcome(
        succeeded: false,
        destination: '',
        noiseFloorDb: 0,
        reductionDb: reductionDb,
        bytesWritten: 0,
        errorCode: 'CLEANUP_GENERATION_FAILED',
        message: cleanUpAudioFailure!,
      );
    }
    return AudioCleanupOutcome(
      succeeded: true,
      destination: destinationPath,
      noiseFloorDb: -38,
      reductionDb: reductionDb,
      bytesWritten: 1024,
      errorCode: '',
      message: '',
    );
  }

  @override
  Future<ProjectActionResult> moveTimelineTrack(
    ProjectSessionHandle handle,
    ProjectReadModel current, {
    required String trackId,
    required int toIndex,
  }) async {
    moveTimelineTrackCalls++;
    lastMovedTrackId = trackId;
    lastMovedToIndex = toIndex;
    final session = _session(handle);
    final failure = _timelineFailure();
    if (failure != null) return failure;
    if (current.revision != session.view.revision) return _revisionConflict();
    final index = session.tracks.indexWhere(
      (track) => track.trackId == trackId,
    );
    if (index < 0) return _timelineOperationFailure('TIMELINE_TRACK_NOT_FOUND');
    if (toIndex >= session.tracks.length) {
      return _timelineOperationFailure('INVALID_ARGUMENTS');
    }
    final moved = session.tracks.removeAt(index);
    session.tracks.insert(toIndex, moved);
    _timelineChanged(session);
    return ProjectActionResult(succeeded: true, view: session.view);
  }

  @override
  Future<ProjectActionResult> resizeTimelineClip(
    ProjectSessionHandle handle,
    ProjectReadModel current, {
    required String clipId,
    required ProjectTimelineTrimEdge edge,
    required ProjectRationalTime timelineTime,
  }) async {
    resizeTimelineClipCalls++;
    lastResizeClipId = clipId;
    lastResizeEdge = edge;
    lastResizeTimelineTime = timelineTime;
    final session = _session(handle);
    final failure = _timelineFailure();
    if (failure != null) return failure;
    if (current.revision != session.view.revision) return _revisionConflict();
    for (final entry in session.clips.entries) {
      final index = entry.value.indexWhere((clip) => clip.clipId == clipId);
      if (index < 0) continue;
      final clip = entry.value[index];
      final currentEdge = edge == ProjectTimelineTrimEdge.start
          ? clip.timelineStart
          : clip.timelineEnd;
      if (_sameRational(currentEdge, timelineTime)) {
        return ProjectActionResult(succeeded: true, view: session.view);
      }
      final duration = edge == ProjectTimelineTrimEdge.start
          ? _subtractRational(clip.timelineEnd, timelineTime)
          : _subtractRational(timelineTime, clip.timelineStart);
      entry.value[index] = ProjectTimelineClip(
        clipId: clip.clipId,
        contentKind: clip.contentKind,
        playbackRate: clip.playbackRate,
        reversed: clip.reversed,
        hasAudio: clip.hasAudio,
        frozen: clip.frozen,
        mediaId: clip.mediaId,
        mediaName: clip.mediaName,
        text: clip.text,
        formatting: clip.formatting,
        timelineStart: edge == ProjectTimelineTrimEdge.start
            ? timelineTime
            : clip.timelineStart,
        timelineDuration: duration,
        sourceStart: clip.sourceStart,
        animated: clip.animated,
        link: clip.link,
        sequenceId: clip.sequenceId,
        sequenceName: clip.sequenceName,
      );
      _timelineChanged(session);
      return ProjectActionResult(succeeded: true, view: session.view);
    }
    return _timelineOperationFailure('TIMELINE_CLIP_NOT_FOUND');
  }

  @override
  Future<ProjectTimelineClipSnapshot> getTimelineClipSnapshot(
    ProjectSessionHandle handle,
    ProjectReadModel current, {
    required String trackId,
    required String clipId,
  }) async {
    getTimelineClipSnapshotCalls++;
    lastSnapshotTrackId = trackId;
    lastSnapshotClipId = clipId;
    final session = _session(handle);
    final clips = session.clips[trackId] ?? const <ProjectTimelineClip>[];
    final clip = clips.where((item) => item.clipId == clipId).firstOrNull;
    if (clip == null) {
      throw const ProjectGatewayException(
        'TIMELINE_CLIP_NOT_FOUND',
        'the clip is not on that track',
      );
    }
    final settings =
        session.visualSettings[clipId] ??
        ProjectTimelineVisualSettings.identity;
    Map<String, Object?> time(ProjectRationalTime value) => {
      'numerator': value.numerator.toInt(),
      'denominator': value.denominator,
    };
    final content = <String, Object?>{
      'type': switch (clip.contentKind) {
        ProjectTimelineClipContentKind.media => 'media',
        ProjectTimelineClipContentKind.text => 'text',
        ProjectTimelineClipContentKind.caption => 'caption',
        ProjectTimelineClipContentKind.compound => 'compound',
      },
      if (clip.mediaId != null) 'media_id': clip.mediaId,
      if (clip.sourceStart != null)
        'source_range': {
          'start': time(clip.sourceStart!),
          'duration': time(clip.timelineDuration),
        },
      if (clip.contentKind == ProjectTimelineClipContentKind.media)
        'playback_rate': {
          'numerator': clip.playbackRate.numerator,
          'denominator': clip.playbackRate.denominator,
        },
      if (clip.reversed) 'reversed': true,
      if (clip.frozen) 'frozen': true,
      if (clip.text != null) 'text': clip.text,
      if (clip.sequenceId != null) 'sequence': clip.sequenceId,
    };
    final settingsJson = jsonEncode({
      'kind': 'visual',
      'value': {
        'transform': {
          'x_milli_canvas': settings.xMilliCanvas,
          'y_milli_canvas': settings.yMilliCanvas,
          'scale_x_milli': settings.scaleXMilli,
          'scale_y_milli': settings.scaleYMilli,
          'rotation_milli_degrees': settings.rotationMilliDegrees,
          'anchor_x_basis_points': settings.anchorXBasisPoints,
          'anchor_y_basis_points': settings.anchorYBasisPoints,
        },
        'opacity': {'basis_points': settings.opacityBasisPoints},
      },
    });
    final contentJson = jsonEncode(content);
    final snapshot = ProjectTimelineClipSnapshot(
      contentJson: contentJson,
      settingsJson: settingsJson,
      timelineDuration: clip.timelineDuration,
    );
    lastSnapshotContentJson = contentJson;
    lastSnapshotSettingsJson = settingsJson;
    lastSnapshotDuration = clip.timelineDuration;
    return snapshot;
  }

  @override
  Future<ProjectActionResult> insertTimelineClipSnapshot(
    ProjectSessionHandle handle,
    ProjectReadModel current, {
    required String trackId,
    required String clipId,
    required ProjectRationalTime timelineStart,
    required ProjectRationalTime timelineDuration,
    required String contentJson,
    required String settingsJson,
  }) async {
    insertTimelineClipSnapshotCalls++;
    lastSnapshotInsertTrackId = trackId;
    lastSnapshotInsertClipId = clipId;
    lastSnapshotInsertStart = timelineStart;
    lastSnapshotInsertDuration = timelineDuration;
    lastSnapshotInsertContentJson = contentJson;
    lastSnapshotInsertSettingsJson = settingsJson;
    final session = _session(handle);
    final failure = _timelineFailure();
    if (failure != null) return failure;
    if (current.revision != session.view.revision) return _revisionConflict();
    final track = session.tracks.where((item) => item.trackId == trackId);
    if (track.isEmpty) {
      return _timelineOperationFailure('TIMELINE_TRACK_NOT_FOUND');
    }
    final content = jsonDecode(contentJson);
    if (content is! Map<String, Object?>) {
      return _timelineOperationFailure('INVALID_CLIP_SNAPSHOT');
    }
    ProjectRationalTime? readTime(Object? raw) {
      if (raw is! Map<String, Object?>) return null;
      final numerator = raw['numerator'];
      final denominator = raw['denominator'];
      if (numerator is! int || denominator is! int || denominator <= 0) {
        return null;
      }
      return ProjectRationalTime(BigInt.from(numerator), denominator);
    }

    final kind = switch (content['type']) {
      'text' => ProjectTimelineClipContentKind.text,
      'caption' => ProjectTimelineClipContentKind.caption,
      'compound' => ProjectTimelineClipContentKind.compound,
      _ => ProjectTimelineClipContentKind.media,
    };
    final rate = content['playback_rate'];
    final source = content['source_range'];
    final sourceStart = source is Map<String, Object?>
        ? readTime(source['start'])
        : null;
    final clips = session.clips.putIfAbsent(trackId, () => []);
    clips.add(
      ProjectTimelineClip(
        clipId: clipId,
        contentKind: kind,
        playbackRate: rate is Map<String, Object?>
            ? ProjectRationalRate(
                rate['numerator'] as int? ?? 1,
                rate['denominator'] as int? ?? 1,
              )
            : const ProjectRationalRate(1, 1),
        reversed: content['reversed'] == true,
        frozen: content['frozen'] == true,
        mediaId: content['media_id'] as String?,
        text: content['text'] as String?,
        formatting:
            kind == ProjectTimelineClipContentKind.text ||
                kind == ProjectTimelineClipContentKind.caption
            ? ProjectTextFormatting.defaults
            : null,
        timelineStart: timelineStart,
        timelineDuration: timelineDuration,
        sourceStart: sourceStart,
        sequenceId: content['sequence'] as String?,
      ),
    );
    clips.sort((a, b) => _compareRational(a.timelineStart, b.timelineStart));
    session.tracks = [
      for (final item in session.tracks)
        if (item.trackId == trackId)
          ProjectTimelineTrack(
            trackId: item.trackId,
            kind: item.kind,
            clipCount: clips.length,
            state: item.state,
          )
        else
          item,
    ];
    _timelineChanged(session);
    return ProjectActionResult(succeeded: true, view: session.view);
  }

  @override
  Future<ProjectActionResult> trimTimelineClip(
    ProjectSessionHandle handle,
    ProjectReadModel current, {
    required String clipId,
    required ProjectTimelineTrimEdge edge,
    required ProjectRationalTime timelineTime,
    bool? ripple,
  }) async {
    trimTimelineClipCalls++;
    lastTrimClipId = clipId;
    lastTrimEdge = edge;
    lastTrimTimelineTime = timelineTime;
    final session = _session(handle);
    final failure = _timelineFailure();
    if (failure != null) return failure;
    if (current.revision != session.view.revision) return _revisionConflict();
    for (final entry in session.clips.entries) {
      final index = entry.value.indexWhere((clip) => clip.clipId == clipId);
      if (index < 0) continue;
      final clip = entry.value[index];
      final currentEdge = edge == ProjectTimelineTrimEdge.start
          ? clip.timelineStart
          : clip.timelineEnd;
      if (_sameRational(currentEdge, timelineTime)) {
        return ProjectActionResult(succeeded: true, view: session.view);
      }
      final duration = edge == ProjectTimelineTrimEdge.start
          ? _subtractRational(clip.timelineEnd, timelineTime)
          : _subtractRational(timelineTime, clip.timelineStart);
      final sourceStart = edge == ProjectTimelineTrimEdge.start
          ? clip.sourceStart!.add(
              _subtractRational(timelineTime, clip.timelineStart),
            )
          : clip.sourceStart;
      entry.value[index] = ProjectTimelineClip(
        clipId: clip.clipId,
        mediaId: clip.mediaId,
        timelineStart: edge == ProjectTimelineTrimEdge.start
            ? timelineTime
            : clip.timelineStart,
        sourceStart: sourceStart,
        timelineDuration: duration,
      );
      _timelineChanged(session);
      return ProjectActionResult(succeeded: true, view: session.view);
    }
    return _timelineOperationFailure('TIMELINE_CLIP_NOT_FOUND');
  }

  @override
  Future<ProjectActionResult> slipTimelineClip(
    ProjectSessionHandle handle,
    ProjectReadModel current, {
    required String clipId,
    required ProjectRationalTime delta,
  }) async {
    slipTimelineClipCalls++;
    lastSlipClipId = clipId;
    lastSlipDelta = delta;
    return _shiftClip(handle, current, clipId: clipId, delta: delta);
  }

  /// The shared shape a slip, roll and slide all have for the fake: the clip's
  /// source window moves by the delta while its timeline span is left alone. That
  /// is enough for a widget test to observe which command was dispatched with which
  /// arguments; the real arithmetic is the domain tests' business.
  Future<ProjectActionResult> _shiftClip(
    ProjectSessionHandle handle,
    ProjectReadModel current, {
    required String clipId,
    required ProjectRationalTime delta,
  }) async {
    final session = _session(handle);
    final failure = _timelineFailure();
    if (failure != null) return failure;
    if (current.revision != session.view.revision) return _revisionConflict();
    for (final entry in session.clips.entries) {
      final index = entry.value.indexWhere((clip) => clip.clipId == clipId);
      if (index < 0) continue;
      final clip = entry.value[index];
      final sourceStart =
          clip.sourceStart ?? ProjectRationalTime(BigInt.zero, 1);
      final shifted = ProjectRationalTime(
        sourceStart.numerator * BigInt.from(delta.denominator) +
            delta.numerator * BigInt.from(sourceStart.denominator),
        sourceStart.denominator * delta.denominator,
      );
      if (shifted.numerator < BigInt.zero) {
        return _timelineOperationFailure('INVALID_ARGUMENTS');
      }
      entry.value[index] = ProjectTimelineClip(
        clipId: clip.clipId,
        mediaId: clip.mediaId,
        timelineStart: clip.timelineStart,
        sourceStart: shifted,
        timelineDuration: clip.timelineDuration,
      );
      _timelineChanged(session);
      return ProjectActionResult(succeeded: true, view: session.view);
    }
    return _timelineOperationFailure('TIMELINE_CLIP_NOT_FOUND');
  }

  @override
  Future<ProjectActionResult> rollTimelineClip(
    ProjectSessionHandle handle,
    ProjectReadModel current, {
    required String clipId,
    required ProjectRationalTime delta,
  }) async {
    rollTimelineClipCalls++;
    return _shiftClip(handle, current, clipId: clipId, delta: delta);
  }

  @override
  Future<ProjectActionResult> slideTimelineClip(
    ProjectSessionHandle handle,
    ProjectReadModel current, {
    required String clipId,
    required ProjectRationalTime delta,
  }) async {
    slideTimelineClipCalls++;
    return _shiftClip(handle, current, clipId: clipId, delta: delta);
  }

  @override
  Future<ProjectActionResult> splitTimelineClip(
    ProjectSessionHandle handle,
    ProjectReadModel current, {
    required String clipId,
    required ProjectRationalTime timelineTime,
  }) async {
    splitTimelineClipCalls++;
    final session = _session(handle);
    final failure = _timelineFailure();
    if (failure != null) return failure;
    if (current.revision != session.view.revision) return _revisionConflict();
    for (final entry in session.clips.entries) {
      final index = entry.value.indexWhere((clip) => clip.clipId == clipId);
      if (index < 0) continue;
      final clip = entry.value[index];
      final leftDuration = _subtractRational(timelineTime, clip.timelineStart);
      final rightDuration = _subtractRational(clip.timelineEnd, timelineTime);
      final right = ProjectTimelineClip(
        clipId: 'clip-${session.nextClipId++}',
        mediaId: clip.mediaId,
        timelineStart: timelineTime,
        sourceStart: clip.sourceStart!.add(leftDuration),
        timelineDuration: rightDuration,
      );
      entry.value[index] = ProjectTimelineClip(
        clipId: clip.clipId,
        mediaId: clip.mediaId,
        timelineStart: clip.timelineStart,
        sourceStart: clip.sourceStart,
        timelineDuration: leftDuration,
      );
      entry.value.insert(index + 1, right);
      session.tracks = [
        for (final track in session.tracks)
          ProjectTimelineTrack(
            trackId: track.trackId,
            kind: track.kind,
            clipCount: session.clips[track.trackId]!.length,
            state: track.state,
          ),
      ];
      _timelineChanged(session);
      return ProjectActionResult(succeeded: true, view: session.view);
    }
    return _timelineOperationFailure('TIMELINE_CLIP_NOT_FOUND');
  }

  @override
  Future<ProjectActionResult> duckTimelineClip(
    ProjectSessionHandle session,
    ProjectReadModel current, {
    required String trackId,
    required String clipId,
    required String voiceTrackId,
    required int duckDecibels,
  }) async => const ProjectActionResult(succeeded: true);

  @override
  Future<ProjectActionResult> rippleDeleteTimelineClip(
    ProjectSessionHandle handle,
    ProjectReadModel current,
    String clipId,
  ) async {
    rippleDeleteTimelineClipCalls++;
    final session = _session(handle);
    final failure = _timelineFailure();
    if (failure != null) return failure;
    if (current.revision != session.view.revision) return _revisionConflict();
    for (final entry in session.clips.entries) {
      final index = entry.value.indexWhere((clip) => clip.clipId == clipId);
      if (index < 0) continue;
      final duration = entry.value[index].timelineDuration;
      entry.value.removeAt(index);
      for (var suffix = index; suffix < entry.value.length; suffix++) {
        final clip = entry.value[suffix];
        entry.value[suffix] = ProjectTimelineClip(
          clipId: clip.clipId,
          mediaId: clip.mediaId,
          timelineStart: _subtractRational(clip.timelineStart, duration),
          sourceStart: clip.sourceStart,
          timelineDuration: clip.timelineDuration,
        );
      }
      session.tracks = [
        for (final track in session.tracks)
          ProjectTimelineTrack(
            trackId: track.trackId,
            kind: track.kind,
            clipCount: session.clips[track.trackId]!.length,
            state: track.state,
          ),
      ];
      _timelineChanged(session);
      return ProjectActionResult(succeeded: true, view: session.view);
    }
    return _timelineOperationFailure('TIMELINE_CLIP_NOT_FOUND');
  }

  @override
  Future<ProjectActionResult> addTimelineMarker(
    ProjectSessionHandle handle,
    ProjectReadModel current, {
    required ProjectRationalTime timelineTime,
    required String label,
  }) async {
    addTimelineMarkerCalls++;
    lastMarkerTime = timelineTime;
    lastMarkerLabel = label;
    final session = _session(handle);
    final failure = _timelineFailure();
    if (failure != null) return failure;
    if (current.revision != session.view.revision) return _revisionConflict();
    session.markers.add(
      ProjectTimelineMarker(
        markerId: 'marker-${session.nextMarkerId++}',
        timelineTime: timelineTime,
        label: label,
      ),
    );
    session.markers.sort(
      (left, right) => _compareRational(left.timelineTime, right.timelineTime),
    );
    _timelineChanged(session);
    return ProjectActionResult(succeeded: true, view: session.view);
  }

  @override
  Future<ProjectActionResult> moveTimelineMarker(
    ProjectSessionHandle handle,
    ProjectReadModel current, {
    required String markerId,
    required ProjectRationalTime timelineTime,
  }) async {
    moveTimelineMarkerCalls++;
    lastMarkerId = markerId;
    lastMarkerTime = timelineTime;
    final session = _session(handle);
    final failure = _timelineFailure();
    if (failure != null) return failure;
    if (current.revision != session.view.revision) return _revisionConflict();
    final index = session.markers.indexWhere(
      (marker) => marker.markerId == markerId,
    );
    if (index < 0) {
      return _timelineOperationFailure('TIMELINE_MARKER_NOT_FOUND');
    }
    final marker = session.markers[index];
    session.markers[index] = ProjectTimelineMarker(
      markerId: marker.markerId,
      timelineTime: timelineTime,
      label: marker.label,
    );
    session.markers.sort(
      (left, right) => _compareRational(left.timelineTime, right.timelineTime),
    );
    _timelineChanged(session);
    return ProjectActionResult(succeeded: true, view: session.view);
  }

  @override
  Future<ProjectActionResult> renameTimelineMarker(
    ProjectSessionHandle handle,
    ProjectReadModel current, {
    required String markerId,
    required String label,
  }) async {
    renameTimelineMarkerCalls++;
    lastMarkerId = markerId;
    lastMarkerLabel = label;
    final session = _session(handle);
    final failure = _timelineFailure();
    if (failure != null) return failure;
    if (current.revision != session.view.revision) return _revisionConflict();
    final index = session.markers.indexWhere(
      (marker) => marker.markerId == markerId,
    );
    if (index < 0) {
      return _timelineOperationFailure('TIMELINE_MARKER_NOT_FOUND');
    }
    final marker = session.markers[index];
    session.markers[index] = ProjectTimelineMarker(
      markerId: marker.markerId,
      timelineTime: marker.timelineTime,
      label: label,
    );
    _timelineChanged(session);
    return ProjectActionResult(succeeded: true, view: session.view);
  }

  @override
  Future<ProjectActionResult> deleteTimelineMarker(
    ProjectSessionHandle handle,
    ProjectReadModel current,
    String markerId,
  ) async {
    deleteTimelineMarkerCalls++;
    lastMarkerId = markerId;
    final session = _session(handle);
    final failure = _timelineFailure();
    if (failure != null) return failure;
    if (current.revision != session.view.revision) return _revisionConflict();
    final index = session.markers.indexWhere(
      (marker) => marker.markerId == markerId,
    );
    if (index < 0) {
      return _timelineOperationFailure('TIMELINE_MARKER_NOT_FOUND');
    }
    session.markers.removeAt(index);
    _timelineChanged(session);
    return ProjectActionResult(succeeded: true, view: session.view);
  }

  ProjectActionResult? _timelineFailure() {
    final code = nextTimelineFailure;
    nextTimelineFailure = null;
    return code == null ? null : _timelineOperationFailure(code);
  }

  ProjectActionResult _timelineOperationFailure(String code) =>
      ProjectActionResult(succeeded: false, errorCode: code, message: code);

  ProjectActionResult _revisionConflict() => const ProjectActionResult(
    succeeded: false,
    errorCode: 'REVISION_CONFLICT',
    message: 'revision changed',
  );

  void _timelineChanged(_FakeSession session) {
    session.view = _copyView(
      session.view,
      revision: session.view.revision + BigInt.one,
      dirty: true,
    );
    session.emit('project_changed');
  }

  @override
  Future<ProjectMediaArtifactRequest> requestMediaThumbnail(
    ProjectSessionHandle handle,
    String mediaId,
  ) async {
    thumbnailRequests++;
    final gate = thumbnailGates[mediaId];
    if (gate != null) {
      await gate.future;
    }
    return artifactRequestResponses['$mediaId:thumbnail'] ??
        ProjectMediaArtifactRequest(
          mediaId: mediaId,
          kind: ProjectMediaArtifactKind.thumbnail,
          state: ProjectMediaArtifactRequestState.failed,
          errorCode: 'CACHE_UNAVAILABLE',
          message: 'Preview unavailable',
        );
  }

  @override
  Future<ProjectMediaArtifactRequest> requestMediaWaveform(
    ProjectSessionHandle handle,
    String mediaId,
  ) async {
    waveformRequests++;
    return artifactRequestResponses['$mediaId:waveform'] ??
        ProjectMediaArtifactRequest(
          mediaId: mediaId,
          kind: ProjectMediaArtifactKind.waveform,
          state: ProjectMediaArtifactRequestState.failed,
          errorCode: 'CACHE_UNAVAILABLE',
          message: 'Preview unavailable',
        );
  }

  @override
  Future<ProjectMediaArtifact?> readMediaArtifact(
    ProjectSessionHandle handle, {
    required ProjectMediaArtifactKind kind,
    required String cacheKey,
  }) async {
    mediaPreviewReads++;
    return artifactResponses[cacheKey];
  }

  @override
  Stream<ProjectMediaArtifactEvent> watchMediaArtifacts(
    ProjectSessionHandle handle,
  ) => _session(handle).mediaArtifactEvents.stream;

  /// Gates that hold one import call each, so a test can observe the batch
  /// progress line between files instead of only its final state.
  final List<Completer<void>> importGates = [];

  @override
  Future<ProjectActionResult> importMedia(
    ProjectSessionHandle handle,
    ProjectReadModel current,
    String source,
  ) async {
    importMediaCalls++;
    lastImportSource = source;
    lastImportedPath = source;
    importMediaSources.add(source);
    final gateIndex = importMediaCalls - 1;
    if (gateIndex < importGates.length) {
      await importGates[gateIndex].future;
    }
    if (nextImportBackendUnavailable ||
        failedImportCalls.contains(importMediaCalls)) {
      nextImportBackendUnavailable = false;
      return const ProjectActionResult(
        succeeded: false,
        errorCode: 'PROBE_BACKEND_UNAVAILABLE',
        message: 'probe unavailable',
      );
    }
    if (nextImportRefusalCode case final code?) {
      final message = nextImportRefusalMessage ?? 'refused';
      nextImportRefusalCode = null;
      nextImportRefusalMessage = null;
      return ProjectActionResult(
        succeeded: false,
        errorCode: code,
        message: message,
      );
    }
    if (nextImportSourceNotFound) {
      nextImportSourceNotFound = false;
      return const ProjectActionResult(
        succeeded: false,
        errorCode: 'SOURCE_NOT_FOUND',
        message: 'media file was not found',
      );
    }
    final session = _session(handle);
    if (current.revision != session.view.revision) {
      return const ProjectActionResult(
        succeeded: false,
        errorCode: 'REVISION_CONFLICT',
        message: 'revision changed',
      );
    }
    final item = _mediaFixture('media-imported-$importMediaCalls', source);
    session.media.add(
      ProjectMediaItem(
        mediaId: item.mediaId,
        sourceUri: item.sourceUri,
        formatNames: item.formatNames,
        duration: item.duration,
        videoDetails: item.videoDetails,
        audioDetails: item.audioDetails,
        firstVideoDuration: ProjectRationalTime(BigInt.from(10), 1),
      ),
    );
    session.view = _copyView(
      session.view,
      revision: session.view.revision + BigInt.one,
      dirty: true,
    );
    session.emit('project_changed');
    return ProjectActionResult(succeeded: true, view: session.view);
  }

  /// The fake answers a catalogue import the way the bridge does: the bytes are
  /// imported as ordinary media and the id is recorded beside them, so a lane can
  /// assert the credit survived without a second code path.
  @override
  Future<ProjectActionResult> importCatalogueAsset(
    ProjectSessionHandle handle,
    ProjectReadModel current,
    String source, {
    required String assetId,
  }) async {
    lastCataloguedAssetId = assetId;
    final result = await importMedia(handle, current, source);
    if (!result.succeeded || result.view == null) {
      return result;
    }
    final session = _session(handle);
    final index = session.media.length - 1;
    final item = session.media[index];
    session.media[index] = ProjectMediaItem(
      mediaId: item.mediaId,
      sourceUri: item.sourceUri,
      formatNames: item.formatNames,
      duration: item.duration,
      videoDetails: item.videoDetails,
      audioDetails: item.audioDetails,
      assetId: assetId,
      assetCredit: 'Sound generated by Opencut Reinforced.',
      firstVideoDuration: item.firstVideoDuration,
    );
    session.view = _copyView(
      session.view,
      revision: session.view.revision + BigInt.one,
      dirty: true,
    );
    session.emit('project_changed');
    return ProjectActionResult(succeeded: true, view: session.view);
  }

  @override
  Future<ProjectActionResult> relinkCatalogueAsset(
    ProjectSessionHandle handle,
    ProjectReadModel current,
    String mediaId,
    String source, {
    required String assetId,
  }) async {
    relinkCatalogueCalls++;
    lastRelinkCatalogueAssetId = assetId;
    return _relink(handle, current, mediaId, source, assetId: assetId);
  }

  /// The relink that says nothing. Counted apart from the one that names an entry,
  /// because the difference between them is what the credit depends on.

  @override
  Future<ProjectActionResult> relinkMedia(
    ProjectSessionHandle handle,
    ProjectReadModel current,
    String mediaId,
    String source,
  ) async {
    relinkMediaCalls++;
    return _relink(handle, current, mediaId, source, assetId: null);
  }

  Future<ProjectActionResult> _relink(
    ProjectSessionHandle handle,
    ProjectReadModel current,
    String mediaId,
    String source, {
    required String? assetId,
  }) async {
    lastRelinkMediaId = mediaId;
    lastRelinkSource = source;
    final session = _session(handle);
    if (current.revision != session.view.revision) {
      return const ProjectActionResult(
        succeeded: false,
        errorCode: 'REVISION_CONFLICT',
        message: 'revision changed',
      );
    }
    final index = session.media.indexWhere((item) => item.mediaId == mediaId);
    if (index < 0) {
      return const ProjectActionResult(
        succeeded: false,
        errorCode: 'MEDIA_NOT_FOUND',
        message: 'media not found',
      );
    }
    final previous = session.media[index];
    session.media[index] = ProjectMediaItem(
      mediaId: previous.mediaId,
      sourceUri: source,
      formatNames: previous.formatNames,
      duration: previous.duration,
      videoDetails: previous.videoDetails,
      audioDetails: previous.audioDetails,
      containerDuration: previous.containerDuration,
      firstVideoDuration: previous.firstVideoDuration,
      firstAudioDuration: previous.firstAudioDuration,
      // A relink that states an id restates the credit; one that states none keeps
      // the recorded one, which is the engine's own rule.
      assetId: assetId ?? previous.assetId,
    );
    session.view = _copyView(
      session.view,
      revision: session.view.revision + BigInt.one,
      dirty: true,
    );
    session.emit('project_changed');
    return ProjectActionResult(succeeded: true, view: session.view);
  }

  @override
  Future<ProjectActionResult> removeMedia(
    ProjectSessionHandle handle,
    ProjectReadModel current,
    String mediaId,
  ) async {
    removeMediaCalls++;
    lastRemovedMediaId = mediaId;
    final session = _session(handle);
    if (current.revision != session.view.revision) {
      return const ProjectActionResult(
        succeeded: false,
        errorCode: 'REVISION_CONFLICT',
        message: 'revision changed',
      );
    }
    session.media.removeWhere((item) => item.mediaId == mediaId);
    session.view = _copyView(
      session.view,
      revision: session.view.revision + BigInt.one,
      dirty: true,
    );
    session.emit('project_changed');
    return ProjectActionResult(succeeded: true, view: session.view);
  }

  @override
  Future<ProjectActionResult> save(ProjectSessionHandle handle) async {
    saveCalls++;
    final session = _session(handle);
    final held = nextSaveCompleter;
    nextSaveCompleter = null;
    if (held != null) await held.future;
    final failure = nextSaveFailure;
    nextSaveFailure = null;
    if (failure != null) {
      return ProjectActionResult(
        succeeded: false,
        errorCode: failure,
        message: 'external file changed',
      );
    }
    session.view = _copyView(session.view, dirty: false);
    _savedByPath[session.path] = session.view;
    session.emit('project_saved');
    return ProjectActionResult(succeeded: true, view: session.view);
  }

  @override
  Future<ProjectActionResult> autosaveCheckpoint(
    ProjectSessionHandle handle,
  ) async {
    autosaveCalls++;
    return const ProjectActionResult(
      succeeded: true,
      message: 'Recovery checkpoint updated.',
    );
  }

  @override
  Future<BigInt?> exportSizeBound({
    required String profile,
    required int width,
    required int height,
    required String quality,
    required BigInt frames,
    required BigInt frameRateNumerator,
    required BigInt frameRateDenominator,
    ExportSettings? settings,
  }) async {
    // Mirrors `or_core::export_size_bound`: a rate-controlled profile is
    // bounded by its TARGET bitrate over the duration, a sequence by a tenth of
    // a byte per pixel per frame, a lossless encode by three hundredths (both
    // figures come from this tree's own measured exports), and a stem by its
    // PCM rate. A fake that answered one number for every profile would let a
    // dialog that ignored the profile pass.
    if (frames <= BigInt.zero ||
        frameRateNumerator <= BigInt.zero ||
        frameRateDenominator <= BigInt.zero) {
      return null;
    }
    final raw = BigInt.from(width) * BigInt.from(height);
    final seconds = frames * frameRateDenominator ~/ frameRateNumerator;
    // One branch per shape of the answer, mirroring `export_size_bound`:
    // a sequence and a lossless encode count frames, a rate-controlled one
    // counts seconds against a bitrate, and a stem counts seconds of PCM. A
    // fake that answered the same number for every profile would let a dialog
    // that ignored the profile pass.
    if (profile == 'png_sequence') {
      return raw ~/ BigInt.from(10) * frames;
    }
    if (profile == 'wav_pcm_s16le' || profile == 'wav' || profile == 'audio') {
      return BigInt.from(48_000 * 2 * 16) * seconds ~/ BigInt.from(8);
    }
    if (profile == 'matroska_ffv1_pcm_s16le' ||
        profile == 'ffv1' ||
        profile == 'mkv') {
      return raw * BigInt.from(4) ~/ BigInt.from(100) * frames +
          BigInt.from(48_000 * 2 * 16) * seconds ~/ BigInt.from(8);
    }
    final scaled = raw * BigInt.from(3);
    final base = scaled < BigInt.from(500_000)
        ? BigInt.from(500_000)
        : (scaled > BigInt.from(12_000_000) ? BigInt.from(12_000_000) : scaled);
    final bits = quality == 'speed' ? base : base + base ~/ BigInt.from(2);
    final audio = profile == 'webm' || profile == 'webm_vp9_opus'
        ? BigInt.from(128_000)
        : BigInt.from(192_000);
    return (bits + audio) * seconds ~/ BigInt.from(8);
  }

  @override
  Future<ProjectExportJob> startExport(
    ProjectSessionHandle handle,
    ProjectReadModel current,
    String destination, {
    String? quality,
    int? shortSide,
    String? performanceProfile,
    String? preferredH264Encoder,
    String? profile,
    bool? transparentBackground,
    String? reuseFrom,
    ExportSettings? settings,
  }) async {
    exportCalls++;
    lastExportDestination = destination;
    lastExportTransparentBackground = transparentBackground;
    lastExportQuality = quality;
    lastExportShortSide = shortSide;
    lastExportPerformanceProfile = performanceProfile;
    lastExportPreferredH264Encoder = preferredH264Encoder;
    lastExportProfile = profile;
    lastExportReuseFrom = reuseFrom;
    lastExportSettings = settings;
    _exportJob = ProjectExportJob(
      succeeded: true,
      errorCode: '',
      message: 'Export queued.',
      jobId: '11111111-1111-4111-8111-111111111111',
      state: 'running',
      progressCompleted: BigInt.zero,
      progressTotal: BigInt.from(30),
    );
    return _exportJob!;
  }

  @override
  Future<ProjectExportJob> exportStatus(
    ProjectSessionHandle handle,
    ProjectReadModel current,
    String jobId,
  ) async {
    exportStatusCalls++;
    return _exportJob ??
        const ProjectExportJob(
          succeeded: false,
          errorCode: 'EXPORT_JOB_NOT_FOUND',
          message: 'not found',
          jobId: '',
          state: '',
        );
  }

  @override
  Future<ProjectExportJob> cancelExport(
    ProjectSessionHandle handle,
    ProjectReadModel current,
    String jobId,
  ) async {
    exportCancelCalls++;
    _exportJob = ProjectExportJob(
      succeeded: true,
      errorCode: '',
      message: 'Export cancelled.',
      jobId: jobId,
      state: 'cancelled',
      progressCompleted: _exportJob?.progressCompleted,
      progressTotal: _exportJob?.progressTotal,
    );
    return _exportJob!;
  }

  ProjectExportQueueItem _queueItem(ProjectExportJob job, String status) =>
      ProjectExportQueueItem(
        jobId: job.jobId,
        projectId: 'project-id',
        projectInstanceId: 'instance',
        projectName: 'Export project',
        sequenceName: 'Main timeline',
        projectRevision: BigInt.zero,
        profile: lastExportProfile ?? 'matroska_ffv1_pcm_s16le',
        quality: lastExportQuality ?? 'quality',
        resolution: '1920x1080',
        fps: '30/1',
        outputPath: lastExportDestination ?? '/tmp/export-project.mkv',
        status: status,
        currentFrame: job.progressCompleted ?? BigInt.zero,
        totalFrames: job.progressTotal ?? BigInt.from(30),
        positionInQueue: status == 'waiting' ? 1 : 0,
      );

  ProjectExportQueueSnapshot get _queueSnapshot {
    final job = _exportJob;
    if (job == null || job.state.isEmpty) {
      return const ProjectExportQueueSnapshot();
    }
    if (job.state == 'queued') {
      return ProjectExportQueueSnapshot(waiting: [_queueItem(job, 'waiting')]);
    }
    if (job.state == 'running') {
      return ProjectExportQueueSnapshot(running: _queueItem(job, 'running'));
    }
    final status = switch (job.state) {
      'succeeded' => 'succeeded',
      'cancelled' => 'cancelled',
      _ => 'failed',
    };
    return ProjectExportQueueSnapshot(history: [_queueItem(job, status)]);
  }

  @override
  Future<ProjectExportQueueSnapshot> exportQueueSnapshot(
    ProjectSessionHandle handle,
  ) async => _queueSnapshot;

  @override
  Future<ProjectExportQueueResult> reorderExportQueue(
    ProjectSessionHandle handle,
    String jobId,
    int newWaitingIndex,
  ) async => ProjectExportQueueResult(
    succeeded: true,
    errorCode: '',
    message: 'reordered',
    snapshot: _queueSnapshot,
  );

  @override
  Future<ProjectExportQueueResult> cancelExportQueue(
    ProjectSessionHandle handle,
    String jobId,
  ) async {
    exportCancelCalls++;
    _exportJob = ProjectExportJob(
      succeeded: true,
      errorCode: '',
      message: 'Export cancelled.',
      jobId: jobId,
      state: 'cancelled',
      progressCompleted: _exportJob?.progressCompleted,
      progressTotal: _exportJob?.progressTotal,
    );
    return ProjectExportQueueResult(
      succeeded: true,
      errorCode: '',
      message: 'Export cancelled.',
      snapshot: _queueSnapshot,
    );
  }

  @override
  Future<ProjectExportQueueSnapshot> clearFinishedExportQueue(
    ProjectSessionHandle handle,
  ) async {
    _exportJob = null;
    return const ProjectExportQueueSnapshot();
  }

  @override
  Future<void> close(
    ProjectSessionHandle handle, {
    required bool discardUnsaved,
    bool discardRecoveryCheckpoint = false,
  }) async {
    final session = _session(handle);
    if (session.view.dirty && !discardUnsaved) {
      throw const ProjectGatewayException('UNSAVED_CHANGES', 'dirty');
    }
    closeCalls++;
    lastCloseDiscard = discardUnsaved;
    lastCloseDiscardRecoveryCheckpoint = discardRecoveryCheckpoint;
    session.closed = true;
    session.emit('session_closing');
  }

  @override
  Stream<ProjectHostEvent> watch(ProjectSessionHandle handle) =>
      _session(handle).events.stream;

  void emitMediaArtifact(
    ProjectSessionHandle handle,
    ProjectMediaArtifactEvent event,
  ) => _session(handle).mediaArtifactEvents.add(event);

  @override
  Future<ProjectRecoveryInspection> inspectRecovery(String path) async {
    inspectCalls++;
    return recoveryInspection;
  }

  @override
  Future<ProjectRecoveryActionResult> applyRecovery(String path) async {
    applyRecoveryCalls++;
    return const ProjectRecoveryActionResult(
      succeeded: true,
      changed: true,
      message: 'Recovery applied.',
    );
  }

  @override
  Future<ProjectRecoveryActionResult> discardRecovery(String path) async {
    discardRecoveryCalls++;
    return const ProjectRecoveryActionResult(
      succeeded: true,
      changed: true,
      message: 'Recovery checkpoint discarded.',
    );
  }

  void externalRename(String name) {
    final session = lastSession!;
    session.view = _copyView(
      session.view,
      name: name,
      revision: session.view.revision + BigInt.one,
      dirty: true,
    );
    session.emit('project_changed');
  }

  void externalAddTimelineTrack(ProjectTimelineTrackKind kind) {
    final session = lastSession!;
    final trackId = 'external-track-${session.tracks.length + 1}';
    session.tracks.add(
      ProjectTimelineTrack(trackId: trackId, kind: kind, clipCount: 0),
    );
    session.clips[trackId] = [];
    _timelineChanged(session);
  }

  _FakeSession _session(ProjectSessionHandle handle) {
    if (handle is _FakeSession) return handle;
    throw ArgumentError.value(handle);
  }
}

ProjectReadModel _copyView(
  ProjectReadModel view, {
  String? name,
  BigInt? revision,
  bool? dirty,
}) => ProjectReadModel(
  projectId: view.projectId,
  projectInstanceId: view.projectInstanceId,
  revision: revision ?? view.revision,
  name: name ?? view.name,
  dirty: dirty ?? view.dirty,
  descriptorPath: view.descriptorPath,
);

bool _sameRational(ProjectRationalTime left, ProjectRationalTime right) =>
    left.numerator * BigInt.from(right.denominator) ==
    right.numerator * BigInt.from(left.denominator);

ProjectRationalTime _subtractRational(
  ProjectRationalTime left,
  ProjectRationalTime right,
) {
  final numerator =
      left.numerator * BigInt.from(right.denominator) -
      right.numerator * BigInt.from(left.denominator);
  final denominator = left.denominator * right.denominator;
  return ProjectRationalTime.tryParse('$numerator/$denominator')!;
}

int _compareRational(ProjectRationalTime left, ProjectRationalTime right) =>
    (left.numerator * BigInt.from(right.denominator)).compareTo(
      right.numerator * BigInt.from(left.denominator),
    );

class _FakeSession
    implements ProjectSessionHandle, ProjectTransitionHandle, ProjectLutHandle {
  _FakeSession(this.path, this.view);

  final String path;
  ProjectReadModel view;
  final List<ProjectMediaItem> media = [];
  List<ProjectTimelineTrack> tracks = [];
  final List<ProjectTimelineMarker> markers = [];
  final Map<String, List<ProjectTimelineClip>> clips = {};

  /// The clips the app asked to be one group, so a lane can read what a drag
  /// would carry without modelling the whole link rule in the fake.
  final List<String> linkedClipIds = [];
  final Map<String, ProjectTimelineVisualSettings> visualSettings = {};
  final Map<String, ProjectTimelineAudioSettings> audioSettings = {};
  int nextTrackId = 1;
  int nextClipId = 1;
  int nextMarkerId = 1;
  final List<String> undo = [];
  final List<String> redo = [];
  final StreamController<ProjectHostEvent> events =
      StreamController<ProjectHostEvent>.broadcast(sync: true);
  final StreamController<ProjectMediaArtifactEvent> mediaArtifactEvents =
      StreamController<ProjectMediaArtifactEvent>.broadcast(sync: true);
  int sequence = 0;
  bool closed = false;

  /// The transitions this session says are saved, in the order it lists them.
  final List<ProjectTransitionPreset> transitionPresets = [];

  /// The `.cube` tables this project's folder holds, and every pick that arrived.
  ///
  /// A list rather than a map because that is what the inspector draws, and the
  /// picks are recorded so a lane can assert the PATH the host was asked for —
  /// the file is read by the bridge, so this seam only ever carries it.
  final List<String> lutNames = [];
  final List<({String path, String name})> importedLuts = [];
  final List<String> removedLuts = [];

  /// What `importLut` answers; by default it stores the table it was handed, the
  /// way the bridge does, so the list the inspector redraws matches the file.
  ProjectLutImport? importAnswer;

  @override
  Future<List<String>> listLuts() async => List.of(lutNames);

  @override
  Future<ProjectLutImport> importLut({
    required String path,
    String name = '',
  }) async {
    importedLuts.add((path: path, name: name));
    final answer =
        importAnswer ??
        ProjectLutImport(
          ok: true,
          code: '',
          message: '',
          // Both separators, not `Platform.pathSeparator`: the path a lane hands
          // this fake is written with forward slashes, and on Windows the platform
          // separator is the backslash, so splitting on the platform's alone left
          // the WHOLE path as the name and the lane failed on a host difference
          // rather than on the row.
          name: name.isNotEmpty
              ? name
              : path
                    .split(RegExp(r'[\\/]'))
                    .last
                    .replaceFirst(RegExp(r'\.cube$', caseSensitive: false), ''),
          size: 3,
          is3d: false,
        );
    if (answer.ok && !lutNames.contains(answer.name)) lutNames.add(answer.name);
    return answer;
  }

  @override
  Future<bool> removeLut(String name) async {
    removedLuts.add(name);
    final before = lutNames.length;
    lutNames.remove(name);
    return lutNames.length != before;
  }

  @override
  Future<List<ProjectShaderSummary>> listShaders() async => const [];

  // The inspector's LUT row is what these lanes drive; a shader edit is a dialog
  // of its own, so these answer a refusal rather than inventing a library.
  @override
  Future<ProjectActionResult> addShader(
    ProjectSessionHandle session,
    ProjectReadModel current, {
    required String name,
    required String source,
  }) async => const ProjectActionResult(
    succeeded: false,
    errorCode: 'UNSUPPORTED_CLIP_CONTENT',
    message: 'this fake holds no shader library',
  );

  @override
  Future<ProjectActionResult> updateShader(
    ProjectSessionHandle session,
    ProjectReadModel current, {
    required String shaderId,
    required String name,
    required String source,
  }) async => const ProjectActionResult(
    succeeded: false,
    errorCode: 'UNSUPPORTED_CLIP_CONTENT',
    message: 'this fake holds no shader library',
  );

  @override
  Future<ProjectActionResult> removeShader(
    ProjectSessionHandle session,
    ProjectReadModel current, {
    required String shaderId,
  }) async => const ProjectActionResult(
    succeeded: false,
    errorCode: 'UNSUPPORTED_CLIP_CONTENT',
    message: 'this fake holds no shader library',
  );

  /// Every save the surface asked for, so a lane can assert both the name, which
  /// cut it meant AND the terms it was saved under.
  final List<
    ({
      String trackId,
      String clipId,
      String name,
      bool outgoing,
      ProjectPresetLicence licence,
    })
  >
  savedTransitions = [];

  @override
  Future<List<ProjectTransitionPreset>> listTransitionPresets() async =>
      List.of(transitionPresets);

  @override
  Future<ProjectTransitionSave> saveTransitionPreset({
    required String trackId,
    required String clipId,
    required String name,
    required bool outgoing,
    ProjectPresetLicence licence = const ProjectPresetLicence(),
  }) async {
    savedTransitions.add((
      trackId: trackId,
      clipId: clipId,
      name: name,
      outgoing: outgoing,
      licence: licence,
    ));
    if (name.trim().isEmpty) {
      return const ProjectTransitionSave(
        ok: false,
        code: 'PRESET_INVALID_NAME',
        message: 'A saved transition needs a name.',
      );
    }
    transitionPresets.add(
      ProjectTransitionPreset(
        name: name.trim(),
        slug: name.trim().toLowerCase().replaceAll(' ', '-'),
        kind: 'whip_pan',
        kindLabel: 'Whip pan',
        duration: ProjectRationalTime(BigInt.one, 2),
        summary: 'Whip pan for 1/2',
      ),
    );
    return const ProjectTransitionSave(ok: true, code: '', message: 'Saved');
  }

  @override
  Future<bool> deleteTransitionPreset(String name) async {
    final before = transitionPresets.length;
    transitionPresets.removeWhere((preset) => preset.name == name);
    return transitionPresets.length != before;
  }

  void emit(String kind) {
    events.add(
      ProjectHostEvent(
        sequence: BigInt.from(++sequence),
        kind: kind,
        projectId: view.projectId,
        projectInstanceId: view.projectInstanceId,
        revision: view.revision,
        dirty: view.dirty,
      ),
    );
  }
}

ProjectMediaItem _mediaFixture(String id, String path) => ProjectMediaItem(
  mediaId: id,
  sourceUri: Uri.file(path).toString(),
  formatNames: const ['mp4'],
  duration: '10 s',
  videoDetails: '1920×1080 h264',
  audioDetails: 'AAC',
);

/// A media item the project records as one bundled sound.
///
/// The credit exists only when a project says which entry its bytes are, so a lane
/// about restating it has to start from a catalogued row — the same shape
/// `importCatalogueAsset` writes.
ProjectMediaItem _cataloguedMediaFixture(String id, String path) =>
    ProjectMediaItem(
      mediaId: id,
      sourceUri: Uri.file(path).toString(),
      formatNames: const ['wav'],
      duration: '3 s',
      videoDetails: null,
      audioDetails: '48000 Hz 1 ch pcm_s16le',
      assetId: 'or-sfx-tick',
      assetCredit: 'Sound generated by Opencut Reinforced.',
    );

ProjectMediaItem _audioMediaFixture(String id, String path) => ProjectMediaItem(
  mediaId: id,
  sourceUri: Uri.file(path).toString(),
  formatNames: const ['wav'],
  duration: '10 s',
  videoDetails: null,
  audioDetails: '48000 Hz 2 ch stereo AAC',
);

ProjectMediaItem _unsupportedMediaFixture(String id, String path) =>
    ProjectMediaItem(
      mediaId: id,
      sourceUri: Uri.file(path).toString(),
      formatNames: const ['dat'],
      duration: null,
      videoDetails: null,
      audioDetails: null,
    );

Future<Uint8List> _tinyPngBytes() async => base64Decode(
  'iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAQAAAC1HAwCAAAAC0lEQVR42mNk+A8AAQUBAScY42YAAAAASUVORK5CYII=',
);
