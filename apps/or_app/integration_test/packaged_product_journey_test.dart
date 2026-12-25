import 'dart:io';
import 'dart:ui' show Size;

import 'package:flutter/foundation.dart' show ValueKey, debugPrint;
import 'package:flutter/gestures.dart' show kSecondaryButton;
import 'package:flutter/material.dart'
    show
        AlertDialog,
        ButtonStyleButton,
        IconButton,
        PopupMenuItem,
        PopupMenuButton,
        Scrollable,
        ScrollableState,
        SnackBar,
        Text,
        Tooltip,
        VoidCallback,
        Widget;
import 'package:flutter_test/flutter_test.dart';
import 'package:integration_test/integration_test.dart';
import 'package:or_app/main.dart';
import 'package:or_app/project/export_profile.dart';
import 'package:or_app/project/project_file_picker.dart';
import 'package:or_app/project/rust_project_gateway.dart';
import 'package:or_app/rust_core_gateway.dart';
import 'package:or_app_bridge/or_app_bridge.dart' show RustLib;

void main() {
  IntegrationTestWidgetsFlutterBinding.ensureInitialized();

  setUpAll(RustLib.init);

  testWidgets('packaged desktop product journey', (tester) async {
    final phase = Platform.environment['OR_PACKAGED_JOURNEY_PHASE'];
    const forbiddenEnvironment = [
      'OR_FFMPEG_PATH',
      'LD_LIBRARY_PATH',
      'DYLD_LIBRARY_PATH',
      'DYLD_FALLBACK_LIBRARY_PATH',
      'DYLD_FRAMEWORK_PATH',
      'DYLD_ROOT_PATH',
      'DYLD_INSERT_LIBRARIES',
      'FFMPEG_DIR',
      'FFMPEG_INSTALL_PREFIX',
      'PKG_CONFIG_PATH',
    ];
    for (final name in forbiddenEnvironment) {
      expect(Platform.environment.containsKey(name), isFalse, reason: name);
    }
    expect(
      Platform.environment.containsKey('OR_FFPROBE_PATH'),
      phase == 'missing-probe',
    );

    final projectPath = _requiredEnvironment('OR_PACKAGED_JOURNEY_PROJECT');
    final mediaPath = _requiredEnvironment('OR_PACKAGED_JOURNEY_MEDIA');
    final unsupportedMediaPath = _requiredEnvironment(
      'OR_PACKAGED_JOURNEY_UNSUPPORTED_MEDIA',
    );
    final missingMediaPath = _requiredEnvironment(
      'OR_PACKAGED_JOURNEY_MISSING_MEDIA',
    );
    final replacementMediaPath = _requiredEnvironment(
      'OR_PACKAGED_JOURNEY_REPLACEMENT_MEDIA',
    );
    final badProjectPath = _requiredEnvironment(
      'OR_PACKAGED_JOURNEY_BAD_PROJECT',
    );
    final exportPath = _requiredEnvironment('OR_PACKAGED_JOURNEY_EXPORT');
    final picker = _JourneyPicker(
      projectPath: projectPath,
      mediaPaths: [mediaPath, unsupportedMediaPath, missingMediaPath],
      replacementMediaPath: replacementMediaPath,
      exportPath: exportPath,
      badProjectPath: badProjectPath,
    );
    const gateway = RustProjectGateway();

    tester.view.physicalSize = const Size(1440, 900);
    addTearDown(tester.view.resetPhysicalSize);
    await tester.pumpWidget(
      OrApp(
        gateway: const RustCoreGateway(),
        projectGateway: gateway,
        projectFilePicker: picker,
      ),
    );

    switch (phase) {
      case 'create':
        await _createAndEdit(tester, picker);
        break;
      case 'reopen':
        await _reopenAndExport(tester, picker);
        break;
      case 'missing-source':
        await _preserveProjectAcrossMissingSource(tester, picker);
        break;
      case 'missing-probe':
        await _preserveProjectAcrossMissingProbe(tester, picker);
        break;
      default:
        fail('Unknown OR_PACKAGED_JOURNEY_PHASE: $phase');
    }
    expect(tester.takeException(), isNull);
  });
}

