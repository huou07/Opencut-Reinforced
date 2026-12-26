import 'dart:async';
import 'dart:convert';
import 'dart:io';
import 'dart:typed_data';
import 'dart:ui' show Size;

import 'package:flutter/foundation.dart' show ValueKey;
import 'package:flutter/material.dart'
    show
        AlertDialog,
        LinearProgressIndicator,
        PopupMenuButton,
        PopupMenuItem,
        SnackBar,
        Text,
        TextFormField;
import 'package:flutter_test/flutter_test.dart';
import 'package:integration_test/integration_test.dart';
import 'package:or_app/library/asset_bytes_write.dart';
import 'package:or_app/library/sound_library.dart';
import 'package:or_app/main.dart';
import 'package:or_app/project/export_profile.dart';
import 'package:or_app/project/project_file_picker.dart';
import 'package:or_app/project/project_gateway.dart';
import 'package:or_app/project/rust_project_gateway.dart';
import 'package:or_app/rust_core_gateway.dart';
import 'package:or_app/screens/viewer_transform_overlay.dart'
    show withTransform;
import 'package:or_app/support/uuid_v4.dart';
import 'package:or_app_bridge/or_app_bridge.dart' show RustLib;
import 'package:or_app_bridge/or_app_bridge.dart' as rust show renderAssetBytes;
import 'package:or_viewer_texture/or_viewer_texture.dart';

