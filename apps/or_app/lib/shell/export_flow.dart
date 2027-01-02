import 'dart:async';

import 'package:flutter/foundation.dart';

import '../project/export_profile.dart';
import '../project/project_file_picker.dart';
import '../project/project_error_message.dart';
import '../project/project_gateway.dart';

/// Options the owner picked in the export dialog, as the picker and gateway
/// need them.
typedef ExportOptions = ({
  ExportProfile profile,
  ExportQuality quality,
  int? shortSide,
  String? performanceProfile,
  String? preferredH264Encoder,

  /// Whether frames composite over transparency; null leaves it to the profile.
  bool? transparentBackground,

  /// A previous delivery of this project whose unchanged frames the engine may
  /// copy instead of re-rendering. Null renders every frame.
  String? reuseFrom,

  /// Per-job extended export choices (Export FPS, resolution, bit depth, audio).
  ExportSettings settings,
});

/// Where an export is in its life, for the compact UI that shows frame counts.
enum ExportProgressPhase {
  idle,
  preparing,
  running,
  publishing,
  completed,
  failed,
  cancelled,
}

/// Presentation-ready export progress, isolated behind a [ValueNotifier] so a
/// frame tick repaints only the small top-bar badge instead of the editor.
class ExportProgress {
  const ExportProgress({
    required this.phase,
    this.currentFrame = 0,
    this.totalFrames = 0,
    this.fps,
  });

  static const idle = ExportProgress(phase: ExportProgressPhase.idle);

  final ExportProgressPhase phase;
  final int currentFrame;
  final int totalFrames;

  /// Measured export throughput in frames per second over a short window.
  ///
  /// Null before the engine has processed a frame and measured a rate.
  final double? fps;

  /// The `42.5 fps` label, when a rate has been measured.
  String? get fpsLabel => formatExportFps(fps);

  bool get isPreparing =>
      phase == ExportProgressPhase.preparing ||
      (phase == ExportProgressPhase.running && totalFrames <= 0);

  /// Whether the frame badge should be drawn while the job is alive or just
  /// completed. Failed and cancelled exports fall back to the status/error
  /// path and the Export button, rather than a stale counter.
  bool get showsFrameBadge =>
      phase == ExportProgressPhase.preparing ||
      phase == ExportProgressPhase.running ||
      phase == ExportProgressPhase.publishing ||
      (phase == ExportProgressPhase.completed && totalFrames > 0);

  double? get fraction {
    if (totalFrames <= 0) return null;
    return (currentFrame / totalFrames).clamp(0.0, 1.0);
  }

  int? get percent {
    final value = fraction;
    if (value == null) return null;
    return (value * 100).round();
  }

  /// Compact label for the phone-width top bar: `120/300`, or `0/...` while
  /// the total frame count is still being prepared. The measured speed is
  /// appended while running so a person can judge how long the wait is.
  String get compactLabel {
    final base = totalFrames <= 0
        ? '$currentFrame/...'
        : phase == ExportProgressPhase.completed
        ? '$totalFrames/$totalFrames'
        : '$currentFrame/$totalFrames';
    final speed = _runningSpeedLabel;
    return speed == null ? base : '$base · $speed';
  }

  /// Fuller desktop label: `120 / 300 frames · 40% · 42.5 fps`.
  String get fullLabel {
    final base = totalFrames <= 0
        ? (phase == ExportProgressPhase.preparing || isPreparing
              ? 'Preparing…'
              : '$currentFrame / ... frames')
        : phase == ExportProgressPhase.completed
        ? '$totalFrames / $totalFrames frames · 100%'
        : '$currentFrame / $totalFrames frames · ${percent ?? 0}%';
    final speed = _runningSpeedLabel;
    return speed == null ? base : '$base · $speed';
  }

  String? get _runningSpeedLabel {
    if (phase == ExportProgressPhase.completed ||
        phase == ExportProgressPhase.failed ||
        phase == ExportProgressPhase.cancelled) {
      return null;
    }
    return fpsLabel;
  }