Future<void> _createAndEdit(WidgetTester tester, _JourneyPicker picker) async {
  await tester.tap(find.byKey(const ValueKey('home-new-project')));
  await tester.pumpAndSettle();
  await tester.enterText(
    find.byKey(const ValueKey('new-project-name')),
    'Packaged Journey',
  );
  await tester.tap(find.byKey(const ValueKey('confirm-new-project')));
  await _pumpUntil(
    tester,
    () => find.text('No timeline tracks').evaluate().isNotEmpty,
    'new project workspace',
  );

  // The editor renders its panels while the project action that opened them is
  // still finishing, and every shell action is disabled until it does. Tapping
  // the import control inside that window dispatched nothing, which is what made
  // the packaged import look like a codec hang.
  final importButton = find.byKey(const ValueKey('media-import'));
  await _waitForImportButton(tester, importButton);
  await tester.tap(importButton);
  await tester.pump();
  // A refusal (busy project action, unreadable source) shows a snackbar for a
  // few seconds; the ten-second progress tick would miss it entirely, so every
  // attempt records the last message the app showed.
  String? seenSnackBar;
  await _pumpUntil(
    tester,
    () => find.text('big-buck-bunny.mp4').evaluate().isNotEmpty,
    'packaged 1080p H.264/AAC MP4 import',
    eachAttempt: () {
      seenSnackBar = _visibleSnackBarMessage(tester) ?? seenSnackBar;
    },
    diagnostic: () => _importDiagnostic(tester, seenSnackBar),
  );
  final mediaId = _singleKeySuffix(tester, 'media-preview-');
  await _pumpUntil(
    tester,
    () => find
        .byKey(ValueKey('media-preview-image-$mediaId'))
        .evaluate()
        .isNotEmpty,
    'packaged thumbnail generation',
    attempts: 1800,
  );

  picker.nextMediaPath = picker.mediaPaths[1];
  await tester.tap(find.byKey(const ValueKey('media-import')));
  await _pumpUntil(
    tester,
    () => find
        .textContaining('the media container is not in the import matrix')
        .evaluate()
        .isNotEmpty,
    'unsupported media feedback',
  );
  expect(find.text('unsupported.mp4'), findsNothing);

  await _createFromTimelineMenu(tester, 'Add video track');
  await _pumpUntil(
    tester,
    () => find.text('No timeline tracks').evaluate().isEmpty,
    'video track creation',
  );
  final addMediaToTimeline = find.byKey(
    ValueKey('media-add-timeline-$mediaId'),
  );
  await _waitForMediaAddToTimelineButton(tester, addMediaToTimeline);
  await tester.tap(addMediaToTimeline);
  await tester.pumpAndSettle();
  await tester.tap(find.byKey(const ValueKey('timeline-confirm-insert')));
  await _pumpUntil(
    tester,
    () => _hasKeyPrefix(tester, 'timeline-clip-'),
    'media insertion into the timeline',
  );

  final mediaClipIds = _timelineClipIds(tester);
  final existingTrackIds = _keySuffixes(tester, 'timeline-track-lock-');
  await _createFromTimelineMenu(tester, 'Add text track');
  await _pumpUntil(
    tester,
    () =>
        _keySuffixes(tester, 'timeline-track-lock-').length >
        existingTrackIds.length,
    'text track creation',
  );
  await _createFromTimelineMenu(tester, 'Add title');
  await _pumpUntil(
    tester,
    () => find
        .byKey(const ValueKey('timeline-text-content'))
        .evaluate()
        .isNotEmpty,
    'title editor',
  );
  await tester.enterText(
    find.byKey(const ValueKey('timeline-text-content')),
    'Opening scene',
  );
  await tester.enterText(
    find.byKey(const ValueKey('timeline-text-duration')),
    '5/1',
  );
  final saveTitle = find.byKey(const ValueKey('timeline-save-text'));
  expect(_controlIsEnabled(tester, saveTitle), isTrue);
  await tester.tap(saveTitle);
  await _pumpUntil(
    tester,
    () =>
        find.byKey(const ValueKey('timeline-text-content')).evaluate().isEmpty,
    'title editor submission',
  );
  final priorFeedback = _visibleSnackBarMessage(tester);
  await _pumpUntil(
    tester,
    () =>
        _timelineClipIds(tester).length == mediaClipIds.length + 1 ||
        _hasNewSnackBarMessage(tester, priorFeedback),
    'insert title over the imported video',
  );
  expect(
    _timelineClipCount(tester),
    mediaClipIds.length + 1,
    reason: 'Title insertion feedback: ${_visibleSnackBarMessage(tester)}',
  );

  final titleClipIds = _timelineClipIds(tester)..removeAll(mediaClipIds);
  expect(titleClipIds, hasLength(1));
  final titleClipId = titleClipIds.single;
  await _openTitleEditor(tester, titleClipId);
  await tester.enterText(
    find.byKey(const ValueKey('timeline-text-content')),
    'A real opening title',
  );
  await tester.tap(find.byKey(const ValueKey('timeline-save-text')));
  await _pumpUntil(
    tester,
    () => find.text('Text: A real opening title').evaluate().isNotEmpty,
    'revise title text before export',
  );

  await _pumpUntil(
    tester,
    () => tester
        .widget<PopupMenuButton<dynamic>>(
          find.byKey(const ValueKey('preview-frame-rate')),
        )
        .enabled,
    'preview frame-rate control readiness',
  );
  await tester.tap(find.byKey(const ValueKey('preview-frame-rate')));
  await _pumpUntil(
    tester,
    () => find.text('24 fps').hitTestable().evaluate().isNotEmpty,
    '24 fps menu option readiness',
  );
  await tester.tap(find.text('24 fps').hitTestable());
  await _pumpUntil(
    tester,
    () => _controlIsEnabled(tester, find.byKey(const ValueKey('preview-play'))),
    'sequence frame rate configuration',
  );
  await _seekWithinTheProject(tester);

  await tester.tap(find.byKey(const ValueKey('workspace-rename')));
  await tester.pumpAndSettle();
  await tester.enterText(
    find.byKey(const ValueKey('rename-project-name')),
    'Packaged Journey Edited',
  );
  await tester.tap(find.byKey(const ValueKey('confirm-rename-project')));
  await _pumpUntil(
    tester,
    () => find.text('Packaged Journey Edited').evaluate().isNotEmpty,
    'project edit',
  );

  final saveButton = find.byKey(const ValueKey('workspace-save'));
  await tester.ensureVisible(saveButton);
  await _pumpUntil(
    tester,
    () =>
        _controlIsEnabled(tester, saveButton) &&
        saveButton.hitTestable().evaluate().isNotEmpty,
    'project save control readiness',
  );
  await tester.tap(saveButton);
  // A save that never settles is either a refused write or a control that never reported
  // success, and the wait said neither. `_saveDiagnostic` already existed for exactly this
  // and was not being passed.
  await _pumpUntil(
    tester,
    () => _projectSaved(tester, saveButton),
    'project save',
    diagnostic: () => _saveDiagnostic(tester, saveButton),
  );
  await tester.tap(find.byKey(const ValueKey('workspace-close')));
  await _pumpUntil(
    tester,
    () => find.byKey(const ValueKey('home-open-project')).evaluate().isNotEmpty,
    'project close before application exit',
  );
  final recentProject = find.byKey(
    ValueKey('recent-project-${picker.projectPath}'),
  );
  await _pumpUntil(
    tester,
    () => recentProject.evaluate().isNotEmpty,
    'saved project in recent history',
  );
  await _openRecentProject(tester, recentProject);
  await _pumpUntil(
    tester,
    () =>
        find.text('Packaged Journey Edited').evaluate().isNotEmpty &&
        find.text('big-buck-bunny.mp4').evaluate().isNotEmpty,
    'same-process recent project reopen',
  );
  final closeButton = find.byKey(const ValueKey('workspace-close'));
  await tester.ensureVisible(closeButton);
  await _pumpUntil(
    tester,
    () => _enabledAndHitTestableTextButton(tester, closeButton),
    'project close control readiness after recent project reopen',
    diagnostic: () => _projectCloseDiagnostic(tester, closeButton),
  );
  await tester.tap(closeButton);
  await _pumpUntil(
    tester,
    () => find.byKey(const ValueKey('home-open-project')).evaluate().isNotEmpty,
    'project close after recent project reopen',
    diagnostic: () => _projectCloseDiagnostic(tester, closeButton),
  );
}