void main() {
  IntegrationTestWidgetsFlutterBinding.ensureInitialized();

  setUpAll(RustLib.init);

  testWidgets(
    'Rust project bridge stores editable titles and manual captions',
    (tester) async {
      final directory = Directory.systemTemp.createTempSync('or-text-bridge-');
      addTearDown(() => directory.deleteSync(recursive: true));
      const gateway = RustProjectGateway();
      final session = await gateway.createProject(
        '${directory.path}/text-project.orproj',
        'Text bridge',
      );
      var current = await gateway.summary(session);
      final textTrackResult = await gateway.addTimelineTrack(
        session,
        current,
        ProjectTimelineTrackKind.text,
      );
      expect(textTrackResult.succeeded, isTrue);
      current = textTrackResult.view!;
      final textTrack = (await gateway.listTimelineTracks(session))
          .items
          .single;
      const titleFormatting = ProjectTextFormatting(
        font: ProjectFontIdentity.bundledInter,
        sizeMilliPoints: 36000,
        weight: ProjectTextWeight.semibold,
        alignment: ProjectTextAlignment.center,
        color: ProjectTextColor.white,
      );
      final insertTitle = await gateway.insertTimelineTextClip(
        session,
        current,
        trackId: textTrack.trackId,
        timelineStart: ProjectRationalTime(BigInt.one, 3),
        timelineDuration: ProjectRationalTime(BigInt.from(5), 2),
        content: const ProjectTimelineTextContent(
          kind: ProjectTimelineClipContentKind.text,
          text: 'Opening title',
          formatting: titleFormatting,
        ),
      );
      expect(insertTitle.succeeded, isTrue);
      current = insertTitle.view!;
      var page = await gateway.listTimelineClips(
        session,
        trackId: textTrack.trackId,
        offset: 0,
        limit: 10,
      );
      final title = page.items.single;
      expect(title.contentKind, ProjectTimelineClipContentKind.text);
      expect(title.text, 'Opening title');
      expect(title.timelineStart.canonical, '1/3');
      expect(title.timelineDuration.canonical, '5/2');
      expect(title.formatting?.weight, ProjectTextWeight.semibold);

      final updateTitle = await gateway.updateTimelineTextClip(
        session,
        current,
        trackId: textTrack.trackId,
        clipId: title.clipId,
        timelineDuration: ProjectRationalTime(BigInt.from(3), 1),
        content: const ProjectTimelineTextContent(
          kind: ProjectTimelineClipContentKind.text,
          text: 'Updated title',
          formatting: titleFormatting,
        ),
      );
      expect(updateTitle.succeeded, isTrue);
      current = updateTitle.view!;
      page = await gateway.listTimelineClips(
        session,
        trackId: textTrack.trackId,
        offset: 0,
        limit: 10,
      );
      expect(page.items.single.text, 'Updated title');
      expect(page.items.single.clipId, title.clipId);
      expect(page.items.single.timelineStart.canonical, '1/3');
      expect(page.items.single.timelineDuration.canonical, '3/1');

      final captionTrackResult = await gateway.addTimelineTrack(
        session,
        current,
        ProjectTimelineTrackKind.caption,
      );
      expect(captionTrackResult.succeeded, isTrue);
      current = captionTrackResult.view!;
      final captionTrack = (await gateway.listTimelineTracks(session))
          .items
          .last;
      final insertCaption = await gateway.insertTimelineTextClip(
        session,
        current,
        trackId: captionTrack.trackId,
        timelineStart: ProjectRationalTime(BigInt.from(4), 1),
        timelineDuration: ProjectRationalTime(BigInt.one, 1),
        content: const ProjectTimelineTextContent(
          kind: ProjectTimelineClipContentKind.caption,
          text: 'A manual caption',
          formatting: ProjectTextFormatting.defaults,
        ),
      );
      expect(insertCaption.succeeded, isTrue);
      current = insertCaption.view!;
      final captions = await gateway.listTimelineClips(
        session,
        trackId: captionTrack.trackId,
        offset: 0,
        limit: 10,
      );
      expect(
        captions.items.single.contentKind,
        ProjectTimelineClipContentKind.caption,
      );
      expect(captions.items.single.text, 'A manual caption');
      expect(captions.items.single.timelineStart.canonical, '4/1');
      expect(captions.items.single.timelineDuration.canonical, '1/1');

      final captionFile = File('${directory.path}/imported-captions.srt');
      await captionFile.writeAsString(
        '1\n00:00:00,125 --> 00:00:02,375\nImported caption\n',
      );
      final importPreview = await gateway.previewTimelineCaptions(
        session,
        captionFile.path,
      );
      expect(importPreview.formatName, 'SubRip');
      expect(importPreview.cueCount, BigInt.one);
      expect(importPreview.formattingLossCount, BigInt.zero);
      expect(importPreview.cues.single.startMs, BigInt.from(125));
      expect(importPreview.cues.single.endMs, BigInt.from(2_375));
      final imported = await gateway.importReviewedTimelineCaptions(
        session,
        current,
        [
          ProjectCaptionCue(
            startMs: importPreview.cues.single.startMs,
            endMs: importPreview.cues.single.endMs,
            text: 'Imported caption, reviewed',
          ),
        ],
      );
      expect(imported.succeeded, isTrue, reason: imported.message);
      expect(imported.message, contains('Imported 1 reviewed captions'));
      current = imported.view!;
      final importedTrack = (await gateway.listTimelineTracks(session))
          .items
          .last;
      expect(importedTrack.kind, ProjectTimelineTrackKind.caption);
      final importedPage = await gateway.listTimelineClips(
        session,
        trackId: importedTrack.trackId,
        offset: 0,
        limit: 10,
      );
      expect(importedPage.items.single.text, 'Imported caption, reviewed');
      expect(importedPage.items.single.timelineStart.canonical, '1/8');
      expect(importedPage.items.single.timelineDuration.canonical, '9/4');
      final saved = await gateway.save(session);
      expect(saved.succeeded, isTrue);
      await gateway.close(session, discardUnsaved: false);
      final reopened = await gateway.openProject(
        '${directory.path}/text-project.orproj',
      );
      final reopenedTrack = (await gateway.listTimelineTracks(reopened))
          .items
          .last;
      final reopenedPage = await gateway.listTimelineClips(
        reopened,
        trackId: reopenedTrack.trackId,
        offset: 0,
        limit: 10,
      );
      expect(reopenedPage.items.single.text, 'Imported caption, reviewed');
      expect(reopenedPage.items.single.timelineStart.canonical, '1/8');
      final reopenedSummary = await gateway.summary(reopened);
      final exportedPath = '${directory.path}/captions.srt';
      final exported = await gateway.exportTimelineCaptions(
        reopened,
        reopenedSummary,
        path: exportedPath,
        format: ProjectCaptionFileFormat.srt,
      );
      expect(exported.succeeded, isTrue, reason: exported.message);
      expect(
        await File(exportedPath).readAsString(),
        contains('00:00:00,125 --> 00:00:02,375'),
      );
      await gateway.close(reopened, discardUnsaved: true);
    },
  );

  testWidgets(
    'packaged local transcription reviews and persists real captions',
    (tester) async {
      tester.view.physicalSize = const Size(1440, 1000);
      addTearDown(tester.view.resetPhysicalSize);
      final fixturePath =
          Platform.environment['OR_TEST_TRANSCRIPTION_MEDIA_PATH'];
      expect(fixturePath, isNotNull);
      expect(File(fixturePath!).existsSync(), isTrue);

      final directory = Directory.systemTemp.createTempSync(
        'or-transcript-ui-',
      );
      addTearDown(() => directory.deleteSync(recursive: true));
      final projectPath = '${directory.path}/transcription.orproj';
      const projectGateway = RustProjectGateway();
      var session = await projectGateway.createProject(
        projectPath,
        'Local captions',
      );
      var current = await projectGateway.summary(session);
      final imported = await projectGateway.importMedia(
        session,
        current,
        fixturePath,
      );
      expect(imported.succeeded, isTrue, reason: imported.message);
      current = imported.view!;
      final media = (await projectGateway.listMediaPage(
        session,
        offset: 0,
        limit: 10,
      )).items.single;
      expect(media.audioDetails, isNotNull);
      expect((await projectGateway.save(session)).succeeded, isTrue);
      await projectGateway.close(session, discardUnsaved: false);

      session = await projectGateway.openProject(projectPath);
      final persistedMedia = (await projectGateway.listMediaPage(
        session,
        offset: 0,
        limit: 10,
      )).items.single;
      expect(persistedMedia.mediaId, media.mediaId);
      expect(persistedMedia.audioDetails, isNotNull);
      await projectGateway.close(session, discardUnsaved: false);

      final picker = _NativeProjectPicker(projectPath)..openPath = projectPath;
      await tester.pumpWidget(
        OrApp(
          gateway: const RustCoreGateway(),
          projectGateway: projectGateway,
          projectFilePicker: picker,
        ),
      );
      await tester.tap(find.byKey(const ValueKey('home-open-project')));
      await _pumpUntilMediaLoaded(tester, media.mediaId);

      final mediaActions = find.byKey(
        ValueKey('media-actions-${media.mediaId}'),
      );
      await _pumpUntilMediaCaptionsAction(tester, media.mediaId);
      await tester.ensureVisible(mediaActions);
      await tester.tap(mediaActions);
      await tester.pumpAndSettle();
      final generateCaptions = find.byKey(
        ValueKey('media-generate-captions-${media.mediaId}'),
      );
      expect(generateCaptions, findsOneWidget);
      await tester.ensureVisible(generateCaptions);
      await tester.tap(generateCaptions);
      await tester.pumpAndSettle();
      expect(find.text('Download local speech model?'), findsOneWidget);
      expect(find.textContaining('Audio is processed locally'), findsOneWidget);

      final downloadClock = Stopwatch()..start();
      await tester.tap(find.text('Download model'));
      await _pumpUntilFinder(
        tester,
        find.text('Downloading local speech model'),
        timeout: const Duration(minutes: 5),
      );
      expect(find.byType(LinearProgressIndicator), findsOneWidget);
      await _pumpUntilFinder(
        tester,
        find.text('Generating captions'),
        timeout: const Duration(minutes: 5),
      );
      final modelDownloadMs = downloadClock.elapsedMilliseconds;
      final transcriptionClock = Stopwatch()..start();

      const reviewTitle = 'Review Local EN transcript captions';
      await _pumpUntilFinderOrSnackBar(
        tester,
        find.text(reviewTitle),
        timeout: const Duration(minutes: 8),
      );
      final transcriptionMs = transcriptionClock.elapsedMilliseconds;
      await tester.pumpAndSettle();
      final firstCue = find.byKey(const ValueKey('caption-import-text-0'));
      final transcript = tester.widget<TextFormField>(firstCue).initialValue!;
      expect(transcript.toLowerCase(), contains('fellow americans'));
      final reviewedText = '$transcript [reviewed]';
      await tester.enterText(firstCue, reviewedText);
      await tester.tap(find.text('Import captions'));
      await tester.pumpAndSettle();

      await tester.tap(find.byKey(const ValueKey('workspace-save')));
      await tester.pumpAndSettle();
      await tester.tap(find.byKey(const ValueKey('workspace-close')));
      await tester.pumpAndSettle();

      picker.openPath = projectPath;
      await tester.tap(find.byKey(const ValueKey('home-open-project')));
      await _pumpUntilMediaLoaded(tester, media.mediaId);
      await tester.tap(find.byKey(const ValueKey('workspace-close')));
      await tester.pumpAndSettle();

      session = await projectGateway.openProject(projectPath);
      final reopened = await projectGateway.summary(session);
      expect(reopened.name, 'Local captions');
      final tracks = (await projectGateway.listTimelineTracks(session)).items;
      final captionTracks = tracks
          .where((track) => track.kind == ProjectTimelineTrackKind.caption)
          .toList();
      expect(captionTracks, hasLength(1));
      final captionPage = await projectGateway.listTimelineClips(
        session,
        trackId: captionTracks.single.trackId,
        offset: 0,
        limit: 100,
      );
      expect(captionPage.items, isNotEmpty);
      expect(captionPage.items.first.text, reviewedText);

      final exportPath = '${directory.path}/reviewed-captions.srt';
      final exported = await projectGateway.exportTimelineCaptions(
        session,
        reopened,
        path: exportPath,
        format: ProjectCaptionFileFormat.srt,
      );
      expect(exported.succeeded, isTrue, reason: exported.message);
      expect(
        (await File(exportPath).readAsString()).toLowerCase(),
        contains('[reviewed]'),
      );
      await projectGateway.close(session, discardUnsaved: true);
      stdout.writeln(
        'OR_LOCAL_TRANSCRIPTION_JOURNEY platform=${Platform.operatingSystem} '
        'model_download_ms=$modelDownloadMs transcription_ms=$transcriptionMs '
        'segments=${captionPage.items.length} result=PASS',
      );
      expect(tester.takeException(), isNull);
    },
  );

  testWidgets('Rust project bridge saves and reopens audio clip settings', (
    tester,
  ) async {
    final directory = Directory.systemTemp.createTempSync('or-audio-bridge-');
    const gateway = RustProjectGateway();
    ProjectSessionHandle? activeSession;
    addTearDown(() async {
      if (activeSession != null) {
        await gateway.close(activeSession, discardUnsaved: true);
      }
      directory.deleteSync(recursive: true);
    });

    final audioPath = '${directory.path}/silent-audio.wav';
    await File(audioPath)
        .writeAsBytes(_silentWave(sampleRate: 48000, frames: 12000));
    var session = await gateway.createProject(
      '${directory.path}/audio-project.orproj',
      'Audio bridge',
    );
    activeSession = session;
    var current = await gateway.summary(session);
    final imported = await gateway.importMedia(session, current, audioPath);
    expect(imported.succeeded, isTrue);
    current = imported.view!;
    final media = (await gateway.listMediaPage(
      session,
      offset: 0,
      limit: 10,
    )).items.single;

    final replacementAudioPath = '${directory.path}/replacement-audio.wav';
    await File(replacementAudioPath)
        .writeAsBytes(_silentWave(sampleRate: 48000, frames: 24000));
    final relinked = await gateway.relinkMedia(
      session,
      current,
      media.mediaId,
      replacementAudioPath,
    );
    expect(relinked.succeeded, isTrue);
    current = relinked.view!;
    final relinkedMedia = (await gateway.listMediaPage(
      session,
      offset: 0,
      limit: 10,
    )).items.single;
    expect(relinkedMedia.mediaId, media.mediaId);
    expect(
      Uri.parse(relinkedMedia.sourceUri).toFilePath(),
      await File(replacementAudioPath).resolveSymbolicLinks(),
    );

    final addedTrack = await gateway.addTimelineTrack(
      session,
      current,
      ProjectTimelineTrackKind.audio,
    );
    expect(addedTrack.succeeded, isTrue);
    current = addedTrack.view!;
    final track = (await gateway.listTimelineTracks(session)).items.single;
    final inserted = await gateway.insertTimelineClip(
      session,
      current,
      trackId: track.trackId,
      mediaId: media.mediaId,
      timelineStart: ProjectRationalTime(BigInt.zero, 1),
      sourceStart: ProjectRationalTime(BigInt.zero, 1),
      duration: ProjectRationalTime(BigInt.one, 4),
    );
    expect(inserted.succeeded, isTrue);
    current = inserted.view!;
    final clip = (await gateway.listTimelineClips(
      session,
      trackId: track.trackId,
      offset: 0,
      limit: 10,
    )).items.single;

    final initial = await gateway.getTimelineClipAudioSettings(
      session,
      current,
      trackId: track.trackId,
      clipId: clip.clipId,
    );
    expect(initial.gainMilliDecibels, 0);
    final settings = ProjectTimelineAudioSettings(
      gainMilliDecibels: -6250,
      panBasisPoints: -3750,
      fadeIn: ProjectRationalTime(BigInt.one, 8),
      fadeOut: ProjectRationalTime(BigInt.one, 16),
      noiseReductionDecibels: 0,
    );
    final updated = await gateway.updateTimelineClipAudioSettings(
      session,
      current,
      trackId: track.trackId,
      clipId: clip.clipId,
      settings: settings,
    );
    expect(updated.succeeded, isTrue);
    current = updated.view!;

    // A fader move is not a settings dialog. The volume slider reads the clip,
    // changes one number and writes it back, so the stage rack has to survive a
    // write that never mentioned it: until 2026-11-21 the slider rebuilt the
    // value from five fields, which cleared the room and the shift.
    final staged = await gateway.updateTimelineClipAudioSettings(
      session,
      current,
      trackId: track.trackId,
      clipId: clip.clipId,
      settings:
          (await gateway.getTimelineClipAudioSettings(
            session,
            current,
            trackId: track.trackId,
            clipId: clip.clipId,
          )).copyWith(
            reverb: const ProjectTimelineReverb(
              decayMilliseconds: 1300,
              mixHundredths: 2200,
              sizeHundredths: 4200,
              dampingHundredths: 3600,
            ),
            pitch: const ProjectTimelinePitch(
              semitonesHundredths: -400,
              mixHundredths: 10000,
            ),
          ),
    );
    expect(staged.succeeded, isTrue, reason: staged.message);
    current = staged.view!;
    final loudness = await gateway.getTimelineClipAudioSettings(
      session,
      current,
      trackId: track.trackId,
      clipId: clip.clipId,
    );
    final quieter = await gateway.updateTimelineClipAudioSettings(
      session,
      current,
      trackId: track.trackId,
      clipId: clip.clipId,
      settings: loudness.copyWith(gainMilliDecibels: -8000),
    );
    expect(quieter.succeeded, isTrue, reason: quieter.message);
    current = quieter.view!;
    final afterFader = await gateway.getTimelineClipAudioSettings(
      session,
      current,
      trackId: track.trackId,
      clipId: clip.clipId,
    );
    expect(afterFader.gainMilliDecibels, -8000);
    expect(afterFader.panBasisPoints, -3750);
    expect(afterFader.reverb?.mixHundredths, 2200);
    expect(afterFader.pitch?.semitonesHundredths, -400);

    final rateUpdated = await gateway.updateTimelineClipPlaybackRate(
      session,
      current,
      trackId: track.trackId,
      clipId: clip.clipId,
      rate: const ProjectRationalRate(2, 1),
    );
    expect(rateUpdated.succeeded, isTrue, reason: rateUpdated.message);
    current = rateUpdated.view!;
    var spedClip = (await gateway.listTimelineClips(
      session,
      trackId: track.trackId,
      offset: 0,
      limit: 10,
    )).items.single;
    expect(spedClip.playbackRate.canonical, '2/1');
    expect(spedClip.timelineDuration.canonical, '1/8');

    final staleRate = await gateway.updateTimelineClipPlaybackRate(
      session,
      updated.view!,
      trackId: track.trackId,
      clipId: clip.clipId,
      rate: const ProjectRationalRate(3, 1),
    );
    expect(staleRate.succeeded, isFalse);
    expect(staleRate.errorCode, 'REVISION_CONFLICT');

    final undo = await gateway.undo(session, current);
    expect(undo.succeeded, isTrue);
    current = undo.view!;
    spedClip = (await gateway.listTimelineClips(
      session,
      trackId: track.trackId,
      offset: 0,
      limit: 10,
    )).items.single;
    expect(spedClip.playbackRate.canonical, '1/1');
    expect(spedClip.timelineDuration.canonical, '1/4');

    final redo = await gateway.redo(session, current);
    expect(redo.succeeded, isTrue);
    current = redo.view!;
    spedClip = (await gateway.listTimelineClips(
      session,
      trackId: track.trackId,
      offset: 0,
      limit: 10,
    )).items.single;
    expect(spedClip.playbackRate.canonical, '2/1');
    expect(spedClip.timelineDuration.canonical, '1/8');

    expect((await gateway.save(session)).succeeded, isTrue);
    await gateway.close(session, discardUnsaved: false);
    activeSession = null;

    session = await gateway.openProject(
      '${directory.path}/audio-project.orproj',
    );
    activeSession = session;
    current = await gateway.summary(session);
    final reopenedTrack = (await gateway.listTimelineTracks(session))
        .items
        .single;
    final reopenedClip = (await gateway.listTimelineClips(
      session,
      trackId: reopenedTrack.trackId,
      offset: 0,
      limit: 10,
    )).items.single;
    final reopened = await gateway.getTimelineClipAudioSettings(
      session,
      current,
      trackId: reopenedTrack.trackId,
      clipId: reopenedClip.clipId,
    );
    // The fader moved once more after the room and the shift were set, and the
    // file holds all three: a slider that clears a stage is visible here, not
    // only in the widget.
    expect(reopened.gainMilliDecibels, -8000);
    expect(reopened.panBasisPoints, -3750);
    expect(reopened.reverb?.mixHundredths, 2200);
    expect(reopened.pitch?.semitonesHundredths, -400);
    expect(reopened.fadeIn.canonical, '1/8');
    expect(reopened.fadeOut.canonical, '1/16');
    expect(reopenedClip.playbackRate.canonical, '2/1');
    expect(reopenedClip.timelineDuration.canonical, '1/8');
    expect(tester.takeException(), isNull);
  });

  testWidgets(
    'timeline clip resize and clipboard keep duration, rate, source and settings',
    (tester) async {
      final directory = Directory.systemTemp.createTempSync('or-resize-clip-');
      const gateway = RustProjectGateway();
      ProjectSessionHandle? activeSession;
      addTearDown(() async {
        if (activeSession != null) {
          await gateway.close(activeSession, discardUnsaved: true);
        }
        directory.deleteSync(recursive: true);
      });

      final audioPath = '${directory.path}/clip-audio.wav';
      await File(audioPath)
          .writeAsBytes(_silentWave(sampleRate: 48000, frames: 48000));
      final session = await gateway.createProject(
        '${directory.path}/resize-clip.orproj',
        'Resize clip',
      );
      activeSession = session;
      var current = await gateway.summary(session);
      final imported = await gateway.importMedia(session, current, audioPath);
      expect(imported.succeeded, isTrue, reason: imported.message);
      current = imported.view!;
      final media = (await gateway.listMediaPage(
        session,
        offset: 0,
        limit: 10,
      )).items.single;

      final addedTrack = await gateway.addTimelineTrack(
        session,
        current,
        ProjectTimelineTrackKind.audio,
      );
      expect(addedTrack.succeeded, isTrue, reason: addedTrack.message);
      current = addedTrack.view!;
      final track = (await gateway.listTimelineTracks(session)).items.single;
      final inserted = await gateway.insertTimelineClip(
        session,
        current,
        trackId: track.trackId,
        mediaId: media.mediaId,
        timelineStart: ProjectRationalTime(BigInt.zero, 1),
        sourceStart: ProjectRationalTime(BigInt.zero, 1),
        duration: ProjectRationalTime(BigInt.one, 1),
      );
      expect(inserted.succeeded, isTrue, reason: inserted.message);
      current = inserted.view!;
      final clip = (await gateway.listTimelineClips(
        session,
        trackId: track.trackId,
        offset: 0,
        limit: 10,
      )).items.single;
      final audioSettings = ProjectTimelineAudioSettings(
        gainMilliDecibels: -600,
        panBasisPoints: 2500,
        fadeIn: ProjectRationalTime(BigInt.one, 4),
        fadeOut: ProjectRationalTime(BigInt.zero, 1),
        noiseReductionDecibels: 0,
      );
      final audioUpdated = await gateway.updateTimelineClipAudioSettings(
        session,
        current,
        trackId: track.trackId,
        clipId: clip.clipId,
        settings: audioSettings,
      );
      expect(audioUpdated.succeeded, isTrue, reason: audioUpdated.message);
      current = audioUpdated.view!;

      // 1 s at 1x widened to 2 s becomes 0.5x while keeping the 1 s source
      // span intact.
      final resized = await gateway.resizeTimelineClip(
        session,
        current,
        clipId: clip.clipId,
        edge: ProjectTimelineTrimEdge.end,
        timelineTime: ProjectRationalTime(BigInt.from(2), 1),
      );
      expect(resized.succeeded, isTrue, reason: resized.message);
      current = resized.view!;
      final resizedClip = (await gateway.listTimelineClips(
        session,
        trackId: track.trackId,
        offset: 0,
        limit: 10,
      )).items.single;
      expect(resizedClip.timelineStart.canonical, '0/1');
      expect(resizedClip.timelineDuration.canonical, '2/1');
      expect(resizedClip.playbackRate.canonical, '1/2');
      expect(resizedClip.sourceStart!.canonical, '0/1');
      final keptAudio = await gateway.getTimelineClipAudioSettings(
        session,
        current,
        trackId: track.trackId,
        clipId: clip.clipId,
      );
      expect(keptAudio.gainMilliDecibels, -600);
      expect(keptAudio.panBasisPoints, 2500);
      expect(keptAudio.fadeIn.canonical, '1/4');

      final snapshot = await gateway.getTimelineClipSnapshot(
        session,
        current,
        trackId: track.trackId,
        clipId: clip.clipId,
      );
      expect(snapshot.timelineDuration.canonical, '2/1');
      expect(snapshot.contentJson, contains('"playback_rate"'));
      expect(snapshot.settingsJson, contains('"gain_millidecibels":-600'));

      final secondTrack = await gateway.addTimelineTrack(
        session,
        current,
        ProjectTimelineTrackKind.audio,
      );
      expect(secondTrack.succeeded, isTrue, reason: secondTrack.message);
      current = secondTrack.view!;
      final tracks = (await gateway.listTimelineTracks(session)).items;
      final pasteTrack = tracks.firstWhere(
        (candidate) => candidate.trackId != track.trackId,
      );
      final pastedClipId = uuidV4();
      final pasted = await gateway.insertTimelineClipSnapshot(
        session,
        current,
        trackId: pasteTrack.trackId,
        clipId: pastedClipId,
        timelineStart: ProjectRationalTime(BigInt.from(3), 1),
        timelineDuration: snapshot.timelineDuration,
        contentJson: snapshot.contentJson,
        settingsJson: snapshot.settingsJson,
      );
      expect(pasted.succeeded, isTrue, reason: pasted.message);
      current = pasted.view!;
      final pastedClip = (await gateway.listTimelineClips(
        session,
        trackId: pasteTrack.trackId,
        offset: 0,
        limit: 10,
      )).items.single;
      expect(pastedClip.clipId, pastedClipId);
      expect(pastedClip.timelineStart.canonical, '3/1');
      expect(pastedClip.timelineDuration.canonical, '2/1');
      expect(pastedClip.playbackRate.canonical, '1/2');
      expect(pastedClip.sourceStart!.canonical, '0/1');
      expect(pastedClip.mediaId, clip.mediaId);
      final pastedAudio = await gateway.getTimelineClipAudioSettings(
        session,
        current,
        trackId: pasteTrack.trackId,
        clipId: pastedClipId,
      );
      expect(pastedAudio.gainMilliDecibels, -600);
      expect(pastedAudio.panBasisPoints, 2500);
      expect(pastedAudio.fadeIn.canonical, '1/4');
      expect(pastedAudio.fadeOut.canonical, '0/1');

      // The source clip is untouched, and one undo removes the pasted copy.
      final sourceClip = (await gateway.listTimelineClips(
        session,
        trackId: track.trackId,
        offset: 0,
        limit: 10,
      )).items.single;
      expect(sourceClip.clipId, clip.clipId);
      expect(sourceClip.timelineStart.canonical, '0/1');
      expect(sourceClip.timelineDuration.canonical, '2/1');
      final undo = await gateway.undo(session, current);
      expect(undo.succeeded, isTrue, reason: undo.message);
      current = undo.view!;
      expect(
        (await gateway.listTimelineClips(
          session,
          trackId: pasteTrack.trackId,
          offset: 0,
          limit: 10,
        )).items,
        isEmpty,
      );
      expect(
        (await gateway.listTimelineClips(
          session,
          trackId: track.trackId,
          offset: 0,
          limit: 10,
        )).items.single.clipId,
        clip.clipId,
      );
      expect(tester.takeException(), isNull);
    },
  );

  testWidgets('a catalogue sound renders, lands on a timeline, and reopens', (
    tester,
  ) async {
    // The library tab and the CLI now take their bytes from one renderer, so
    // the bytes have to survive the whole path a person takes: render, check
    // against the catalogue's digest, import as media, insert on an audio
    // track, save and reopen. A renderer that produced a plausible WAV with
    // the wrong length would pass a header check here and fail this lane.
    final directory = Directory.systemTemp.createTempSync('or-sfx-bridge-');
    addTearDown(() => directory.deleteSync(recursive: true));
    final view = await rust.renderAssetBytes(id: 'or-sfx-whoosh');
    expect(view, isNotNull);
    expect(view!.id, 'or-sfx-whoosh');
    expect(view.matches, isTrue, reason: 'the build broke its own catalogue');
    expect(view.fileName, 'or-sfx-whoosh.wav');

    final effect = soundEffectById('or-sfx-whoosh');
    expect(effect, isNotNull);
    final plan = planAssetBytesWrite(
      id: effect!.id,
      label: effect.name,
      rendered: view,
    );
    expect(plan.writes, isTrue, reason: plan.refusal);
    final audioPath =
        '${directory.path}${Platform.pathSeparator}${plan.fileName}';
    await File(audioPath).writeAsBytes(plan.bytes!, flush: true);

    const gateway = RustProjectGateway();
    final projectPath = '${directory.path}/sfx-project.orproj';
    var session = await gateway.createProject(projectPath, 'Whoosh');
    var current = await gateway.summary(session);
    final imported = await gateway.importCatalogueAsset(
      session,
      current,
      audioPath,
      assetId: 'or-sfx-whoosh',
    );
    expect(imported.succeeded, isTrue, reason: imported.message);
    current = imported.view!;
    final media = (await gateway.listMediaPage(
      session,
      offset: 0,
      limit: 10,
    )).items.single;
    // 700 ms of mono PCM at 48 kHz is what the catalogue records, so the
    // probe's own reading is the second opinion on the digest.
    expect(media.audioDetails, isNotNull);
    expect(media.duration, isNotNull);
    // The project records which catalogue entry the bytes are, so the credit a
    // licence owes is answerable from the file rather than from a list.
    expect(media.assetId, 'or-sfx-whoosh');
    expect(media.assetCredit, 'Sound generated by Opencut Reinforced.');

    final addedTrack = await gateway.addTimelineTrack(
      session,
      current,
      ProjectTimelineTrackKind.audio,
    );
    expect(addedTrack.succeeded, isTrue);
    current = addedTrack.view!;
    final track = (await gateway.listTimelineTracks(session)).items.single;
    final inserted = await gateway.insertTimelineClip(
      session,
      current,
      trackId: track.trackId,
      mediaId: media.mediaId,
      timelineStart: ProjectRationalTime(BigInt.zero, 1),
      sourceStart: ProjectRationalTime(BigInt.zero, 1),
      duration: ProjectRationalTime(BigInt.from(7), 10),
    );
    expect(inserted.succeeded, isTrue, reason: inserted.message);
    current = inserted.view!;
    expect((await gateway.save(session)).succeeded, isTrue);
    await gateway.close(session, discardUnsaved: false);

    session = await gateway.openProject(projectPath);
    addTearDown(() => gateway.close(session, discardUnsaved: true));
    final reopenedTrack = (await gateway.listTimelineTracks(session))
        .items
        .single;
    final reopenedClip = (await gateway.listTimelineClips(
      session,
      trackId: reopenedTrack.trackId,
      offset: 0,
      limit: 10,
    )).items.single;
    expect(reopenedClip.timelineDuration.canonical, '7/10');
    expect(reopenedClip.mediaId, media.mediaId);
    // The credit survives save and reopen because it is written into the
    // project, and it survives a MOVE because a relink that says nothing about
    // the catalogue keeps what the project already recorded.
    final reopenedMedia = (await gateway.listMediaPage(
      session,
      offset: 0,
      limit: 10,
    )).items.single;
    expect(reopenedMedia.assetId, 'or-sfx-whoosh');
    expect(reopenedMedia.assetCredit, 'Sound generated by Opencut Reinforced.');
    final movedPath = '${directory.path}/moved-whoosh.wav';
    await File(audioPath).copy(movedPath);
    final reopenedSummary = await gateway.summary(session);
    final moved = await gateway.relinkMedia(
      session,
      reopenedSummary,
      reopenedMedia.mediaId,
      movedPath,
    );
    expect(moved.succeeded, isTrue, reason: moved.message);
    final afterMove = (await gateway.listMediaPage(
      session,
      offset: 0,
      limit: 10,
    )).items.single;
    expect(
      afterMove.assetId,
      'or-sfx-whoosh',
      reason: 'a move must not delete the credit a licence requires',
    );
    expect(tester.takeException(), isNull);
  });

  testWidgets('explicit discard removes only the live session checkpoint', (
    tester,
  ) async {
    final directory = Directory.systemTemp.createTempSync('or-discard-bridge-');
    addTearDown(() => directory.deleteSync(recursive: true));
    const gateway = RustProjectGateway();
    final path = '${directory.path}/discard-project.orproj';
    final session = await gateway.createProject(path, 'Saved');
    final current = await gateway.summary(session);
    final renamed = await gateway.rename(session, current, 'Unsaved');
    expect(renamed.succeeded, isTrue);
    expect((await gateway.autosaveCheckpoint(session)).succeeded, isTrue);
    expect(
      (await gateway.inspectRecovery(path)).kind,
      ProjectRecoveryKind.candidate,
    );

    await gateway.close(
      session,
      discardUnsaved: true,
      discardRecoveryCheckpoint: true,
    );
    expect(
      (await gateway.inspectRecovery(path)).kind,
      ProjectRecoveryKind.none,
    );
    expect(tester.takeException(), isNull);
  });

  testWidgets('native Flutter project lifecycle uses one Rust host', (
    tester,
  ) async {
    // A fixed logical viewport: physicalSize alone depends on the host's
    // device pixel ratio, and a 2x host would lay the workspace out compact.
    tester.view.physicalSize = const Size(1280, 900);
    tester.view.devicePixelRatio = 1;
    addTearDown(tester.view.resetPhysicalSize);
    addTearDown(tester.view.resetDevicePixelRatio);
    final directory = Directory.systemTemp.createTempSync('or-flutter-cli-');
    addTearDown(() => directory.deleteSync(recursive: true));
    final projectPath = '${directory.path}/native-project.orproj';
    final picker = _NativeProjectPicker(projectPath);
    final gateway = _ObservedRustProjectGateway();
    final creation = gateway.projectCreationCompletion;
    const coreGateway = RustCoreGateway();

    await tester.pumpWidget(
      OrApp(
        gateway: coreGateway,
        projectGateway: gateway,
        projectFilePicker: picker,
      ),
    );
    await tester.tap(find.byKey(const ValueKey('home-new-project')));
    await tester.pumpAndSettle();
    await tester.enterText(
      find.byKey(const ValueKey('new-project-name')),
      'Native Project',
    );
    await tester.tap(find.byKey(const ValueKey('confirm-new-project')));
    await tester.pump();
    final creationCompleted = await tester.runAsync(
      () => creation
          .then((_) => true)
          .timeout(const Duration(seconds: 30), onTimeout: () => false),
    );
    expect(
      creationCompleted,
      isTrue,
      reason:
          'Native project creation did not complete within 30 seconds at '
          '$projectPath; native bridge error: '
          '${gateway.lastError ?? "none recorded"}',
    );
    await _pumpUntilProjectPanelsLoaded(tester);

    final session = gateway.activeSession;
    final errorMessage = tester
        .widgetList<Text>(
          find.descendant(
            of: find.byType(SnackBar),
            matching: find.byType(Text),
          ),
        )
        .map((text) => text.data)
        .whereType<String>()
        .join(' | ');
    expect(
      session,
      isNotNull,
      reason: '$errorMessage; native bridge error: ${gateway.lastError}',
    );
    final initial = await gateway.summary(session!);
    expect(initial.name, 'Native Project');
    expect(initial.revision, BigInt.zero);
    expect(initial.dirty, isFalse);
    final descriptorPath = initial.descriptorPath;

    await tester.tap(find.byKey(const ValueKey('or-brand-home')));
    await tester.pumpAndSettle();
    await tester.tap(find.byKey(const ValueKey('nav-settings')));
    await tester.pumpAndSettle();
    await tester.tap(find.byKey(const ValueKey('settings-section-advanced')));
    await tester.pumpAndSettle();
    expect(find.text('Local CLI session'), findsOneWidget);
    expect(find.text('Available'), findsOneWidget);
    expect(find.text(descriptorPath), findsOneWidget);
    expect(find.textContaining('token'), findsNothing);
    expect(find.textContaining('--attach "<descriptor-path>"'), findsOneWidget);
    await tester.tap(
      find.byKey(const ValueKey('settings-open-editor-preview')),
    );
    await tester.pumpAndSettle();

    final events = <ProjectHostEvent>[];
    final eventSubscription = gateway.watch(session).listen(events.add);
    addTearDown(eventSubscription.cancel);

    await _renameProject(tester, 'From Flutter');
    expect((await gateway.summary(session)).revision, BigInt.one);
    expect(find.text('Unsaved changes'), findsOneWidget);

    await tester.tap(find.byKey(const ValueKey('workspace-undo')));
    await tester.pumpAndSettle();
    expect((await gateway.summary(session)).name, 'Native Project');
    expect((await gateway.summary(session)).revision, BigInt.two);

    await tester.tap(find.byKey(const ValueKey('workspace-redo')));
    await tester.pumpAndSettle();
    expect((await gateway.summary(session)).name, 'From Flutter');
    expect((await gateway.summary(session)).revision, BigInt.from(3));

    await tester.tap(find.byKey(const ValueKey('workspace-save')));
    await tester.pumpAndSettle();
    expect((await gateway.summary(session)).dirty, isFalse);
    expect((await gateway.summary(session)).revision, BigInt.from(3));

    await tester.tap(find.byKey(const ValueKey('workspace-close')));
    await tester.pumpAndSettle();
    expect(File(descriptorPath).existsSync(), isFalse);

    picker.openPath = projectPath;
    await tester.tap(find.byKey(const ValueKey('home-open-project')));
    await _pumpUntilProjectPanelsLoaded(tester);
    final reopened = await gateway.summary(gateway.activeSession!);
    expect(reopened.projectId, initial.projectId);
    expect(reopened.projectInstanceId, isNot(initial.projectInstanceId));
    expect(reopened.name, 'From Flutter');
    expect(reopened.revision, BigInt.from(3));
    expect(reopened.dirty, isFalse);
    expect(find.text('No timeline tracks'), findsOneWidget);

    await tester.tap(find.byKey(const ValueKey('workspace-close')));
    await tester.pumpAndSettle();
    await tester.runAsync(
      () => Future<void>.delayed(const Duration(milliseconds: 150)),
    );
    expect(events.map((event) => event.sequence).toList(), [
      BigInt.one,
      BigInt.two,
      BigInt.from(3),
      BigInt.from(4),
      BigInt.from(5),
    ]);
    expect(events.map((event) => event.kind).toList(), [
      'project_changed',
      'project_changed',
      'project_changed',
      'project_saved',
      'session_closing',
    ]);
  });

  testWidgets('native preview transport keeps exact time and explicit rate', (
    tester,
  ) async {
    // A fixed logical viewport: physicalSize alone depends on the host's
    // device pixel ratio, and a 2x host would lay the workspace out compact.
    tester.view.physicalSize = const Size(1280, 900);
    tester.view.devicePixelRatio = 1;
    addTearDown(tester.view.resetPhysicalSize);
    addTearDown(tester.view.resetDevicePixelRatio);
    final directory = Directory.systemTemp.createTempSync('or-preview-');
    addTearDown(() => directory.deleteSync(recursive: true));
    final gateway = _ObservedRustProjectGateway();
    const coreGateway = RustCoreGateway();
    await tester.pumpWidget(
      OrApp(
        gateway: coreGateway,
        projectGateway: gateway,
        projectFilePicker: _NativeProjectPicker(
          '${directory.path}/preview.orproj',
        ),
      ),
    );
    await tester.tap(find.byKey(const ValueKey('home-new-project')));
    await tester.pumpAndSettle();
    await tester.enterText(
      find.byKey(const ValueKey('new-project-name')),
      'Preview Project',
    );
    await tester.tap(find.byKey(const ValueKey('confirm-new-project')));
    await _pumpUntilProjectPanelsLoaded(tester);

    final session = gateway.activeSession!;
    expect(await OrViewerTexture.textureId(), isNotNull);
    final project = await gateway.summary(session);
    final createdPreview = await gateway.previewState(session);
    expect(
      createdPreview.sequenceFrameRate?.canonical,
      '30/1',
      reason: 'the create dialog starts a project at its default rate',
    );

    // Playback and stepping need a sequence rate. Clear the one the create
    // dialog applied so the refusal this test protects is actually exercised.
    final cleared = await gateway.setTimelineSequenceFrameRate(
      session,
      project,
      null,
    );
    expect(cleared.succeeded, isTrue);
    final clearedProject = await gateway.summary(session);
    expect(clearedProject.revision, project.revision + BigInt.one);
    expect(
      (await gateway.previewState(session)).sequenceFrameRate,
      isNull,
      reason: 'clearing the rate leaves the project without one',
    );

    final exactTime = ProjectRationalTime(BigInt.from(7), 15);
    final preview = await gateway.previewSeek(session, exactTime);
    expect(preview.position.canonical, '7/15');
    expect(preview.presentedTime?.canonical, '7/15');
    expect(preview.frameSequence, greaterThan(BigInt.zero));
    expect(preview.width, greaterThan(0));
    expect(preview.height, greaterThan(0));
    expect((await gateway.summary(session)).revision, clearedProject.revision);
    await expectLater(
      gateway.previewPlay(session),
      throwsA(
        isA<ProjectGatewayException>().having(
          (error) => error.code,
          'code',
          'SEQUENCE_FRAME_RATE_REQUIRED',
        ),
      ),
    );

    final configured = await gateway.setTimelineSequenceFrameRate(
      session,
      clearedProject,
      const ProjectRationalRate(24, 1),
    );
    expect(configured.succeeded, isTrue);
    expect(configured.view?.revision, clearedProject.revision + BigInt.one);
    final configuredPreview = await gateway.previewState(session);
    expect(configuredPreview.sequenceFrameRate?.canonical, '24/1');
    expect(configuredPreview.contentEnd, isNull);
    expect(tester.takeException(), isNull);
  });

  testWidgets(
    'native timeline bridge edits, history, and save reopen use one Rust host',
    (tester) async {
      final directory = Directory.systemTemp.createTempSync(
        'or-timeline-bridge-',
      );
      final projectPath = '${directory.path}/timeline-project.orproj';
      final missingSourcePath = '${directory.path}/offline-video.mov';
      await File(projectPath).writeAsString(
        jsonEncode(
          _offlineVideoTimelineProject(Uri.file(missingSourcePath).toString()),
        ),
      );
      final gateway = _ObservedRustProjectGateway();
      addTearDown(() async {
        final session = gateway.activeSession;
        if (session != null) {
          await gateway.close(session, discardUnsaved: true);
        }
        directory.deleteSync(recursive: true);
      });

      final session = await gateway.openProject(projectPath);
      var current = await gateway.summary(session);
      final originalProjectId = current.projectId;
      final originalInstanceId = current.projectInstanceId;
      final emptyTracks = await gateway.listTimelineTracks(session);
      expect(emptyTracks.items, isEmpty);
      expect(emptyTracks.projectId, originalProjectId);
      expect(emptyTracks.projectInstanceId, originalInstanceId);
      expect(emptyTracks.projectRevision, BigInt.zero);

      final mediaPage = await gateway.listMediaPage(
        session,
        offset: 0,
        limit: 10,
      );
      final media = mediaPage.items.single;
      expect(media.containerDuration?.canonical, '4/1');
      expect(media.firstVideoDuration?.canonical, '4/1');
      expect(media.firstAudioDuration, isNull);

      final added = await gateway.addTimelineTrack(
        session,
        current,
        ProjectTimelineTrackKind.video,
      );
      expect(added.succeeded, isTrue, reason: gateway.lastError?.toString());
      current = added.view!;
      expect(current.revision, BigInt.one);
      expect(current.projectId, originalProjectId);
      expect(current.projectInstanceId, originalInstanceId);
      final tracks = await gateway.listTimelineTracks(session);
      final track = tracks.items.single;
      expect(
        track.trackId,
        matches(
          RegExp(
            r'^[0-9a-f]{8}-[0-9a-f]{4}-4[0-9a-f]{3}-[89ab][0-9a-f]{3}-[0-9a-f]{12}$',
          ),
        ),
      );
      expect(track.kind, ProjectTimelineTrackKind.video);
      expect(track.clipCount, 0);
      expect(tracks.projectRevision, current.revision);

      final inserted = await gateway.insertTimelineClip(
        session,
        current,
        trackId: track.trackId,
        mediaId: media.mediaId,
        timelineStart: ProjectRationalTime(BigInt.zero, 1),
        sourceStart: ProjectRationalTime(BigInt.one, 2),
        duration: ProjectRationalTime(BigInt.from(2), 1),
      );
      expect(inserted.succeeded, isTrue);
      current = inserted.view!;
      expect(current.revision, BigInt.from(2));
      var page = await gateway.listTimelineClips(
        session,
        trackId: track.trackId,
        offset: 0,
        limit: 100,
      );
      final clip = page.items.single;
      expect(
        clip.clipId,
        matches(
          RegExp(
            r'^[0-9a-f]{8}-[0-9a-f]{4}-4[0-9a-f]{3}-[89ab][0-9a-f]{3}-[0-9a-f]{12}$',
          ),
        ),
      );
      expect(clip.mediaId, media.mediaId);
      expect(clip.timelineStart.canonical, '0/1');
      expect(clip.sourceStart!.canonical, '1/2');
      expect(clip.timelineDuration.canonical, '2/1');
      expect(page.projectRevision, current.revision);

      final undoneInsert = await gateway.undo(session, current);
      expect(undoneInsert.succeeded, isTrue);
      current = undoneInsert.view!;
      expect(current.revision, BigInt.from(3));
      expect(
        (await gateway.listTimelineClips(
          session,
          trackId: track.trackId,
          offset: 0,
          limit: 100,
        )).items,
        isEmpty,
      );

      final redoneInsert = await gateway.redo(session, current);
      expect(redoneInsert.succeeded, isTrue);
      current = redoneInsert.view!;
      expect(current.revision, BigInt.from(4));
      page = await gateway.listTimelineClips(
        session,
        trackId: track.trackId,
        offset: 0,
        limit: 100,
      );
      expect(page.items.single.clipId, clip.clipId);

      final snap = await gateway.resolveTimelineSnap(
        session,
        current,
        operation: ProjectTimelineSnapOperation.move,
        clipId: clip.clipId,
        targetTrackId: track.trackId,
        targetTime: ProjectRationalTime(BigInt.one, 16),
      );
      expect(snap.projectId, originalProjectId);
      expect(snap.projectInstanceId, originalInstanceId);
      expect(snap.projectRevision, current.revision);
      expect(snap.rawTargetTime.canonical, '1/16');
      expect(snap.resolvedTargetTime.canonical, '0/1');
      expect(snap.snapped, isTrue);
      expect(snap.targetKind, ProjectTimelineSnapTargetKind.timelineZero);

      final moved = await gateway.moveTimelineClip(
        session,
        current,
        clipId: clip.clipId,
        trackId: track.trackId,
        timelineStart: ProjectRationalTime(BigInt.from(3), 1),
      );
      expect(moved.succeeded, isTrue);
      current = moved.view!;
      expect(current.revision, BigInt.from(5));
      page = await gateway.listTimelineClips(
        session,
        trackId: track.trackId,
        offset: 0,
        limit: 100,
      );
      expect(page.items.single.clipId, clip.clipId);
      expect(page.items.single.mediaId, clip.mediaId);
      expect(page.items.single.sourceStart!.canonical, '1/2');
      expect(page.items.single.timelineDuration.canonical, '2/1');
      expect(page.items.single.timelineStart.canonical, '3/1');

      final noOpMove = await gateway.moveTimelineClip(
        session,
        current,
        clipId: clip.clipId,
        trackId: track.trackId,
        timelineStart: ProjectRationalTime(BigInt.from(3), 1),
      );
      expect(noOpMove.succeeded, isTrue);
      current = noOpMove.view!;
      expect(current.revision, BigInt.from(5));

      final trimmedStart = await gateway.trimTimelineClip(
        session,
        current,
        clipId: clip.clipId,
        edge: ProjectTimelineTrimEdge.start,
        timelineTime: ProjectRationalTime(BigInt.from(7), 2),
      );
      expect(trimmedStart.succeeded, isTrue);
      current = trimmedStart.view!;
      expect(current.revision, BigInt.from(6));
      page = await gateway.listTimelineClips(
        session,
        trackId: track.trackId,
        offset: 0,
        limit: 100,
      );
      expect(page.items.single.timelineStart.canonical, '7/2');
      expect(page.items.single.sourceStart!.canonical, '1/1');
      expect(page.items.single.timelineDuration.canonical, '3/2');

      final trimmedEnd = await gateway.trimTimelineClip(
        session,
        current,
        clipId: clip.clipId,
        edge: ProjectTimelineTrimEdge.end,
        timelineTime: ProjectRationalTime(BigInt.from(9), 2),
      );
      expect(trimmedEnd.succeeded, isTrue);
      current = trimmedEnd.view!;
      expect(current.revision, BigInt.from(7));
      page = await gateway.listTimelineClips(
        session,
        trackId: track.trackId,
        offset: 0,
        limit: 100,
      );
      expect(
        page.items.single.timelineStart
            .add(page.items.single.timelineDuration)
            .canonical,
        '9/2',
      );
      expect(page.items.single.timelineDuration.canonical, '1/1');

      final noOpTrim = await gateway.trimTimelineClip(
        session,
        current,
        clipId: clip.clipId,
        edge: ProjectTimelineTrimEdge.end,
        timelineTime: ProjectRationalTime(BigInt.from(9), 2),
      );
      expect(noOpTrim.succeeded, isTrue);
      current = noOpTrim.view!;
      expect(current.revision, BigInt.from(7));

      final split = await gateway.splitTimelineClip(
        session,
        current,
        clipId: clip.clipId,
        timelineTime: ProjectRationalTime(BigInt.from(4), 1),
      );
      expect(split.succeeded, isTrue);
      current = split.view!;
      expect(current.revision, BigInt.from(8));
      page = await gateway.listTimelineClips(
        session,
        trackId: track.trackId,
        offset: 0,
        limit: 100,
      );
      expect(page.items, hasLength(2));
      final rightClip = page.items.singleWhere(
        (candidate) => candidate.clipId != clip.clipId,
      );
      expect(rightClip.timelineStart.canonical, '4/1');
      expect(rightClip.sourceStart!.canonical, '3/2');
      expect(rightClip.timelineDuration.canonical, '1/2');

      final insertedLater = await gateway.insertTimelineClip(
        session,
        current,
        trackId: track.trackId,
        mediaId: media.mediaId,
        timelineStart: ProjectRationalTime(BigInt.from(6), 1),
        sourceStart: ProjectRationalTime(BigInt.zero, 1),
        duration: ProjectRationalTime(BigInt.one, 1),
      );
      expect(insertedLater.succeeded, isTrue);
      current = insertedLater.view!;
      expect(current.revision, BigInt.from(9));
      page = await gateway.listTimelineClips(
        session,
        trackId: track.trackId,
        offset: 0,
        limit: 100,
      );
      expect(page.items, hasLength(3));
      final laterClip = page.items.singleWhere(
        (candidate) =>
            candidate.clipId != clip.clipId &&
            candidate.clipId != rightClip.clipId,
      );
      expect(laterClip.timelineStart.canonical, '6/1');

      final rippleDeleted = await gateway.rippleDeleteTimelineClip(
        session,
        current,
        rightClip.clipId,
      );
      expect(rippleDeleted.succeeded, isTrue);
      current = rippleDeleted.view!;
      expect(current.revision, BigInt.from(10));
      page = await gateway.listTimelineClips(
        session,
        trackId: track.trackId,
        offset: 0,
        limit: 100,
      );
      expect(page.items, hasLength(2));
      expect(page.items[0].clipId, clip.clipId);
      expect(page.items[0].timelineStart.canonical, '7/2');
      expect(page.items[1].clipId, laterClip.clipId);
      expect(page.items[1].timelineStart.canonical, '11/2');

      final undoneRipple = await gateway.undo(session, current);
      expect(undoneRipple.succeeded, isTrue);
      current = undoneRipple.view!;
      expect(current.revision, BigInt.from(11));
      page = await gateway.listTimelineClips(
        session,
        trackId: track.trackId,
        offset: 0,
        limit: 100,
      );
      expect(page.items, hasLength(3));
      expect(page.items[1].clipId, rightClip.clipId);
      expect(page.items[2].timelineStart.canonical, '6/1');

      final redoneRipple = await gateway.redo(session, current);
      expect(redoneRipple.succeeded, isTrue);
      current = redoneRipple.view!;
      expect(current.revision, BigInt.from(12));
      expect(
        (await gateway.listTimelineClips(
          session,
          trackId: track.trackId,
          offset: 0,
          limit: 100,
        )).items,
        hasLength(2),
      );
      final initialVisual = await gateway.getTimelineClipVisualSettings(
        session,
        current,
        trackId: track.trackId,
        clipId: clip.clipId,
      );
      expect(initialVisual.xMilliCanvas, 0);
      expect(initialVisual.scaleXMilli, 1000);
      expect(initialVisual.opacityBasisPoints, 10000);
      final visualSettings = ProjectTimelineVisualSettings(
        xMilliCanvas: 250,
        yMilliCanvas: -125,
        scaleXMilli: 1500,
        scaleYMilli: 750,
        rotationMilliDegrees: 15000,
        anchorXBasisPoints: 2500,
        anchorYBasisPoints: 7500,
        cropLeftBasisPoints: 1000,
        cropTopBasisPoints: 2000,
        cropRightBasisPoints: 500,
        cropBottomBasisPoints: 1500,
        opacityBasisPoints: 6250,
        // A compositing mode, a mask and a key: the three fields a viewer move
        // used to reset, because the gateway wrote them unconditionally with the
        // defaults a hand-written copy carried.
        blend: ProjectTimelineBlend.screen,
        mask: const ProjectTimelineMask(
          shape: ProjectMaskShape.ellipse,
          centreXBasisPoints: 3000,
          centreYBasisPoints: 7000,
          widthBasisPoints: 4000,
          heightBasisPoints: 2500,
          rotationMilliDegrees: 15000,
          featherBasisPoints: 800,
          inverted: true,
        ),
        chromaKey: const ProjectTimelineChromaKey(
          red: 12,
          green: 200,
          blue: 30,
          similarityBasisPoints: 2500,
          smoothnessBasisPoints: 900,
          spillBasisPoints: 4000,
        ),
        updateBlend: true,
        updateMask: true,
        updateChromaKey: true,
        brightnessAmountMilli: 500,
        contrastAmountMilli: 1250,
        saturationAmountMilli: 750,
        gaussianBlurRadiusMilli: 1000,
        transitionIn: ProjectTimelineTransition.crossDissolve,
        transitionInDuration: ProjectRationalTime(BigInt.one, 2),
        transitionOut: ProjectTimelineTransition.wipe,
        transitionOutDuration: ProjectRationalTime(BigInt.one, 4),
        modifiedEffects: {
          ProjectTimelineEffectKind.brightness,
          ProjectTimelineEffectKind.contrast,
          ProjectTimelineEffectKind.saturation,
          ProjectTimelineEffectKind.gaussianBlur,
        },
        updateTransitionIn: true,
        updateTransitionOut: true,
      );
      final visualUpdate = await gateway.updateTimelineClipVisualSettings(
        session,
        current,
        trackId: track.trackId,
        clipId: clip.clipId,
        settings: visualSettings,
      );
      expect(visualUpdate.succeeded, isTrue);
      current = visualUpdate.view!;
      expect(current.revision, BigInt.from(13));
      final updatedVisual = await gateway.getTimelineClipVisualSettings(
        session,
        current,
        trackId: track.trackId,
        clipId: clip.clipId,
      );
      expect(updatedVisual.xMilliCanvas, visualSettings.xMilliCanvas);
      expect(updatedVisual.yMilliCanvas, visualSettings.yMilliCanvas);
      expect(updatedVisual.scaleXMilli, visualSettings.scaleXMilli);
      expect(updatedVisual.scaleYMilli, visualSettings.scaleYMilli);
      expect(
        updatedVisual.rotationMilliDegrees,
        visualSettings.rotationMilliDegrees,
      );
      expect(
        updatedVisual.anchorXBasisPoints,
        visualSettings.anchorXBasisPoints,
      );
      expect(
        updatedVisual.anchorYBasisPoints,
        visualSettings.anchorYBasisPoints,
      );
      expect(
        updatedVisual.cropLeftBasisPoints,
        visualSettings.cropLeftBasisPoints,
      );
      expect(
        updatedVisual.cropTopBasisPoints,
        visualSettings.cropTopBasisPoints,
      );
      expect(
        updatedVisual.cropRightBasisPoints,
        visualSettings.cropRightBasisPoints,
      );
      expect(
        updatedVisual.cropBottomBasisPoints,
        visualSettings.cropBottomBasisPoints,
      );
      expect(
        updatedVisual.opacityBasisPoints,
        visualSettings.opacityBasisPoints,
      );
      expect(updatedVisual.brightnessAmountMilli, 500);
      expect(updatedVisual.contrastAmountMilli, 1250);
      expect(updatedVisual.saturationAmountMilli, 750);
      expect(updatedVisual.gaussianBlurRadiusMilli, 1000);
      expect(updatedVisual.blend, ProjectTimelineBlend.screen);
      expect(updatedVisual.mask, visualSettings.mask);
      expect(updatedVisual.chromaKey, visualSettings.chromaKey);
      expect(
        updatedVisual.transitionIn,
        ProjectTimelineTransition.crossDissolve,
      );
      expect(updatedVisual.transitionInDuration!.canonical, '1/2');
      expect(updatedVisual.transitionOut, ProjectTimelineTransition.wipe);
      expect(updatedVisual.transitionOutDuration!.canonical, '1/4');

      // A viewer move states a position and nothing else. Until 2026-11-21 it
      // also stored the mask, the blend mode and the key colour of a value it
      // rebuilt by hand, so dragging a graded clip cleared its grade. This is the
      // same command the overlay sends: no `update*` flag, so nothing but the
      // transform may change.
      final nudged = await gateway.updateTimelineClipVisualSettings(
        session,
        current,
        trackId: track.trackId,
        clipId: clip.clipId,
        settings: withTransform(
          updatedVisual,
          xMilliCanvas: updatedVisual.xMilliCanvas + 120,
        ),
      );
      expect(nudged.succeeded, isTrue);
      current = nudged.view!;
      expect(current.revision, BigInt.from(14));
      final movedVisual = await gateway.getTimelineClipVisualSettings(
        session,
        current,
        trackId: track.trackId,
        clipId: clip.clipId,
      );
      expect(movedVisual.xMilliCanvas, updatedVisual.xMilliCanvas + 120);
      expect(movedVisual.blend, ProjectTimelineBlend.screen);
      expect(movedVisual.mask, updatedVisual.mask);
      expect(movedVisual.chromaKey, updatedVisual.chromaKey);
      expect(movedVisual.brightnessAmountMilli, 500);
      // The rest of the update is a full statement either way, so the value the
      // move carried is what the clip holds: the move must not have changed the
      // transform it was not asked about either.
      expect(movedVisual.scaleXMilli, updatedVisual.scaleXMilli);
      expect(
        movedVisual.rotationMilliDegrees,
        updatedVisual.rotationMilliDegrees,
      );

      // A pixelate applied to a clip that does not carry one yet is the append
      // arm of the same command. Until 2026-11-22 the bridge's table of "which
      // effect did this caller name" stopped one kind short of the last one it
      // could build, so this call answered success and stored nothing: the size
      // was in the view, the clip was unchanged, and the only symptom was a
      // picture that never changed.
      final pixelated = await gateway.updateTimelineClipVisualSettings(
        session,
        current,
        trackId: track.trackId,
        clipId: clip.clipId,
        settings: movedVisual.copyWith(
          pixelateSizeMilli: 24000,
          modifiedEffects: {ProjectTimelineEffectKind.pixelate},
        ),
      );
      expect(pixelated.succeeded, isTrue);
      current = pixelated.view!;
      expect(current.revision, BigInt.from(15));
      final blockVisual = await gateway.getTimelineClipVisualSettings(
        session,
        current,
        trackId: track.trackId,
        clipId: clip.clipId,
      );
      expect(
        blockVisual.pixelateSizeMilli,
        24000,
        reason: 'a named block size must reach the clip',
      );
      expect(
        blockVisual.effectStack,
        contains(ProjectTimelineEffectKind.pixelate.index + 1),
        reason: 'the pixelate must be an entry in the stack, not only a value',
      );
      // And it keeps what it did not name.
      expect(blockVisual.brightnessAmountMilli, 500);
      expect(blockVisual.blend, ProjectTimelineBlend.screen);

      final trackState = await gateway.setTimelineTrackState(
        session,
        current,
        trackId: track.trackId,
        state: const ProjectTimelineTrackState(
          locked: true,
          visible: false,
          muted: false,
          solo: true,
        ),
      );
      expect(trackState.succeeded, isTrue);
      current = trackState.view!;
      expect(current.revision, BigInt.from(16));
      final updatedTrack = (await gateway.listTimelineTracks(session))
          .items
          .single;
      expect(updatedTrack.state.locked, isTrue);
      expect(updatedTrack.state.visible, isFalse);
      expect(updatedTrack.state.solo, isTrue);
      expect(
        (await gateway.listMediaPage(session, offset: 0, limit: 10)).items,
        hasLength(1),
      );

      final saved = await gateway.save(session);
      expect(saved.succeeded, isTrue);
      expect(saved.view?.revision, BigInt.from(16));
      expect(saved.view?.dirty, isFalse);
      await gateway.close(session, discardUnsaved: false);

      final reopenedSession = await gateway.openProject(projectPath);
      final reopened = await gateway.summary(reopenedSession);
      expect(reopened.projectId, originalProjectId);
      expect(reopened.projectInstanceId, isNot(originalInstanceId));
      expect(reopened.revision, BigInt.from(16));
      expect(reopened.dirty, isFalse);
      final reopenedTracks = await gateway.listTimelineTracks(reopenedSession);
      expect(reopenedTracks.items.single.trackId, track.trackId);
      expect(reopenedTracks.items.single.kind, ProjectTimelineTrackKind.video);
      expect(reopenedTracks.items.single.state.locked, isTrue);
      expect(reopenedTracks.items.single.state.visible, isFalse);
      expect(reopenedTracks.items.single.state.solo, isTrue);
      final reopenedVisual = await gateway.getTimelineClipVisualSettings(
        reopenedSession,
        reopened,
        trackId: track.trackId,
        clipId: clip.clipId,
      );
      expect(reopenedVisual.xMilliCanvas, visualSettings.xMilliCanvas + 120);
      expect(reopenedVisual.yMilliCanvas, visualSettings.yMilliCanvas);
      expect(reopenedVisual.scaleXMilli, visualSettings.scaleXMilli);
      expect(reopenedVisual.scaleYMilli, visualSettings.scaleYMilli);
      expect(
        reopenedVisual.rotationMilliDegrees,
        visualSettings.rotationMilliDegrees,
      );
      expect(
        reopenedVisual.anchorXBasisPoints,
        visualSettings.anchorXBasisPoints,
      );
      expect(
        reopenedVisual.anchorYBasisPoints,
        visualSettings.anchorYBasisPoints,
      );
      expect(
        reopenedVisual.cropLeftBasisPoints,
        visualSettings.cropLeftBasisPoints,
      );
      expect(
        reopenedVisual.cropTopBasisPoints,
        visualSettings.cropTopBasisPoints,
      );
      expect(
        reopenedVisual.cropRightBasisPoints,
        visualSettings.cropRightBasisPoints,
      );
      expect(
        reopenedVisual.cropBottomBasisPoints,
        visualSettings.cropBottomBasisPoints,
      );
      expect(
        reopenedVisual.opacityBasisPoints,
        visualSettings.opacityBasisPoints,
      );
      expect(reopenedVisual.brightnessAmountMilli, 500);
      expect(reopenedVisual.contrastAmountMilli, 1250);
      expect(reopenedVisual.saturationAmountMilli, 750);
      expect(reopenedVisual.gaussianBlurRadiusMilli, 1000);
      expect(reopenedVisual.blend, ProjectTimelineBlend.screen);
      // The pixelate survived the save and the reopen, which is the half a
      // bridge-only lane cannot see: the entry was in the stack, so it is in
      // the file.
      expect(reopenedVisual.pixelateSizeMilli, 24000);
      expect(
        reopenedVisual.effectStack,
        contains(ProjectTimelineEffectKind.pixelate.index + 1),
      );
      expect(reopenedVisual.mask, visualSettings.mask);
      expect(reopenedVisual.chromaKey, visualSettings.chromaKey);
      expect(
        reopenedVisual.transitionIn,
        ProjectTimelineTransition.crossDissolve,
      );
      expect(reopenedVisual.transitionInDuration!.canonical, '1/2');
      expect(reopenedVisual.transitionOut, ProjectTimelineTransition.wipe);
      expect(reopenedVisual.transitionOutDuration!.canonical, '1/4');
      final reopenedClips = (await gateway.listTimelineClips(
        reopenedSession,
        trackId: track.trackId,
        offset: 0,
        limit: 100,
      )).items;
      expect(reopenedClips, hasLength(2));
      expect(reopenedClips[0].clipId, clip.clipId);
      expect(reopenedClips[0].timelineStart.canonical, '7/2');
      expect(reopenedClips[1].clipId, laterClip.clipId);
      expect(reopenedClips[1].timelineStart.canonical, '11/2');
      expect(
        (await gateway.listMediaPage(
          reopenedSession,
          offset: 0,
          limit: 10,
        )).items.single.mediaId,
        media.mediaId,
      );
      final historyAfterReopen = await gateway.undo(reopenedSession, reopened);
      expect(historyAfterReopen.succeeded, isFalse);
      expect(historyAfterReopen.errorCode, 'NOTHING_TO_UNDO');
    },
  );

  testWidgets(
    'native media bridge persists offline media through undo and save',
    (tester) async {
      final directory = Directory.systemTemp.createTempSync('or-media-bridge-');
      final projectPath = '${directory.path}/media-project.orproj';
      final missingSourcePath = '${directory.path}/offline-source.mkv';
      await File(projectPath).writeAsString(
        jsonEncode(
          _offlineMediaProject(Uri.file(missingSourcePath).toString()),
        ),
      );
      final gateway = _ObservedRustProjectGateway();
      addTearDown(() async {
        final session = gateway.activeSession;
        if (session != null) {
          await gateway.close(session, discardUnsaved: true);
        }
        directory.deleteSync(recursive: true);
      });

      final session = await gateway.openProject(projectPath);
      final original = await gateway.listMediaPage(
        session,
        offset: 0,
        limit: 50,
      );
      expect(original.items, hasLength(1));
      expect(
        original.items.single.mediaId,
        '22222222-2222-4222-8222-222222222222',
      );
      expect(original.items.single.formatNames, ['matroska']);
      expect(
        original.items.single.sourceUri,
        Uri.file(missingSourcePath).toString(),
      );
      expect(File(missingSourcePath).existsSync(), isFalse);

      final thumbnailRequest = await gateway.requestMediaThumbnail(
        session,
        original.items.single.mediaId,
      );
      expect(thumbnailRequest.kind, ProjectMediaArtifactKind.thumbnail);
      expect(
        thumbnailRequest.state,
        ProjectMediaArtifactRequestState.notApplicable,
      );
      expect(thumbnailRequest.cacheKey, isNull);
      final waveformRequest = await gateway.requestMediaWaveform(
        session,
        original.items.single.mediaId,
      );
      expect(waveformRequest.kind, ProjectMediaArtifactKind.waveform);
      expect(
        waveformRequest.state,
        ProjectMediaArtifactRequestState.notApplicable,
      );
      expect((await gateway.summary(session)).revision, BigInt.zero);
      await expectLater(
        gateway.readMediaArtifact(
          session,
          kind: ProjectMediaArtifactKind.thumbnail,
          cacheKey: 'A' * 64,
        ),
        throwsA(
          isA<ProjectGatewayException>().having(
            (error) => error.code,
            'code',
            'INVALID_CACHE_KEY',
          ),
        ),
      );

      final removed = await gateway.removeMedia(
        session,
        await gateway.summary(session),
        original.items.single.mediaId,
      );
      expect(removed.succeeded, isTrue);
      expect(
        (await gateway.listMediaPage(session, offset: 0, limit: 50)).items,
        isEmpty,
      );

      final undone = await gateway.undo(session, removed.view!);
      expect(undone.succeeded, isTrue);
      final restored = await gateway.listMediaPage(
        session,
        offset: 0,
        limit: 50,
      );
      expect(restored.items.single.mediaId, original.items.single.mediaId);
      expect(restored.items.single.sourceUri, original.items.single.sourceUri);
      expect(
        restored.items.single.formatNames,
        original.items.single.formatNames,
      );

      final saved = await gateway.save(session);
      expect(saved.succeeded, isTrue);
      expect(saved.view?.dirty, isFalse);
      await gateway.close(session, discardUnsaved: false);

      final reopenedSession = await gateway.openProject(projectPath);
      final reopened = await gateway.listMediaPage(
        reopenedSession,
        offset: 0,
        limit: 50,
      );
      expect(reopened.items, hasLength(1));
      expect(reopened.items.single.mediaId, original.items.single.mediaId);
      expect(reopened.items.single.sourceUri, original.items.single.sourceUri);
      expect(reopened.items.single.formatNames, ['matroska']);
      expect((await gateway.summary(reopenedSession)).dirty, isFalse);
      expect(File(missingSourcePath).existsSync(), isFalse);
    },
  );
}