  factory ExportProgress.fromJob(ProjectExportJob job) {
    final current = job.progressCompleted?.toInt() ?? 0;
    final total = job.progressTotal?.toInt() ?? 0;
    if (job.state == 'cancelled') {
      return ExportProgress(
        phase: ExportProgressPhase.cancelled,
        currentFrame: current,
        totalFrames: total,
      );
    }
    if (!job.succeeded || job.state == 'failed') {
      return ExportProgress(
        phase: ExportProgressPhase.failed,
        currentFrame: current,
        totalFrames: total,
      );
    }
    switch (job.state) {
      case 'queued':
        return ExportProgress(
          phase: ExportProgressPhase.preparing,
          totalFrames: total,
        );
      case 'running':
        return ExportProgress(
          phase: total > 0
              ? ExportProgressPhase.running
              : ExportProgressPhase.preparing,
          currentFrame: current,
          totalFrames: total,
          fps: job.progressFps,
        );
      case 'succeeded':
        return ExportProgress(
          phase: ExportProgressPhase.completed,
          currentFrame: total > 0 ? total : current,
          totalFrames: total,
        );
      default:
        return ExportProgress(
          phase: total > 0
              ? ExportProgressPhase.running
              : ExportProgressPhase.preparing,
          currentFrame: current,
          totalFrames: total,
          fps: job.progressFps,
        );
    }
  }

  @override
  bool operator ==(Object other) =>
      other is ExportProgress &&
      other.phase == phase &&
      other.currentFrame == currentFrame &&
      other.totalFrames == totalFrames &&
      other.fps == fps;

  @override
  int get hashCode => Object.hash(phase, currentFrame, totalFrames, fps);
}

/// One export: options, the job, its polling timer, the chosen destination and
/// publishing the finished file.
///
/// The shell keeps only presentation state. Everything that outlives a frame
/// (the job, its timer, the pending destination) lives here, so a rebuild
/// never re-creates or leaks it, and the flow is testable with a fake gateway.
class ExportFlow extends ChangeNotifier {
  ExportFlow({
    required this.gateway,
    required this.picker,
    required this.chooseOptions,
    required this.chooseFrameRate,
    required this.onProjectSummary,
    required this.onExported,
    this.onEnqueued,
  });

  final ProjectGateway gateway;
  final ProjectFilePicker picker;
  final Future<ExportOptions?> Function() chooseOptions;

  /// Asks for the sequence frame rate when the project has none. Exports are
  /// encoded at that rate, so a project that never had one cannot encode at
  /// all; asking here means the owner learns it before picking a format and a
  /// destination instead of after.
  final Future<ProjectRationalRate?> Function() chooseFrameRate;
  final void Function(ProjectReadModel current) onProjectSummary;

  /// Called with the published file, the engine detail of the job (such as the
  /// encoder it opened) when the job reported one, and the profile it was written
  /// as.
  ///
  /// The profile travels because "an export finished" is not one fact: a delivered
  /// PNG sequence is a folder a later export can copy unchanged frames from, and an
  /// MP4 is one inter-frame stream that cannot be. A caller that recorded every
  /// destination as a delivery would overwrite the sequence's folder with a video
  /// file and lose the reuse the person was relying on.
  final void Function(String destination, String? detail, ExportProfile profile)
  onExported;

  /// Tells the global queue controller which tab enqueued a job so the tab
  /// strip can show activity even though the queue is host-owned.
  final void Function(ProjectSessionHandle session, ProjectExportJob job)?
  onEnqueued;

  /// Poll quickly on the browser remote where every frame crosses the network
  /// (about 10 updates a second, inside the 8–15 Hz budget) and keep the
  /// local/desktop cadence at 2.5 Hz. The progress [ValueNotifier] keeps the
  /// timeline and editor widgets out of the repaint path either way.
  static Duration get pollInterval => kIsWeb
      ? const Duration(milliseconds: 100)
      : const Duration(milliseconds: 400);
  Timer? _pollTimer;
  bool _pollInFlight = false;
  static const _maxStatusFailures = 5;