Future<void> _reopenAndExport(
  WidgetTester tester,
  _JourneyPicker picker,
) async {
  final recentProject = find.byKey(
    ValueKey('recent-project-${picker.projectPath}'),
  );
  // THE APP RESTORES ITS TABS. `fd3dc2df` gave the tab row a session model so the row
  // survives the window closing, and a restart therefore reopens the project the window
  // had open instead of showing the start screen — which is what the shell is FOR.
  //
  // This wait used to require a recent-project ROW, which only the start screen has, and
  // it timed out on three platforms while the app sat on a perfectly good editor showing
  // `Packaged Journey Edited` with `workspace_*6 timeline-clip-*4`. The diagnostic added
  // to prove that is worth keeping: it is what turned "timed out" into a screen name.
  await _pumpUntil(
    tester,
    () =>
        recentProject.evaluate().isNotEmpty ||
        _keyPrefixCount(tester, 'workspace-') > 0,
    'the start screen or the restored workspace after a restart',
    diagnostic: () =>
        'home_${_keyPrefixCount(tester, 'home-')} '
        'recent_${_keyPrefixCount(tester, 'recent-project-')} '
        'workspace_${_keyPrefixCount(tester, 'workspace-')} '
        'timeline_${_keyPrefixCount(tester, 'timeline-clip-')} '
        'project_file=${File(picker.projectPath).existsSync()} '
        'texts=${_visibleTexts(tester)}',
  );
  // Only the start screen has a row to open; a restored workspace is already open.
  if (recentProject.evaluate().isNotEmpty) {
    await _openRecentProject(tester, recentProject);
  }
  await _pumpUntil(
    tester,
    () =>
        find.text('Packaged Journey Edited').evaluate().isNotEmpty &&
        find.text('big-buck-bunny.mp4').evaluate().isNotEmpty &&
        find.text('Text: A real opening title').evaluate().isNotEmpty &&
        _hasKeyPrefix(tester, 'timeline-clip-'),
    'saved project reopen with media and timeline',
    attempts: 900,
  );
  // Capture the source item identity before adding the exported file to the
  // media library, which gives the project a second media-actions key.
  final mediaId = _singleKeySuffix(tester, 'media-actions-');
  final timelineClipCountBeforeImport = _timelineClipCount(tester);

  await _seekWithinTheProject(tester);

  await tester.tap(find.byKey(const ValueKey('export-project')));
  await _pumpUntil(
    tester,
    () => find.text('Export video').evaluate().isNotEmpty,
    'export profile selection',
  );
  // ASK FOR WEBM, because the destination this journey exports to ends in `.webm`.
  //
  // The dialog starts on the PLATFORM DEFAULT, and the engine refuses a named profile whose
  // extension contradicts the destination -- a correct refusal, since a correct container
  // behind the wrong file name reads as corrupt to every program that opens by extension.
  // On the Linux lane the default happened to agree with the extension and the journey
  // passed; where H.264 is unavailable the default is WebM and it passed; a runner whose
  // default is MP4 with a `.webm` destination got
  // `INVALID_EXPORT_PROFILE` and waited ten minutes for a render that was refused at once.
  //
  // Picking the intent EXPLICITLY is what a person does when the default is not what they
  // want, and it makes the journey independent of which encoder the runner has.
  final smaller = find.byKey(const ValueKey('export-intent-smaller'));
  if (smaller.evaluate().isNotEmpty) {
    await tester.tap(smaller);
    await tester.pumpAndSettle();
  }
  final exportTimer = Stopwatch()..start();
  await tester.tap(find.text('Continue'));
  // 720 frames of 1080p VP9 encode in ~95 s on the Linux lane and in over
  // three minutes on a two-core Windows runner, so the bound has to cover the
  // slowest host we ship while still failing an export that stops advancing.
  //
  // The LIGHT journey exports 48 frames of 320x180 and finishes in seconds, but it keeps
  // the same bound: the wait measures "has it stopped advancing", not "how fast is this
  // machine", and a shorter bound on a shared runner would turn a slow machine into a
  // failure. The cost of a generous bound is only paid when something is actually wrong.
  await _pumpUntil(
    tester,
    () => find.text('Export complete').evaluate().isNotEmpty,
    'export to the existing destination',
    attempts: 6000,
    diagnostic: () => 'status="${_exportStatusText(tester)}"',
  );
  exportTimer.stop();
  expect(File(picker.exportPath).lengthSync(), greaterThan(0));
  debugPrint(
    'OR_PACKAGED_EXPORT_METRICS profile=webm_vp9_opus '
    'elapsed_ms=${exportTimer.elapsedMilliseconds} '
    'bytes=${File(picker.exportPath).lengthSync()}',
  );

  final importButton = find.byKey(const ValueKey('media-import'));
  picker.nextMediaPath = picker.exportPath;
  await _waitForImportButton(tester, importButton);
  await tester.tap(importButton);
  await _pumpUntil(
    tester,
    () => find.text('existing-export.webm').evaluate().isNotEmpty,
    'reimport packaged WebM export into the same project',
  );
  final importedMediaIds = _keySuffixes(tester, 'media-actions-')
    ..remove(mediaId);
  expect(importedMediaIds, hasLength(1));
  final importedMediaId = importedMediaIds.single;
  final addExportToTimeline = find.byKey(
    ValueKey('media-add-timeline-$importedMediaId'),
  );
  await _waitForMediaAddToTimelineButton(tester, addExportToTimeline);
  await tester.tap(addExportToTimeline);
  await tester.pumpAndSettle();
  await _pumpUntil(
    tester,
    () => find
        .byKey(const ValueKey('timeline-insert-start'))
        .evaluate()
        .isNotEmpty,
    'insert exported clip controls',
  );
  // Same-track overlap is rejected; place the reimport after the source clip.
  await tester.enterText(
    find.byKey(const ValueKey('timeline-insert-start')),
    _requiredEnvironment('OR_PACKAGED_JOURNEY_REIMPORT_START'),
  );
  await tester.tap(find.byKey(const ValueKey('timeline-confirm-insert')));
  await _pumpUntil(
    tester,
    () => _timelineClipCount(tester) == timelineClipCountBeforeImport + 1,
    'insert reimported WebM export into the timeline',
  );

  await tester.tap(find.byKey(ValueKey('media-actions-$mediaId')));
  await tester.pumpAndSettle();
  picker.nextMediaPath = picker.replacementMediaPath;
  await tester.tap(find.byKey(ValueKey('media-relink-$mediaId')));
  await _pumpUntil(
    tester,
    () =>
        find.text('relinked-bunny.mp4').evaluate().isNotEmpty &&
        find.byKey(ValueKey('media-actions-$mediaId')).evaluate().isNotEmpty &&
        _hasKeyPrefix(tester, 'timeline-clip-'),
    'relink source while preserving its MediaId',
  );
  expect(_hasKeyPrefix(tester, 'timeline-clip-'), isTrue);
  final saveButton = find.byKey(const ValueKey('workspace-save'));
  await tester.ensureVisible(saveButton);
  await _pumpUntil(
    tester,
    () =>
        _controlIsEnabled(tester, saveButton) &&
        saveButton.hitTestable().evaluate().isNotEmpty,
    'relinked project save control readiness',
  );
  await tester.tap(saveButton);
  await _pumpUntil(
    tester,
    () => _projectSaved(tester, saveButton),
    'save relinked media source',
    diagnostic: () => _saveDiagnostic(tester, saveButton),
  );
}