Map<String, Object?> _offlineMediaProject(String sourceUri) => {
  'format': 'opencut-reinforced-project',
  'schema_version': 2,
  'project': {
    'id': '01234567-89ab-4def-8123-456789abcdef',
    'revision': 0,
    'name': 'Offline media fixture',
    'media': [
      {
        'id': '22222222-2222-4222-8222-222222222222',
        'source': {'kind': 'local_file', 'uri': sourceUri},
        'metadata': {
          'format_names': ['matroska'],
          'duration': null,
          'file_size_bytes': 0,
          'streams': [],
        },
      },
    ],
  },
};

Map<String, Object?> _offlineVideoTimelineProject(String sourceUri) => {
  'format': 'opencut-reinforced-project',
  'schema_version': 3,
  'project': {
    'id': '01234567-89ab-4def-8123-456789abcdef',
    'revision': 0,
    'name': 'Offline video timeline fixture',
    'media': [
      {
        'id': '22222222-2222-4222-8222-222222222222',
        'source': {'kind': 'local_file', 'uri': sourceUri},
        'metadata': {
          'format_names': ['mov'],
          'duration': {'numerator': 4, 'denominator': 1},
          'file_size_bytes': 0,
          'streams': [
            {
              'kind': 'video',
              'metadata': {
                'index': 0,
                'codec_name': 'h264',
                'width': 1920,
                'height': 1080,
                'pixel_format': 'yuv420p',
                'average_frame_rate': {'numerator': 24, 'denominator': 1},
                'duration': {'numerator': 4, 'denominator': 1},
              },
            },
          ],
        },
      },
    ],
    'timeline': {'tracks': []},
  },
};