  /// Frame-level progress for the isolated top-bar badge. Updated without
  /// calling [notifyListeners], so the shell and timeline are not rebuilt for
  /// every frame.
  final ValueNotifier<ExportProgress> progress = ValueNotifier<ExportProgress>(
    ExportProgress.idle,
  );
  final List<_ExportTracker> _trackers = [];
  _ExportTracker? _latest;
  ProjectExportJob? _job;
  String? _status;
  bool _failed = false;
  ProjectSessionHandle? _session;
  ProjectReadModel? _projectView;

  ProjectExportJob? get job => _job;
  String? get status => _status;
  bool get failed => _failed;
  bool get publishing => _latest?.publishing ?? false;

  /// True while any export owned by this flow is active or being published.
  bool get isActive => _trackers.any((tracker) => tracker.isActive);

  /// Whether this host can start an export at all.
  bool get enabled => picker.supportsExport;

  /// Starts one more export for [session].
  ///
  /// A previous export on this session no longer blocks opening the dialog:
  /// the host queue is sequential and accepts every new request, so the main
  /// Export button always remains the Export button.
  Future<void> start(ProjectSessionHandle session) async {
    if (!picker.supportsExport) return;
    _session = session;
    progress.value = ExportProgress.idle;
    String? destination;
    try {
      var current = await gateway.summary(session);
      if (!_isCurrent(session)) return;
      if (!await _ensureFrameRate(session, current)) return;
      current = await gateway.summary(session);
      if (!_isCurrent(session)) return;
      final choice = await chooseOptions();
      if (choice == null || !_isCurrent(session)) return;
      destination = await picker.saveExportPath(
        suggestedName: choice.profile.suggestedName(current.name),
        profile: choice.profile,
      );
      if (destination == null) return;
      if (!_isCurrent(session)) {
        await _discard(destination);
        return;
      }
      progress.value = const ExportProgress(
        phase: ExportProgressPhase.preparing,
      );
      final result = await gateway.startExport(
        session,
        current,
        destination,
        quality: choice.profile.hasQualityChoice
            ? choice.quality.wireName
            : null,
        shortSide: choice.shortSide,
        performanceProfile: choice.performanceProfile,
        preferredH264Encoder: choice.preferredH264Encoder,
        // Named explicitly: a sequence writes a FOLDER, and a folder carries no
        // extension for the engine to read a profile from.
        profile: choice.profile.wireName,
        transparentBackground: choice.transparentBackground,
        reuseFrom: choice.reuseFrom,
        settings: choice.settings,
      );
      if (!_isCurrent(session)) {
        await _discard(destination);
        return;
      }
      onProjectSummary(current);
      onEnqueued?.call(session, result);
      final tracker = _ExportTracker(
        session: session,
        projectView: current,
        destination: destination,
        profile: choice.profile,
        job: result,
      );
      _latest = tracker;
      _projectView = current;
      _job = result;
      _failed = !result.succeeded;
      _status = exportJobLabel(result);
      progress.value = ExportProgress.fromJob(result);
      notifyListeners();
      if (!result.succeeded) {
        await _discard(destination);
        return;
      }
      _trackers.add(tracker);
      if (result.isActive) {
        _startPolling();
      } else if (result.state == 'succeeded') {
        await _publishTracker(tracker, result);
      }
    } on ProjectGatewayException catch (error) {
      if (destination != null) await _discard(destination);
      if (_isCurrent(session)) {
        _status = projectErrorMessage(error);
        _failed = true;
        progress.value = const ExportProgress(
          phase: ExportProgressPhase.failed,
        );
        notifyListeners();
      }
    } catch (_) {
      if (destination != null) await _discard(destination);
      if (_isCurrent(session)) {
        _status = 'Export could not start';
        _failed = true;
        progress.value = const ExportProgress(
          phase: ExportProgressPhase.failed,
        );
        notifyListeners();
      }
    }
  }

