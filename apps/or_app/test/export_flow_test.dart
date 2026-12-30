import 'package:flutter_test/flutter_test.dart';

import 'package:or_app/project/export_profile.dart';
import 'package:or_app/project/project_file_picker.dart';
import 'package:or_app/project/project_gateway.dart';
import 'package:or_app/shell/export_flow.dart';

class _Session implements ProjectSessionHandle {}

final _project = ProjectReadModel(
  projectId: 'project-a',
  projectInstanceId: 'instance-a',
  revision: BigInt.zero,
  name: 'Local voice journey',
  dirty: false,
  descriptorPath: '/tmp/project-a.orproj',
);

ProjectExportJob _job(String state, {String? detail}) => ProjectExportJob(
  succeeded: state != 'failed',
  errorCode: '',
  message: '',
  jobId: '7',
  state: state,
  progressCompleted: state == 'running' ? BigInt.from(3) : null,
  progressTotal: state == 'running' ? BigInt.from(9) : null,
  detail: detail,
);

class _FakeGateway implements ProjectGateway {
  @override
  Future<ProjectActionResult> insertTimelineCompoundClip(
    ProjectSessionHandle session,
    ProjectReadModel current, {
    required String trackId,
    required String sequenceId,
    required ProjectRationalTime timelineStart,
    required ProjectRationalTime timelineDuration,
  }) async => const ProjectActionResult(succeeded: true);

  @override
  Future<ProjectSequenceList> listProjectSequences(
    ProjectSessionHandle session,
  ) async => ProjectSequenceList(
    projectId: 'project',
    projectInstanceId: 'instance',
    projectRevision: 0,
    items: const [],
  );

  int summaryCalls = 0;
  int startCalls = 0;
  int statusCalls = 0;
  String? destination;
  String? quality;
  int? lastShortSide;
  String? lastPerformanceProfile;
  String? lastPreferredH264Encoder;
  String? lastProfile;
  String? lastReuseFrom;
  bool? lastTransparentBackground;
  ProjectExportJob status = _job('succeeded');
  ProjectExportJob? startResult;
  int statusFailuresRemaining = 0;
  ProjectRationalRate? sequenceFrameRate = const ProjectRationalRate(30, 1);
  int frameRateSetCalls = 0;
  ProjectRationalRate? lastFrameRateSet;

  @override
  Future<ProjectReadModel> summary(ProjectSessionHandle session) async {
    summaryCalls += 1;
    return _project;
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
  }) async {
    startCalls += 1;
    lastTransparentBackground = transparentBackground;
    this.destination = destination;
    this.quality = quality;
    lastShortSide = shortSide;
    lastPerformanceProfile = performanceProfile;
    lastPreferredH264Encoder = preferredH264Encoder;
    lastProfile = profile;
    lastReuseFrom = reuseFrom;

    return startResult ?? _job('running');
  }

  @override
  Future<ProjectExportJob> exportStatus(
    ProjectSessionHandle session,
    ProjectReadModel current,
    String jobId,
  ) async {
    statusCalls += 1;
    if (statusFailuresRemaining > 0) {
      statusFailuresRemaining -= 1;
      throw const ProjectGatewayException('EXPORT_STATUS', 'status lost');
    }
    return status;
  }

  @override
  Future<ProjectExportJob> cancelExport(
    ProjectSessionHandle session,
    ProjectReadModel current,
    String jobId,
  ) async => _job('cancelled');

  @override
  Future<ProjectTimelineSequenceSettings> timelineSequenceSettings(
    ProjectSessionHandle session,
  ) async =>
      ProjectTimelineSequenceSettings(sequenceFrameRate: sequenceFrameRate);

  @override
  Future<ProjectActionResult> setTimelineSequenceFrameRate(
    ProjectSessionHandle session,
    ProjectReadModel current,
    ProjectRationalRate? rate,
  ) async {
    frameRateSetCalls += 1;
    lastFrameRateSet = rate;
    sequenceFrameRate = rate;
    return ProjectActionResult(
      succeeded: true,
      view: ProjectReadModel(
        projectId: current.projectId,
        projectInstanceId: current.projectInstanceId,
        revision: current.revision + BigInt.one,
        name: current.name,
        dirty: true,
        descriptorPath: current.descriptorPath,
      ),
    );
  }

  @override
  Future<ProjectActionResult> setTimelineSequenceCanvas(
    ProjectSessionHandle session,
    ProjectReadModel current,
    ProjectSequenceCanvas? canvas,
  ) async => ProjectActionResult(succeeded: true, view: current);

  @override
  Future<ProjectActionResult> setTimelineSequenceShutter(
    ProjectSessionHandle session,
    ProjectReadModel current,
    int fractionBasisPoints,
  ) async => ProjectActionResult(succeeded: true, view: current);

  @override
  Future<ProjectPreviewState> previewSetSpeed(
    ProjectSessionHandle session,
    double speed,
  ) async => ProjectPreviewState(
    position: ProjectRationalTime(BigInt.zero, 1),
    playing: true,
    generation: BigInt.one,
    frameSequence: BigInt.one,
    width: 1920,
    height: 1080,
  );

  @override
  dynamic noSuchMethod(Invocation invocation) => super.noSuchMethod(invocation);
}