Future<void> _renameProject(WidgetTester tester, String name) async {
  await tester.tap(find.byKey(const ValueKey('workspace-rename')));
  await tester.pumpAndSettle();
  await tester.enterText(
    find.byKey(const ValueKey('rename-project-name')),
    name,
  );
  await tester.tap(find.byKey(const ValueKey('confirm-rename-project')));
  await tester.pumpAndSettle();
  expect(
    tester
        .widget<Text>(find.byKey(const ValueKey('workspace-project-name')))
        .data,
    name,
  );
}

Future<void> _pumpUntilFinder(
  WidgetTester tester,
  Finder finder, {
  required Duration timeout,
}) async {
  final deadline = DateTime.now().add(timeout);
  while (DateTime.now().isBefore(deadline)) {
    await tester.pump(const Duration(milliseconds: 100));
    if (tester.any(finder)) return;
  }
  fail('Timed out waiting for $finder after $timeout.');
}

Future<void> _pumpUntilFinderOrSnackBar(
  WidgetTester tester,
  Finder finder, {
  required Duration timeout,
}) async {
  final deadline = DateTime.now().add(timeout);
  final snackBars = find.byType(SnackBar);
  while (DateTime.now().isBefore(deadline)) {
    await tester.pump(const Duration(milliseconds: 100));
    if (tester.any(finder)) return;
    if (tester.any(snackBars)) {
      final content = tester.widget<SnackBar>(snackBars.first).content;
      final message = content is Text ? content.data : content.toString();
      fail('Local transcription stopped before review: $message');
    }
  }
  final dialog = find.byType(AlertDialog);
  final statusText = tester
      .widgetList<Text>(
        find.descendant(of: dialog, matching: find.byType(Text)),
      )
      .map((text) => text.data)
      .whereType<String>()
      .join(' | ');
  fail(
    'Timed out waiting for $finder after $timeout. '
    'Active dialog status: ${statusText.isEmpty ? 'none' : statusText}.',
  );
}