  /// Cancels the latest running job, or aborts publishing a finished one.
  ///
  /// The UI's cancel controls live inside the Export Status Queue panel; this
  /// method remains for the job centre and for programmatic callers.
  Future<void> cancel() async {
    final tracker = _latestActiveTracker();
    final session = tracker?.session ?? _session;
    final project = tracker?.projectView ?? _projectView;
    final job = tracker?.job ?? _job;
    if (tracker != null && tracker.publishing) {
      try {
        await picker.cancelExportPublish(tracker.destination);
        tracker.publishing = false;
        _status = exportJobLabel(job!);
        progress.value = const ExportProgress(
          phase: ExportProgressPhase.cancelled,
        );
      } catch (_) {
        _status = 'Export cancellation failed';
        _failed = true;
        progress.value = const ExportProgress(
          phase: ExportProgressPhase.failed,
        );
      }
      notifyListeners();
      return;
    }
    if (session == null || project == null || job == null || !job.isActive) {
      return;
    }
    try {
      final result = await gateway.cancelExport(session, project, job.jobId);
      if (!_isCurrent(session)) return;
      if (tracker != null) {
        tracker.job = result;
        tracker.cancelRequested = true;
        if (!result.succeeded || !result.isActive) {
          tracker.done = true;
          if (result.state == 'cancelled') {
            await _discard(tracker.destination);
          }
        }
      }
      final isLatest = identical(tracker, _latest);
      if (isLatest) {
        _job = result;
        _failed = !result.succeeded;
        _status = exportJobLabel(result);
        progress.value = ExportProgress.fromJob(result);
      }
      notifyListeners();
      _stopPollingIfIdle();
    } catch (_) {
      if (!_isCurrent(session)) return;
      _status = 'Export cancellation failed';
      _failed = true;
      progress.value = const ExportProgress(phase: ExportProgressPhase.failed);
      notifyListeners();
    }
  }

  /// Forgets the jobs when the project goes away; the host keeps running the
  /// immutable snapshots it already accepted, and the file is published there.
  void detach() {
    _session = null;
    _pollTimer?.cancel();
    _pollTimer = null;
    _trackers.clear();
    _latest = null;
    _job = null;
    _status = null;
    _failed = false;
    _projectView = null;
    progress.value = ExportProgress.idle;
  }

  @override
  void dispose() {
    _pollTimer?.cancel();
    progress.dispose();
    super.dispose();
  }

  _ExportTracker? _latestActiveTracker() {
    if (_latest != null && _latest!.isActive) return _latest;
    for (var index = _trackers.length - 1; index >= 0; index -= 1) {
      if (_trackers[index].isActive) return _trackers[index];
    }
    return null;
  }

  void _startPolling() {
    _pollTimer ??= Timer.periodic(pollInterval, (_) => unawaited(_poll()));
  }

  void _stopPollingIfIdle() {
    if (_trackers.any((tracker) => !tracker.done && tracker.job.isActive)) {
      return;
    }
    _pollTimer?.cancel();
    _pollTimer = null;
  }