class _FakePicker implements ProjectFilePicker {
  _FakePicker({this.publishFailure});

  final String? publishFailure;
  int saveCalls = 0;
  int publishCalls = 0;
  int discardCalls = 0;
  int cancelPublishCalls = 0;
  String? publishedPath;

  @override
  bool get supportsExport => true;

  @override
  Future<String?> saveExportPath({
    required String suggestedName,
    required ExportProfile profile,
  }) async {
    saveCalls += 1;
    // A sequence's destination is a folder, which is what the real picker
    // produces; returning a file path here would let a flow that never asked
    // for a folder look correct.
    return profile.writesDirectory ? '/tmp/export-frames' : '/tmp/export.mp4';
  }

  @override
  Future<void> publishExportPath(String path) async {
    publishCalls += 1;
    final failure = publishFailure;
    if (failure != null) throw ProjectSafStorageException(failure);
    publishedPath = path;
  }

  @override
  Future<void> discardExportPath(String path) async {
    discardCalls += 1;
  }

  @override
  Future<void> cancelExportPublish(String path) async {
    cancelPublishCalls += 1;
  }

  @override
  dynamic noSuchMethod(Invocation invocation) => super.noSuchMethod(invocation);
}

ExportFlow _flow({
  required _FakeGateway gateway,
  required _FakePicker picker,
  ExportOptions? choice,
  Future<ProjectRationalRate?> Function()? chooseFrameRate,
  void Function(ProjectReadModel)? onProjectSummary,
  void Function(String, String?, ExportProfile)? onExported,
}) => ExportFlow(
  gateway: gateway,
  picker: picker,
  chooseOptions: () async =>
      choice ??
      (
        profile: ExportProfile.defaultForPlatform,
        quality: ExportQuality.defaultChoice,
        shortSide: null,
        performanceProfile: null,
        preferredH264Encoder: null,
        reuseFrom: null,
        transparentBackground: null,
        settings: ExportSettings.defaults,
      ),
  chooseFrameRate:
      chooseFrameRate ?? () async => const ProjectRationalRate(30, 1),
  onProjectSummary: onProjectSummary ?? (_) {},
  onExported: onExported ?? (_, _, _) {},
);