Future<void> _pumpUntilMediaLoaded(WidgetTester tester, String mediaId) async {
  final actions = find.byKey(ValueKey('media-actions-$mediaId'));
  for (var attempt = 0; attempt < 300; attempt++) {
    if (tester.any(actions)) return;
    await tester.pump(const Duration(milliseconds: 100));
  }
  fail('The opened project media $mediaId did not appear in the workspace.');
}

Future<void> _pumpUntilMediaCaptionsAction(
  WidgetTester tester,
  String mediaId,
) async {
  final actions = find.byKey(ValueKey('media-actions-$mediaId'));
  final captionAction = ValueKey('media-generate-captions-$mediaId');
  for (var attempt = 0; attempt < 300; attempt++) {
    if (tester.any(actions)) {
      final menu = tester.widget<PopupMenuButton<String>>(actions);
      final context = tester.element(actions);
      if (menu
          .itemBuilder(context)
          .any(
            (entry) =>
                entry is PopupMenuItem<String> && entry.key == captionAction,
          )) {
        return;
      }
    }
    await tester.pump(const Duration(milliseconds: 100));
  }
  fail(
    'Generate Captions did not become available after reopening media $mediaId. '
    'Saved audio details were checked before opening the workspace.',
  );
}

Future<void> _pumpUntilProjectPanelsLoaded(WidgetTester tester) async {
  // Keyed, not copy-based: the empty-panel wording is design-facing and has
  // already drifted once, which turned a copy edit into a red macOS job.
  final noMedia = find.byKey(const ValueKey('media-library-empty'));
  final noTracks = find.byKey(const ValueKey('timeline-empty-add-video'));
  for (var attempt = 0; attempt < 300; attempt++) {
    if (tester.any(noMedia) && tester.any(noTracks)) {
      return;
    }
    await tester.pump(const Duration(milliseconds: 100));
  }
  final visible = tester
      .widgetList<Text>(find.byType(Text))
      .map((text) => text.data)
      .whereType<String>()
      .toSet()
      .join(' / ');
  fail(
    'The native project workspace did not finish loading its empty panels. '
    'visible="$visible"',
  );
}