  /// Makes sure the sequence has a frame rate before the export dialog opens.
  ///
  /// Returns true when a rate is set and the session is still current. A
  /// cancel, a failed command or a replaced session returns false, and the
  /// caller stops without writing anything.
  Future<bool> _ensureFrameRate(
    ProjectSessionHandle session,
    ProjectReadModel current,
  ) async {
    final ProjectTimelineSequenceSettings settings;
    try {
      settings = await gateway.timelineSequenceSettings(session);
    } on ProjectGatewayException catch (error) {
      if (_isCurrent(session)) {
        _status = projectErrorMessage(error);
        _failed = true;
        notifyListeners();
      }
      return false;
    }
    if (!_isCurrent(session)) return false;
    if (settings.sequenceFrameRate != null) return true;
    final rate = await chooseFrameRate();
    if (rate == null || !_isCurrent(session)) return false;
    try {
      final result = await gateway.setTimelineSequenceFrameRate(
        session,
        current,
        rate,
      );
      if (!_isCurrent(session)) return false;
      if (!result.succeeded) {
        _status = projectErrorMessage(
          ProjectGatewayException(result.errorCode, result.message),
        );
        _failed = true;
        notifyListeners();
        return false;
      }
      final view = result.view;
      if (view != null) onProjectSummary(view);
      return true;
    } on ProjectGatewayException catch (error) {
      if (_isCurrent(session)) {
        _status = projectErrorMessage(error);
        _failed = true;
        notifyListeners();
      }
      return false;
    }
  }

  bool _isCurrent(ProjectSessionHandle session) => identical(session, _session);

  Future<void> _poll() async {
    if (_pollInFlight) return;
    final active = _trackers
        .where((tracker) => !tracker.done && tracker.job.isActive)
        .toList(growable: false);
    if (active.isEmpty) {
      _stopPollingIfIdle();
      return;
    }
    _pollInFlight = true;
    try {
      for (final tracker in active) {
        if (tracker.done || !tracker.job.isActive) continue;
        if (!_isCurrent(tracker.session)) continue;
        try {
          final status = await gateway.exportStatus(
            tracker.session,
            tracker.projectView,
            tracker.job.jobId,
          );
          if (!_isCurrent(tracker.session)) continue;
          tracker.statusFailures = 0;
          await _applyStatus(tracker, status);
        } catch (_) {
          if (!_isCurrent(tracker.session)) continue;
          tracker.statusFailures += 1;
          if (tracker.statusFailures >= _maxStatusFailures) {
            tracker.done = true;
            if (identical(tracker, _latest)) {
              _status = 'Export status unavailable';
              _failed = true;
              progress.value = const ExportProgress(
                phase: ExportProgressPhase.failed,
              );
              notifyListeners();
            }
            await _discard(tracker.destination);
          } else if (identical(tracker, _latest)) {
            _status = 'Export status unavailable, retrying…';
            notifyListeners();
          }
        }
      }
    } finally {
      _pollInFlight = false;
      _stopPollingIfIdle();
    }
  }

  Future<void> _applyStatus(
    _ExportTracker tracker,
    ProjectExportJob status,
  ) async {
    final isLatest = identical(tracker, _latest);
    if (status.succeeded && status.state == 'succeeded') {
      tracker.job = status;
      tracker.publishing = true;
      if (isLatest) {
        final completed = ExportProgress.fromJob(status);
        _job = status;
        _failed = false;
        _status = 'Saving export to the selected location…';
        progress.value = ExportProgress(
          phase: ExportProgressPhase.publishing,
          currentFrame: completed.totalFrames > 0
              ? completed.totalFrames
              : completed.currentFrame,
          totalFrames: completed.totalFrames,
        );
        notifyListeners();
      }
      await _publishTracker(tracker, status);
      return;
    }
    tracker.job = status;
    if (!status.succeeded || !status.isActive) {
      tracker.done = true;
      if (status.state == 'cancelled') {
        await _discard(tracker.destination);
      } else if (status.state == 'failed' || !status.succeeded) {
        await _discard(tracker.destination);
      }
      if (isLatest) {
        _job = status;
        _failed = !status.succeeded || status.state == 'failed';
        _status = exportJobLabel(status);
        progress.value = ExportProgress.fromJob(status);
        notifyListeners();
      }
      return;
    }
    if (isLatest) {
      final previousJob = _job;
      final previousProgress = progress.value;
      final previousFailed = _failed;
      _job = status;
      _failed = !status.succeeded || status.state == 'failed';
      _status = exportJobLabel(status);
      final nextProgress = ExportProgress.fromJob(status);
      progress.value = nextProgress;
      final frameOnlyTick =
          previousJob != null &&
          previousJob.jobId == status.jobId &&
          previousJob.state == status.state &&
          previousFailed == _failed &&
          previousProgress.phase == nextProgress.phase &&
          status.isActive;
      if (!frameOnlyTick) notifyListeners();
    }
  }