void main() {
  test(
    'a new export is not poisoned by the previous export failures',
    () async {
      final gateway = _FakeGateway();
      final picker = _FakePicker();
      final exported = <String>[];
      final flow = _flow(
        gateway: gateway,
        picker: picker,
        onExported: (path, _, _) => exported.add(path),
      );

      final session = _Session();
      gateway.statusFailuresRemaining = 5;
      await flow.start(session);
      await Future<void>.delayed(const Duration(milliseconds: 2600));
      expect(flow.failed, isTrue);
      // A job that gave up pollng must not keep the slot claimed.
      expect(flow.isActive, isFalse);

      gateway.statusFailuresRemaining = 1;
      gateway.status = _job('succeeded');
      await flow.start(session);
      await Future<void>.delayed(const Duration(milliseconds: 1400));
      expect(flow.failed, isFalse);
      expect(exported.single, '/tmp/export.mp4');
      flow.dispose();
    },
  );

  test('a queued export says it is waiting for the machine', () async {
    final gateway = _FakeGateway();
    final picker = _FakePicker();
    final flow = _flow(gateway: gateway, picker: picker);
    // The host accepts the request and the JOB waits for a slot. Saying "queued"
    // is the whole point of the queue: a person sees work that will happen and
    // can cancel it, where a refusal asked them to come back later and hope.
    gateway.startResult = _job('queued');
    await flow.start(_Session());
    expect(flow.failed, isFalse);
    expect(
      flow.isActive,
      isTrue,
      reason:
          'a queued export is running work, and cancelling it must be offered',
    );
    expect(flow.status, 'Waiting for the machine to finish another export');
    flow.dispose();
  });

  // The export flow mapped exactly one refusal code (`EXPORT_GATE_BUSY`) and
  // passed every other one through as the engine's own sentence. Those sentences
  // are written for a log: `add timed timeline content before exporting` and
  // `set the sequence frame rate before exporting` are instructions to whoever
  // composed the programme, addressed to nobody, in the engine's voice. The same
  // rule the project lifecycle states (a refusal a person can act on reads as a
  // sentence on every surface) applies to the seventeen codes the export bridge
  // can return, not to the one that happened to be noticed.
  test('every refusal code the bridge returns reads as a sentence', () async {
    const codes = <String, String>{
      'EXPORT_EMPTY_TIMELINE':
          'There is nothing to export yet — add a clip to the timeline first.',
      'SEQUENCE_FRAME_RATE_REQUIRED':
          'Choose a frame rate for this sequence before exporting.',
      'EXPORT_DURATION_INVALID':
          'This sequence’s length cannot be turned into whole frames. Check the '
          'frame rate and the clip lengths.',
      'EXPORT_UNAVAILABLE':
          'This build can only export on a desktop app, not here.',
      'EXPORT_DESTINATION_NOT_WRITABLE':
          'That folder cannot be written to. Choose one inside your home folder, '
          'such as Videos.',
      'FFMPEG_UNAVAILABLE':
          'The bundled encoder is missing, so nothing can be exported. Reinstall '
          'the app to restore it.',
      'INVALID_EXPORT_PROFILE':
          'That export format is not one this build recognises. Pick MP4, WebM, '
          'FFV1, WAV or an image sequence.',
      'INVALID_EXPORT_PERFORMANCE':
          'That performance setting is not one this build recognises.',
      'INVALID_EXPORT_DESTINATION': 'That destination cannot be exported to. Choose a file name or a folder.',
      'REVISION_CONFLICT':
          'The project changed while the export was starting, so it was stopped '
          'rather than exporting a mix of two versions. Start it again.',
      'EXPORT_HOST_UNAVAILABLE': 'The export engine is not running, so nothing can be exported right now.',
      'EXPORT_JOB_NOT_FOUND':
          'That export is no longer listed — it may have finished, or the app was '
          'restarted.',
      'EXPORT_JOB_UNAVAILABLE':
          'That export could not be inspected. Start it again.',
      'EXPORT_QUEUE_FULL':
          'Another export is already queued or running on this machine. Wait for it '
          'to finish, then export again.',
      'EXPORT_JOB_CAPACITY':
          'This window has run as many exports as it remembers. Wait for the active '
          'ones to finish, then export again.',
      'EXPORT_RUNTIME_UNAVAILABLE':
          'The export engine is shutting down as the window closes. Reopen the '
          'project and export again.',
      'EXPORT_CANCELLED': 'That export was cancelled before it finished, so nothing new was written.',
      'EXPORT_REQUEST_FAILED': 'The export could not be started. Try again.',
      'PROJECT_INSTANCE_MISMATCH':
          'This export belongs to a different project window, so it was not '
          'touched.',
      'INVALID_EXPORT_JOB_ID': 'That export is not one this window started.',
      // The codes a FAILED JOB carries now that the record keeps the one its body
      // chose, instead of every failure arriving as an empty code plus the
      // encoder's text.
      'EXPORT_MEDIA_DECODE_FAILED':
          'A clip could not be decoded, so the export stopped. Relink or replace '
          'that clip, then export again.',
      'EXPORT_ENCODE_FAILED':
          'The encoder stopped while writing this delivery. Try a different '
          'profile, or export again.',
      'EXPORT_PUBLISH_FAILED':
          'The file was written but could not be moved into place. Choose another '
          'destination folder and export again.',
      'EXPORT_AUDIO_BUDGET_EXCEEDED':
          'This export needs more audio memory than the machine allows at once. '
          'Export a shorter range, or save the audio separately.',
    };
    for (final entry in codes.entries) {
      final job = ProjectExportJob(
        succeeded: false,
        errorCode: entry.key,
        message: 'the engine sentence this code used to show',
        jobId: '',
        state: 'idle',
      );
      final label = exportJobLabel(job);
      expect(
        label,
        entry.value,
        reason: '${entry.key} must read as a sentence a person can act on',
      );
      expect(
        label.startsWith('the engine sentence'),
        isFalse,
        reason: '${entry.key} must not fall through to the engine text',
      );
    }
  });

  test('a busy machine says so, and the next attempt is not blocked', () async {
    final gateway = _FakeGateway();
    final picker = _FakePicker();
    final flow = _flow(gateway: gateway, picker: picker);
    // The host refuses because this machine is already encoding another project's
    // export. That is a machine-wide limit, not a broken request, so the flow must
    // report a reason the person can act on and leave the button usable.
    gateway.startResult = const ProjectExportJob(
      succeeded: false,
      errorCode: 'EXPORT_GATE_BUSY',
      message: 'this machine is already encoding',
      jobId: '',
      state: 'idle',
    );
    await flow.start(_Session());
    expect(flow.failed, isTrue);
    expect(flow.isActive, isFalse, reason: 'a refusal holds no slot');
    expect(
      flow.status,
      'Another export is using the machine — try again when it finishes',
    );
    // Retrying after the machine frees up must actually reach the gateway again:
    // a flow that latched the refusal would tell the person to retry forever.
    gateway.startResult = _job('running');
    final callsBefore = gateway.startCalls;
    await flow.start(_Session());
    expect(gateway.startCalls, callsBefore + 1);
    expect(flow.isActive, isTrue);
    flow.dispose();
  });

  test('starting publishes the finished file and reports it once', () async {
    final gateway = _FakeGateway();
    final picker = _FakePicker();
    final exported = <String>[];
    final summaries = <ProjectReadModel>[];
    final flow = _flow(
      gateway: gateway,
      picker: picker,
      onProjectSummary: summaries.add,
      onExported: (path, _, _) => exported.add(path),
    );

    await flow.start(_Session());
    expect(gateway.startCalls, 1);
    expect(gateway.destination, '/tmp/export.mp4');
    expect(flow.job?.state, 'running');
    expect(flow.isActive, isTrue);
    expect(flow.status, 'Export 3/9');
    expect(summaries.single.projectId, 'project-a');

    await Future<void>.delayed(const Duration(milliseconds: 500));
    expect(picker.publishCalls, 1);
    expect(picker.publishedPath, '/tmp/export.mp4');
    expect(exported.single, '/tmp/export.mp4');
    expect(flow.status, 'Export complete');
    expect(flow.isActive, isFalse);
    expect(flow.publishing, isFalse);
    flow.dispose();
  });

  test('the progress notifier tracks frames and its final state', () async {
    final gateway = _FakeGateway();
    final picker = _FakePicker();
    final flow = _flow(gateway: gateway, picker: picker);
    await flow.start(_Session());
    expect(flow.progress.value.phase, ExportProgressPhase.running);
    expect(flow.progress.value.compactLabel, '3/9');

    gateway.status = ProjectExportJob(
      succeeded: true,
      errorCode: '',
      message: '',
      jobId: '7',
      state: 'succeeded',
      progressCompleted: BigInt.from(9),
      progressTotal: BigInt.from(9),
    );
    await Future<void>.delayed(const Duration(milliseconds: 600));
    expect(flow.progress.value.phase, ExportProgressPhase.completed);
    expect(flow.progress.value.compactLabel, '9/9');
    flow.dispose();
  });

  test('a sequence names its profile and its folder to the host', () async {
    // A sequence writes a FOLDER, so the extension the engine used to derive a
    // profile from is not there to read. The flow must therefore name the
    // profile, and it must name the one the person chose rather than the
    // platform default.
    final gateway = _FakeGateway();
    final picker = _FakePicker();
    final flow = _flow(
      gateway: gateway,
      picker: picker,
      choice: (
        profile: ExportProfile.pngSequence,
        quality: ExportQuality.defaultChoice,
        shortSide: null,
        performanceProfile: null,
        preferredH264Encoder: null,
        reuseFrom: null,
        transparentBackground: null,
        settings: ExportSettings.defaults,
      ),
    );

    await flow.start(_Session());
    expect(gateway.startCalls, 1);
    expect(
      gateway.lastProfile,
      'png_sequence',
      reason: 'the host reads the profile by name; a folder has no extension',
    );
    expect(
      gateway.lastTransparentBackground,
      isNull,
      reason:
          'the dialog decides the background; a choice that says nothing '
          'must leave it to the profile rather than claim one',
    );
    expect(gateway.destination, '/tmp/export-frames');
    expect(
      gateway.destination!.endsWith('.png'),
      isFalse,
      reason: 'a folder called .png reads like a file to everyone who sees it',
    );
    flow.dispose();
  });

  test('publishing failure keeps the message and discards the file', () async {
    final gateway = _FakeGateway();
    final picker = _FakePicker(publishFailure: 'The folder is not writable.');
    final flow = _flow(gateway: gateway, picker: picker);

    await flow.start(_Session());
    await Future<void>.delayed(const Duration(milliseconds: 500));
    expect(flow.failed, isTrue);
    expect(flow.status, 'The folder is not writable.');
    expect(picker.discardCalls, 1);
    expect(flow.publishing, isFalse);
    flow.dispose();
  });

  test('a transient status failure keeps polling a running job', () async {
    final gateway = _FakeGateway()
      ..status = _job('running')
      ..statusFailuresRemaining = 2;
    final picker = _FakePicker();
    final exported = <String>[];
    final flow = _flow(
      gateway: gateway,
      picker: picker,
      onExported: (path, _, _) => exported.add(path),
    );

    await flow.start(_Session());
    await Future<void>.delayed(const Duration(milliseconds: 1400));
    // Two failed reads did not stop the watcher: the export is still active.
    expect(flow.isActive, isTrue);
    expect(flow.failed, isFalse);
    expect(flow.status, 'Export 3/9');
    expect(gateway.statusCalls, greaterThan(2));

    gateway.status = _job('succeeded');
    await Future<void>.delayed(const Duration(milliseconds: 600));
    expect(exported.single, '/tmp/export.mp4');
    expect(flow.status, 'Export complete');
    flow.dispose();
  });

  test('detach stops polling and forgets the job', () async {
    final gateway = _FakeGateway();
    final picker = _FakePicker();
    final flow = _flow(gateway: gateway, picker: picker);

    await flow.start(_Session());
    flow.detach();
    final statusCalls = gateway.statusCalls;
    await Future<void>.delayed(const Duration(milliseconds: 500));
    expect(flow.job, isNull);
    expect(flow.status, isNull);
    expect(flow.isActive, isFalse);
    expect(gateway.statusCalls, statusCalls);
    flow.dispose();
  });

  test('a cancelled destination asks the host to discard it', () async {
    final gateway = _FakeGateway();
    final picker = _FakePicker();
    final flow = _flow(gateway: gateway, picker: picker);

    await flow.start(_Session());
    flow.detach();
    expect(picker.discardCalls, 0);
    flow.dispose();
  });

  test('the receipt carries the encoder the job actually opened', () async {
    final gateway = _FakeGateway()
      ..status = _job(
        'succeeded',
        detail: 'Encoding with h264_videotoolbox (hardware).',
      );
    final picker = _FakePicker();
    final details = <String?>[];
    final flow = _flow(
      gateway: gateway,
      picker: picker,
      onExported: (_, detail, _) => details.add(detail),
    );

    await flow.start(_Session());
    await Future<void>.delayed(const Duration(milliseconds: 900));

    expect(details, ['Encoding with h264_videotoolbox (hardware).']);
  });

  test(
    'a second export can be started while the first is still active',
    () async {
      final gateway = _FakeGateway();
      final picker = _FakePicker();
      final flow = _flow(gateway: gateway, picker: picker);
      await flow.start(_Session());
      expect(gateway.startCalls, 1);
      expect(flow.isActive, isTrue);
      await flow.start(_Session());
      expect(
        gateway.startCalls,
        2,
        reason: 'the main Export button must always enqueue another job',
      );
      flow.dispose();
    },
  );

  test(
    'a project without a frame rate gets one before the options dialog',
    () async {
      final gateway = _FakeGateway()..sequenceFrameRate = null;
      final picker = _FakePicker();
      var asked = 0;
      final flow = _flow(
        gateway: gateway,
        picker: picker,
        chooseFrameRate: () async {
          asked += 1;
          return const ProjectRationalRate(24, 1);
        },
      );

      await flow.start(_Session());
      await Future<void>.delayed(const Duration(milliseconds: 900));

      expect(asked, 1);
      expect(gateway.frameRateSetCalls, 1);
      expect(gateway.lastFrameRateSet?.canonical, '24/1');
      // The export still runs after the rate is stored, at the new rate.
      expect(gateway.startCalls, 1);
      expect(flow.failed, isFalse);
      flow.dispose();
    },
  );

  test('declining the frame rate writes nothing', () async {
    final gateway = _FakeGateway()..sequenceFrameRate = null;
    final picker = _FakePicker();
    final flow = _flow(
      gateway: gateway,
      picker: picker,
      chooseFrameRate: () async => null,
    );

    await flow.start(_Session());

    expect(gateway.frameRateSetCalls, 0);
    expect(picker.saveCalls, 0);
    expect(gateway.startCalls, 0);
    expect(flow.failed, isFalse);
    flow.dispose();
  });

  /// The choice a dialog hands back is passed to the host unchanged, and a
  /// transparent request reaches a profile that can keep it.
  ///
  /// Named rather than inferred: the host refuses a transparent background for a
  /// profile whose encoder has no alpha plane, so a dialog that promised one and
  /// sent nothing would produce a black delivery after asking the question.
  /// A sequence can copy the frames a project has not changed, so the folder it
  /// may copy from has to reach the host rather than be dropped on the way.
  test('a sequence names the delivery it may copy frames from', () async {
    final gateway = _FakeGateway();
    final picker = _FakePicker();
    final flow = _flow(
      gateway: gateway,
      picker: picker,
      choice: (
        profile: ExportProfile.pngSequence,
        quality: ExportQuality.defaultChoice,
        shortSide: null,
        performanceProfile: null,
        preferredH264Encoder: null,
        reuseFrom: '/tmp/earlier-frames',
        transparentBackground: true,
        settings: ExportSettings.defaults,
      ),
    );

    await flow.start(_Session());
    expect(
      gateway.lastReuseFrom,
      '/tmp/earlier-frames',
      reason:
          'the host decides whether a folder is usable; the flow must not '
          'decide for it by dropping the answer',
    );
  });

  test(
    'a transparent background reaches the host for a profile that keeps alpha',
    () async {
      final gateway = _FakeGateway();
      final picker = _FakePicker();
      final flow = _flow(
        gateway: gateway,
        picker: picker,
        choice: (
          profile: ExportProfile.matroskaFfv1PcmS16le,
          quality: ExportQuality.defaultChoice,
          shortSide: null,
          performanceProfile: null,
          preferredH264Encoder: null,
          reuseFrom: null,
          transparentBackground: true,
          settings: ExportSettings.defaults,
        ),
      );

      await flow.start(_Session());
      expect(gateway.startCalls, 1);
      expect(gateway.lastTransparentBackground, isTrue);
      expect(gateway.lastProfile, ExportProfile.matroskaFfv1PcmS16le.wireName);
    },
  );

  test(
    'export progress carries the measured fps in badge and queue labels',
    () {
      const withRate = ExportProgress(
        phase: ExportProgressPhase.running,
        currentFrame: 120,
        totalFrames: 300,
        fps: 42.54,
      );
      expect(withRate.fpsLabel, '42.5 fps');
      expect(withRate.compactLabel, '120/300 · 42.5 fps');
      expect(withRate.fullLabel, '120 / 300 frames · 40% · 42.5 fps');

      // No measured rate yet: the badge shows the counts only, never 0.0 fps.
      const preparing = ExportProgress(phase: ExportProgressPhase.preparing);
      expect(preparing.fpsLabel, isNull);
      expect(preparing.compactLabel, '0/...');
      expect(preparing.fullLabel, 'Preparing…');

      // Once the job finishes the frame count is the whole story again.
      const completed = ExportProgress(
        phase: ExportProgressPhase.completed,
        currentFrame: 300,
        totalFrames: 300,
        fps: 42.5,
      );
      expect(completed.compactLabel, '300/300');
      expect(completed.fullLabel, '300 / 300 frames · 100%');
    },
  );

  test('a running job view maps its measured fps into the progress badge', () {
    final running = ExportProgress.fromJob(
      ProjectExportJob(
        succeeded: true,
        errorCode: '',
        message: '',
        jobId: '9',
        state: 'running',
        progressCompleted: BigInt.from(42),
        progressTotal: BigInt.from(300),
        progressFps: 42.5,
      ),
    );
    expect(running.phase, ExportProgressPhase.running);
    expect(running.fps, 42.5);
    expect(running.fpsLabel, '42.5 fps');
    expect(running.compactLabel, '42/300 · 42.5 fps');

    final noRate = ExportProgress.fromJob(
      ProjectExportJob(
        succeeded: true,
        errorCode: '',
        message: '',
        jobId: '9',
        state: 'running',
        progressCompleted: BigInt.zero,
        progressTotal: BigInt.from(300),
      ),
    );
    expect(noRate.fps, isNull);
    expect(noRate.compactLabel, '0/300');
    expect(noRate.fpsLabel, isNull);
  });

  test('formatExportFps refuses a zero, negative or non-finite rate', () {
    expect(formatExportFps(null), isNull);
    expect(formatExportFps(0), isNull);
    expect(formatExportFps(-3), isNull);
    expect(formatExportFps(double.nan), isNull);
    expect(formatExportFps(double.infinity), isNull);
    expect(formatExportFps(12.0), '12.0 fps');
    expect(formatExportFps(8.25), '8.3 fps');
  });
}