/// The workspace reports a clean project through the save control, not through
/// the status text: the text is suppressed whenever the bar carries a transient
/// status such as an export receipt, and it is absent in the compact layout. The
/// control's tooltip and disabled state say "saved" in every layout.
bool _projectSaved(WidgetTester tester, Finder saveButton) =>
    find.byTooltip('Saved').evaluate().isNotEmpty &&
    !_controlIsEnabled(tester, saveButton);

/// What the workspace showed when a save did not settle, so a timeout can be
/// read as either a refused write or a control that never reported success.
String _saveDiagnostic(WidgetTester tester, Finder saveButton) {
  final labels = find
      .byType(Text)
      .evaluate()
      .map((element) => (element.widget as Text).data)
      .whereType<String>()
      .where((text) => text == 'Saved' || text == 'Unsaved')
      .toList();
  final snack = find.byType(SnackBar);
  final message = snack.evaluate().isEmpty
      ? '<none>'
      : find
            .descendant(of: snack.first, matching: find.byType(Text))
            .evaluate()
            .map((element) => (element.widget as Text).data)
            .whereType<String>()
            .join(' | ');
  return 'save_state=${labels.isEmpty ? '<none>' : labels.join(',')} '
      'saved_tooltip=${find.byTooltip('Saved').evaluate().isNotEmpty} '
      'enabled=${_controlIsEnabled(tester, saveButton)} '
      'snackbar="${message.isEmpty ? '<empty>' : message}"';
}