class _NativeProjectPicker implements ProjectFilePicker {
  @override
  Future<String?> openTimelineFile() async => null;

  _NativeProjectPicker(this.projectPath);

  final String projectPath;
  String? openPath;

  @override
  bool get isSupported => true;

  @override
  bool get supportsMediaImport => true;

  @override
  bool get supportsExport => true;

  @override
  Future<List<String>> openMediaFolderPaths() async => const [];

  @override
  Future<String?> openProjectPath() async => openPath;

  @override
  Future<String> restoreRecentProject(
    String path, {
    String? documentUri,
  }) async => path;

  @override
  String? projectDocumentUriFor(String path) => null;

  @override
  Future<List<String>> openMediaSources() async => const [];

  @override
  Future<List<String>> openMediaFolderSources() async => const [];

  @override
  Future<String?> saveProjectPath({required String suggestedName}) async =>
      projectPath;

  @override
  Future<String?> saveExportPath({
    required String suggestedName,
    required ExportProfile profile,
  }) async => null;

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

Uint8List _silentWave({required int sampleRate, required int frames}) {
  final sampleBytes = frames * 2;
  final bytes = Uint8List(44 + sampleBytes);
  void writeAscii(int offset, String value) {
    bytes.setRange(offset, offset + value.length, value.codeUnits);
  }

  void writeU16(int offset, int value) {
    bytes[offset] = value & 0xff;
    bytes[offset + 1] = (value >> 8) & 0xff;
  }

  void writeU32(int offset, int value) {
    for (var byte = 0; byte < 4; byte++) {
      bytes[offset + byte] = (value >> (8 * byte)) & 0xff;
    }
  }

  writeAscii(0, 'RIFF');
  writeU32(4, 36 + sampleBytes);
  writeAscii(8, 'WAVE');
  writeAscii(12, 'fmt ');
  writeU32(16, 16);
  writeU16(20, 1);
  writeU16(22, 1);
  writeU32(24, sampleRate);
  writeU32(28, sampleRate * 2);
  writeU16(32, 2);
  writeU16(34, 16);
  writeAscii(36, 'data');
  writeU32(40, sampleBytes);
  return bytes;
}

class _ObservedRustProjectGateway implements ProjectGateway {
  @override
  Future<ProjectMissingMediaRelinkResult> relinkMissingMedia(
    ProjectSessionHandle session,
    ProjectReadModel current,
    List<String> candidatePaths,
  ) => _gateway.relinkMissingMedia(session, current, candidatePaths);