  Future<void> _publishTracker(
    _ExportTracker tracker,
    ProjectExportJob status,
  ) async {
    final isLatest = identical(tracker, _latest);
    try {
      await picker.publishExportPath(tracker.destination);
      if (!_isCurrent(tracker.session)) return;
      tracker.done = true;
      tracker.publishing = false;
      if (isLatest) {
        _status = 'Export complete';
        _failed = false;
        progress.value = ExportProgress.fromJob(status);
        notifyListeners();
      }
      onExported(tracker.destination, status.detail, tracker.profile);
    } on ProjectSafStorageException catch (error) {
      if (!_isCurrent(tracker.session)) return;
      tracker.done = true;
      tracker.publishing = false;
      if (isLatest) {
        _status = error.message;
        _failed = true;
        progress.value = ExportProgress(
          phase: ExportProgressPhase.failed,
          currentFrame: status.progressCompleted?.toInt() ?? 0,
          totalFrames: status.progressTotal?.toInt() ?? 0,
        );
        notifyListeners();
      }
      await _discard(tracker.destination);
    } catch (_) {
      if (!_isCurrent(tracker.session)) return;
      tracker.done = true;
      tracker.publishing = false;
      if (isLatest) {
        _status = 'The export could not be saved to the selected location.';
        _failed = true;
        progress.value = ExportProgress(
          phase: ExportProgressPhase.failed,
          currentFrame: status.progressCompleted?.toInt() ?? 0,
          totalFrames: status.progressTotal?.toInt() ?? 0,
        );
        notifyListeners();
      }
      await _discard(tracker.destination);
    }
  }

  Future<void> _discard(String path) async {
    try {
      await picker.discardExportPath(path);
    } catch (_) {
      // Preserve the primary export result if cleanup fails.
    }
  }
}

class _ExportTracker {
  _ExportTracker({
    required this.session,
    required this.projectView,
    required this.destination,
    required this.profile,
    required this.job,
  });

  final ProjectSessionHandle session;
  final ProjectReadModel projectView;
  final String destination;
  final ExportProfile profile;
  ProjectExportJob job;
  bool publishing = false;
  bool done = false;
  bool cancelRequested = false;
  int statusFailures = 0;

  bool get isActive => !done && (job.isActive || publishing);
}