Future<void> _preserveProjectAcrossMissingSource(
  WidgetTester tester,
  _JourneyPicker picker,
) async {
  await tester.tap(find.byKey(const ValueKey('home-open-project')));
  await _pumpUntil(
    tester,
    () =>
        find.text('Packaged Journey Edited').evaluate().isNotEmpty &&
        find.text('relinked-bunny.mp4').evaluate().isNotEmpty,
    'project reopen before failure checks',
  );

  final importButton = find.byKey(const ValueKey('media-import'));
  picker.nextMediaPath = picker.mediaPaths[2];
  await _waitForImportButton(tester, importButton);
  await tester.tap(importButton);
  await _pumpUntil(
    tester,
    () => find
        .text(
          'Imported 0 of 1 selected files. 1 could not be imported. '
          'The selected media file could not be found. Check that the source still exists.',
        )
        .evaluate()
        .isNotEmpty,
    'unavailable external media feedback',
  );
  expect(find.text('relinked-bunny.mp4'), findsWidgets);
}

Future<void> _preserveProjectAcrossMissingProbe(
  WidgetTester tester,
  _JourneyPicker picker,
) async {
  await tester.tap(find.byKey(const ValueKey('home-open-project')));
  await _pumpUntil(
    tester,
    () =>
        find.text('Packaged Journey Edited').evaluate().isNotEmpty &&
        find.text('relinked-bunny.mp4').evaluate().isNotEmpty,
    'project reopen before missing-probe check',
  );

  final importButton = find.byKey(const ValueKey('media-import'));
  // This phase runs with the packaged inspector removed, so the bridge falls
  // back to the libavformat it links. The runner requires the saved project to
  // stay byte-identical here, so the phase feeds a file neither backend can
  // classify: the app must refuse it with a clear message and leave the project
  // untouched instead of importing a broken item. The dedicated
  // "packaged media inspector could not start" copy stays covered by the shell
  // widget test, because this process always has a linked decoder to fall back
  // to.
  final itemsBefore = _keySuffixes(tester, 'media-preview-').length;
  final unprobeable = File(
    '${Directory.systemTemp.path}/or-journey-unprobeable-'
    '${DateTime.now().microsecondsSinceEpoch}.mp4',
  );
  await unprobeable.writeAsBytes(List<int>.filled(4096, 0x41));
  addTearDown(() {
    if (unprobeable.existsSync()) unprobeable.deleteSync();
  });
  picker.nextMediaPath = unprobeable.path;
  await _waitForImportButton(tester, importButton);
  await tester.tap(importButton);
  await _pumpUntil(
    tester,
    () => find
        .textContaining('the media container is not in the import matrix')
        .evaluate()
        .isNotEmpty,
    'missing packaged probe feedback',
    diagnostic: () =>
        'unprobeable=${unprobeable.path} '
        'exists=${unprobeable.existsSync()} '
        '${_importDiagnostic(tester, _visibleSnackBarMessage(tester))}',
  );
  expect(
    _keySuffixes(tester, 'media-preview-').length,
    itemsBefore,
    reason: 'a file neither backend can classify must not join the library',
  );

  expect(find.text('relinked-bunny.mp4'), findsWidgets);

  picker.nextExportPath = _requiredEnvironment(
    'OR_PACKAGED_JOURNEY_FAILED_EXPORT',
  );
  await tester.tap(find.byKey(const ValueKey('export-project')));
  await _pumpUntil(
    tester,
    () => find.text('Export video').evaluate().isNotEmpty,
    'failed export profile selection',
  );
  // The same platform-default problem as the first export: this phase's destination ends in
  // `.webm`, and the dialog's default is MP4 wherever H.264 is available.
  final failedSmaller = find.byKey(const ValueKey('export-intent-smaller'));
  if (failedSmaller.evaluate().isNotEmpty) {
    await tester.tap(failedSmaller);
    await tester.pumpAndSettle();
  }
  await tester.tap(find.text('Continue'));
  // The app renders the CODE's sentence, not the engine's message: `EXPORT_DESTINATION_NOT_WRITABLE`
  // draws "That folder cannot be written to. Choose one inside your home folder, such as
  // Videos." The lane looked for the engine's own words ("Export destination is a folder"),
  // which is the text a person has not been shown since the sentence tables landed — so it
  // waited for a string that could never appear while a perfectly correct refusal was on
  // screen. This is the third lane in this journey to have outlived a message it asserts on.
  final folderRefusal = 'That folder cannot be written to';
  await _pumpUntil(
    tester,
    () =>
        find.textContaining(folderRefusal).evaluate().isNotEmpty ||
        find.textContaining('cannot be replaced').evaluate().isNotEmpty,
    'failed replacement feedback',
    attempts: 1800,
    diagnostic: () => 'status="${_exportStatusText(tester)}"',
  );

  await _pumpUntil(
    tester,
    () => find.byType(SnackBar).evaluate().isEmpty,
    'transient failure feedback dismissal',
  );
  await tester.tap(find.byKey(const ValueKey('or-brand-home')));
  await tester.pumpAndSettle();
  picker.openPath = picker.badProjectPath;
  await tester.tap(find.byKey(const ValueKey('home-open-project')));
  await _pumpUntil(
    tester,
    () => find.byType(SnackBar).evaluate().isNotEmpty,
    'failed project reopen feedback',
  );
  expect(File(picker.projectPath).existsSync(), isTrue);
  expect(File(picker.projectPath).lengthSync(), greaterThan(0));
}