  int reversedCalls = 0;
  bool? lastReversed;
  int frozenCalls = 0;
  bool? lastFrozen;
  ProjectSessionHandle? activeSession;
  Object? lastError;
  final Completer<void> _projectCreationCompletion = Completer<void>();
  Future<void> get projectCreationCompletion =>
      _projectCreationCompletion.future;
  static const _gateway = RustProjectGateway();

  @override
  Future<ProjectSessionHandle> createProject(String path, String name) async {
    try {
      return activeSession = await _gateway.createProject(path, name);
    } catch (error) {
      lastError = error;
      rethrow;
    } finally {
      _projectCreationCompletion.complete();
    }
  }

  @override
  Future<ProjectSessionHandle> openProject(String path) async =>
      activeSession = await _gateway.openProject(path);

  @override
  Future<ProjectReadModel> summary(ProjectSessionHandle session) =>
      _gateway.summary(session);

  @override
  Future<ProjectPreviewState> previewState(ProjectSessionHandle session) =>
      _gateway.previewState(session);

  @override
  Future<ProjectPreviewState> previewSeek(
    ProjectSessionHandle session,
    ProjectRationalTime position,
  ) => _gateway.previewSeek(session, position);

  @override
  Future<ProjectPreviewState> previewResetMeters(
    ProjectSessionHandle session,
  ) => _gateway.previewResetMeters(session);

  @override
  Future<ProjectLoudnessCorrection?> previewLoudnessCorrection(
    ProjectSessionHandle session, {
    ProjectLoudnessTarget target = ProjectLoudnessTarget.broadcast,
  }) => _gateway.previewLoudnessCorrection(session, target: target);

  @override
  Future<ProjectPreviewState> previewPlay(ProjectSessionHandle session) =>
      _gateway.previewPlay(session);

  @override
  Future<ProjectPreviewState> previewPause(ProjectSessionHandle session) =>
      _gateway.previewPause(session);

  @override
  Future<ProjectPreviewState> previewStep(
    ProjectSessionHandle session,
    ProjectPreviewFrameStep direction,
  ) => _gateway.previewStep(session, direction);

  @override
  Future<ProjectPreviewState> previewTick(ProjectSessionHandle session) =>
      _gateway.previewTick(session);

  @override
  Future<ProjectActionResult> setTimelineSequenceFrameRate(
    ProjectSessionHandle session,
    ProjectReadModel current,
    ProjectRationalRate? sequenceFrameRate,
  ) => _gateway.setTimelineSequenceFrameRate(
    session,
    current,
    sequenceFrameRate,
  );

  @override
  Future<ProjectActionResult> rename(
    ProjectSessionHandle session,
    ProjectReadModel current,
    String name,
  ) => _gateway.rename(session, current, name);

  @override
  Future<ProjectActionResult> undo(
    ProjectSessionHandle session,
    ProjectReadModel current,
  ) => _gateway.undo(session, current);

  @override
  Future<ProjectActionResult> redo(
    ProjectSessionHandle session,
    ProjectReadModel current,
  ) => _gateway.redo(session, current);

  @override
  Future<ProjectMediaPage> listMediaPage(
    ProjectSessionHandle session, {
    required int offset,
    required int limit,
    String? query,
  }) => _gateway.listMediaPage(
    session,
    offset: offset,
    limit: limit,
    query: query,
  );

  @override
  Future<List<String>> projectAssetCredits(ProjectSessionHandle session) =>
      _gateway.projectAssetCredits(session);

  @override
  Future<DeliveryReceipt?> deliveryReceipt(
    ProjectSessionHandle session,
    String destination,
  ) => _gateway.deliveryReceipt(session, destination);

  @override
  Future<ProjectTimelineTracks> listTimelineTracks(
    ProjectSessionHandle session,
  ) => _gateway.listTimelineTracks(session);

  @override
  Future<ProjectTimelineClipPage> listTimelineClips(
    ProjectSessionHandle session, {
    required String trackId,
    required int offset,
    required int limit,
  }) => _gateway.listTimelineClips(
    session,
    trackId: trackId,
    offset: offset,
    limit: limit,
  );

  @override
  Future<ProjectTimelineVisualSettings> getTimelineClipVisualSettings(
    ProjectSessionHandle session,
    ProjectReadModel current, {
    required String trackId,
    required String clipId,
  }) => _gateway.getTimelineClipVisualSettings(
    session,
    current,
    trackId: trackId,
    clipId: clipId,
  );

  @override
  Future<ProjectActionResult> updateTimelineClipVisualSettings(
    ProjectSessionHandle session,
    ProjectReadModel current, {
    required String trackId,
    required String clipId,
    required ProjectTimelineVisualSettings settings,
  }) => _gateway.updateTimelineClipVisualSettings(
    session,
    current,
    trackId: trackId,
    clipId: clipId,
    settings: settings,
  );

  @override
  Future<ProjectTimelineAudioSettings> getTimelineClipAudioSettings(
    ProjectSessionHandle session,
    ProjectReadModel current, {
    required String trackId,
    required String clipId,
  }) => _gateway.getTimelineClipAudioSettings(
    session,
    current,
    trackId: trackId,
    clipId: clipId,
  );

  @override
  Future<ProjectActionResult> updateTimelineClipAudioSettings(
    ProjectSessionHandle session,
    ProjectReadModel current, {
    required String trackId,
    required String clipId,
    required ProjectTimelineAudioSettings settings,
  }) => _gateway.updateTimelineClipAudioSettings(
    session,
    current,
    trackId: trackId,
    clipId: clipId,
    settings: settings,
  );