/// What an export refusal means, for the codes the bridge can return.
///
/// One table rather than a branch inside the label: the label has four call sites,
/// and a sentence that exists in one of them is the same defect as no sentence at
/// all (see the project lifecycle's AC15). Null means "no wording here", which is
/// how an unrecognised code stays visible instead of being folded into a generic
/// apology.
///
/// The engine's own message is never preferred over this table: those strings are
/// addressed to whoever composed the programme, not to whoever is exporting it.
String? exportRefusalSentence(String code) => switch (code) {
  // A refusal because the machine is already encoding is not a failure to fix:
  // the same button works once a slot frees. It is also the OLD shape — a busy
  // machine now queues the export inside the job — but a host that predates the
  // queue is a real thing to be looking at, and reading "export failed" there
  // would send the person to the format dialog.
  'EXPORT_GATE_BUSY' =>
    'Another export is using the machine — try again when it finishes',
  'EXPORT_EMPTY_TIMELINE' =>
    'There is nothing to export yet — add a clip to the timeline first.',
  'SEQUENCE_FRAME_RATE_REQUIRED' =>
    'Choose a frame rate for this sequence before exporting.',
  'EXPORT_DURATION_INVALID' =>
    'This sequence’s length cannot be turned into whole frames. Check the frame '
        'rate and the clip lengths.',
  'EXPORT_UNAVAILABLE' =>
    'This build can only export on a desktop app, not here.',
  'EXPORT_DESTINATION_NOT_WRITABLE' =>
    'That folder cannot be written to. Choose one inside your home folder, such '
        'as Videos.',
  'FFMPEG_UNAVAILABLE' =>
    'The bundled encoder is missing, so nothing can be exported. Reinstall the '
        'app to restore it.',
  'INVALID_EXPORT_PROFILE' =>
    'That export format is not one this build recognises. Pick MP4, WebM, FFV1, '
        'WAV or an image sequence.',
  'INVALID_EXPORT_PERFORMANCE' =>
    'That performance setting is not one this build recognises.',
  'INVALID_EXPORT_DESTINATION' =>
    'That destination cannot be exported to. Choose a file name or a folder.',
  'EXPORT_FRAME_RATE_INVALID' => 'That Export FPS is not valid. Enter a positive rate or fraction between 1 and 240.',
  'EXPORT_RESOLUTION_INVALID' => 'That custom resolution is not valid. Choose even dimensions between 16 and 7680 pixels.',
  'EXPORT_BIT_DEPTH_UNSUPPORTED' => 'The selected codec does not support that bit depth. Choose 8-bit or another codec.',
  'EXPORT_AUDIO_INVALID' => 'That audio setting is not valid. Choose a supported codec, sample rate and channel count.',
  // An export REPLACES its destination, so this refusal is the one that protects work: the file
  // named is one the project is reading, and writing over it would leave a render where a source
  // used to be. It says WHICH file, because the person can see that file in the library.
  'EXPORT_DESTINATION_IS_A_SOURCE' =>
    'That destination is a file this project uses, so exporting there would replace the original. '
        'Choose another file name or folder.',
  'REVISION_CONFLICT' =>
    'The project changed while the export was starting, so it was stopped rather '
        'than exporting a mix of two versions. Start it again.',
  'EXPORT_HOST_UNAVAILABLE' =>
    'The export engine is not running, so nothing can be exported right now.',
  'EXPORT_JOB_NOT_FOUND' =>
    'That export is no longer listed — it may have finished, or the app was '
        'restarted.',
  'EXPORT_JOB_UNAVAILABLE' =>
    'That export could not be inspected. Start it again.',
  'EXPORT_REQUEST_FAILED' => 'The export could not be started. Try again.',
  // The three ways a job submission is refused, and a cancellation. They were the
  // gap in this table while the comment above claimed there was none: the submit
  // path returns a code out of a `("CODE", "message")` tuple rather than from the
  // request's own refusals, and a cancelled JOB reports its code on the record, so
  // neither shape was covered by the table that was written for the first shape.
  'EXPORT_QUEUE_FULL' => 'Another export is already queued or running on this machine. Wait for it to finish, then export again.',
  'EXPORT_DESTINATION_IN_USE' => 'Another queued or running export already writes to that destination. Choose a different file name.',
  'EXPORT_JOB_NOT_WAITING' => 'That export has already started, so its place in the waiting list cannot be changed.',
  'EXPORT_JOB_RUNNING' => 'The export that is already running cannot be reordered. Wait for it to finish or cancel it in the queue.',
  'EXPORT_QUEUE_INDEX_INVALID' => 'That place in the waiting list is no longer available. The queue has been refreshed.',
  'EXPORT_JOB_ALREADY_FINISHED' =>
    'That export has already finished, so the queue cannot change it.',
  'EXPORT_JOB_CAPACITY' => 'This window has run as many exports as it remembers. Wait for the active ones to finish, then export again.',
  'EXPORT_RUNTIME_UNAVAILABLE' => 'The export engine is shutting down as the window closes. Reopen the project and export again.',
  'EXPORT_CANCELLED' =>
    'That export was cancelled before it finished, so nothing new was written.',
  'EXPORT_MEDIA_DECODE_FAILED' => 'A clip could not be decoded, so the export stopped. Relink or replace that clip, then export again.',
  'EXPORT_NO_AUDIO' => 'Nothing on the timeline makes a sound, so this delivery would be silent. Add an audio clip, or export a picture instead.',
  'EXPORT_SHORT_SIDE_NOT_EVEN' => 'A video frame needs even dimensions, so that delivery height cannot be used. Choose the even size beside it.',
  'EXPORT_SHORT_SIDE_OUT_OF_RANGE' => 'That delivery size is outside the range OR can render. Choose a short side between 16 and 7680 pixels.',
  'EXPORT_MEMORY_BUDGET_EXCEEDED' => 'This delivery needs more memory than OR is allowed to hold, so the export stopped before reading any clip. Choose a smaller delivery size, or close another project, then export again.',
  'EXPORT_ENCODE_FAILED' => 'The encoder stopped while writing this delivery. Try a different profile, or export again.',
  'EXPORT_PUBLISH_FAILED' => 'The file was written but could not be moved into place. Choose another destination folder and export again.',
  'EXPORT_RENDER_STOPPED' => 'The renderer stopped before the last frame. Save the project, reopen it, and export again.',
  'EXPORT_RENDER_OUT_OF_ORDER' => 'The renderer produced frames out of order, so nothing was delivered. Export again; if it repeats, shorten the range.',
  'EXPORT_AUDIO_BUDGET_EXCEEDED' => 'This export needs more audio memory than the machine allows at once. Export a shorter range, or save the audio separately.',
  'EXPORT_AUDIO_BLOCK_INVALID' => 'An audio block was larger than this build can carry. Export a shorter range, or save the audio separately.',
  'PROJECT_INSTANCE_MISMATCH' =>
    'This export belongs to a different project window, so it was not touched.',
  'INVALID_EXPORT_JOB_ID' => 'That export is not one this window started.',
  _ => null,
};