String _requiredEnvironment(String name) {
  final value = Platform.environment[name];
  if (value == null || value.isEmpty) {
    fail('Missing environment variable $name');
  }
  return value;
}

String _singleKeySuffix(WidgetTester tester, String prefix) {
  final values = _keySuffixes(tester, prefix);
  expect(values, hasLength(1));
  return values.single;
}

Set<String> _keySuffixes(WidgetTester tester, String prefix) => tester
    .widgetList<Widget>(
      find.byWidgetPredicate((widget) {
        final key = widget.key;
        return key is ValueKey<String> &&
            key.value.startsWith(prefix) &&
            !key.value.startsWith('media-preview-image-');
      }),
    )
    .map((widget) => (widget.key as ValueKey<String>).value)
    .where((value) => value.length > prefix.length)
    .map((value) => value.substring(prefix.length))
    // `media-preview-<id>` and the row's decorations (`media-preview-progress-<id>`,
    // `media-preview-retry-<id>`) share a prefix; the decorations carry the id
    // again, so they must not look like a second item.
    .where(
      (value) => !value.startsWith('progress-') && !value.startsWith('retry-'),
    )
    .toSet();

Set<String> _timelineClipIds(WidgetTester tester) => _keySuffixes(
  tester,
  'timeline-clip-',
).where((suffix) => !suffix.startsWith('tooltip-')).toSet();

int _timelineClipCount(WidgetTester tester) => _timelineClipIds(tester).length;

String? _visibleSnackBarMessage(WidgetTester tester) {
  for (final snackBar in tester.widgetList<SnackBar>(find.byType(SnackBar))) {
    final content = snackBar.content;
    if (content is Text) return content.data;
  }
  return null;
}

bool _hasNewSnackBarMessage(WidgetTester tester, String? previousMessage) {
  final message = _visibleSnackBarMessage(tester);
  return message != null && message != previousMessage;
}

bool _hasKeyPrefix(WidgetTester tester, String prefix) => tester
    .widgetList<Widget>(
      find.byWidgetPredicate((widget) {
        final key = widget.key;
        return key is ValueKey<String> && key.value.startsWith(prefix);
      }),
    )
    .isNotEmpty;

/// Scrubs the playhead, which is the transport interaction this journey can
/// drive: the viewer hides its transport bar while the pointer is idle and
/// disables its buttons whenever a project action is in flight, so pressing play
/// from a headless test would press a disabled control. Playback itself is
/// covered by the native preview transport test and the runtime transport tests.
Future<void> _seekWithinTheProject(WidgetTester tester) async {
  final ruler = find.byKey(const ValueKey('preview-scrub-ruler'));
  await _pumpUntil(
    tester,
    () => ruler.hitTestable().evaluate().isNotEmpty,
    'preview scrub ruler readiness',
  );
  await tester.tapAt(tester.getCenter(ruler));
  await tester.pump(const Duration(milliseconds: 200));
}