  @override
  Future<ProjectClipAnimation> getTimelineClipAnimation(
    ProjectSessionHandle session,
    ProjectReadModel current, {
    required String trackId,
    required String clipId,
  }) => _gateway.getTimelineClipAnimation(
    session,
    current,
    trackId: trackId,
    clipId: clipId,
  );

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
  }) => _gateway.previewClipTransition(
    handle,
    current,
    trackId: trackId,
    clipId: clipId,
    kind: kind,
    progressBasisPoints: progressBasisPoints,
    width: width,
    height: height,
  );

  @override
  Future<ProjectClipTracking> trackTimelineClip(
    ProjectSessionHandle session,
    ProjectReadModel current, {
    required String trackId,
    required String clipId,
    required bool stabilise,
    int strideFrames = 1,
  }) => _gateway.trackTimelineClip(
    session,
    current,
    trackId: trackId,
    clipId: clipId,
    stabilise: stabilise,
    strideFrames: strideFrames,
  );

  @override
  Future<ProjectActionResult> updateTimelineClipAnimation(
    ProjectSessionHandle session,
    ProjectReadModel current, {
    required String trackId,
    required String clipId,
    required ProjectClipAnimation animation,
  }) => _gateway.updateTimelineClipAnimation(
    session,
    current,
    trackId: trackId,
    clipId: clipId,
    animation: animation,
  );

  @override
  Future<ProjectActionResult> updateTimelineClipPlaybackRate(
    ProjectSessionHandle session,
    ProjectReadModel current, {
    required String trackId,
    required String clipId,
    required ProjectRationalRate rate,
  }) => _gateway.updateTimelineClipPlaybackRate(
    session,
    current,
    trackId: trackId,
    clipId: clipId,
    rate: rate,
  );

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
    ProjectSessionHandle session, {
    required int offset,
    required int limit,
  }) => _gateway.listTimelineMarkers(session, offset: offset, limit: limit);

  @override
  Future<ProjectTimelineSnapResult> resolveTimelineSnap(
    ProjectSessionHandle session,
    ProjectReadModel current, {
    required ProjectTimelineSnapOperation operation,
    required String clipId,
    String? targetTrackId,
    required ProjectRationalTime targetTime,
  }) => _gateway.resolveTimelineSnap(
    session,
    current,
    operation: operation,
    clipId: clipId,
    targetTrackId: targetTrackId,
    targetTime: targetTime,
  );

  @override
  Future<ProjectActionResult> addTimelineTrack(
    ProjectSessionHandle session,
    ProjectReadModel current,
    ProjectTimelineTrackKind kind,
  ) => _gateway.addTimelineTrack(session, current, kind);

  @override
  Future<ProjectActionResult> importReviewedTimelineCaptions(
    ProjectSessionHandle session,
    ProjectReadModel current,
    List<ProjectCaptionCue> cues,
  ) => _gateway.importReviewedTimelineCaptions(session, current, cues);

  @override
  Future<ProjectCaptionImportPreview> previewTimelineCaptions(
    ProjectSessionHandle session,
    String path,
  ) => _gateway.previewTimelineCaptions(session, path);

  @override
  Future<ProjectTranscriptionModel> transcriptionModel(
    ProjectSessionHandle session,
  ) => _gateway.transcriptionModel(session);

  @override
  Future<List<ProjectTranscriptionModel>> transcriptionModels(
    ProjectSessionHandle session,
  ) => _gateway.transcriptionModels(session);

  @override
  Future<ProjectTranscriptionModel> selectTranscriptionModel(
    ProjectSessionHandle session,
    String modelId,
  ) => _gateway.selectTranscriptionModel(session, modelId);

  @override
  Future<ProjectTranscriptionModel> removeTranscriptionModel(
    ProjectSessionHandle session,
    String modelId,
  ) => _gateway.removeTranscriptionModel(session, modelId);

  @override
  Future<ProjectModelDownload> beginTranscriptionModelDownload(
    ProjectSessionHandle session,
    String modelId,
  ) => _gateway.beginTranscriptionModelDownload(session, modelId);

  @override
  Future<ProjectTranscriptionModel> finishTranscriptionModelDownload(
    ProjectSessionHandle session,
    String downloadId,
  ) => _gateway.finishTranscriptionModelDownload(session, downloadId);

  @override
  Future<void> cancelTranscriptionModelDownload(
    ProjectSessionHandle session,
    String downloadId,
  ) => _gateway.cancelTranscriptionModelDownload(session, downloadId);

  @override
  Future<ProjectTranscriptionJob> startTranscription(
    ProjectSessionHandle session,
    ProjectReadModel current,
    String mediaId,
  ) => _gateway.startTranscription(session, current, mediaId);

  @override
  Future<ProjectTranscriptionJob> transcriptionJob(
    ProjectSessionHandle session,
    String jobId,
  ) => _gateway.transcriptionJob(session, jobId);

  @override
  Future<ProjectTranscriptProposal?> transcriptionProposal(
    ProjectSessionHandle session,
    String jobId,
  ) => _gateway.transcriptionProposal(session, jobId);

  @override
  Future<void> clearTranscriptionProposal(
    ProjectSessionHandle session,
    String jobId,
  ) => _gateway.clearTranscriptionProposal(session, jobId);

  @override
  Future<void> cancelTranscription(
    ProjectSessionHandle session,
    String jobId,
  ) => _gateway.cancelTranscription(session, jobId);

  @override
  Future<ProjectActionResult> exportTimelineCaptions(
    ProjectSessionHandle session,
    ProjectReadModel current, {
    required String path,
    required ProjectCaptionFileFormat format,
  }) => _gateway.exportTimelineCaptions(
    session,
    current,
    path: path,
    format: format,
  );

  @override
  Future<ProjectActionResult> removeTimelineTrack(
    ProjectSessionHandle session,
    ProjectReadModel current,
    String trackId,
  ) => _gateway.removeTimelineTrack(session, current, trackId);

  @override
  Future<List<ProjectComposition>> listCompositions(
    ProjectSessionHandle session,
  ) => _gateway.listCompositions(session);

  @override
  Future<List<ProjectCompositionDependency>> compositionDependencies(
    ProjectSessionHandle session,
    String id,
  ) => _gateway.compositionDependencies(session, id);

  @override
  Future<ProjectBusResult> updateTimelineBusRoom(
    ProjectSessionHandle session,
    ProjectReadModel current, {
    required String busId,
    required int roomDecayMilliseconds,
    required int roomMixHundredths,
  }) => _gateway.updateTimelineBusRoom(
    session,
    current,
    busId: busId,
    roomDecayMilliseconds: roomDecayMilliseconds,
    roomMixHundredths: roomMixHundredths,
  );

  @override
  Future<ProjectBusResult> setTimelineBusState(
    ProjectSessionHandle session,
    ProjectReadModel current, {
    required String busId,
    required bool muted,
    required bool solo,
  }) => _gateway.setTimelineBusState(
    session,
    current,
    busId: busId,
    muted: muted,
    solo: solo,
  );

  @override
  Future<ProjectBusResult> addTimelineBus(
    ProjectSessionHandle session,
    ProjectReadModel current, {
    required String name,
    required int roomDecayMilliseconds,
    required int roomMixHundredths,
  }) => _gateway.addTimelineBus(
    session,
    current,
    name: name,
    roomDecayMilliseconds: roomDecayMilliseconds,
    roomMixHundredths: roomMixHundredths,
  );

  @override
  Future<ProjectActionResult> setTimelineTrackState(
    ProjectSessionHandle session,
    ProjectReadModel current, {
    required String trackId,
    required ProjectTimelineTrackState state,
  }) => _gateway.setTimelineTrackState(
    session,
    current,
    trackId: trackId,
    state: state,
  );

  @override
  Future<ProjectActionResult> insertTimelineClip(
    ProjectSessionHandle session,
    ProjectReadModel current, {
    required String trackId,
    required String mediaId,
    required ProjectRationalTime timelineStart,
    required ProjectRationalTime sourceStart,
    required ProjectRationalTime duration,
    String? mode,
    String? overwriteSplitClipId,
  }) => _gateway.insertTimelineClip(
    session,
    current,
    trackId: trackId,
    mediaId: mediaId,
    timelineStart: timelineStart,
    sourceStart: sourceStart,
    duration: duration,
  );

  @override
  Future<ProjectActionResult> insertTimelineTextClip(
    ProjectSessionHandle session,
    ProjectReadModel current, {
    required String trackId,
    required ProjectRationalTime timelineStart,
    required ProjectRationalTime timelineDuration,
    required ProjectTimelineTextContent content,
  }) => _gateway.insertTimelineTextClip(
    session,
    current,
    trackId: trackId,
    timelineStart: timelineStart,
    timelineDuration: timelineDuration,
    content: content,
  );

  @override
  Future<ProjectActionResult> updateTimelineTextClip(
    ProjectSessionHandle session,
    ProjectReadModel current, {
    required String trackId,
    required String clipId,
    required ProjectRationalTime timelineDuration,
    required ProjectTimelineTextContent content,
  }) => _gateway.updateTimelineTextClip(
    session,
    current,
    trackId: trackId,
    clipId: clipId,
    timelineDuration: timelineDuration,
    content: content,
  );

  @override
  Future<ProjectActionResult> moveTimelineClip(
    ProjectSessionHandle session,
    ProjectReadModel current, {
    required String clipId,
    required String trackId,
    required ProjectRationalTime timelineStart,
  }) => _gateway.moveTimelineClip(
    session,
    current,
    clipId: clipId,
    trackId: trackId,
    timelineStart: timelineStart,
  );

  @override
  Future<ProjectActionResult> deleteTimelineClip(
    ProjectSessionHandle session,
    ProjectReadModel current,
    String clipId,
  ) => _gateway.deleteTimelineClip(session, current, clipId);

  @override
  Future<ProjectActionResult> linkTimelineClips(
    ProjectSessionHandle session,
    ProjectReadModel current, {
    required List<String> clipIds,
    bool unlink = false,
  }) => _gateway.linkTimelineClips(
    session,
    current,
    clipIds: clipIds,
    unlink: unlink,
  );

  @override
  Future<AudioCleanupOutcome> cleanUpAudio(
    ProjectSessionHandle session, {
    required String sourcePath,
    required String destinationPath,
    int? noiseFloorDb,
    required int reductionDb,
  }) => _gateway.cleanUpAudio(
    session,
    sourcePath: sourcePath,
    destinationPath: destinationPath,
    noiseFloorDb: noiseFloorDb,
    reductionDb: reductionDb,
  );

  @override
  Future<MotionMaterializationOutcome> materializeIllustration({
    required String sourcePath,
    required String destinationPath,
    required int frameRateNumerator,
    required int frameRateDenominator,
    required int width,
    required int height,
    required String title,
  }) => _gateway.materializeIllustration(
    sourcePath: sourcePath,
    destinationPath: destinationPath,
    frameRateNumerator: frameRateNumerator,
    frameRateDenominator: frameRateDenominator,
    width: width,
    height: height,
    title: title,
  );

  @override
  Future<ProjectActionResult> moveTimelineTrack(
    ProjectSessionHandle session,
    ProjectReadModel current, {
    required String trackId,
    required int toIndex,
  }) => _gateway.moveTimelineTrack(
    session,
    current,
    trackId: trackId,
    toIndex: toIndex,
  );

  @override
  Future<ProjectActionResult> resizeTimelineClip(
    ProjectSessionHandle session,
    ProjectReadModel current, {
    required String clipId,
    required ProjectTimelineTrimEdge edge,
    required ProjectRationalTime timelineTime,
  }) => _gateway.resizeTimelineClip(
    session,
    current,
    clipId: clipId,
    edge: edge,
    timelineTime: timelineTime,
  );

  @override
  Future<ProjectTimelineClipSnapshot> getTimelineClipSnapshot(
    ProjectSessionHandle session,
    ProjectReadModel current, {
    required String trackId,
    required String clipId,
  }) => _gateway.getTimelineClipSnapshot(
    session,
    current,
    trackId: trackId,
    clipId: clipId,
  );

  @override
  Future<ProjectActionResult> insertTimelineClipSnapshot(
    ProjectSessionHandle session,
    ProjectReadModel current, {
    required String trackId,
    required String clipId,
    required ProjectRationalTime timelineStart,
    required ProjectRationalTime timelineDuration,
    required String contentJson,
    required String settingsJson,
  }) => _gateway.insertTimelineClipSnapshot(
    session,
    current,
    trackId: trackId,
    clipId: clipId,
    timelineStart: timelineStart,
    timelineDuration: timelineDuration,
    contentJson: contentJson,
    settingsJson: settingsJson,
  );

  @override
  Future<ProjectActionResult> trimTimelineClip(
    ProjectSessionHandle session,
    ProjectReadModel current, {
    required String clipId,
    required ProjectTimelineTrimEdge edge,
    required ProjectRationalTime timelineTime,
    bool? ripple,
  }) => _gateway.trimTimelineClip(
    session,
    current,
    clipId: clipId,
    edge: edge,
    timelineTime: timelineTime,
  );

  @override
  Future<ProjectActionResult> slipTimelineClip(
    ProjectSessionHandle session,
    ProjectReadModel current, {
    required String clipId,
    required ProjectRationalTime delta,
  }) async =>
      _gateway.slipTimelineClip(session, current, clipId: clipId, delta: delta);

  @override
  Future<ProjectActionResult> rollTimelineClip(
    ProjectSessionHandle session,
    ProjectReadModel current, {
    required String clipId,
    required ProjectRationalTime delta,
  }) =>
      _gateway.rollTimelineClip(session, current, clipId: clipId, delta: delta);

  @override
  Future<ProjectActionResult> slideTimelineClip(
    ProjectSessionHandle session,
    ProjectReadModel current, {
    required String clipId,
    required ProjectRationalTime delta,
  }) => _gateway.slideTimelineClip(
    session,
    current,
    clipId: clipId,
    delta: delta,
  );

  @override
  Future<ProjectActionResult> splitTimelineClip(
    ProjectSessionHandle session,
    ProjectReadModel current, {
    required String clipId,
    required ProjectRationalTime timelineTime,
  }) => _gateway.splitTimelineClip(
    session,
    current,
    clipId: clipId,
    timelineTime: timelineTime,
  );

  @override
  Future<ProjectActionResult> duckTimelineClip(
    ProjectSessionHandle session,
    ProjectReadModel current, {
    required String trackId,
    required String clipId,
    required String voiceTrackId,
    required int duckDecibels,
  }) => _gateway.duckTimelineClip(
    session,
    current,
    trackId: trackId,
    clipId: clipId,
    voiceTrackId: voiceTrackId,
    duckDecibels: duckDecibels,
  );

  @override
  Future<ProjectActionResult> rippleDeleteTimelineClip(
    ProjectSessionHandle session,
    ProjectReadModel current,
    String clipId,
  ) => _gateway.rippleDeleteTimelineClip(session, current, clipId);

  @override
  Future<ProjectActionResult> addTimelineMarker(
    ProjectSessionHandle session,
    ProjectReadModel current, {
    required ProjectRationalTime timelineTime,
    required String label,
  }) => _gateway.addTimelineMarker(
    session,
    current,
    timelineTime: timelineTime,
    label: label,
  );

  @override
  Future<ProjectActionResult> moveTimelineMarker(
    ProjectSessionHandle session,
    ProjectReadModel current, {
    required String markerId,
    required ProjectRationalTime timelineTime,
  }) => _gateway.moveTimelineMarker(
    session,
    current,
    markerId: markerId,
    timelineTime: timelineTime,
  );

  @override
  Future<ProjectActionResult> renameTimelineMarker(
    ProjectSessionHandle session,
    ProjectReadModel current, {
    required String markerId,
    required String label,
  }) => _gateway.renameTimelineMarker(
    session,
    current,
    markerId: markerId,
    label: label,
  );

  @override
  Future<ProjectActionResult> deleteTimelineMarker(
    ProjectSessionHandle session,
    ProjectReadModel current,
    String markerId,
  ) => _gateway.deleteTimelineMarker(session, current, markerId);

  @override
  Future<ProjectMediaArtifactRequest> requestMediaThumbnail(
    ProjectSessionHandle session,
    String mediaId,
  ) => _gateway.requestMediaThumbnail(session, mediaId);

  @override
  Future<ProjectMediaArtifactRequest> requestMediaWaveform(
    ProjectSessionHandle session,
    String mediaId,
  ) => _gateway.requestMediaWaveform(session, mediaId);

  @override
  Future<ProjectMediaArtifact?> readMediaArtifact(
    ProjectSessionHandle session, {
    required ProjectMediaArtifactKind kind,
    required String cacheKey,
  }) => _gateway.readMediaArtifact(session, kind: kind, cacheKey: cacheKey);

  @override
  Stream<ProjectMediaArtifactEvent> watchMediaArtifacts(
    ProjectSessionHandle session,
  ) => _gateway.watchMediaArtifacts(session);

  @override
  Future<ProjectActionResult> importMedia(
    ProjectSessionHandle session,
    ProjectReadModel current,
    String path,
  ) => _gateway.importMedia(session, current, path);

  @override
  Future<ProjectActionResult> importCatalogueAsset(
    ProjectSessionHandle session,
    ProjectReadModel current,
    String path, {
    required String assetId,
  }) => _gateway.importCatalogueAsset(session, current, path, assetId: assetId);

  @override
  Future<ProjectActionResult> relinkMedia(
    ProjectSessionHandle session,
    ProjectReadModel current,
    String mediaId,
    String path,
  ) => _gateway.relinkMedia(session, current, mediaId, path);

  @override
  Future<ProjectActionResult> removeMedia(
    ProjectSessionHandle session,
    ProjectReadModel current,
    String mediaId,
  ) => _gateway.removeMedia(session, current, mediaId);

  @override
  Future<ProjectActionResult> save(ProjectSessionHandle session) =>
      _gateway.save(session);

  @override
  Future<ProjectActionResult> autosaveCheckpoint(
    ProjectSessionHandle session,
  ) => _gateway.autosaveCheckpoint(session);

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
    ProjectSessionHandle session,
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
  }) => _gateway.startExport(
    session,
    current,
    destination,
    quality: quality,
    shortSide: shortSide,
    performanceProfile: performanceProfile,
    preferredH264Encoder: preferredH264Encoder,
    profile: profile,
    transparentBackground: transparentBackground,
    reuseFrom: reuseFrom,
    settings: settings,
  );

  @override
  Future<ProjectTimelineSequenceSettings> timelineSequenceSettings(
    ProjectSessionHandle session,
  ) => _gateway.timelineSequenceSettings(session);

  @override
  Future<ProjectActionResult> setTimelineSequenceCanvas(
    ProjectSessionHandle session,
    ProjectReadModel current,
    ProjectSequenceCanvas? canvas,
  ) => _gateway.setTimelineSequenceCanvas(session, current, canvas);

  @override
  Future<ProjectActionResult> setTimelineSequenceShutter(
    ProjectSessionHandle session,
    ProjectReadModel current,
    int fractionBasisPoints,
  ) => _gateway.setTimelineSequenceShutter(
    session,
    current,
    fractionBasisPoints,
  );

  @override
  Future<ProjectActionResult> setTimelineMaster(
    ProjectSessionHandle session,
    ProjectReadModel current, {
    required int gainMillidecibels,
    required int? ceilingMillidecibels,
  }) => _gateway.setTimelineMaster(
    session,
    current,
    gainMillidecibels: gainMillidecibels,
    ceilingMillidecibels: ceilingMillidecibels,
  );

  @override
  Future<ProjectPreviewState> previewSetSpeed(
    ProjectSessionHandle session,
    double speed,
  ) => _gateway.previewSetSpeed(session, speed);

  @override
  Future<ProjectExportJob> exportStatus(
    ProjectSessionHandle session,
    ProjectReadModel current,
    String jobId,
  ) => _gateway.exportStatus(session, current, jobId);

  @override
  Future<ProjectExportJob> cancelExport(
    ProjectSessionHandle session,
    ProjectReadModel current,
    String jobId,
  ) => _gateway.cancelExport(session, current, jobId);

  @override
  Future<void> close(
    ProjectSessionHandle session, {
    required bool discardUnsaved,
    bool discardRecoveryCheckpoint = false,
  }) async {
    await _gateway.close(
      session,
      discardUnsaved: discardUnsaved,
      discardRecoveryCheckpoint: discardRecoveryCheckpoint,
    );
    if (identical(activeSession, session)) activeSession = null;
  }

  @override
  Stream<ProjectHostEvent> watch(ProjectSessionHandle session) =>
      _gateway.watch(session);

  @override
  Future<ProjectRecoveryInspection> inspectRecovery(String path) =>
      _gateway.inspectRecovery(path);

  @override
  Future<ProjectRecoveryActionResult> applyRecovery(String path) =>
      _gateway.applyRecovery(path);

  @override
  Future<ProjectRecoveryActionResult> discardRecovery(String path) =>
      _gateway.discardRecovery(path);

  @override
  dynamic noSuchMethod(Invocation invocation) => super.noSuchMethod(invocation);
}