/// The one-line label the workspace shows for [job].
String exportJobLabel(ProjectExportJob job) {
  if (!job.succeeded) {
    // A refusal because the machine is already encoding is not a failure to fix:
    // the same button works once a slot frees. Saying so is the difference
    // between "try again in a minute" and "this file format is broken".
    //
    // It is also the OLD answer: a busy machine now queues the export inside the
    // job, so this branch only fires against a host that predates the queue. It
    // stays because a stale host is a real thing to be looking at, and reading
    // "export failed" there would send the person to the format dialog.
    // Every code the export bridge can return has a sentence here, not just the
    // one that happened to be noticed. The engine's own text is written for a log
    // ("add timed timeline content before exporting") and reading it is what makes
    // a refusal feel like a stack trace; a code this table does not know falls
    // through to it deliberately, so a new code is visible rather than silent.
    //
    // That paragraph was here while four codes were missing from the table, so it is
    // now held rather than asserted: crates/or_app_bridge/tests/export_refusal_sentences.rs
    // reads every export code out of the bridge's own source and fails when one has no
    // sentence here. A comment cannot keep a promise; a lane can.
    final sentence = exportRefusalSentence(job.errorCode);
    if (sentence != null) return sentence;
    return job.message.isEmpty ? 'Export failed' : job.message;
  }
  return switch (job.state) {
    // Waiting for a slot on a busy machine. Named rather than folded into
    // "running", because a person watching a queued export needs to know the
    // difference between "the encoder is working" and "the encoder is working on
    // somebody else's file first".
    'queued' => 'Waiting for the machine to finish another export',
    'running' =>
      job.progressCompleted != null && job.progressTotal != null
          ? 'Export ${job.progressCompleted}/${job.progressTotal}'
          : 'Exporting',
    'succeeded' => 'Export complete',
    'failed' => job.failureMessage ?? 'Export failed',
    'cancelled' => 'Export cancelled',
    _ => job.message,
  };
}