Future<void> _pumpUntil(
  WidgetTester tester,
  bool Function() ready,
  String operation, {
  int attempts = 600,
  String Function()? diagnostic,
  void Function()? eachAttempt,
}) async {
  for (var attempt = 0; attempt < attempts; attempt++) {
    if (ready()) return;
    eachAttempt?.call();
    if (diagnostic != null && (attempt + 1) % 100 == 0) {
      debugPrint(
        'OR_PACKAGED_JOURNEY_PROGRESS operation="$operation" '
        'elapsed_ms=${(attempt + 1) * 100} ${diagnostic()}',
      );
    }
    await tester.pump(const Duration(milliseconds: 100));
  }
  final detail = diagnostic == null ? '' : ' ${diagnostic()}';
  fail('Timed out waiting for $operation.$detail');
}

/// The editor creates tracks, titles and captions from one menu, so a journey
/// that taps a per-kind button is tapping a control this editor does not have.
/// What the library was showing when an import did not arrive. A bare timeout
/// says nothing about whether the picker, the probe or the UI was at fault.
String _importDiagnostic(WidgetTester tester, [String? seenSnackBar]) {
  final snack = find.byType(SnackBar);
  final message = snack.evaluate().isEmpty
      ? '<none>'
      : find
            .descendant(of: snack.first, matching: find.byType(Text))
            .evaluate()
            .map((element) => (element.widget as Text).data)
            .whereType<String>()
            .join(' | ');
  final previews = _keySuffixes(tester, 'media-preview-');
  final visible = find
      .byType(Text)
      .evaluate()
      .map((element) => (element.widget as Text).data)
      .whereType<String>()
      .where((text) => text.trim().isNotEmpty)
      .toSet()
      .join(' / ');
  return 'snackbar=${snack.evaluate().isNotEmpty} message="$message" '
      'seenSnackBar="${seenSnackBar ?? '<none>'}" '
      'libraryItems=${previews.length} visible="$visible"';
}

Future<void> _createFromTimelineMenu(WidgetTester tester, String entry) async {
  final menu = find.byKey(const ValueKey('timeline-create-menu'));
  await tester.ensureVisible(menu);
  await tester.tap(menu);
  await tester.pumpAndSettle();
  final item = find.widgetWithText(PopupMenuItem<String>, entry);
  await tester.tap(item.last);
  await tester.pumpAndSettle();
}

/// Reads the enabled state of a Material button whatever its concrete type.
/// The shell has changed control types before (the save control moved from a
/// TextButton to an IconButton), and a cast turned a moved control into what
/// looked like a product defect.
bool _controlIsEnabled(WidgetTester tester, Finder finder) {
  for (final element in finder.evaluate()) {
    final widget = element.widget;
    final VoidCallback? onPressed = switch (widget) {
      IconButton() => widget.onPressed,
      ButtonStyleButton() => widget.onPressed,
      _ => null,
    };
    if (onPressed != null) return true;
  }
  return false;
}

bool _enabledAndHitTestableTextButton(WidgetTester tester, Finder finder) =>
    finder.evaluate().isNotEmpty &&
    _controlIsEnabled(tester, finder) &&
    finder.hitTestable().evaluate().isNotEmpty;

String _projectCloseDiagnostic(WidgetTester tester, Finder closeButton) {
  final closeEnabled =
      closeButton.evaluate().isNotEmpty &&
      _controlIsEnabled(tester, closeButton);
  return 'closeEnabled=$closeEnabled '
      'projectVisible=${find.byKey(const ValueKey("workspace-project-name")).evaluate().isNotEmpty} '
      'savedBadge=${find.text("Saved").evaluate().isNotEmpty} '
      'dirtyBadge=${find.text("Unsaved changes").evaluate().isNotEmpty} '
      'recoveryDialog=${find.byType(AlertDialog).evaluate().isNotEmpty} '
      'snackbar=${find.byType(SnackBar).evaluate().isNotEmpty}';
}

String _exportStatusText(WidgetTester tester) {
  final status = find.byKey(const ValueKey('export-status'));
  if (status.evaluate().isEmpty) return '<not visible>';
  return tester.widget<Tooltip>(status).message ?? '<no message>';
}

Future<void> _waitForImportButton(WidgetTester tester, Finder button) async {
  await tester.ensureVisible(button);
  await _pumpUntil(
    tester,
    () =>
        _controlIsEnabled(tester, button) &&
        button.hitTestable().evaluate().isNotEmpty,
    'media import control readiness',
  );
}

Future<void> _waitForMediaAddToTimelineButton(
  WidgetTester tester,
  Finder button,
) async {
  await tester.ensureVisible(button);
  await _pumpUntil(
    tester,
    () =>
        _controlIsEnabled(tester, button) &&
        button.hitTestable().evaluate().isNotEmpty,
    'media add-to-timeline control readiness',
  );
}

class _JourneyPicker implements ProjectFilePicker {
  @override
  Future<String?> openTimelineFile() async => null;

  @override
  Future<List<String>> openMediaFolderPaths() async => const [];

  _JourneyPicker({
    required this.projectPath,
    required this.mediaPaths,
    required this.replacementMediaPath,
    required this.exportPath,
    required this.badProjectPath,
  }) : nextMediaPath = mediaPaths.first,
       nextExportPath = exportPath;

  final String projectPath;
  final List<String> mediaPaths;
  final String replacementMediaPath;
  final String exportPath;
  final String badProjectPath;
  String? openPath;
  String nextMediaPath;
  String nextExportPath;

  @override
  bool get isSupported => true;

  @override
  bool get supportsMediaImport => true;

  @override
  bool get supportsExport => true;

  @override
  Future<String?> openProjectPath() async => openPath ?? projectPath;

  @override
  Future<String> restoreRecentProject(
    String path, {
    String? documentUri,
  }) async => path;

  @override
  String? projectDocumentUriFor(String path) => null;

  @override
  Future<List<String>> openMediaSources() async => [nextMediaPath];

  @override
  Future<List<String>> openMediaFolderSources() async => mediaPaths;

  @override
  Future<String?> saveProjectPath({required String suggestedName}) async =>
      projectPath;

  @override
  Future<String?> saveExportPath({
    required String suggestedName,
    required ExportProfile profile,
  }) async => nextExportPath;

  @override
  Future<String?> openCaptionFile() async => null;

  @override
  Future<String?> openCompanionInput({
    required String label,
    required List<String> extensions,
  }) async => null;

  @override
  Future<void> cleanupCaptionFile(String path) async {}

  @override
  Future<String?> saveCaptionPath({required String suggestedName}) async =>
      null;

  @override
  Future<void> publishCaptionPath(String path) async {}

  @override
  Future<void> discardCaptionPath(String path) async {}

  @override
  Future<void> publishExportPath(String path) async {}

  @override
  Future<void> discardExportPath(String path) async {}

  @override
  Future<void> cancelExportPublish(String path) async {}

  @override
  Future<ProjectFileSyncResult?> synchronizeProjectPath(String path) async =>
      null;
}

/// Opens the title editor the way the editor exposes it: the clip's own menu,
/// then the full dialog's Edit Title action.
Future<void> _openTitleEditor(WidgetTester tester, String clipId) async {
  // A snackbar sits over the bottom of the timeline on short windows and
  // swallows the first click, so wait for transient feedback to clear before
  // reaching for the clip.
  await _pumpUntil(
    tester,
    () => find.byType(SnackBar).evaluate().isEmpty,
    'timeline feedback clearing before the clip menu',
  );
  final clip = find.byKey(ValueKey('timeline-clip-$clipId'));
  await tester.ensureVisible(clip);
  await tester.tap(clip, buttons: kSecondaryButton);
  await tester.pumpAndSettle();
  await tester.tap(find.text('Advanced clip actions…'));
  await tester.pumpAndSettle();
  await tester.tap(find.byKey(ValueKey('timeline-edit-text-$clipId')));
  await tester.pumpAndSettle();
}

/// Opens a Home recent-project row.
///
/// A short window pushes the recent rows under the fold: at 1440x900 the first
/// row's centre sat at y=968, outside the render tree, and the page's own
/// scroll extent is only ~133 px, so the row is reachable — but gesture drags
/// and `ensureVisible` both left it where it was. Scroll the page by its
/// position and tap, the way the row would be reached by hand.
/// How many widgets carry a key that starts with `prefix`.
///
/// `_pumpUntil`'s diagnostic hook takes a string, so a count is the cheapest fact that says
/// whether the list was empty, short, or showing a different project.
/// The first few strings a person would read on the screen, which says WHICH screen.
String _visibleTexts(WidgetTester tester) {
  final seen = <String>[];
  for (final text in tester.widgetList<Text>(find.byType(Text))) {
    final value = text.data;
    if (value != null && value.trim().isNotEmpty) {
      seen.add(value.trim());
    }
    if (seen.length == 16) break;
  }
  return seen.isEmpty ? 'none' : seen.join(' / ');
}

int _keyPrefixCount(WidgetTester tester, String prefix) => tester
    .widgetList<Widget>(
      find.byWidgetPredicate((widget) {
        final key = widget.key;
        return key is ValueKey<String> && key.value.startsWith(prefix);
      }),
    )
    .length;

Future<void> _openRecentProject(WidgetTester tester, Finder row) async {
  final scrollable = find.descendant(
    of: find.byKey(const ValueKey('home-scroll')),
    matching: find.byType(Scrollable),
  );
  final position = tester.state<ScrollableState>(scrollable).position;
  position.jumpTo(position.maxScrollExtent);
  await tester.pumpAndSettle();
  await tester.tap(row);
}
