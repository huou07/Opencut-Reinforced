import 'ai_model_download.dart';

import 'dart:async';
import 'dart:convert';
import 'dart:io';

import 'package:flutter/foundation.dart';
import 'package:flutter/services.dart';

import 'package:or_app_bridge/or_app_bridge.dart' as rust;
import 'package:or_viewer_texture/or_viewer_texture.dart';

import 'ai_models.dart';
import 'audio_bus_level.dart';
import 'export_profile.dart';
import 'gif_conversion.dart';
import 'project_diagnostics.dart';
import 'project_gateway.dart';

class RustProjectGateway
    implements
        ProjectGateway,
        ProjectPreviewScopesGateway,
        DetachedWebSurfaceGateway,
        ProjectSaveAsGateway,
        ProjectAiGenerationGateway,
        ProjectDiagnosticsGateway,
        ProjectAiModelGateway,
        ProjectAiModelDownloadGateway,
        GifConversionGateway,
        TimelineBusLevelGateway {
  const RustProjectGateway();

  /// Runs one bridge call and turns the bridge's own exception into the window's.
  ///
  /// `rust.ProjectBridgeError` is generated and implements `FrbException` with a
  /// code, a message and no `toString`, so an unconverted one reaches a surface as
  /// `Instance of 'ProjectBridgeError'` — the code and the reason both gone. Ten
  /// methods of this gateway used to let it through while the rest converted it;
  /// `test/bridge_error_guard_test.dart` now holds every one of them to this.
  static Future<T> _converted<T>(Future<T> Function() call) async {
    try {
      return await call();
    } on rust.ProjectBridgeError catch (error) {
      throw ProjectGatewayException(error.code, error.message);
    }
  }

  @override
  Future<ProjectSessionHandle> createProject(String path, String name) async {
    try {
      return _RustProjectSession(
        await rust.createProject(path: path, name: name),
      );
    } on rust.ProjectBridgeError catch (error) {
      throw ProjectGatewayException(error.code, error.message);
    }
  }

  @override
  Future<void> saveProjectAs(ProjectSessionHandle session, String path) async {
    final result = await _host(session).saveAs(destination: path);
    if (!result.succeeded) {
      throw ProjectGatewayException(result.errorCode, result.message);
    }
  }

  @override
  Future<ProjectSessionHandle> openProject(String path) async {
    try {
      return _RustProjectSession(await rust.openProject(path: path));
    } on rust.ProjectBridgeError catch (error) {
      throw ProjectGatewayException(error.code, error.message);
    }
  }

  @override
  Future<ProjectWebSurfaceState> startWebSurface(
    ProjectSessionHandle session, {
    required String host,
    required int port,
  }) async {
    try {
      return _webState(
        await _host(session).startWebSurface(host: host, port: port),
      );
    } on rust.ProjectBridgeError catch (error) {
      throw ProjectGatewayException(error.code, error.message);
    }
  }

  /// Starts the browser surface while the window has no project open.
  ///
  /// The Web page must be able to create its first project itself, so the socket
  /// is not tied to a live session. The same global runtime later receives the
  /// project through the page's own lifecycle routes.
  @override
  Future<ProjectWebSurfaceState> startDetachedWebSurface({
    required String host,
    required int port,
  }) async {
    try {
      return _webState(
        await rust.startWebSurfaceDetached(host: host, port: port),
      );
    } on rust.ProjectBridgeError catch (error) {
      throw ProjectGatewayException(error.code, error.message);
    }
  }

  @override
  Future<ProjectWebSurfaceState> stopDetachedWebSurface() async {
    try {
      return _webState(await rust.stopWebSurfaceDetached());
    } on rust.ProjectBridgeError catch (error) {
      throw ProjectGatewayException(error.code, error.message);
    }
  }

  @override
  Future<ProjectWebSurfaceState> webSurfaceStateDetached() async {
    try {
      return _webState(await rust.webSurfaceStateDetached());
    } on rust.ProjectBridgeError catch (error) {
      throw ProjectGatewayException(error.code, error.message);
    }
  }

  @override
  Future<ProjectWebSurfaceState> stopWebSurface(
    ProjectSessionHandle session,
  ) async {
    try {
      return _webState(await _host(session).stopWebSurface());
    } on rust.ProjectBridgeError catch (error) {
      throw ProjectGatewayException(error.code, error.message);
    }
  }

  @override
  Future<ProjectWebSurfaceState> webSurfaceState(
    ProjectSessionHandle session,
  ) async {
    try {
      return _webState(await _host(session).webSurfaceState());
    } on rust.ProjectBridgeError catch (error) {
      throw ProjectGatewayException(error.code, error.message);
    }
  }

  static ProjectWebSurfaceState _webState(rust.WebSurfaceState state) =>
      ProjectWebSurfaceState(
        running: state.running,
        address: state.address,
        host: state.host,
        port: state.port,
        connections: state.connections.toInt(),
      );

  @override
  @override
  Future<ProjectOtioExport> exportOtio(ProjectSessionHandle session) async {
    try {
      final view = await _host(session).exportOtio();
      return ProjectOtioExport(
        json: view.json,
        clips: view.clips.toInt(),
        gaps: view.gaps.toInt(),
        complete: view.complete,
        skipped: [
          for (final skipped in view.skipped)
            ProjectOtioSkipped(track: skipped.track, content: skipped.content),
        ],
      );
    } on rust.ProjectBridgeError catch (error) {
      throw ProjectGatewayException(error.code, error.message);
    }
  }

  @override
  Future<ProjectOtioImport> importOtio(
    ProjectSessionHandle session,
    String path,
  ) async {
    try {
      final view = await _host(session).importOtio(path: path);
      return ProjectOtioImport(
        tracks: view.tracks.toInt(),
        clips: view.clips.toInt(),
        skipped: view.skipped.toInt(),
        unresolved: List<String>.unmodifiable(view.unresolved),
        mismatched: List<String>.unmodifiable(view.mismatched),
      );
    } on rust.ProjectBridgeError catch (error) {
      throw ProjectGatewayException(error.code, error.message);
    }
  }

  @override
  Future<ProjectReadModel> summary(ProjectSessionHandle session) async {
    try {
      return _readModel(await _host(session).summary());
    } on rust.ProjectBridgeError catch (error) {
      throw ProjectGatewayException(error.code, error.message);
    }
  }

  @override
  Future<ProjectPreviewState> previewState(ProjectSessionHandle session) async {
    try {
      return _preview(await _host(session).previewState());
    } on rust.ProjectBridgeError catch (error) {
      throw ProjectGatewayException(error.code, error.message);
    }
  }

  @override
  Future<ProjectPreviewState> previewSetScopes(
    ProjectSessionHandle session, {
    required bool enabled,
  }) async {
    try {
      return _preview(await _host(session).previewSetScopes(enabled: enabled));
    } on rust.ProjectBridgeError catch (error) {
      throw ProjectGatewayException(error.code, error.message);
    }
  }

  @override
  Future<ProjectPreviewState> previewSeek(
    ProjectSessionHandle session,
    ProjectRationalTime position,
  ) async {
    try {
      if (Platform.isAndroid) {
        return await _androidPreview(
          session,
          rust.PreviewPreparationActionView.seek,
          position: _rustTime(position),
        );
      }
      return _preview(
        await _host(session).previewSeek(position: _rustTime(position)),
      );
    } on rust.ProjectBridgeError catch (error) {
      throw ProjectGatewayException(error.code, error.message);
    }
  }

  Future<ProjectPreviewState> _androidPreview(
    ProjectSessionHandle session,
    rust.PreviewPreparationActionView action, {
    rust.RationalTimeView? position,
  }) async {
    final host = _host(session);
    final prepared = await host.previewPrepare(
      action: action,
      position: position,
    );
    final requestId = prepared.requestId;
    if (requestId == null) return _preview(prepared.state);
    try {
      final registered = await OrViewerTexture.setMediaSources(
        prepared.sources,
        generation: requestId,
        owner: (await host.summary()).projectInstanceId,
      );
      if (!registered) {
        throw const ProjectGatewayException(
          'MEDIA_SOURCE_REGISTRATION_FAILED',
          'An Android media source could not be registered. Select it again and retry preview.',
        );
      }
      return _preview(await host.previewCompletePrepared(requestId: requestId));
    } catch (error) {
      // A concurrently closed host has already cancelled and released its work.
      try {
        await host.previewAbortPrepared(requestId: requestId);
      } on rust.ProjectBridgeError catch (abortError) {
        if (abortError.code != 'PROJECT_CLOSED') rethrow;
      }
      if (error is PlatformException) {
        throw ProjectGatewayException(
          error.code,
          error.message ??
              'Android media access is unavailable. Select the source again.',
        );
      }
      if (error is MissingPluginException) {
        throw const ProjectGatewayException(
          'MEDIA_SOURCE_UNAVAILABLE',
          'Android media access is unavailable. Restart the application.',
        );
      }
      rethrow;
    }
  }

  @override
  Future<ProjectPreviewState> previewResetMeters(
    ProjectSessionHandle session,
  ) async {
    return _preview(
      await _converted(() => _host(session).previewResetMeters()),
    );
  }

  @override
  Future<ProjectLoudnessCorrection?> previewLoudnessCorrection(
    ProjectSessionHandle session, {
    ProjectLoudnessTarget target = ProjectLoudnessTarget.broadcast,
  }) async {
    final view = await _converted(
      () => _host(session).previewLoudnessCorrection(target: target.toWire()),
    );
    if (view == null) return null;
    return ProjectLoudnessCorrection(
      target: target,
      measuredLufs: view.measuredLufs,
      distanceLu: view.distanceLu,
      gainMillidecibels: view.gainMillidecibels,
      clamped: view.clamped,
      limiterEngaged: view.limiterEngaged,
      actionable: view.actionable,
      summary: view.summary,
    );
  }

  @override
  Future<ProjectPreviewState> previewPlay(ProjectSessionHandle session) async {
    try {
      if (Platform.isAndroid) {
        return await _androidPreview(
          session,
          rust.PreviewPreparationActionView.play,
        );
      }
      return _preview(await _host(session).previewPlay());
    } on rust.ProjectBridgeError catch (error) {
      throw ProjectGatewayException(error.code, error.message);
    }
  }

  @override
  Future<ProjectPreviewState> previewPause(ProjectSessionHandle session) async {
    try {
      return _preview(await _host(session).previewPause());
    } on rust.ProjectBridgeError catch (error) {
      throw ProjectGatewayException(error.code, error.message);
    }
  }

  @override
  Future<ProjectPreviewState> previewStep(
    ProjectSessionHandle session,
    ProjectPreviewFrameStep direction,
  ) async {
    try {
      if (Platform.isAndroid) {
        return await _androidPreview(
          session,
          direction == ProjectPreviewFrameStep.previous
              ? rust.PreviewPreparationActionView.stepPrevious
              : rust.PreviewPreparationActionView.stepNext,
        );
      }
      return _preview(
        await _host(session).previewStep(
          direction: switch (direction) {
            ProjectPreviewFrameStep.previous =>
              rust.PreviewFrameStepView.previous,
            ProjectPreviewFrameStep.next => rust.PreviewFrameStepView.next,
          },
        ),
      );
    } on rust.ProjectBridgeError catch (error) {
      throw ProjectGatewayException(error.code, error.message);
    }
  }

  @override
  Future<ProjectPreviewState> previewTick(ProjectSessionHandle session) async {
    try {
      if (Platform.isAndroid) {
        return await _androidPreview(
          session,
          rust.PreviewPreparationActionView.tick,
        );
      }
      return _preview(await _host(session).previewTick());
    } on rust.ProjectBridgeError catch (error) {
      throw ProjectGatewayException(error.code, error.message);
    }
  }

  @override
  Future<ProjectActionResult> setTimelineSequenceFrameRate(
    ProjectSessionHandle session,
    ProjectReadModel current,
    ProjectRationalRate? sequenceFrameRate,
  ) async => _action(
    await _host(session).setTimelineSequenceFrameRate(
      projectId: current.projectId,
      projectInstanceId: current.projectInstanceId,
      expectedRevision: current.revision,
      sequenceFrameRate: sequenceFrameRate == null
          ? null
          : rust.RationalRateView(
              numerator: sequenceFrameRate.numerator,
              denominator: sequenceFrameRate.denominator,
            ),
    ),
  );

  @override
  Future<ProjectTimelineSequenceSettings> timelineSequenceSettings(
    ProjectSessionHandle session,
  ) async {
    try {
      final settings = await _host(session).timelineSequenceSettings();
      final rate = settings.sequenceFrameRate;
      final canvas = settings.sequenceCanvas;
      return ProjectTimelineSequenceSettings(
        sequenceFrameRate: rate == null
            ? null
            : ProjectRationalRate(rate.numerator, rate.denominator),
        sequenceCanvas: canvas == null
            ? null
            : ProjectSequenceCanvas(canvas.width, canvas.height),
        masterGainMillidecibels: settings.masterGainMillidecibels,
        masterCeilingMillidecibels: settings.masterCeilingMillidecibels,
      );
    } on rust.ProjectBridgeError catch (error) {
      throw ProjectGatewayException(error.code, error.message);
    }
  }

  @override
  Future<ProjectDiagnostics> loadProjectDiagnostics(
    ProjectSessionHandle session,
  ) async {
    final raw = await _converted(() => _host(session).projectDiagnosticsJson());
    final decoded = jsonDecode(raw);
    if (decoded is! Map<String, Object?>) {
      throw const ProjectGatewayException(
        'PROJECT_VALIDATE_UNREADABLE',
        'the host did not describe the project validation result',
      );
    }
    return ProjectDiagnostics.fromQueryResult(decoded);
  }

  @override
  Future<ProjectAiModelCatalog> aiModels() async {
    final catalog = await _converted(rust.aiModels);
    return ProjectAiModelCatalog(
      storeRoot: catalog.storeRoot,
      models: [
        for (final model in catalog.models)
          ProjectAiModel(
            modelId: model.modelId,
            label: model.label,
            task: model.task,
            taskLabel: model.taskLabel,
            summary: model.summary,
            license: model.license,
            provenance: model.provenance,
            source: model.source,
            sizeBytes: model.sizeBytes.toInt(),
            sha256: model.sha256,
            installed: model.installed,
          ),
      ],
    );
  }

  @override
  Future<ProjectAiModelActionResult> installAiModel({
    required String modelId,
    required String sourcePath,
  }) async {
    try {
      final result = await rust.installAiModel(
        modelId: modelId,
        sourcePath: sourcePath,
      );
      return ProjectAiModelActionResult(
        ok: result.ok,
        modelId: result.modelId,
        installed: result.installed,
        code: result.code,
        message: result.message,
      );
    } on rust.ProjectBridgeError catch (error) {
      return ProjectAiModelActionResult(
        ok: false,
        modelId: modelId,
        installed: false,
        code: error.code,
        message: error.message,
      );
    }
  }

  @override
  Future<ProjectAiModelActionResult> downloadAiModel(String modelId) async {
    final catalog = await aiModels();
    ProjectAiModel? model;
    for (final candidate in catalog.models) {
      if (candidate.modelId == modelId) {
        model = candidate;
        break;
      }
    }
    if (model == null) {
      return ProjectAiModelActionResult(
        ok: false,
        modelId: modelId,
        installed: false,
        code: 'UNKNOWN_AI_MODEL',
        message: 'no local AI model is named $modelId',
      );
    }
    if (model.installed) {
      return ProjectAiModelActionResult(
        ok: true,
        modelId: modelId,
        installed: true,
        code: '',
        message: 'The model is already installed.',
      );
    }
    File? downloaded;
    try {
      downloaded = await downloadAiModelFile(model);
      return await installAiModel(
        modelId: modelId,
        sourcePath: downloaded.path,
      );
    } on AiModelDownloadException catch (error) {
      return ProjectAiModelActionResult(
        ok: false,
        modelId: modelId,
        installed: false,
        code: error.code,
        message: error.message,
      );
    } catch (error) {
      return ProjectAiModelActionResult(
        ok: false,
        modelId: modelId,
        installed: false,
        code: 'MODEL_DOWNLOAD_FAILED',
        message: 'The model could not be downloaded: $error',
      );
    } finally {
      if (downloaded != null) await deleteAiModelDownload(downloaded);
    }
  }

  @override
  Future<ProjectAiModelActionResult> removeAiModel(String modelId) async {
    try {
      final result = await rust.removeAiModel(modelId: modelId);
      return ProjectAiModelActionResult(
        ok: result.ok,
        modelId: result.modelId,
        installed: result.installed,
        code: result.code,
        message: result.message,
      );
    } on rust.ProjectBridgeError catch (error) {
      return ProjectAiModelActionResult(
        ok: false,
        modelId: modelId,
        installed: true,
        code: error.code,
        message: error.message,
      );
    }
  }

  @override
  Future<ProjectAiGenerationStatus> aiGenerationSettings(
    ProjectSessionHandle session,
  ) async {
    try {
      final view = await _host(session).projectAiGenerationSettings();
      return ProjectAiGenerationStatus(
        stored: view.stored,
        settings: ProjectAiGenerationSettings(
          width: view.width,
          height: view.height,
          frameRateNumerator: view.frameRateNumerator,
          frameRateDenominator: view.frameRateDenominator,
        ),
        generatedAssets: view.generatedAssets
            .map(
              (asset) => ProjectGeneratedAsset(
                mediaId: asset.mediaId,
                kind: asset.kind,
                source: asset.source,
                width: asset.width,
                height: asset.height,
                frameRateNumerator: asset.frameRateNumerator,
                frameRateDenominator: asset.frameRateDenominator,
                compatible: asset.compatible,
                differences: asset.differences,
                exportNeedsRegeneration: asset.exportNeedsRegeneration,
              ),
            )
            .toList(),
        exportWarning: view.exportWarning,
      );
    } on rust.ProjectBridgeError catch (error) {
      throw ProjectGatewayException(error.code, error.message);
    }
  }

  @override
  Future<ProjectActionResult> setAiGeneration(
    ProjectSessionHandle session,
    ProjectReadModel current, {
    required int width,
    required int height,
    required int frameRateNumerator,
    required int frameRateDenominator,
  }) async => _action(
    await _host(session).setProjectAiGeneration(
      projectId: current.projectId,
      projectInstanceId: current.projectInstanceId,
      expectedRevision: current.revision,
      width: width,
      height: height,
      frameRateNumerator: frameRateNumerator,
      frameRateDenominator: frameRateDenominator,
    ),
  );

  @override
  Future<ProjectActionResult> recordMediaGeneration(
    ProjectSessionHandle session,
    ProjectReadModel current, {
    required String mediaId,
    required String kind,
    String? source,
    required int width,
    required int height,
    required int frameRateNumerator,
    required int frameRateDenominator,
    required int settingsWidth,
    required int settingsHeight,
    required int settingsFrameRateNumerator,
    required int settingsFrameRateDenominator,
  }) async => _action(
    await _host(session).setMediaGeneration(
      projectId: current.projectId,
      projectInstanceId: current.projectInstanceId,
      expectedRevision: current.revision,
      mediaId: mediaId,
      kind: kind,
      source: source,
      width: width,
      height: height,
      frameRateNumerator: frameRateNumerator,
      frameRateDenominator: frameRateDenominator,
      settingsWidth: settingsWidth,
      settingsHeight: settingsHeight,
      settingsFrameRateNumerator: settingsFrameRateNumerator,
      settingsFrameRateDenominator: settingsFrameRateDenominator,
    ),
  );

  @override
  Future<ProjectActionResult> setTimelineMaster(
    ProjectSessionHandle session,
    ProjectReadModel current, {
    required int gainMillidecibels,
    required int? ceilingMillidecibels,
  }) async => _action(
    await _host(session).setTimelineMaster(
      projectId: current.projectId,
      projectInstanceId: current.projectInstanceId,
      expectedRevision: current.revision,
      gainMillidecibels: gainMillidecibels,
      ceilingMillidecibels: ceilingMillidecibels,
    ),
  );

  @override
  Future<ProjectActionResult> setTimelineSequenceCanvas(
    ProjectSessionHandle session,
    ProjectReadModel current,
    ProjectSequenceCanvas? canvas,
  ) async => _action(
    await _host(session).setTimelineSequenceCanvas(
      projectId: current.projectId,
      projectInstanceId: current.projectInstanceId,
      expectedRevision: current.revision,
      width: canvas?.width,
      height: canvas?.height,
    ),
  );

  @override
  Future<ProjectActionResult> setTimelineSequenceShutter(
    ProjectSessionHandle session,
    ProjectReadModel current,
    int fractionBasisPoints,
  ) async => _action(
    await _host(session).setTimelineSequenceShutter(
      projectId: current.projectId,
      projectInstanceId: current.projectInstanceId,
      expectedRevision: current.revision,
      fractionBasisPoints: fractionBasisPoints,
    ),
  );

  @override
  Future<ProjectPreviewState> previewSetSpeed(
    ProjectSessionHandle session,
    double speed,
  ) async {
    try {
      return _preview(await _host(session).previewSetSpeed(speed: speed));
    } on rust.ProjectBridgeError catch (error) {
      throw ProjectGatewayException(error.code, error.message);
    }
  }

  /// Not drawable without a surface: the window's own viewer reads a texture.
  ///
  /// The desktop never asks for bytes — it binds the texture the runtime publishes — so
  /// a call here is a caller that took the browser's path on a machine that has the
  /// cheaper one.
  @override
  Future<Uint8List> previewFramePng(
    ProjectSessionHandle session,
    ProjectRationalTime position, {
    int maxWidth = 1280,
    bool cache = true,
  }) async => throw UnsupportedError(
    'the desktop draws its preview through a texture; a still as bytes is the '
    'browser\'s path (docs/architecture/remote-web-shares-the-window.md)',
  );

  @override
  Future<ProjectActionResult> rename(
    ProjectSessionHandle session,
    ProjectReadModel current,
    String name,
  ) async => _action(
    await _host(session).rename(
      projectId: current.projectId,
      projectInstanceId: current.projectInstanceId,
      expectedRevision: current.revision,
      name: name,
    ),
  );

  @override
  Future<ProjectActionResult> undo(
    ProjectSessionHandle session,
    ProjectReadModel current,
  ) async => _action(
    await _host(session).undo(
      projectId: current.projectId,
      projectInstanceId: current.projectInstanceId,
      expectedRevision: current.revision,
    ),
  );

  @override
  Future<ProjectActionResult> redo(
    ProjectSessionHandle session,
    ProjectReadModel current,
  ) async => _action(
    await _host(session).redo(
      projectId: current.projectId,
      projectInstanceId: current.projectInstanceId,
      expectedRevision: current.revision,
    ),
  );

  @override
  Future<ProjectMediaPage> listMediaPage(
    ProjectSessionHandle session, {
    required int offset,
    required int limit,
    String? query,
  }) async {
    try {
      final page = await _host(session).listMediaPage(
        offset: BigInt.from(offset),
        limit: BigInt.from(limit),
        query: query,
      );
      return ProjectMediaPage(
        projectId: page.projectId,
        projectInstanceId: page.projectInstanceId,
        projectRevision: page.projectRevision,
        items: page.items
            .map(
              (item) => ProjectMediaItem(
                mediaId: item.mediaId,
                sourceUri: item.sourceUri,
                sourceAvailable: item.sourceAvailable,
                formatNames: List.unmodifiable(item.formatNames),
                duration: item.duration,
                videoDetails: item.videoDetails,
                hasVideoStream: item.videoDetails != null,
                hasAudioStream: item.audioDetails != null,
                audioDetails: item.audioDetails,
                provenanceTool: item.provenanceTool,
                provenanceVersion: item.provenanceVersion,
                provenanceSourceProject: item.provenanceSourceProject,
                provenanceManifest: item.provenanceManifest,
                provenanceCommand: item.provenanceCommand,
                provenanceOutput: item.provenanceOutput,
                provenanceRecord: item.provenanceRecord,
                assetId: item.assetId,
                assetCredit: item.assetCredit,
                containerDuration: item.containerDuration == null
                    ? null
                    : _projectRationalTime(item.containerDuration!),
                firstVideoDuration: item.firstVideoDuration == null
                    ? null
                    : _projectRationalTime(item.firstVideoDuration!),
                firstAudioDuration: item.firstAudioDuration == null
                    ? null
                    : _projectRationalTime(item.firstAudioDuration!),
              ),
            )
            .toList(growable: false),
        totalCount: page.totalCount.toInt(),
        offset: page.offset.toInt(),
        limit: page.limit.toInt(),
        nextOffset: page.nextOffset?.toInt(),
      );
    } on rust.ProjectBridgeError catch (error) {
      throw ProjectGatewayException(error.code, error.message);
    }
  }

  @override
  Future<List<String>> projectAssetCredits(ProjectSessionHandle session) async {
    // A plain read with no project revision and no command: the bridge answers an
    // empty list rather than an error when a page cannot be read, so there is no
    // failure here that would hide a credit a person owes.
    return _host(session).projectAssetCredits();
  }

  @override
  Future<DeliveryReceipt?> deliveryReceipt(
    ProjectSessionHandle session,
    String destination,
  ) async {
    try {
      final view = await _host(session)
          .deliveryReceipt(destination: destination);
      if (view == null) return null;
      return DeliveryReceipt(
        path: view.path,
        sidecar: view.sidecar,
        clips: view.clips.toInt(),
        digest: view.digest,
        currentDigest: view.currentDigest,
        belongsToThisProject: view.belongsToThisProject,
        compared: view.compared,
        differences: [
          for (final difference in view.differences)
            DeliveryDifference(
              clipId: difference.clipId,
              kind: difference.kind,
              track: difference.track,
              clip: difference.clip,
            ),
        ],
        sequenceDifferences: view.sequenceDifferences,
        codec: view.codec,
        width: view.width,
        height: view.height,
        frameRateNumerator: view.frameRateNumerator,
        frameRateDenominator: view.frameRateDenominator,
        encoder: view.encoder,
        videoQuality: view.videoQuality,
        bitDepth: view.bitDepth,
        audioCodec: view.audioCodec,
        audioBitrateBps: view.audioBitrateBps,
        audioSampleRate: view.audioSampleRate,
        audioBitDepth: view.audioBitDepth,
        audioChannels: view.audioChannels,
        proresProfile: view.proresProfile,
        videoBitrateBps: view.videoBitrateBps.toInt(),
        videoCrf: view.videoCrf,
        encodePreset: view.encodePreset,
      );
    } on rust.ProjectBridgeError catch (error) {
      throw ProjectGatewayException(error.code, error.message);
    }
  }

  @override
  Future<ProjectTimelineTracks> listTimelineTracks(
    ProjectSessionHandle session,
  ) async {
    try {
      final result = await _host(session).listTimelineTracks();
      return ProjectTimelineTracks(
        projectId: result.projectId,
        projectInstanceId: result.projectInstanceId,
        projectRevision: result.projectRevision,
        items: result.items
            .map(
              (track) => ProjectTimelineTrack(
                trackId: track.trackId,
                kind: _projectTimelineKind(track.kind),
                clipCount: track.clipCount.toInt(),
                state: ProjectTimelineTrackState(
                  locked: track.state.locked,
                  visible: track.state.visible,
                  muted: track.state.muted,
                  solo: track.state.solo,
                  gainMillidecibels: track.state.gainMillidecibels,
                  panBasisPoints: track.state.panBasisPoints,
                  effects: [
                    for (final effect in track.state.effects)
                      ProjectTrackEffect(
                        id: effect.id,
                        amountMilli: effect.amountMilli,
                        radiusMilli: effect.radiusMilli,
                        levels: effect.levels,
                        bypassed: effect.bypassed,
                      ),
                  ],
                  bus: track.state.bus,
                  // Read back, not only written: the send had a value in the
                  // domain and a control in the dialog, but this read path left
                  // it out, so reopening the mixer showed the share at 0 % after
                  // somebody had set it. A control that forgets its own value is
                  // a control that makes the next edit an overwrite.
                  sendBasisPoints: track.state.sendBasisPoints,
                  sendIsPreFader: track.state.sendIsPreFader,
                ),
              ),
            )
            .toList(growable: false),
        buses: [
          for (final bus in result.buses)
            ProjectAudioBus(
              id: bus.id,
              name: bus.name,
              summary: bus.summary,
              roomDecayMilliseconds: bus.roomDecayMilliseconds,
              roomMixHundredths: bus.roomMixHundredths,
              muted: bus.muted,
              solo: bus.solo,
              gainMillidecibels: bus.gainMillidecibels,
              panBasisPoints: bus.panBasisPoints,
            ),
        ],
      );
    } on rust.ProjectBridgeError catch (error) {
      throw ProjectGatewayException(error.code, error.message);
    }
  }

  @override
  Future<ProjectTimelineClipPage> listTimelineClips(
    ProjectSessionHandle session, {
    required String trackId,
    required int offset,
    required int limit,
  }) async {
    try {
      final page = await _host(session).listTimelineClips(
        trackId: trackId,
        offset: BigInt.from(offset),
        limit: BigInt.from(limit),
      );
      return ProjectTimelineClipPage(
        projectId: page.projectId,
        projectInstanceId: page.projectInstanceId,
        projectRevision: page.projectRevision,
        trackId: page.trackId,
        items: page.items.map(_projectClip).toList(growable: false),
        totalCount: page.totalCount.toInt(),
        offset: page.offset.toInt(),
        limit: page.limit.toInt(),
        nextOffset: page.nextOffset?.toInt(),
      );
    } on rust.ProjectBridgeError catch (error) {
      throw ProjectGatewayException(error.code, error.message);
    }
  }

  @override
  Future<ProjectTimelineVisualSettings> getTimelineClipVisualSettings(
    ProjectSessionHandle session,
    ProjectReadModel current, {
    required String trackId,
    required String clipId,
  }) async {
    try {
      final settings = await _host(session).getTimelineClipVisualSettings(
        projectId: current.projectId,
        projectInstanceId: current.projectInstanceId,
        expectedRevision: current.revision,
        trackId: trackId,
        clipId: clipId,
      );
      return ProjectTimelineVisualSettings(
        xMilliCanvas: settings.xMilliCanvas,
        yMilliCanvas: settings.yMilliCanvas,
        scaleXMilli: settings.scaleXMilli,
        scaleYMilli: settings.scaleYMilli,
        rotationMilliDegrees: settings.rotationMilliDegrees,
        anchorXBasisPoints: settings.anchorXBasisPoints,
        anchorYBasisPoints: settings.anchorYBasisPoints,
        cropLeftBasisPoints: settings.cropLeftBasisPoints,
        cropTopBasisPoints: settings.cropTopBasisPoints,
        cropRightBasisPoints: settings.cropRightBasisPoints,
        cropBottomBasisPoints: settings.cropBottomBasisPoints,
        opacityBasisPoints: settings.opacityBasisPoints,
        blend: ProjectTimelineBlend.fromCode(settings.blendKind),
        mask: settings.maskShapeKind == 0
            ? null
            : ProjectTimelineMask(
                shape: ProjectMaskShape.fromCode(settings.maskShapeKind),
                centreXBasisPoints: settings.maskCentreXBasisPoints,
                centreYBasisPoints: settings.maskCentreYBasisPoints,
                widthBasisPoints: settings.maskWidthBasisPoints,
                heightBasisPoints: settings.maskHeightBasisPoints,
                rotationMilliDegrees: settings.maskRotationMilliDegrees,
                featherBasisPoints: settings.maskFeatherBasisPoints,
                inverted: settings.maskInverted,
              ),
        cornerPin: settings.cornerPinPresent
            ? ProjectTimelineCornerPin(
                topLeft: ProjectCorner(
                  xBasisPoints: settings.cornerPinTopLeftXBasisPoints,
                  yBasisPoints: settings.cornerPinTopLeftYBasisPoints,
                ),
                topRight: ProjectCorner(
                  xBasisPoints: settings.cornerPinTopRightXBasisPoints,
                  yBasisPoints: settings.cornerPinTopRightYBasisPoints,
                ),
                bottomRight: ProjectCorner(
                  xBasisPoints: settings.cornerPinBottomRightXBasisPoints,
                  yBasisPoints: settings.cornerPinBottomRightYBasisPoints,
                ),
                bottomLeft: ProjectCorner(
                  xBasisPoints: settings.cornerPinBottomLeftXBasisPoints,
                  yBasisPoints: settings.cornerPinBottomLeftYBasisPoints,
                ),
              )
            : null,
        chromaKey: settings.chromaKeyPresent
            ? ProjectTimelineChromaKey(
                red: settings.keyRed,
                green: settings.keyGreen,
                blue: settings.keyBlue,
                similarityBasisPoints: settings.keySimilarityBasisPoints,
                smoothnessBasisPoints: settings.keySmoothnessBasisPoints,
                spillBasisPoints: settings.keySpillBasisPoints,
              )
            : null,
        backgroundRemoval: settings.backgroundRemovalPresent
            ? ProjectTimelineBackgroundRemoval(
                modelId: settings.backgroundRemovalModel,
                edgeShiftBasisPoints:
                    settings.backgroundRemovalEdgeShiftBasisPoints,
                featherBasisPoints:
                    settings.backgroundRemovalFeatherBasisPoints,
              )
            : null,
        curveMaster: settings.curveMaster,
        curveRed: settings.curveRed,
        curveGreen: settings.curveGreen,
        curveBlue: settings.curveBlue,
        updateCurves: settings.updateCurves,
        wheelShadowsBlueAmber: settings.wheelShadowsBlueAmber,
        wheelShadowsGreenMagenta: settings.wheelShadowsGreenMagenta,
        wheelShadowsLumaCodes: settings.wheelShadowsLumaCodes,
        wheelMidtonesBlueAmber: settings.wheelMidtonesBlueAmber,
        wheelMidtonesGreenMagenta: settings.wheelMidtonesGreenMagenta,
        wheelMidtonesLumaCodes: settings.wheelMidtonesLumaCodes,
        wheelHighlightsBlueAmber: settings.wheelHighlightsBlueAmber,
        wheelHighlightsGreenMagenta: settings.wheelHighlightsGreenMagenta,
        wheelHighlightsLumaCodes: settings.wheelHighlightsLumaCodes,
        updateWheels: settings.updateWheels,
        lutName: settings.lutName,
        lutAmountBasisPoints: settings.lutAmountBasisPoints,
        updateLut: settings.updateLut,
        shaderName: settings.shaderName,
        shaderAmountBasisPoints: settings.shaderAmountBasisPoints,
        shaderParametersMilli: Int32List.fromList(
          settings.shaderParametersMilli,
        ),
        updateShader: settings.updateShader,
        adjustment: settings.adjustment,
        updateAdjustment: settings.updateAdjustment,
        brightnessAmountMilli: settings.brightnessAmountMilli,
        contrastAmountMilli: settings.contrastAmountMilli,
        saturationAmountMilli: settings.saturationAmountMilli,
        gaussianBlurRadiusMilli: settings.gaussianBlurRadiusMilli,
        exposureStopsMilli: settings.exposureStopsMilli,
        temperatureAmountMilli: settings.temperatureAmountMilli,
        tintAmountMilli: settings.tintAmountMilli,
        vibranceAmountMilli: settings.vibranceAmountMilli,
        vignetteAmountMilli: settings.vignetteAmountMilli,
        sharpenAmountMilli: settings.sharpenAmountMilli,
        sharpenRadiusMilli: settings.sharpenRadiusMilli,
        posterizeLevels: settings.posterizeLevels,
        hueRotateDegreesMilli: settings.hueRotateDegreesMilli,
        motionBlurDistanceMilli: settings.motionBlurDistanceMilli,
        motionBlurAngleMilliDegrees: settings.motionBlurAngleMilliDegrees,
        spinBlurSweepMilliDegrees: settings.spinBlurSweepMilliDegrees,
        zoomBlurAmountBasisPoints: settings.zoomBlurAmountBasisPoints,
        glowRadiusMilli: settings.glowRadiusMilli,
        glowAmountBasisPoints: settings.glowAmountBasisPoints,
        grainAmountBasisPoints: settings.grainAmountBasisPoints,
        grainSizeHundredths: settings.grainSizeHundredths,
        shadowLiftBasisPoints: settings.shadowLiftBasisPoints,
        highlightRecoverBasisPoints: settings.highlightRecoverBasisPoints,
        clarityAmountBasisPoints: settings.clarityAmountBasisPoints,
        clarityRadiusMilli: settings.clarityRadiusMilli,
        pixelateSizeMilli: settings.pixelateSizeMilli,
        glitchDistanceMilli: settings.glitchDistanceMilli,
        glitchBandMilli: settings.glitchBandMilli,
        edgeDetectAmountBasisPoints: settings.edgeDetectAmountBasisPoints,
        sketchAmountBasisPoints: settings.sketchAmountBasisPoints,
        vhsChromaShiftMilli: settings.vhsChromaShiftMilli,
        vhsScanlineBasisPoints: settings.vhsScanlineBasisPoints,
        bypassedEffects: settings.effectBypassedMask,
        effectStack: Uint8List.fromList(settings.effectStack),
        updateEffectStack: settings.updateEffectStack,
        transitionIn: _projectTransition(settings.transitionInKind),
        transitionInDuration: _projectRationalTime(
          settings.transitionInDuration,
        ),
        transitionInEasing: _projectTransitionEasing(
          settings.transitionInEasing,
        ),
        transitionOut: _projectTransition(settings.transitionOutKind),
        transitionOutDuration: _projectRationalTime(
          settings.transitionOutDuration,
        ),
        transitionOutEasing: _projectTransitionEasing(
          settings.transitionOutEasing,
        ),
        audio: settings.audio == null
            ? null
            : projectAudioSettings(settings.audio!),
      );
    } on rust.ProjectBridgeError catch (error) {
      throw ProjectGatewayException(error.code, error.message);
    }
  }

  @override
  Future<ProjectActionResult> updateTimelineClipVisualSettings(
    ProjectSessionHandle session,
    ProjectReadModel current, {
    required String trackId,
    required String clipId,
    required ProjectTimelineVisualSettings settings,
  }) async => _action(
    await _host(session).updateTimelineClipVisualSettings(
      projectId: current.projectId,
      projectInstanceId: current.projectInstanceId,
      expectedRevision: current.revision,
      trackId: trackId,
      clipId: clipId,
      settings: rust.ProjectTimelineVisualSettingsView(
        effectStack: Uint8List.fromList(settings.effectStack),
        updateEffectStack: settings.updateEffectStack,
        effectBypassedMask: settings.bypassedEffects,
        updateEffectBypass: settings.updateEffectBypass,
        xMilliCanvas: settings.xMilliCanvas,
        yMilliCanvas: settings.yMilliCanvas,
        scaleXMilli: settings.scaleXMilli,
        scaleYMilli: settings.scaleYMilli,
        rotationMilliDegrees: settings.rotationMilliDegrees,
        anchorXBasisPoints: settings.anchorXBasisPoints,
        anchorYBasisPoints: settings.anchorYBasisPoints,
        cropLeftBasisPoints: settings.cropLeftBasisPoints,
        cropTopBasisPoints: settings.cropTopBasisPoints,
        cropRightBasisPoints: settings.cropRightBasisPoints,
        cropBottomBasisPoints: settings.cropBottomBasisPoints,
        opacityBasisPoints: settings.opacityBasisPoints,
        blendKind: settings.blend.code,
        updateBlend: settings.updateBlend,
        maskShapeKind: settings.mask?.shape.code ?? 0,
        maskCentreXBasisPoints: settings.mask?.centreXBasisPoints ?? 5000,
        maskCentreYBasisPoints: settings.mask?.centreYBasisPoints ?? 5000,
        maskWidthBasisPoints: settings.mask?.widthBasisPoints ?? 10000,
        maskHeightBasisPoints: settings.mask?.heightBasisPoints ?? 10000,
        maskRotationMilliDegrees: settings.mask?.rotationMilliDegrees ?? 0,
        maskFeatherBasisPoints: settings.mask?.featherBasisPoints ?? 0,
        maskInverted: settings.mask?.inverted ?? false,
        updateMask: settings.updateMask,
        cornerPinPresent: settings.cornerPin != null,
        cornerPinTopLeftXBasisPoints:
            settings.cornerPin?.topLeft.xBasisPoints ?? 0,
        cornerPinTopLeftYBasisPoints:
            settings.cornerPin?.topLeft.yBasisPoints ?? 0,
        cornerPinTopRightXBasisPoints:
            settings.cornerPin?.topRight.xBasisPoints ?? 10000,
        cornerPinTopRightYBasisPoints:
            settings.cornerPin?.topRight.yBasisPoints ?? 0,
        cornerPinBottomRightXBasisPoints:
            settings.cornerPin?.bottomRight.xBasisPoints ?? 10000,
        cornerPinBottomRightYBasisPoints:
            settings.cornerPin?.bottomRight.yBasisPoints ?? 10000,
        cornerPinBottomLeftXBasisPoints:
            settings.cornerPin?.bottomLeft.xBasisPoints ?? 0,
        cornerPinBottomLeftYBasisPoints:
            settings.cornerPin?.bottomLeft.yBasisPoints ?? 10000,
        updateCornerPin: settings.updateCornerPin,
        chromaKeyPresent: settings.chromaKey != null,
        keyRed: settings.chromaKey?.red ?? 0,
        keyGreen: settings.chromaKey?.green ?? 255,
        keyBlue: settings.chromaKey?.blue ?? 0,
        keySimilarityBasisPoints:
            settings.chromaKey?.similarityBasisPoints ?? 4000,
        keySmoothnessBasisPoints:
            settings.chromaKey?.smoothnessBasisPoints ?? 1000,
        keySpillBasisPoints: settings.chromaKey?.spillBasisPoints ?? 5000,
        updateChromaKey: settings.updateChromaKey,
        backgroundRemovalPresent: settings.backgroundRemoval != null,
        backgroundRemovalModel: settings.backgroundRemoval?.modelId ?? '',
        backgroundRemovalEdgeShiftBasisPoints:
            settings.backgroundRemoval?.edgeShiftBasisPoints ?? 0,
        backgroundRemovalFeatherBasisPoints:
            settings.backgroundRemoval?.featherBasisPoints ?? 0,
        updateBackgroundRemoval: settings.updateBackgroundRemoval,
        curveMaster: settings.curveMaster,
        curveRed: settings.curveRed,
        curveGreen: settings.curveGreen,
        curveBlue: settings.curveBlue,
        updateCurves: settings.updateCurves,
        wheelShadowsBlueAmber: settings.wheelShadowsBlueAmber,
        wheelShadowsGreenMagenta: settings.wheelShadowsGreenMagenta,
        wheelShadowsLumaCodes: settings.wheelShadowsLumaCodes,
        wheelMidtonesBlueAmber: settings.wheelMidtonesBlueAmber,
        wheelMidtonesGreenMagenta: settings.wheelMidtonesGreenMagenta,
        wheelMidtonesLumaCodes: settings.wheelMidtonesLumaCodes,
        wheelHighlightsBlueAmber: settings.wheelHighlightsBlueAmber,
        wheelHighlightsGreenMagenta: settings.wheelHighlightsGreenMagenta,
        wheelHighlightsLumaCodes: settings.wheelHighlightsLumaCodes,
        updateWheels: settings.updateWheels,
        lutName: settings.lutName,
        lutAmountBasisPoints: settings.lutAmountBasisPoints,
        updateLut: settings.updateLut,
        shaderName: settings.shaderName,
        shaderAmountBasisPoints: settings.shaderAmountBasisPoints,
        shaderParametersMilli: Int32List.fromList(
          settings.shaderParametersMilli,
        ),
        updateShader: settings.updateShader,
        adjustment: settings.adjustment,
        updateAdjustment: settings.updateAdjustment,
        brightnessAmountMilli: settings.brightnessAmountMilli,
        contrastAmountMilli: settings.contrastAmountMilli,
        saturationAmountMilli: settings.saturationAmountMilli,
        gaussianBlurRadiusMilli: settings.gaussianBlurRadiusMilli,
        exposureStopsMilli: settings.exposureStopsMilli,
        temperatureAmountMilli: settings.temperatureAmountMilli,
        tintAmountMilli: settings.tintAmountMilli,
        vibranceAmountMilli: settings.vibranceAmountMilli,
        vignetteAmountMilli: settings.vignetteAmountMilli,
        sharpenAmountMilli: settings.sharpenAmountMilli,
        sharpenRadiusMilli: settings.sharpenRadiusMilli,
        posterizeLevels: settings.posterizeLevels,
        hueRotateDegreesMilli: settings.hueRotateDegreesMilli,
        motionBlurDistanceMilli: settings.motionBlurDistanceMilli,
        motionBlurAngleMilliDegrees: settings.motionBlurAngleMilliDegrees,
        spinBlurSweepMilliDegrees: settings.spinBlurSweepMilliDegrees,
        updateSpinBlur: settings.modifiedEffects.contains(
          ProjectTimelineEffectKind.spinBlur,
        ),
        zoomBlurAmountBasisPoints: settings.zoomBlurAmountBasisPoints,
        updateZoomBlur: settings.modifiedEffects.contains(
          ProjectTimelineEffectKind.zoomBlur,
        ),
        glowRadiusMilli: settings.glowRadiusMilli,
        glowAmountBasisPoints: settings.glowAmountBasisPoints,
        updateGlow: settings.modifiedEffects.contains(
          ProjectTimelineEffectKind.glow,
        ),
        grainAmountBasisPoints: settings.grainAmountBasisPoints,
        grainSizeHundredths: settings.grainSizeHundredths,
        updateGrain: settings.modifiedEffects.contains(
          ProjectTimelineEffectKind.grain,
        ),
        shadowLiftBasisPoints: settings.shadowLiftBasisPoints,
        highlightRecoverBasisPoints: settings.highlightRecoverBasisPoints,
        updateShadowHighlight: settings.modifiedEffects.contains(
          ProjectTimelineEffectKind.shadowHighlight,
        ),
        clarityAmountBasisPoints: settings.clarityAmountBasisPoints,
        clarityRadiusMilli: settings.clarityRadiusMilli,
        updateClarity: settings.modifiedEffects.contains(
          ProjectTimelineEffectKind.clarity,
        ),
        pixelateSizeMilli: settings.pixelateSizeMilli,
        updatePixelate: settings.modifiedEffects.contains(
          ProjectTimelineEffectKind.pixelate,
        ),
        glitchDistanceMilli: settings.glitchDistanceMilli,
        glitchBandMilli: settings.glitchBandMilli,
        updateGlitch: settings.modifiedEffects.contains(
          ProjectTimelineEffectKind.glitch,
        ),
        edgeDetectAmountBasisPoints: settings.edgeDetectAmountBasisPoints,
        updateEdgeDetect: settings.modifiedEffects.contains(
          ProjectTimelineEffectKind.edgeDetect,
        ),
        sketchAmountBasisPoints: settings.sketchAmountBasisPoints,
        updateSketch: settings.modifiedEffects.contains(
          ProjectTimelineEffectKind.sketch,
        ),
        vhsChromaShiftMilli: settings.vhsChromaShiftMilli,
        vhsScanlineBasisPoints: settings.vhsScanlineBasisPoints,
        updateVhs: settings.modifiedEffects.contains(
          ProjectTimelineEffectKind.vhs,
        ),
        updateExposure: settings.modifiedEffects.contains(
          ProjectTimelineEffectKind.exposure,
        ),
        updateTemperature: settings.modifiedEffects.contains(
          ProjectTimelineEffectKind.temperature,
        ),
        updateTint: settings.modifiedEffects.contains(
          ProjectTimelineEffectKind.tint,
        ),
        updateVibrance: settings.modifiedEffects.contains(
          ProjectTimelineEffectKind.vibrance,
        ),
        updateVignette: settings.modifiedEffects.contains(
          ProjectTimelineEffectKind.vignette,
        ),
        updateSharpen: settings.modifiedEffects.contains(
          ProjectTimelineEffectKind.sharpen,
        ),
        updatePosterize: settings.modifiedEffects.contains(
          ProjectTimelineEffectKind.posterize,
        ),
        updateMotionBlur: settings.modifiedEffects.contains(
          ProjectTimelineEffectKind.motionBlur,
        ),
        updateHueRotate: settings.modifiedEffects.contains(
          ProjectTimelineEffectKind.hueRotate,
        ),
        updateBrightness: settings.modifiedEffects.contains(
          ProjectTimelineEffectKind.brightness,
        ),
        updateContrast: settings.modifiedEffects.contains(
          ProjectTimelineEffectKind.contrast,
        ),
        updateSaturation: settings.modifiedEffects.contains(
          ProjectTimelineEffectKind.saturation,
        ),
        updateGaussianBlur: settings.modifiedEffects.contains(
          ProjectTimelineEffectKind.gaussianBlur,
        ),
        transitionInKind: _rustTransition(settings.transitionIn),
        transitionInDuration: _rustTime(
          settings.transitionInDuration ?? ProjectRationalTime(BigInt.zero, 1),
        ),
        transitionInEasing: settings.transitionInEasing.code,
        updateTransitionIn: settings.updateTransitionIn,
        transitionOutKind: _rustTransition(settings.transitionOut),
        transitionOutDuration: _rustTime(
          settings.transitionOutDuration ?? ProjectRationalTime(BigInt.zero, 1),
        ),
        transitionOutEasing: settings.transitionOutEasing.code,
        updateTransitionOut: settings.updateTransitionOut,
        audio: settings.audio == null
            ? null
            : rustAudioSettings(settings.audio!),
      ),
    ),
  );

  @override
  Future<ProjectClipAnimation> getTimelineClipAnimation(
    ProjectSessionHandle session,
    ProjectReadModel current, {
    required String trackId,
    required String clipId,
  }) async {
    try {
      final animation = await _host(session).getTimelineClipAnimation(
        projectId: current.projectId,
        projectInstanceId: current.projectInstanceId,
        expectedRevision: current.revision,
        trackId: trackId,
        clipId: clipId,
      );
      return _projectAnimation(animation);
    } on rust.ProjectBridgeError catch (error) {
      throw ProjectGatewayException(error.code, error.message);
    }
  }

  @override
  Future<ProjectClipTracking> trackTimelineClip(
    ProjectSessionHandle session,
    ProjectReadModel current, {
    required String trackId,
    required String clipId,
    required bool stabilise,
    int strideFrames = 1,
  }) async {
    final view = await _host(session).trackTimelineClip(
      projectId: current.projectId,
      projectInstanceId: current.projectInstanceId,
      expectedRevision: current.revision,
      trackId: trackId,
      clipId: clipId,
      stabilise: stabilise,
      strideFrames: strideFrames,
    );
    return ProjectClipTracking(
      succeeded: view.succeeded,
      errorCode: view.errorCode,
      message: view.message,
      keyframes: view.keyframes,
      movedPixelsX: view.movedPixelsX,
      movedPixelsY: view.movedPixelsY,
      measuredFrames: view.measuredFrames,
      sourceWidth: view.sourceWidth,
      sourceHeight: view.sourceHeight,
      workingFactor: view.workingFactor,
      gaps: view.gaps,
      steady: view.steady,
    );
  }

  @override
  Future<Uint8List?> previewClipTransition(
    ProjectSessionHandle session,
    ProjectReadModel current, {
    required String trackId,
    required String clipId,
    required String kind,
    required int progressBasisPoints,
    int width = 192,
    int height = 108,
  }) async {
    final view = await _host(session).previewClipTransition(
      projectId: current.projectId,
      projectInstanceId: current.projectInstanceId,
      expectedRevision: current.revision,
      trackId: trackId,
      clipId: clipId,
      kind: kind,
      progressBasisPoints: progressBasisPoints,
      width: width,
      height: height,
    );
    if (!view.ok) return null;
    return Uint8List.fromList(view.png);
  }

  @override
  Future<ProjectActionResult> updateTimelineClipAnimation(
    ProjectSessionHandle session,
    ProjectReadModel current, {
    required String trackId,
    required String clipId,
    required ProjectClipAnimation animation,
  }) async => _action(
    await _host(session).updateTimelineClipAnimation(
      projectId: current.projectId,
      projectInstanceId: current.projectInstanceId,
      expectedRevision: current.revision,
      trackId: trackId,
      clipId: clipId,
      animation: rust.ProjectClipAnimationView(
        opacityBasisPoints: _rustKeyframes(animation.opacityBasisPoints),
        xMilliCanvas: _rustKeyframes(animation.xMilliCanvas),
        yMilliCanvas: _rustKeyframes(animation.yMilliCanvas),
        scaleXMilli: _rustKeyframes(animation.scaleXMilli),
        scaleYMilli: _rustKeyframes(animation.scaleYMilli),
        rotationMilliDegrees: _rustKeyframes(animation.rotationMilliDegrees),
        maskCentreXBasisPoints: _rustKeyframes(
          animation.maskCentreXBasisPoints,
        ),
        maskCentreYBasisPoints: _rustKeyframes(
          animation.maskCentreYBasisPoints,
        ),
        maskWidthBasisPoints: _rustKeyframes(animation.maskWidthBasisPoints),
        maskHeightBasisPoints: _rustKeyframes(animation.maskHeightBasisPoints),
        maskRotationMilliDegrees: _rustKeyframes(
          animation.maskRotationMilliDegrees,
        ),
      ),
    ),
  );

  @override
  Future<ProjectTimelineAudioSettings> getTimelineClipAudioSettings(
    ProjectSessionHandle session,
    ProjectReadModel current, {
    required String trackId,
    required String clipId,
  }) async {
    try {
      final settings = await _host(session).getTimelineClipAudioSettings(
        projectId: current.projectId,
        projectInstanceId: current.projectInstanceId,
        expectedRevision: current.revision,
        trackId: trackId,
        clipId: clipId,
      );
      return projectAudioSettings(settings);
    } on rust.ProjectBridgeError catch (error) {
      throw ProjectGatewayException(error.code, error.message);
    }
  }

  @override
  Future<ProjectActionResult> updateTimelineClipAudioSettings(
    ProjectSessionHandle session,
    ProjectReadModel current, {
    required String trackId,
    required String clipId,
    required ProjectTimelineAudioSettings settings,
  }) async => _action(
    await _host(session).updateTimelineClipAudioSettings(
      projectId: current.projectId,
      projectInstanceId: current.projectInstanceId,
      expectedRevision: current.revision,
      trackId: trackId,
      clipId: clipId,
      settings: rustAudioSettings(settings),
    ),
  );

  @override
  Future<ProjectActionResult> updateTimelineClipPlaybackRate(
    ProjectSessionHandle session,
    ProjectReadModel current, {
    required String trackId,
    required String clipId,
    required ProjectRationalRate rate,
  }) async => _action(
    await _host(session).updateTimelineClipPlaybackRate(
      projectId: current.projectId,
      projectInstanceId: current.projectInstanceId,
      expectedRevision: current.revision,
      trackId: trackId,
      clipId: clipId,
      rate: rust.RationalRateView(
        numerator: rate.numerator,
        denominator: rate.denominator,
      ),
    ),
  );

  @override
  Future<ProjectActionResult> setTimelineClipReversed(
    ProjectSessionHandle session,
    ProjectReadModel current, {
    required String trackId,
    required String clipId,
    required bool reversed,
  }) async => _action(
    await _host(session).setTimelineClipReversed(
      projectId: current.projectId,
      projectInstanceId: current.projectInstanceId,
      expectedRevision: current.revision,
      trackId: trackId,
      clipId: clipId,
      reversed: reversed,
    ),
  );

  @override
  Future<ProjectActionResult> setTimelineClipFrozen(
    ProjectSessionHandle session,
    ProjectReadModel current, {
    required String trackId,
    required String clipId,
    required bool frozen,
  }) async => _action(
    await _host(session).setTimelineClipFrozen(
      projectId: current.projectId,
      projectInstanceId: current.projectInstanceId,
      expectedRevision: current.revision,
      trackId: trackId,
      clipId: clipId,
      frozen: frozen,
    ),
  );

  @override
  Future<ProjectTimelineMarkerPage> listTimelineMarkers(
    ProjectSessionHandle session, {
    required int offset,
    required int limit,
  }) async {
    try {
      final page = await _host(session).listTimelineMarkers(
        offset: BigInt.from(offset),
        limit: BigInt.from(limit),
      );
      return ProjectTimelineMarkerPage(
        projectId: page.projectId,
        projectInstanceId: page.projectInstanceId,
        projectRevision: page.projectRevision,
        items: page.items
            .map(
              (marker) => ProjectTimelineMarker(
                markerId: marker.markerId,
                timelineTime: _projectRationalTime(marker.timelineTime),
                label: marker.label,
              ),
            )
            .toList(growable: false),
        totalCount: page.totalCount.toInt(),
        offset: page.offset.toInt(),
        limit: page.limit.toInt(),
        nextOffset: page.nextOffset?.toInt(),
      );
    } on rust.ProjectBridgeError catch (error) {
      throw ProjectGatewayException(error.code, error.message);
    }
  }

  @override
  Future<ProjectTimelineSnapResult> resolveTimelineSnap(
    ProjectSessionHandle session,
    ProjectReadModel current, {
    required ProjectTimelineSnapOperation operation,
    required String clipId,
    String? targetTrackId,
    required ProjectRationalTime targetTime,
  }) async {
    try {
      final result = await _host(session).resolveTimelineSnap(
        projectId: current.projectId,
        projectInstanceId: current.projectInstanceId,
        expectedRevision: current.revision,
        operation: switch (operation) {
          ProjectTimelineSnapOperation.move =>
            rust.TimelineSnapOperationView.move,
          ProjectTimelineSnapOperation.trimStart =>
            rust.TimelineSnapOperationView.trimStart,
          ProjectTimelineSnapOperation.trimEnd =>
            rust.TimelineSnapOperationView.trimEnd,
        },
        clipId: clipId,
        targetTrackId: targetTrackId,
        targetTimeNumerator: targetTime.numerator.toInt(),
        targetTimeDenominator: targetTime.denominator,
      );
      return ProjectTimelineSnapResult(
        projectId: result.projectId,
        projectInstanceId: result.projectInstanceId,
        projectRevision: result.projectRevision,
        rawTargetTime: _projectRationalTime(result.rawTargetTime),
        resolvedTargetTime: _projectRationalTime(result.resolvedTargetTime),
        snapped: result.snapped,
        movingAnchor: switch (result.movingAnchor) {
          rust.TimelineSnapMovingAnchorView.none =>
            ProjectTimelineSnapMovingAnchor.none,
          rust.TimelineSnapMovingAnchorView.start =>
            ProjectTimelineSnapMovingAnchor.start,
          rust.TimelineSnapMovingAnchorView.end =>
            ProjectTimelineSnapMovingAnchor.end,
        },
        targetKind: switch (result.targetKind) {
          rust.TimelineSnapTargetKindView.none =>
            ProjectTimelineSnapTargetKind.none,
          rust.TimelineSnapTargetKindView.timelineZero =>
            ProjectTimelineSnapTargetKind.timelineZero,
          rust.TimelineSnapTargetKindView.clipStart =>
            ProjectTimelineSnapTargetKind.clipStart,
          rust.TimelineSnapTargetKindView.clipEnd =>
            ProjectTimelineSnapTargetKind.clipEnd,
          rust.TimelineSnapTargetKindView.marker =>
            ProjectTimelineSnapTargetKind.marker,
        },
        targetTime: _projectRationalTime(result.targetTime),
        targetTrackId: result.targetTrackId,
        targetClipId: result.targetClipId,
        targetMarkerId: result.targetMarkerId,
      );
    } on rust.ProjectBridgeError catch (error) {
      throw ProjectGatewayException(error.code, error.message);
    }
  }

  @override
  Future<ProjectActionResult> addTimelineTrack(
    ProjectSessionHandle session,
    ProjectReadModel current,
    ProjectTimelineTrackKind kind,
  ) async => _action(
    await _host(session).addTimelineTrack(
      projectId: current.projectId,
      projectInstanceId: current.projectInstanceId,
      expectedRevision: current.revision,
      kind: _rustTimelineKind(kind),
    ),
  );

  @override
  Future<ProjectActionResult> importReviewedTimelineCaptions(
    ProjectSessionHandle session,
    ProjectReadModel current,
    List<ProjectCaptionCue> cues,
  ) async => _action(
    await _host(session).importReviewedTimelineCaptions(
      projectId: current.projectId,
      projectInstanceId: current.projectInstanceId,
      expectedRevision: current.revision,
      cues: cues
          .map(
            (cue) => rust.ProjectCaptionCueView(
              startMs: cue.startMs,
              endMs: cue.endMs,
              text: cue.text,
            ),
          )
          .toList(growable: false),
    ),
  );

  @override
  Future<ProjectActionResult> exportTimelineCaptions(
    ProjectSessionHandle session,
    ProjectReadModel current, {
    required String path,
    required ProjectCaptionFileFormat format,
  }) async => _action(
    await _host(session).exportTimelineCaptions(
      projectId: current.projectId,
      projectInstanceId: current.projectInstanceId,
      expectedRevision: current.revision,
      path: path,
      format: switch (format) {
        ProjectCaptionFileFormat.srt => rust.CaptionFileFormatView.srt,
        ProjectCaptionFileFormat.webVtt => rust.CaptionFileFormatView.webVtt,
      },
    ),
  );

  @override
  Future<ProjectCaptionImportPreview> previewTimelineCaptions(
    ProjectSessionHandle session,
    String path,
  ) async {
    final rust.ProjectCaptionImportPreviewView preview;
    try {
      preview = await _host(session).previewTimelineCaptions(path: path);
    } on rust.ProjectBridgeError catch (error) {
      throw ProjectGatewayException(error.code, error.message);
    }
    return ProjectCaptionImportPreview(
      formatName: preview.formatName,
      cueCount: preview.cueCount,
      formattingLossCount: preview.formattingLossCount,
      emptyCuesSkipped: preview.emptyCuesSkipped,
      maxCaptionTextBytes: preview.maxCaptionTextBytes,
      cues: List.unmodifiable(
        preview.cues.map(
          (cue) => ProjectCaptionCue(
            startMs: cue.startMs,
            endMs: cue.endMs,
            text: cue.text,
          ),
        ),
      ),
    );
  }

  @override
  Future<ProjectTranscriptionModel> transcriptionModel(
    ProjectSessionHandle session,
  ) async => _transcriptionModel(await _host(session).transcriptionModel());

  @override
  Future<List<ProjectTranscriptionModel>> transcriptionModels(
    ProjectSessionHandle session,
  ) async => [
    for (final option in await _host(session).transcriptionModels())
      _transcriptionModel(option),
  ];

  @override
  Future<ProjectTranscriptionModel> selectTranscriptionModel(
    ProjectSessionHandle session,
    String modelId,
  ) async => _transcriptionModel(
    await _converted(
      () => _host(session).selectTranscriptionModel(modelId: modelId),
    ),
  );

  @override
  Future<ProjectTranscriptionModel> removeTranscriptionModel(
    ProjectSessionHandle session,
    String modelId,
  ) async => _transcriptionModel(
    await _converted(
      () => _host(session).removeTranscriptionModel(modelId: modelId),
    ),
  );

  @override
  Future<ProjectModelDownload> beginTranscriptionModelDownload(
    ProjectSessionHandle session,
    String modelId,
  ) async => _modelDownload(
    await _converted(
      () => _host(session).beginTranscriptionModelDownload(modelId: modelId),
    ),
  );

  @override
  Future<ProjectTranscriptionModel> finishTranscriptionModelDownload(
    ProjectSessionHandle session,
    String downloadId,
  ) async => _transcriptionModel(
    await _converted(
      () =>
          _host(session)
              .finishTranscriptionModelDownload(downloadId: downloadId),
    ),
  );

  @override
  Future<void> cancelTranscriptionModelDownload(
    ProjectSessionHandle session,
    String downloadId,
  ) => _converted(
    () =>
        _host(session).cancelTranscriptionModelDownload(downloadId: downloadId),
  );

  @override
  Future<ProjectTranscriptionJob> startTranscription(
    ProjectSessionHandle session,
    ProjectReadModel current,
    String mediaId,
  ) async => _transcriptionJob(
    await _converted(
      () => _host(session).startTranscription(
        projectId: current.projectId,
        projectInstanceId: current.projectInstanceId,
        expectedRevision: current.revision,
        mediaId: mediaId,
      ),
    ),
  );

  @override
  Future<ProjectTranscriptionJob> transcriptionJob(
    ProjectSessionHandle session,
    String jobId,
  ) async => _transcriptionJob(
    await _converted(() => _host(session).transcriptionJob(jobId: jobId)),
  );

  @override
  Future<ProjectTranscriptProposal?> transcriptionProposal(
    ProjectSessionHandle session,
    String jobId,
  ) async {
    final proposal = await _converted(
      () => _host(session).transcriptionProposal(jobId: jobId),
    );
    if (proposal == null) return null;
    return _transcriptProposal(proposal);
  }

  @override
  Future<void> clearTranscriptionProposal(
    ProjectSessionHandle session,
    String jobId,
  ) =>
      _converted(() => _host(session).clearTranscriptionProposal(jobId: jobId));

  @override
  Future<void> cancelTranscription(
    ProjectSessionHandle session,
    String jobId,
  ) async {
    await _converted(() => _host(session).cancelTranscription(jobId: jobId));
  }

  @override
  Future<ProjectActionResult> removeTimelineTrack(
    ProjectSessionHandle session,
    ProjectReadModel current,
    String trackId,
  ) async => _action(
    await _host(session).removeTimelineTrack(
      projectId: current.projectId,
      projectInstanceId: current.projectInstanceId,
      expectedRevision: current.revision,
      trackId: trackId,
    ),
  );

  @override
  @override
  Future<List<ProjectCompositionDependency>> compositionDependencies(
    ProjectSessionHandle session,
    String id,
  ) async {
    final rows = await _converted(
      () => _host(session).compositionDependencies(id: id),
    );
    return [
      for (final row in rows)
        ProjectCompositionDependency(
          path: row.path,
          digest: row.digest,
          changed: row.changed,
          missing: row.missing,
        ),
    ];
  }

  @override
  Future<List<ProjectComposition>> listCompositions(
    ProjectSessionHandle session,
  ) async {
    final rows = await _converted(() => _host(session).listCompositions());
    return [
      for (final row in rows)
        ProjectComposition(
          id: row.id,
          mediaId: row.mediaId,
          sourceKind: row.sourceKind,
          source: row.source,
          output: row.output,
          state: row.state,
          detail: row.detail,
          dependencies: row.dependencies,
          autoRefresh: row.autoRefresh,
        ),
    ];
  }

  @override
  Future<bool> setCompositionAutoRefresh(
    ProjectSessionHandle session,
    String id, {
    required bool watching,
  }) async => await _converted(
    () => _host(session).setCompositionAutoRefresh(id: id, watching: watching),
  );

  @override
  Future<int> compositionFingerprint(ProjectSessionHandle session) async =>
      (await _converted(() => _host(session).compositionFingerprint())).toInt();

  @override
  Future<ProjectExportJob> renderComposition(
    ProjectSessionHandle session,
    String id,
  ) async {
    // The identity comes from the session's own describe(), not from a read model the
    // form happened to hold: a render is submitted to the runtime that owns the project,
    // and a stale read model would name a revision the host has already moved past.
    final identity = _readModel(
      await _converted(() => _host(session).summary()),
    );
    return _exportJob(
      await _host(session).renderComposition(
        projectId: identity.projectId,
        projectInstanceId: identity.projectInstanceId,
        linkId: id,
      ),
    );
  }

  @override
  Future<ProjectExportJob> compositionRenderStatus(
    ProjectSessionHandle session,
    String jobId,
  ) async {
    final identity = _readModel(
      await _converted(() => _host(session).summary()),
    );
    return _exportJob(
      await _host(session).compositionRenderStatus(
        projectId: identity.projectId,
        projectInstanceId: identity.projectInstanceId,
        jobId: jobId,
      ),
    );
  }

  @override
  Future<ProjectExportJob> cancelCompositionRender(
    ProjectSessionHandle session,
    String jobId,
  ) async {
    final identity = _readModel(
      await _converted(() => _host(session).summary()),
    );
    return _exportJob(
      await _host(session).cancelCompositionRender(
        projectId: identity.projectId,
        projectInstanceId: identity.projectInstanceId,
        jobId: jobId,
      ),
    );
  }

  @override
  Future<ProjectBusResult> setTimelineBusLevel(
    ProjectSessionHandle session,
    ProjectReadModel current, {
    required String busId,
    required int gainMillidecibels,
    required int panBasisPoints,
  }) async {
    final result = await _host(session).setTimelineBusLevel(
      projectId: current.projectId,
      projectInstanceId: current.projectInstanceId,
      expectedRevision: current.revision,
      busId: busId,
      gainMillidecibels: gainMillidecibels,
      panBasisPoints: panBasisPoints,
    );
    return ProjectBusResult(
      succeeded: result.succeeded,
      errorCode: result.errorCode,
      message: result.message,
      busId: result.busId,
    );
  }

  @override
  Future<ProjectBusResult> setTimelineBusState(
    ProjectSessionHandle session,
    ProjectReadModel current, {
    required String busId,
    required bool muted,
    required bool solo,
  }) async {
    final result = await _host(session).setTimelineBusState(
      projectId: current.projectId,
      projectInstanceId: current.projectInstanceId,
      expectedRevision: current.revision,
      busId: busId,
      muted: muted,
      solo: solo,
    );
    return ProjectBusResult(
      succeeded: result.succeeded,
      errorCode: result.errorCode,
      message: result.message,
      busId: result.busId,
    );
  }

  @override
  Future<ProjectBusResult> updateTimelineBusRoom(
    ProjectSessionHandle session,
    ProjectReadModel current, {
    required String busId,
    required int roomDecayMilliseconds,
    required int roomMixHundredths,
  }) async {
    final result = await _host(session).updateTimelineBusRoom(
      projectId: current.projectId,
      projectInstanceId: current.projectInstanceId,
      expectedRevision: current.revision,
      busId: busId,
      roomDecayMilliseconds: roomDecayMilliseconds,
      roomMixHundredths: roomMixHundredths,
    );
    return ProjectBusResult(
      succeeded: result.succeeded,
      errorCode: result.errorCode,
      message: result.message,
      busId: result.busId,
    );
  }

  @override
  Future<ProjectBusResult> addTimelineBus(
    ProjectSessionHandle session,
    ProjectReadModel current, {
    required String name,
    required int roomDecayMilliseconds,
    required int roomMixHundredths,
  }) async {
    final result = await _host(session).addTimelineBus(
      projectId: current.projectId,
      projectInstanceId: current.projectInstanceId,
      expectedRevision: current.revision,
      name: name,
      roomDecayMilliseconds: roomDecayMilliseconds,
      roomMixHundredths: roomMixHundredths,
    );
    return ProjectBusResult(
      succeeded: result.succeeded,
      errorCode: result.errorCode,
      message: result.message,
      busId: result.busId,
    );
  }

  @override
  Future<ProjectActionResult> linkTimelineClips(
    ProjectSessionHandle session,
    ProjectReadModel current, {
    required List<String> clipIds,
    bool unlink = false,
  }) async => _action(
    await _host(session).linkTimelineClips(
      projectId: current.projectId,
      projectInstanceId: current.projectInstanceId,
      expectedRevision: current.revision,
      clipIds: clipIds,
      unlink: unlink,
    ),
  );

  @override
  Future<ProjectActionResult> setTimelineTrackState(
    ProjectSessionHandle session,
    ProjectReadModel current, {
    required String trackId,
    required ProjectTimelineTrackState state,
  }) async => _action(
    await _host(session).setTimelineTrackState(
      projectId: current.projectId,
      projectInstanceId: current.projectInstanceId,
      expectedRevision: current.revision,
      trackId: trackId,
      state: rust.ProjectTimelineTrackStateView(
        locked: state.locked,
        visible: state.visible,
        muted: state.muted,
        solo: state.solo,
        gainMillidecibels: state.gainMillidecibels,
        panBasisPoints: state.panBasisPoints,
        effects: [
          for (final effect in state.effects)
            rust.EffectPresetEntryView(
              id: effect.id,
              amountMilli: effect.amountMilli,
              radiusMilli: effect.radiusMilli,
              levels: effect.levels,
              bypassed: effect.bypassed,
            ),
        ],
        updateEffects: state.updateEffects,
        bus: state.bus,
        updateBus: state.updateBus,
        sendBasisPoints: state.sendBasisPoints,
        updateSend: state.updateSend,
        sendIsPreFader: state.sendIsPreFader,
        updateSendPreFader: state.updateSendPreFader,
      ),
    ),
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
  }) async => _action(
    await _host(session).insertTimelineClip(
      projectId: current.projectId,
      projectInstanceId: current.projectInstanceId,
      expectedRevision: current.revision,
      trackId: trackId,
      mediaId: mediaId,
      timelineStartNumerator: timelineStart.numerator.toInt(),
      timelineStartDenominator: timelineStart.denominator,
      sourceStartNumerator: sourceStart.numerator.toInt(),
      sourceStartDenominator: sourceStart.denominator,
      durationNumerator: duration.numerator.toInt(),
      durationDenominator: duration.denominator,
      mode: mode,
      overwriteSplitClipId: overwriteSplitClipId,
    ),
  );

  @override
  Future<ProjectActionResult> insertTimelineTextClip(
    ProjectSessionHandle session,
    ProjectReadModel current, {
    required String trackId,
    required ProjectRationalTime timelineStart,
    required ProjectRationalTime timelineDuration,
    required ProjectTimelineTextContent content,
  }) async => _action(
    await _host(session).insertTimelineTextClip(
      projectId: current.projectId,
      projectInstanceId: current.projectInstanceId,
      expectedRevision: current.revision,
      trackId: trackId,
      contentKind: _rustClipContentKind(content.kind),
      timelineStartNumerator: timelineStart.numerator.toInt(),
      timelineStartDenominator: timelineStart.denominator,
      timelineDurationNumerator: timelineDuration.numerator.toInt(),
      timelineDurationDenominator: timelineDuration.denominator,
      text: content.text,
      formatting: _rustTextFormatting(content.formatting),
    ),
  );

  @override
  Future<ProjectSequenceList> listProjectSequences(
    ProjectSessionHandle session,
  ) async {
    final list = await _converted(() => _host(session).projectSequences());
    return ProjectSequenceList(
      projectId: list.projectId,
      projectInstanceId: list.projectInstanceId,
      projectRevision: list.projectRevision.toInt(),
      items: list.items
          .map(
            (sequence) => ProjectSequenceSummary(
              id: sequence.id,
              name: sequence.name,
              tracks: sequence.tracks.toInt(),
              clips: sequence.clips.toInt(),
              sequenceFrameRate: sequence.sequenceFrameRate == null
                  ? null
                  : _projectRationalRate(sequence.sequenceFrameRate!),
              sequenceCanvas: sequence.sequenceCanvas == null
                  ? null
                  : ProjectSequenceCanvas(
                      sequence.sequenceCanvas!.width,
                      sequence.sequenceCanvas!.height,
                    ),
            ),
          )
          .toList(growable: false),
    );
  }

  @override
  @override
  Future<ProjectActionResult> insertTimelineCompoundClip(
    ProjectSessionHandle session,
    ProjectReadModel current, {
    required String trackId,
    required String sequenceId,
    required ProjectRationalTime timelineStart,
    required ProjectRationalTime timelineDuration,
  }) async => _action(
    await _host(session).insertTimelineCompoundClip(
      projectId: current.projectId,
      projectInstanceId: current.projectInstanceId,
      expectedRevision: current.revision,
      trackId: trackId,
      sequenceId: sequenceId,
      timelineStartNumerator: timelineStart.numerator.toInt(),
      timelineStartDenominator: timelineStart.denominator,
      timelineDurationNumerator: timelineDuration.numerator.toInt(),
      timelineDurationDenominator: timelineDuration.denominator,
    ),
  );

  @override
  Future<ProjectSequenceTimeline> sequenceTimeline(
    ProjectSessionHandle session,
    String sequenceId,
  ) async {
    final view = await _converted(
      () => _host(session).sequenceTimeline(sequenceId: sequenceId),
    );
    return ProjectSequenceTimeline(
      projectId: view.projectId,
      projectInstanceId: view.projectInstanceId,
      projectRevision: view.projectRevision.toInt(),
      sequenceId: view.sequenceId,
      name: view.name,
      sequenceFrameRate: view.sequenceFrameRate == null
          ? null
          : ProjectRationalRate(
              view.sequenceFrameRate!.numerator.toInt(),
              view.sequenceFrameRate!.denominator,
            ),
      sequenceCanvas: view.sequenceCanvas == null
          ? null
          : ProjectSequenceCanvas(
              view.sequenceCanvas!.width,
              view.sequenceCanvas!.height,
            ),
      shutterBasisPoints: view.shutterBasisPoints,
      tracks: view.tracks
          .map(
            (track) => ProjectSequenceTrack(
              trackId: track.trackId,
              kind: _projectTimelineKind(track.kind),
              state: _projectTrackState(track.state),
              clips: track.clips.map(_projectClip).toList(),
            ),
          )
          .toList(),
      markers: view.markers
          .map(
            (marker) => ProjectTimelineMarker(
              markerId: marker.markerId,
              timelineTime: _projectRationalTime(marker.timelineTime),
              label: marker.label,
            ),
          )
          .toList(growable: false),
    );
  }

  @override
  Future<ProjectActionResult> addSequenceTrack(
    ProjectSessionHandle session,
    ProjectReadModel current, {
    required String sequenceId,
    required ProjectTimelineTrackKind kind,
  }) async => _action(
    await _host(session).addSequenceTrack(
      projectId: current.projectId,
      projectInstanceId: current.projectInstanceId,
      expectedRevision: current.revision,
      sequenceId: sequenceId,
      kind: switch (kind) {
        ProjectTimelineTrackKind.video => rust.TimelineTrackKindView.video,
        ProjectTimelineTrackKind.audio => rust.TimelineTrackKindView.audio,
        ProjectTimelineTrackKind.text => rust.TimelineTrackKindView.text,
        ProjectTimelineTrackKind.caption => rust.TimelineTrackKindView.caption,
      },
    ),
  );

  @override
  Future<ProjectActionResult> insertSequenceCaptionClip(
    ProjectSessionHandle session,
    ProjectReadModel current, {
    required String sequenceId,
    required String trackId,
    required ProjectRationalTime timelineStart,
    required ProjectRationalTime timelineDuration,
    required String text,
  }) async => _action(
    await _host(session).insertSequenceCaptionClip(
      projectId: current.projectId,
      projectInstanceId: current.projectInstanceId,
      expectedRevision: current.revision,
      sequenceId: sequenceId,
      trackId: trackId,
      timelineStartNumerator: timelineStart.numerator.toInt(),
      timelineStartDenominator: timelineStart.denominator,
      timelineDurationNumerator: timelineDuration.numerator.toInt(),
      timelineDurationDenominator: timelineDuration.denominator,
      text: text,
    ),
  );

  @override
  Future<ProjectActionResult> insertSequenceTextClip(
    ProjectSessionHandle session,
    ProjectReadModel current, {
    required String sequenceId,
    required String trackId,
    required ProjectRationalTime timelineStart,
    required ProjectRationalTime timelineDuration,
    required String text,
  }) async => _action(
    await _host(session).insertSequenceTextClip(
      projectId: current.projectId,
      projectInstanceId: current.projectInstanceId,
      expectedRevision: current.revision,
      sequenceId: sequenceId,
      trackId: trackId,
      timelineStartNumerator: timelineStart.numerator.toInt(),
      timelineStartDenominator: timelineStart.denominator,
      timelineDurationNumerator: timelineDuration.numerator.toInt(),
      timelineDurationDenominator: timelineDuration.denominator,
      text: text,
    ),
  );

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
  }) async => _action(
    await _host(session).insertSequenceMediaClip(
      projectId: current.projectId,
      projectInstanceId: current.projectInstanceId,
      expectedRevision: current.revision,
      sequenceId: sequenceId,
      trackId: trackId,
      mediaId: mediaId,
      timelineStartNumerator: timelineStart.numerator.toInt(),
      timelineStartDenominator: timelineStart.denominator,
      sourceStartNumerator: sourceStart.numerator.toInt(),
      sourceStartDenominator: sourceStart.denominator,
      durationNumerator: duration.numerator.toInt(),
      durationDenominator: duration.denominator,
    ),
  );

  @override
  Future<ProjectActionResult> removeSequenceClip(
    ProjectSessionHandle session,
    ProjectReadModel current, {
    required String sequenceId,
    required String clipId,
  }) async => _action(
    await _host(session).removeSequenceClip(
      projectId: current.projectId,
      projectInstanceId: current.projectInstanceId,
      expectedRevision: current.revision,
      sequenceId: sequenceId,
      clipId: clipId,
    ),
  );

  @override
  Future<ProjectActionResult> moveSequenceTrack(
    ProjectSessionHandle session,
    ProjectReadModel current, {
    required String sequenceId,
    required String trackId,
    required int toIndex,
  }) async => _action(
    await _host(session).moveSequenceTrack(
      projectId: current.projectId,
      projectInstanceId: current.projectInstanceId,
      expectedRevision: current.revision,
      sequenceId: sequenceId,
      trackId: trackId,
      toIndex: toIndex,
    ),
  );

  @override
  Future<ProjectActionResult> updateSequenceTextClip(
    ProjectSessionHandle session,
    ProjectReadModel current, {
    required String sequenceId,
    required String clipId,
    required ProjectRationalTime timelineDuration,
    required ProjectTimelineTextContent content,
  }) async => _action(
    await _host(session).updateSequenceTextClip(
      projectId: current.projectId,
      projectInstanceId: current.projectInstanceId,
      expectedRevision: current.revision,
      sequenceId: sequenceId,
      clipId: clipId,
      timelineDurationNumerator: timelineDuration.numerator.toInt(),
      timelineDurationDenominator: timelineDuration.denominator,
      contentKind: _rustClipContentKind(content.kind),
      text: content.text,
      formatting: _rustTextFormatting(content.formatting),
    ),
  );

  @override
  Future<ProjectActionResult> moveSequenceClips(
    ProjectSessionHandle session,
    ProjectReadModel current, {
    required String sequenceId,
    required String trackId,
    required List<String> clipIds,
    required ProjectRationalTime delta,
  }) async => _action(
    await _host(session).moveSequenceClips(
      projectId: current.projectId,
      projectInstanceId: current.projectInstanceId,
      expectedRevision: current.revision,
      sequenceId: sequenceId,
      trackId: trackId,
      clipIds: clipIds,
      deltaNumerator: delta.numerator.toInt(),
      deltaDenominator: delta.denominator,
    ),
  );

  @override
  Future<ProjectActionResult> slipSequenceClip(
    ProjectSessionHandle session,
    ProjectReadModel current, {
    required String sequenceId,
    required String clipId,
    required ProjectRationalTime delta,
  }) async => _action(
    await _host(session).slipSequenceClip(
      projectId: current.projectId,
      projectInstanceId: current.projectInstanceId,
      expectedRevision: current.revision,
      sequenceId: sequenceId,
      clipId: clipId,
      deltaNumerator: delta.numerator.toInt(),
      deltaDenominator: delta.denominator,
    ),
  );

  @override
  Future<ProjectActionResult> rollSequenceClip(
    ProjectSessionHandle session,
    ProjectReadModel current, {
    required String sequenceId,
    required String clipId,
    required ProjectRationalTime delta,
  }) async => _action(
    await _host(session).rollSequenceClip(
      projectId: current.projectId,
      projectInstanceId: current.projectInstanceId,
      expectedRevision: current.revision,
      sequenceId: sequenceId,
      clipId: clipId,
      deltaNumerator: delta.numerator.toInt(),
      deltaDenominator: delta.denominator,
    ),
  );

  @override
  Future<ProjectActionResult> slideSequenceClip(
    ProjectSessionHandle session,
    ProjectReadModel current, {
    required String sequenceId,
    required String clipId,
    required ProjectRationalTime delta,
  }) async => _action(
    await _host(session).slideSequenceClip(
      projectId: current.projectId,
      projectInstanceId: current.projectInstanceId,
      expectedRevision: current.revision,
      sequenceId: sequenceId,
      clipId: clipId,
      deltaNumerator: delta.numerator.toInt(),
      deltaDenominator: delta.denominator,
    ),
  );

  @override
  Future<ProjectActionResult> removeSequenceTrack(
    ProjectSessionHandle session,
    ProjectReadModel current, {
    required String sequenceId,
    required String trackId,
  }) async => _action(
    await _host(session).removeSequenceTrack(
      projectId: current.projectId,
      projectInstanceId: current.projectInstanceId,
      expectedRevision: current.revision,
      sequenceId: sequenceId,
      trackId: trackId,
    ),
  );

  @override
  Future<ProjectActionResult> setSequenceTrackState(
    ProjectSessionHandle session,
    ProjectReadModel current, {
    required String sequenceId,
    required String trackId,
    required ProjectTimelineTrackState state,
  }) async => _action(
    await _host(session).setSequenceTrackState(
      projectId: current.projectId,
      projectInstanceId: current.projectInstanceId,
      expectedRevision: current.revision,
      sequenceId: sequenceId,
      trackId: trackId,
      state: rust.ProjectTimelineTrackStateView(
        locked: state.locked,
        visible: state.visible,
        muted: state.muted,
        solo: state.solo,
        gainMillidecibels: state.gainMillidecibels,
        panBasisPoints: state.panBasisPoints,
        effects: state.effects
            .map(
              (entry) => rust.EffectPresetEntryView(
                id: entry.id,
                amountMilli: entry.amountMilli,
                radiusMilli: entry.radiusMilli,
                levels: entry.levels,
                bypassed: entry.bypassed,
              ),
            )
            .toList(growable: false),
        updateEffects: state.updateEffects,
        bus: state.bus,
        updateBus: state.updateBus,
        sendBasisPoints: state.sendBasisPoints,
        updateSend: state.updateSend,
        sendIsPreFader: state.sendIsPreFader,
        updateSendPreFader: state.updateSendPreFader,
      ),
    ),
  );

  @override
  Future<ProjectActionResult> splitSequenceClip(
    ProjectSessionHandle session,
    ProjectReadModel current, {
    required String sequenceId,
    required String clipId,
    required ProjectRationalTime timelineTime,
  }) async => _action(
    await _host(session).splitSequenceClip(
      projectId: current.projectId,
      projectInstanceId: current.projectInstanceId,
      expectedRevision: current.revision,
      sequenceId: sequenceId,
      clipId: clipId,
      timelineTimeNumerator: timelineTime.numerator.toInt(),
      timelineTimeDenominator: timelineTime.denominator,
    ),
  );

  @override
  Future<ProjectActionResult> rippleDeleteSequenceClip(
    ProjectSessionHandle session,
    ProjectReadModel current, {
    required String sequenceId,
    required String clipId,
  }) async => _action(
    await _host(session).rippleDeleteSequenceClip(
      projectId: current.projectId,
      projectInstanceId: current.projectInstanceId,
      expectedRevision: current.revision,
      sequenceId: sequenceId,
      clipId: clipId,
    ),
  );

  @override
  Future<ProjectActionResult> moveSequenceClip(
    ProjectSessionHandle session,
    ProjectReadModel current, {
    required String sequenceId,
    required String clipId,
    required String trackId,
    required ProjectRationalTime timelineStart,
  }) async => _action(
    await _host(session).moveSequenceClip(
      projectId: current.projectId,
      projectInstanceId: current.projectInstanceId,
      expectedRevision: current.revision,
      sequenceId: sequenceId,
      clipId: clipId,
      trackId: trackId,
      timelineStartNumerator: timelineStart.numerator.toInt(),
      timelineStartDenominator: timelineStart.denominator,
    ),
  );

  @override
  Future<ProjectActionResult> trimSequenceClip(
    ProjectSessionHandle session,
    ProjectReadModel current, {
    required String sequenceId,
    required String clipId,
    required String edge,
    required ProjectRationalTime timelineTime,
    required bool ripple,
  }) async => _action(
    await _host(session).trimSequenceClip(
      projectId: current.projectId,
      projectInstanceId: current.projectInstanceId,
      expectedRevision: current.revision,
      sequenceId: sequenceId,
      clipId: clipId,
      edge: edge,
      timelineTimeNumerator: timelineTime.numerator.toInt(),
      timelineTimeDenominator: timelineTime.denominator,
      ripple: ripple,
    ),
  );

  @override
  Future<ProjectActionResult> createTimelineSequence(
    ProjectSessionHandle session,
    ProjectReadModel current, {
    required String name,
    required int frameRateNumerator,
    required int frameRateDenominator,
    required int canvasWidth,
    required int canvasHeight,
  }) async => _action(
    await _host(session).createTimelineSequence(
      name: name,
      frameRateNumerator: frameRateNumerator,
      frameRateDenominator: frameRateDenominator,
      canvasWidth: canvasWidth,
      canvasHeight: canvasHeight,
    ),
  );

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
  }) async => _action(
    await _host(session).setSequenceOutput(
      projectId: current.projectId,
      projectInstanceId: current.projectInstanceId,
      expectedRevision: current.revision,
      sequenceId: sequenceId,
      canvasWidth: canvasWidth,
      canvasHeight: canvasHeight,
      frameRateNumerator: frameRateNumerator,
      frameRateDenominator: frameRateDenominator,
      shutterBasisPoints: shutterBasisPoints,
    ),
  );

  @override
  Future<ProjectActionResult> renameTimelineSequence(
    ProjectSessionHandle session,
    ProjectReadModel current, {
    required String sequenceId,
    required String name,
  }) async => _action(
    await _host(session)
        .renameTimelineSequence(sequenceId: sequenceId, name: name),
  );

  @override
  Future<ProjectActionResult> removeTimelineSequence(
    ProjectSessionHandle session,
    ProjectReadModel current, {
    required String sequenceId,
  }) async => _action(
    await _host(session).removeTimelineSequence(sequenceId: sequenceId),
  );

  @override
  Future<ProjectActionResult> updateTimelineTextClip(
    ProjectSessionHandle session,
    ProjectReadModel current, {
    required String trackId,
    required String clipId,
    required ProjectRationalTime timelineDuration,
    required ProjectTimelineTextContent content,
  }) async => _action(
    await _host(session).updateTimelineTextClip(
      projectId: current.projectId,
      projectInstanceId: current.projectInstanceId,
      expectedRevision: current.revision,
      trackId: trackId,
      clipId: clipId,
      contentKind: _rustClipContentKind(content.kind),
      timelineDurationNumerator: timelineDuration.numerator.toInt(),
      timelineDurationDenominator: timelineDuration.denominator,
      text: content.text,
      formatting: _rustTextFormatting(content.formatting),
    ),
  );

  @override
  Future<ProjectActionResult> moveTimelineClip(
    ProjectSessionHandle session,
    ProjectReadModel current, {
    required String clipId,
    required String trackId,
    required ProjectRationalTime timelineStart,
  }) async => _action(
    await _host(session).moveTimelineClip(
      projectId: current.projectId,
      projectInstanceId: current.projectInstanceId,
      expectedRevision: current.revision,
      clipId: clipId,
      trackId: trackId,
      timelineStartNumerator: timelineStart.numerator.toInt(),
      timelineStartDenominator: timelineStart.denominator,
    ),
  );

  @override
  Future<ProjectActionResult> moveTimelineClips(
    ProjectSessionHandle session,
    ProjectReadModel current, {
    required String trackId,
    required List<String> clipIds,
    required ProjectRationalTime delta,
  }) async {
    return _action(
      await _host(session).moveTimelineClips(
        projectId: current.projectId,
        projectInstanceId: current.projectInstanceId,
        expectedRevision: current.revision,
        trackId: trackId,
        clipIds: clipIds,
        deltaNumerator: delta.numerator.toInt(),
        deltaDenominator: delta.denominator,
      ),
    );
  }

  @override
  Future<ProjectActionResult> deleteTimelineClip(
    ProjectSessionHandle session,
    ProjectReadModel current,
    String clipId,
  ) async => _action(
    await _host(session).deleteTimelineClip(
      projectId: current.projectId,
      projectInstanceId: current.projectInstanceId,
      expectedRevision: current.revision,
      clipId: clipId,
    ),
  );

  @override
  Future<GifInfo> inspectGif(
    ProjectSessionHandle session,
    String source,
  ) async {
    final view = await _converted(
      () => _host(session).inspectGif(source: source),
    );
    if (!view.succeeded) {
      throw ProjectGatewayException(
        view.errorCode.isEmpty ? 'GIF_INVALID' : view.errorCode,
        view.message,
      );
    }
    return GifInfo(
      width: view.width,
      height: view.height,
      frames: view.frames,
      durationMs: view.durationMs.toInt(),
      loopCount: view.loopCount,
      loopInfinite: view.loopInfinite,
      hasTransparency: view.hasTransparency,
      webmAlphaSupported: view.webmAlphaSupported,
      matroskaAlphaSupported: view.matroskaAlphaSupported,
    );
  }

  @override
  Future<GifConversionOutcome> convertGif(
    ProjectSessionHandle session,
    String source,
    GifConvertOptions options,
  ) async {
    final view = await _converted(
      () => _host(session).convertGif(
        source: source,
        width: options.width,
        height: options.height,
        fps: options.fps,
        loops: options.loops,
        format: options.format.wireName,
        backgroundRgb: options.backgroundRgb,
        quality: options.quality,
      ),
    );
    return GifConversionOutcome(
      succeeded: view.succeeded,
      errorCode: view.errorCode,
      message: view.message,
      destination: view.destination,
      width: view.width,
      height: view.height,
      fps: view.fps,
      frames: view.frames.toInt(),
      durationMs: view.durationMs.toInt(),
      plays: view.plays,
      hasTransparency: view.hasTransparency,
      transparencyPreserved: view.transparencyPreserved,
      format: view.format,
    );
  }

  @override
  Future<AudioCleanupOutcome> cleanUpAudio(
    ProjectSessionHandle session, {
    required String sourcePath,
    required String destinationPath,
    int? noiseFloorDb,
    required int reductionDb,
  }) async {
    final view = await _host(session).cleanUpAudio(
      source: sourcePath,
      destination: destinationPath,
      noiseFloorDb: noiseFloorDb,
      reductionDb: reductionDb,
    );
    return AudioCleanupOutcome(
      succeeded: view.succeeded,
      destination: view.destination,
      noiseFloorDb: view.noiseFloorDb,
      reductionDb: view.reductionDb,
      bytesWritten: view.bytesWritten.toInt(),
      errorCode: view.errorCode,
      message: view.message,
    );
  }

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
    final view = await rust.materializeMotionSceneFromCode(
      sourcePath: sourcePath,
      outputPath: destinationPath,
      frameRateNumerator: frameRateNumerator,
      frameRateDenominator: frameRateDenominator,
      width: width,
      height: height,
      title: title,
    );
    return MotionMaterializationOutcome(
      succeeded: view.succeeded,
      destinationPath: view.outputPath,
      frameCount: view.frameCount.toInt(),
      width: view.width,
      height: view.height,
      frameRateNumerator: view.frameRateNumerator,
      frameRateDenominator: view.frameRateDenominator,
      bytesWritten: view.bytesWritten.toInt(),
      errorCode: view.code,
      message: view.message,
    );
  }

  @override
  Future<ProjectActionResult> moveTimelineTrack(
    ProjectSessionHandle session,
    ProjectReadModel current, {
    required String trackId,
    required int toIndex,
  }) async => _action(
    await _host(session).moveTimelineTrack(
      projectId: current.projectId,
      projectInstanceId: current.projectInstanceId,
      expectedRevision: current.revision,
      trackId: trackId,
      toIndex: toIndex,
    ),
  );

  @override
  Future<ProjectActionResult> resizeTimelineClip(
    ProjectSessionHandle session,
    ProjectReadModel current, {
    required String clipId,
    required ProjectTimelineTrimEdge edge,
    required ProjectRationalTime timelineTime,
  }) async => _action(
    await _host(session).resizeTimelineClip(
      projectId: current.projectId,
      projectInstanceId: current.projectInstanceId,
      expectedRevision: current.revision,
      clipId: clipId,
      edge: edge == ProjectTimelineTrimEdge.start
          ? rust.TimelineTrimEdgeView.start
          : rust.TimelineTrimEdgeView.end,
      timelineTimeNumerator: timelineTime.numerator.toInt(),
      timelineTimeDenominator: timelineTime.denominator,
    ),
  );

  @override
  Future<ProjectTimelineClipSnapshot> getTimelineClipSnapshot(
    ProjectSessionHandle session,
    ProjectReadModel current, {
    required String trackId,
    required String clipId,
  }) async {
    try {
      final snapshot = await _host(session).getTimelineClipSnapshot(
        projectId: current.projectId,
        projectInstanceId: current.projectInstanceId,
        expectedRevision: current.revision,
        trackId: trackId,
        clipId: clipId,
      );
      return ProjectTimelineClipSnapshot(
        contentJson: snapshot.contentJson,
        settingsJson: snapshot.settingsJson,
        timelineDuration: ProjectRationalTime(
          BigInt.from(snapshot.timelineDurationNumerator),
          snapshot.timelineDurationDenominator,
        ),
      );
    } on rust.ProjectBridgeError catch (error) {
      throw ProjectGatewayException(error.code, error.message);
    }
  }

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
  }) async => _action(
    await _host(session).insertTimelineClipSnapshot(
      projectId: current.projectId,
      projectInstanceId: current.projectInstanceId,
      expectedRevision: current.revision,
      trackId: trackId,
      clipId: clipId,
      timelineStartNumerator: timelineStart.numerator.toInt(),
      timelineStartDenominator: timelineStart.denominator,
      timelineDurationNumerator: timelineDuration.numerator.toInt(),
      timelineDurationDenominator: timelineDuration.denominator,
      contentJson: contentJson,
      settingsJson: settingsJson,
    ),
  );

  @override
  Future<ProjectActionResult> trimTimelineClip(
    ProjectSessionHandle session,
    ProjectReadModel current, {
    required String clipId,
    required ProjectTimelineTrimEdge edge,
    required ProjectRationalTime timelineTime,
    bool? ripple,
  }) async => _action(
    await _host(session).trimTimelineClip(
      projectId: current.projectId,
      projectInstanceId: current.projectInstanceId,
      expectedRevision: current.revision,
      clipId: clipId,
      edge: switch (edge) {
        ProjectTimelineTrimEdge.start => rust.TimelineTrimEdgeView.start,
        ProjectTimelineTrimEdge.end => rust.TimelineTrimEdgeView.end,
      },
      timelineTimeNumerator: timelineTime.numerator.toInt(),
      timelineTimeDenominator: timelineTime.denominator,
      ripple: ripple,
    ),
  );

  @override
  Future<ProjectActionResult> slipTimelineClip(
    ProjectSessionHandle session,
    ProjectReadModel current, {
    required String clipId,
    required ProjectRationalTime delta,
  }) async => _action(
    await _host(session).slipTimelineClip(
      projectId: current.projectId,
      projectInstanceId: current.projectInstanceId,
      expectedRevision: current.revision,
      clipId: clipId,
      deltaNumerator: delta.numerator.toInt(),
      deltaDenominator: delta.denominator,
    ),
  );

  @override
  Future<ProjectActionResult> rollTimelineClip(
    ProjectSessionHandle session,
    ProjectReadModel current, {
    required String clipId,
    required ProjectRationalTime delta,
  }) async => _action(
    await _host(session).rollTimelineClip(
      projectId: current.projectId,
      projectInstanceId: current.projectInstanceId,
      expectedRevision: current.revision,
      clipId: clipId,
      deltaNumerator: delta.numerator.toInt(),
      deltaDenominator: delta.denominator,
    ),
  );

  @override
  Future<ProjectActionResult> slideTimelineClip(
    ProjectSessionHandle session,
    ProjectReadModel current, {
    required String clipId,
    required ProjectRationalTime delta,
  }) async => _action(
    await _host(session).slideTimelineClip(
      projectId: current.projectId,
      projectInstanceId: current.projectInstanceId,
      expectedRevision: current.revision,
      clipId: clipId,
      deltaNumerator: delta.numerator.toInt(),
      deltaDenominator: delta.denominator,
    ),
  );

  @override
  Future<ProjectActionResult> splitTimelineClip(
    ProjectSessionHandle session,
    ProjectReadModel current, {
    required String clipId,
    required ProjectRationalTime timelineTime,
  }) async => _action(
    await _host(session).splitTimelineClip(
      projectId: current.projectId,
      projectInstanceId: current.projectInstanceId,
      expectedRevision: current.revision,
      clipId: clipId,
      timelineTimeNumerator: timelineTime.numerator.toInt(),
      timelineTimeDenominator: timelineTime.denominator,
    ),
  );

  @override
  Future<ProjectActionResult> duckTimelineClip(
    ProjectSessionHandle session,
    ProjectReadModel current, {
    required String trackId,
    required String clipId,
    required String voiceTrackId,
    required int duckDecibels,
  }) async => _action(
    await _host(session).duckTimelineClip(
      projectId: current.projectId,
      projectInstanceId: current.projectInstanceId,
      expectedRevision: current.revision,
      trackId: trackId,
      clipId: clipId,
      voiceTrackId: voiceTrackId,
      duckMillidecibels: duckDecibels * 1000,
    ),
  );

  @override
  Future<ProjectActionResult> rippleDeleteTimelineClip(
    ProjectSessionHandle session,
    ProjectReadModel current,
    String clipId,
  ) async => _action(
    await _host(session).rippleDeleteTimelineClip(
      projectId: current.projectId,
      projectInstanceId: current.projectInstanceId,
      expectedRevision: current.revision,
      clipId: clipId,
    ),
  );

  @override
  Future<ProjectActionResult> addSequenceMarker(
    ProjectSessionHandle session,
    ProjectReadModel current, {
    required String sequenceId,
    required ProjectRationalTime timelineTime,
    required String label,
  }) async => _action(
    await _host(session).addSequenceMarker(
      projectId: current.projectId,
      projectInstanceId: current.projectInstanceId,
      expectedRevision: current.revision,
      sequenceId: sequenceId,
      timelineTimeNumerator: timelineTime.numerator.toInt(),
      timelineTimeDenominator: timelineTime.denominator,
      label: label,
    ),
  );

  @override
  Future<ProjectActionResult> addTimelineMarker(
    ProjectSessionHandle session,
    ProjectReadModel current, {
    required ProjectRationalTime timelineTime,
    required String label,
  }) async => _action(
    await _host(session).addTimelineMarker(
      projectId: current.projectId,
      projectInstanceId: current.projectInstanceId,
      expectedRevision: current.revision,
      timelineTimeNumerator: timelineTime.numerator.toInt(),
      timelineTimeDenominator: timelineTime.denominator,
      label: label,
    ),
  );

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
  }) async {
    final detected = await _host(session).detectBeatsForMedia(
      projectId: current.projectId,
      projectInstanceId: current.projectInstanceId,
      expectedRevision: current.revision,
      mediaId: mediaId,
      detector: detector,
      sensitivity: sensitivity,
      minConfidence: minConfidence,
      addMarkers: addMarkers,
      offsetNumerator: timelineOffset.numerator.toInt(),
      offsetDenominator: timelineOffset.denominator,
    );
    return _action(detected.result);
  }

  @override
  Future<ProjectActionResult> moveSequenceMarker(
    ProjectSessionHandle session,
    ProjectReadModel current, {
    required String sequenceId,
    required String markerId,
    required ProjectRationalTime timelineTime,
  }) async => _action(
    await _host(session).moveSequenceMarker(
      projectId: current.projectId,
      projectInstanceId: current.projectInstanceId,
      expectedRevision: current.revision,
      sequenceId: sequenceId,
      markerId: markerId,
      timelineTimeNumerator: timelineTime.numerator.toInt(),
      timelineTimeDenominator: timelineTime.denominator,
    ),
  );

  @override
  Future<ProjectActionResult> renameSequenceMarker(
    ProjectSessionHandle session,
    ProjectReadModel current, {
    required String sequenceId,
    required String markerId,
    required String label,
  }) async => _action(
    await _host(session).renameSequenceMarker(
      projectId: current.projectId,
      projectInstanceId: current.projectInstanceId,
      expectedRevision: current.revision,
      sequenceId: sequenceId,
      markerId: markerId,
      label: label,
    ),
  );

  @override
  Future<ProjectActionResult> deleteSequenceMarker(
    ProjectSessionHandle session,
    ProjectReadModel current, {
    required String sequenceId,
    required String markerId,
  }) async => _action(
    await _host(session).deleteSequenceMarker(
      projectId: current.projectId,
      projectInstanceId: current.projectInstanceId,
      expectedRevision: current.revision,
      sequenceId: sequenceId,
      markerId: markerId,
    ),
  );

  @override
  Future<ProjectActionResult> moveTimelineMarker(
    ProjectSessionHandle session,
    ProjectReadModel current, {
    required String markerId,
    required ProjectRationalTime timelineTime,
  }) async => _action(
    await _host(session).moveTimelineMarker(
      projectId: current.projectId,
      projectInstanceId: current.projectInstanceId,
      expectedRevision: current.revision,
      markerId: markerId,
      timelineTimeNumerator: timelineTime.numerator.toInt(),
      timelineTimeDenominator: timelineTime.denominator,
    ),
  );

  @override
  Future<ProjectActionResult> renameTimelineMarker(
    ProjectSessionHandle session,
    ProjectReadModel current, {
    required String markerId,
    required String label,
  }) async => _action(
    await _host(session).renameTimelineMarker(
      projectId: current.projectId,
      projectInstanceId: current.projectInstanceId,
      expectedRevision: current.revision,
      markerId: markerId,
      label: label,
    ),
  );

  @override
  Future<ProjectActionResult> deleteTimelineMarker(
    ProjectSessionHandle session,
    ProjectReadModel current,
    String markerId,
  ) async => _action(
    await _host(session).deleteTimelineMarker(
      projectId: current.projectId,
      projectInstanceId: current.projectInstanceId,
      expectedRevision: current.revision,
      markerId: markerId,
    ),
  );

  @override
  Future<ProjectMediaArtifactRequest> requestMediaThumbnail(
    ProjectSessionHandle session,
    String mediaId,
  ) async => _artifactRequest(
    await _host(session).requestMediaThumbnail(mediaId: mediaId),
  );

  @override
  Future<ProjectMediaArtifactRequest> requestMediaWaveform(
    ProjectSessionHandle session,
    String mediaId,
  ) async => _artifactRequest(
    await _host(session).requestMediaWaveform(mediaId: mediaId),
  );

  @override
  Future<ProjectMediaArtifact?> readMediaArtifact(
    ProjectSessionHandle session, {
    required ProjectMediaArtifactKind kind,
    required String cacheKey,
  }) async {
    try {
      final artifact = await _host(session)
          .readMediaArtifact(kind: _rustArtifactKind(kind), cacheKey: cacheKey);
      if (artifact == null) return null;
      return ProjectMediaArtifact(
        bytes: artifact.bytes,
        mimeType: artifact.mimeType,
      );
    } on rust.ProjectBridgeError catch (error) {
      throw ProjectGatewayException(error.code, error.message);
    }
  }

  @override
  Stream<ProjectMediaArtifactEvent> watchMediaArtifacts(
    ProjectSessionHandle session,
  ) =>
      _host(session)
          .subscribeMediaArtifactEvents()
          .map(_mediaArtifactEvent)
          .transform(_translating<ProjectMediaArtifactEvent>());

  static ProjectMediaArtifactEvent _mediaArtifactEvent(
    rust.MediaArtifactEventView event,
  ) => ProjectMediaArtifactEvent(
    sequence: event.sequence,
    mediaId: event.mediaId,
    kind: _artifactKind(event.kind),
    cacheKey: event.cacheKey,
    jobId: event.jobId,
    state: switch (event.state) {
      rust.MediaArtifactEventStateView.succeeded =>
        ProjectMediaArtifactEventState.succeeded,
      rust.MediaArtifactEventStateView.failed =>
        ProjectMediaArtifactEventState.failed,
      rust.MediaArtifactEventStateView.cancelled =>
        ProjectMediaArtifactEventState.cancelled,
    },
    errorCode: event.errorCode,
  );

  /// A raw bridge error must never reach the shell, which handles the typed
  /// gateway exception only.
  static StreamTransformer<T, T> _translating<T>() =>
      StreamTransformer<T, T>.fromHandlers(
        handleError: (error, stackTrace, sink) => sink.addError(
          error is rust.ProjectBridgeError
              ? ProjectGatewayException(error.code, error.message)
              : error,
          stackTrace,
        ),
      );

  @override
  Future<ProjectActionResult> importMedia(
    ProjectSessionHandle session,
    ProjectReadModel current,
    String source,
  ) async => _action(
    await _host(session).importMedia(
      projectId: current.projectId,
      projectInstanceId: current.projectInstanceId,
      expectedRevision: current.revision,
      path: source,
    ),
  );

  @override
  Future<Uint8List> previewScene3d(
    ProjectSessionHandle session,
    String sceneJson, {
    required int timeMs,
    int width = 640,
    int height = 360,
  }) => _converted(
    () => _host(session).previewScene3D(
      sceneJson: sceneJson,
      timeMs: BigInt.from(timeMs),
      width: width,
      height: height,
    ),
  );

  @override
  Future<ProjectScene3dAddResult> addScene3d(
    ProjectSessionHandle session,
    ProjectReadModel current,
    String sceneJson,
  ) async {
    final answer = await _converted(
      () => _host(session).addScene3DMedia(
        projectId: current.projectId,
        projectInstanceId: current.projectInstanceId,
        expectedRevision: current.revision,
        sceneJson: sceneJson,
      ),
    );
    return ProjectScene3dAddResult(
      result: _action(answer.result),
      mediaId: answer.mediaId,
    );
  }

  @override
  Future<ProjectActionResult> updateScene3d(
    ProjectSessionHandle session,
    ProjectReadModel current,
    String mediaId,
    String sceneJson,
  ) async => _action(
    await _converted(
      () => _host(session).updateScene3DMedia(
        projectId: current.projectId,
        projectInstanceId: current.projectInstanceId,
        expectedRevision: current.revision,
        mediaId: mediaId,
        sceneJson: sceneJson,
      ),
    ),
  );

  @override
  Future<ProjectActionResult> importCatalogueAsset(
    ProjectSessionHandle session,
    ProjectReadModel current,
    String source, {
    required String assetId,
  }) async => _action(
    await _host(session).importMediaRecording(
      projectId: current.projectId,
      projectInstanceId: current.projectInstanceId,
      expectedRevision: current.revision,
      path: source,
      assetId: assetId,
    ),
  );

  @override
  @override
  Future<ProjectMissingMediaRelinkResult> relinkMissingMedia(
    ProjectSessionHandle session,
    ProjectReadModel current,
    List<String> candidatePaths,
  ) async {
    final view = await _host(session).relinkMissingMedia(
      projectId: current.projectId,
      projectInstanceId: current.projectInstanceId,
      expectedRevision: current.revision,
      candidates: candidatePaths,
    );
    return ProjectMissingMediaRelinkResult(
      succeeded: view.succeeded,
      errorCode: view.errorCode,
      errorMessage: view.errorMessage,
      relinked: view.relinked,
      skipped: view.skipped
          .map(
            (skip) => ProjectMissingMediaSkip(
              mediaId: skip.mediaId,
              reason: skip.reason,
              candidates: skip.candidates,
            ),
          )
          .toList(growable: false),
    );
  }

  @override
  Future<ProjectActionResult> relinkMedia(
    ProjectSessionHandle session,
    ProjectReadModel current,
    String mediaId,
    String source,
  ) async => _action(
    await _host(session).relinkMedia(
      projectId: current.projectId,
      projectInstanceId: current.projectInstanceId,
      expectedRevision: current.revision,
      mediaId: mediaId,
      path: source,
    ),
  );

  @override
  Future<ProjectActionResult> relinkCatalogueAsset(
    ProjectSessionHandle session,
    ProjectReadModel current,
    String mediaId,
    String source, {
    required String assetId,
  }) async => _action(
    await _host(session).relinkMediaRecording(
      projectId: current.projectId,
      projectInstanceId: current.projectInstanceId,
      expectedRevision: current.revision,
      mediaId: mediaId,
      path: source,
      assetId: assetId,
    ),
  );

  @override
  Future<ProjectActionResult> removeMedia(
    ProjectSessionHandle session,
    ProjectReadModel current,
    String mediaId,
  ) async => _action(
    await _host(session).removeMedia(
      projectId: current.projectId,
      projectInstanceId: current.projectInstanceId,
      expectedRevision: current.revision,
      mediaId: mediaId,
    ),
  );

  @override
  Future<ProjectActionResult> save(ProjectSessionHandle session) async =>
      _action(await _host(session).save());

  @override
  Future<ProjectActionResult> autosaveCheckpoint(
    ProjectSessionHandle session,
  ) async => _action(await _host(session).autosaveCheckpoint());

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
  }) async => settings == null
      ? rust.exportSizeBound(
          profile: profile,
          width: width,
          height: height,
          quality: quality,
          frames: frames,
          frameRateNumerator: frameRateNumerator,
          frameRateDenominator: frameRateDenominator,
        )
      : rust.exportSizeBoundWithSettings(
          profile: profile,
          width: width,
          height: height,
          quality: quality,
          frames: frames,
          frameRateNumerator: frameRateNumerator,
          frameRateDenominator: frameRateDenominator,
          settings: _settingsView(settings),
        );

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
  }) async => _exportJob(
    await (settings == null
        ? _host(session).startExport(
            projectId: current.projectId,
            projectInstanceId: current.projectInstanceId,
            expectedRevision: current.revision,
            destination: destination,
            quality: quality,
            shortSide: shortSide,
            performanceProfile: performanceProfile,
            preferredH264Encoder: preferredH264Encoder,
            profile: profile,
            transparentBackground: transparentBackground,
            reuseFrom: reuseFrom,
          )
        : _host(session).startExportWithSettings(
            projectId: current.projectId,
            projectInstanceId: current.projectInstanceId,
            expectedRevision: current.revision,
            destination: destination,
            quality: quality,
            shortSide: shortSide,
            performanceProfile: performanceProfile,
            preferredH264Encoder: preferredH264Encoder,
            profile: profile,
            transparentBackground: transparentBackground,
            reuseFrom: reuseFrom,
            settings: _settingsView(settings),
          )),
  );

  static rust.ExportSettingsView _settingsView(ExportSettings settings) =>
      rust.ExportSettingsView(
        exportFrameRateNumerator: settings.exportFrameRateNumerator,
        exportFrameRateDenominator: settings.exportFrameRateDenominator,
        customWidth: settings.customWidth,
        customHeight: settings.customHeight,
        videoBitDepth: settings.videoBitDepth,
        videoBitrateBps: settings.videoBitrateBps == null
            ? null
            : BigInt.from(settings.videoBitrateBps!),
        videoCrf: settings.videoCrf,
        encodePreset: settings.encodePreset,
        proresProfile: settings.proresProfile,
        audioCodec: settings.audioCodec,
        audioBitrateBps: settings.audioBitrateBps,
        audioSampleRate: settings.audioSampleRate,
        audioBitDepth: settings.audioBitDepth,
        audioChannels: settings.audioChannels,
      );

  @override
  Future<ProjectExportJob> exportStatus(
    ProjectSessionHandle session,
    ProjectReadModel current,
    String jobId,
  ) async => _exportJob(
    await _host(session).exportStatus(
      projectId: current.projectId,
      projectInstanceId: current.projectInstanceId,
      jobId: jobId,
    ),
  );

  @override
  Future<ProjectExportJob> cancelExport(
    ProjectSessionHandle session,
    ProjectReadModel current,
    String jobId,
  ) async => _exportJob(
    await _host(session).cancelExport(
      projectId: current.projectId,
      projectInstanceId: current.projectInstanceId,
      jobId: jobId,
    ),
  );

  @override
  Future<ProjectExportQueueSnapshot> exportQueueSnapshot(
    ProjectSessionHandle session,
  ) async => _exportQueueSnapshot(await _host(session).exportQueueSnapshot());

  @override
  Future<ProjectExportQueueResult> reorderExportQueue(
    ProjectSessionHandle session,
    String jobId,
    int newWaitingIndex,
  ) async => _exportQueueResult(
    await _host(session)
        .reorderExportQueue(jobId: jobId, newWaitingIndex: newWaitingIndex),
  );

  @override
  Future<ProjectExportQueueResult> cancelExportQueue(
    ProjectSessionHandle session,
    String jobId,
  ) async =>
      _exportQueueResult(await _host(session).cancelExportQueue(jobId: jobId));

  @override
  Future<ProjectExportQueueSnapshot> clearFinishedExportQueue(
    ProjectSessionHandle session,
  ) async =>
      _exportQueueSnapshot(await _host(session).clearFinishedExportQueue());

  @override
  Future<void> close(
    ProjectSessionHandle session, {
    required bool discardUnsaved,
    bool discardRecoveryCheckpoint = false,
  }) async {
    final result = await _host(session).close(
      discardUnsaved: discardUnsaved,
      discardRecoveryCheckpoint: discardRecoveryCheckpoint,
    );
    if (!result.succeeded) {
      throw ProjectGatewayException(result.errorCode, result.message);
    }
    if (Platform.isAndroid) {
      try {
        await OrViewerTexture.clearMediaSources();
      } on PlatformException catch (error) {
        throw ProjectGatewayException(
          error.code,
          error.message ?? 'Android media descriptors could not be released.',
        );
      }
    }
  }

  @override
  Stream<ProjectHostEvent> watch(ProjectSessionHandle session) =>
      _host(session)
          .subscribeEvents()
          .map(
            (event) => ProjectHostEvent(
              sequence: event.sequence,
              kind: event.kind,
              projectId: event.projectId,
              projectInstanceId: event.projectInstanceId,
              revision: event.revision,
              dirty: event.dirty,
            ),
          )
          .transform(_translating<ProjectHostEvent>());

  @override
  Future<ProjectRecoveryInspection> inspectRecovery(String path) async {
    final inspection = await rust.inspectRecovery(path: path);
    return ProjectRecoveryInspection(
      kind: switch (inspection.status) {
        'candidate' => ProjectRecoveryKind.candidate,
        'stale' => ProjectRecoveryKind.stale,
        'conflict' => ProjectRecoveryKind.conflict,
        'invalid' => ProjectRecoveryKind.invalid,
        _ => ProjectRecoveryKind.none,
      },
      projectId: inspection.projectId,
      baseRevision: inspection.baseRevision,
      recoveryRevision: inspection.recoveryRevision,
      recoveryName: inspection.recoveryName,
      conflictReason: inspection.conflictReason,
      message: inspection.message,
    );
  }

  @override
  Future<ProjectRecoveryActionResult> applyRecovery(String path) async =>
      _recoveryAction(await rust.applyRecovery(path: path));

  @override
  Future<ProjectRecoveryActionResult> discardRecovery(String path) async =>
      _recoveryAction(await rust.discardRecovery(path: path));

  static rust.ProjectHostHandle _host(ProjectSessionHandle session) {
    if (session is _RustProjectSession) return session.host;
    throw ArgumentError.value(session, 'session', 'belongs to another gateway');
  }

  static ProjectReadModel _readModel(rust.ProjectView view) => ProjectReadModel(
    projectId: view.projectId,
    projectInstanceId: view.projectInstanceId,
    revision: view.revision,
    name: view.name,
    dirty: view.dirty,
    descriptorPath: view.descriptorPath,
  );

  static ProjectActionResult _action(rust.ProjectActionResult result) =>
      ProjectActionResult(
        succeeded: result.succeeded,
        errorCode: result.errorCode,
        message: result.message,
        view: result.view == null ? null : _readModel(result.view!),
      );

  static ProjectExportJob _exportJob(rust.ProjectExportJobView value) =>
      ProjectExportJob(
        succeeded: value.succeeded,
        errorCode: value.errorCode,
        message: value.message,
        jobId: value.jobId,
        state: value.state,
        progressCompleted: value.progressCompleted,
        progressTotal: value.progressTotal,
        progressFps: value.progressFps,
        detail: value.detail,
        failureMessage: value.failureMessage,
      );

  static ProjectExportQueueItem _exportQueueItem(
    rust.ProjectExportQueueItemView value,
  ) => ProjectExportQueueItem(
    jobId: value.jobId,
    projectId: value.projectId,
    projectInstanceId: value.projectInstanceId,
    projectName: value.projectName,
    sequenceName: value.sequenceName,
    projectRevision: value.projectRevision,
    profile: value.profile,
    quality: value.quality,
    resolution: value.resolution,
    fps: value.fps,
    outputPath: value.outputPath,
    status: value.status,
    currentFrame: value.currentFrame,
    totalFrames: value.totalFrames,
    positionInQueue: value.positionInQueue,
    errorCode: value.errorCode,
    errorMessage: value.errorMessage,
    detail: value.detail,
    codec: value.codec,
    videoQuality: value.videoQuality,
    width: value.width,
    height: value.height,
    fpsNumerator: value.fpsNumerator,
    fpsDenominator: value.fpsDenominator,
    bitDepth: value.bitDepth,
    audioCodec: value.audioCodec,
    audioBitrateBps: value.audioBitrateBps,
    audioSampleRate: value.audioSampleRate,
    audioBitDepth: value.audioBitDepth,
    audioChannels: value.audioChannels,
    proresProfile: value.proresProfile,
    fpsNow: value.fpsNow,
  );

  static ProjectExportQueueSnapshot _exportQueueSnapshot(
    rust.ProjectExportQueueSnapshotView value,
  ) => ProjectExportQueueSnapshot(
    running: value.running == null ? null : _exportQueueItem(value.running!),
    waiting: [for (final item in value.waiting) _exportQueueItem(item)],
    history: [for (final item in value.history) _exportQueueItem(item)],
  );

  static ProjectExportQueueResult _exportQueueResult(
    rust.ProjectExportQueueResultView value,
  ) => ProjectExportQueueResult(
    succeeded: value.succeeded,
    errorCode: value.errorCode,
    message: value.message,
    snapshot: _exportQueueSnapshot(value.snapshot),
  );

  static ProjectTranscriptionModel _transcriptionModel(
    rust.ProjectTranscriptionModelView value,
  ) => ProjectTranscriptionModel(
    modelId: value.modelId,
    label: value.label,
    version: value.version,
    license: value.license,
    language: value.language,
    sizeBytes: value.sizeBytes,
    source: value.source,
    installed: value.installed,
    providerAvailable: value.providerAvailable,
    active: value.active,
  );

  static ProjectModelDownload _modelDownload(
    rust.ProjectModelDownloadView value,
  ) => ProjectModelDownload(
    downloadId: value.downloadId,
    modelId: value.modelId,
    destination: value.destination,
    source: value.source,
    sizeBytes: value.sizeBytes,
    license: value.license,
  );

  static ProjectTranscriptionJob _transcriptionJob(
    rust.ProjectTranscriptionJobView value,
  ) => ProjectTranscriptionJob(
    jobId: value.jobId,
    state: value.state,
    progressCompleted: value.progressCompleted,
    progressTotal: value.progressTotal,
    failureMessage: value.failureMessage,
  );

  static ProjectTranscriptProposal _transcriptProposal(
    rust.ProjectTranscriptProposalView value,
  ) => ProjectTranscriptProposal(
    projectId: value.projectId,
    projectRevision: value.projectRevision,
    mediaId: value.mediaId,
    mediaSha256: value.mediaSha256,
    providerId: value.providerId,
    modelId: value.modelId,
    modelVersion: value.modelVersion,
    modelLicense: value.modelLicense,
    language: value.language,
    maxCaptionTextBytes: value.maxCaptionTextBytes,
    segments: List.unmodifiable(
      value.segments.map(
        (segment) => ProjectTranscriptSegment(
          startMs: segment.startMs,
          endMs: segment.endMs,
          text: segment.text,
          confidence: segment.confidence,
        ),
      ),
    ),
  );

  static ProjectRecoveryActionResult _recoveryAction(
    rust.RecoveryActionResult result,
  ) => ProjectRecoveryActionResult(
    succeeded: result.succeeded,
    changed: result.changed,
    message: result.message,
  );

  static ProjectMediaArtifactKind _artifactKind(
    rust.MediaArtifactKindView kind,
  ) => switch (kind) {
    rust.MediaArtifactKindView.thumbnail => ProjectMediaArtifactKind.thumbnail,
    rust.MediaArtifactKindView.waveform => ProjectMediaArtifactKind.waveform,
  };

  static rust.MediaArtifactKindView _rustArtifactKind(
    ProjectMediaArtifactKind kind,
  ) => switch (kind) {
    ProjectMediaArtifactKind.thumbnail => rust.MediaArtifactKindView.thumbnail,
    ProjectMediaArtifactKind.waveform => rust.MediaArtifactKindView.waveform,
  };

  static ProjectMediaArtifactRequest _artifactRequest(
    rust.MediaArtifactRequestView request,
  ) => ProjectMediaArtifactRequest(
    mediaId: request.mediaId,
    kind: _artifactKind(request.kind),
    cacheKey: request.cacheKey,
    jobId: request.jobId,
    state: switch (request.state) {
      rust.MediaArtifactRequestStateView.ready =>
        ProjectMediaArtifactRequestState.ready,
      rust.MediaArtifactRequestStateView.queued =>
        ProjectMediaArtifactRequestState.queued,
      rust.MediaArtifactRequestStateView.running =>
        ProjectMediaArtifactRequestState.running,
      rust.MediaArtifactRequestStateView.notApplicable =>
        ProjectMediaArtifactRequestState.notApplicable,
      rust.MediaArtifactRequestStateView.failed =>
        ProjectMediaArtifactRequestState.failed,
    },
    errorCode: request.errorCode,
    message: request.message,
  );

  static ProjectClipAnimation _projectAnimation(
    rust.ProjectClipAnimationView value,
  ) => ProjectClipAnimation(
    opacityBasisPoints: _projectKeyframes(value.opacityBasisPoints),
    xMilliCanvas: _projectKeyframes(value.xMilliCanvas),
    yMilliCanvas: _projectKeyframes(value.yMilliCanvas),
    scaleXMilli: _projectKeyframes(value.scaleXMilli),
    scaleYMilli: _projectKeyframes(value.scaleYMilli),
    rotationMilliDegrees: _projectKeyframes(value.rotationMilliDegrees),
    maskCentreXBasisPoints: _projectKeyframes(value.maskCentreXBasisPoints),
    maskCentreYBasisPoints: _projectKeyframes(value.maskCentreYBasisPoints),
    maskWidthBasisPoints: _projectKeyframes(value.maskWidthBasisPoints),
    maskHeightBasisPoints: _projectKeyframes(value.maskHeightBasisPoints),
    maskRotationMilliDegrees: _projectKeyframes(value.maskRotationMilliDegrees),
  );

  static List<ProjectKeyframe> _projectKeyframes(
    List<rust.ProjectKeyframeView> values,
  ) => [
    for (final value in values)
      ProjectKeyframe(
        at: _projectRationalTime(value.at),
        value: value.value,
        easing: ProjectKeyframeEasing.fromWire(value.easing),
      ),
  ];

  static List<rust.ProjectKeyframeView> _rustKeyframes(
    List<ProjectKeyframe> keyframes,
  ) => [
    for (final keyframe in keyframes)
      rust.ProjectKeyframeView(
        at: _rustTime(keyframe.at),
        value: keyframe.value,
        easing: keyframe.easing.wireName,
      ),
  ];

  static ProjectRationalTime _projectRationalTime(
    rust.RationalTimeView value,
  ) => ProjectRationalTime(BigInt.from(value.numerator), value.denominator);

  static ProjectRationalRate _projectRationalRate(
    rust.RationalRateView value,
  ) => ProjectRationalRate(value.numerator, value.denominator);

  static ProjectTextFormatting _projectTextFormatting(
    rust.ProjectTextFormattingView value,
  ) => ProjectTextFormatting(
    font: switch (value.font) {
      rust.FontIdentityView.bundledInter => ProjectFontIdentity.bundledInter,
      rust.FontIdentityView.beVietnamPro => ProjectFontIdentity.beVietnamPro,
    },
    sizeMilliPoints: value.sizeMilliPoints,
    weight: switch (value.weight) {
      rust.TextWeightView.regular => ProjectTextWeight.regular,
      rust.TextWeightView.medium => ProjectTextWeight.medium,
      rust.TextWeightView.semibold => ProjectTextWeight.semibold,
      rust.TextWeightView.bold => ProjectTextWeight.bold,
    },
    alignment: switch (value.alignment) {
      rust.TextAlignmentView.start => ProjectTextAlignment.start,
      rust.TextAlignmentView.center => ProjectTextAlignment.center,
      rust.TextAlignmentView.end => ProjectTextAlignment.end,
    },
    color: ProjectTextColor(
      red: value.color.red,
      green: value.color.green,
      blue: value.color.blue,
      alpha: value.color.alpha,
    ),
    anchor: switch (value.anchor) {
      rust.TextVerticalAnchorView.top => ProjectTextVerticalAnchor.top,
      rust.TextVerticalAnchorView.center => ProjectTextVerticalAnchor.center,
      rust.TextVerticalAnchorView.bottom => ProjectTextVerticalAnchor.bottom,
    },
    offsetXBasisPoints: value.offsetXBasisPoints,
    offsetYBasisPoints: value.offsetYBasisPoints,
    background: value.background == null
        ? null
        : ProjectTextBackground(
            color: ProjectTextColor(
              red: value.background!.color.red,
              green: value.background!.color.green,
              blue: value.background!.color.blue,
              alpha: value.background!.color.alpha,
            ),
            paddingMilliPoints: value.background!.paddingMilliPoints,
          ),
    opacityBasisPoints: value.opacityBasisPoints,
    lineHeightPermille: value.lineHeightPermille,
    letterSpacingMilliPoints: value.letterSpacingMilliPoints,
  );

  static rust.ProjectTextFormattingView _rustTextFormatting(
    ProjectTextFormatting value,
  ) => rust.ProjectTextFormattingView(
    font: switch (value.font) {
      ProjectFontIdentity.bundledInter => rust.FontIdentityView.bundledInter,
      ProjectFontIdentity.beVietnamPro => rust.FontIdentityView.beVietnamPro,
    },
    sizeMilliPoints: value.sizeMilliPoints,
    weight: switch (value.weight) {
      ProjectTextWeight.regular => rust.TextWeightView.regular,
      ProjectTextWeight.medium => rust.TextWeightView.medium,
      ProjectTextWeight.semibold => rust.TextWeightView.semibold,
      ProjectTextWeight.bold => rust.TextWeightView.bold,
    },
    alignment: switch (value.alignment) {
      ProjectTextAlignment.start => rust.TextAlignmentView.start,
      ProjectTextAlignment.center => rust.TextAlignmentView.center,
      ProjectTextAlignment.end => rust.TextAlignmentView.end,
    },
    color: rust.ProjectTextColorView(
      red: value.color.red,
      green: value.color.green,
      blue: value.color.blue,
      alpha: value.color.alpha,
    ),
    anchor: switch (value.anchor) {
      ProjectTextVerticalAnchor.top => rust.TextVerticalAnchorView.top,
      ProjectTextVerticalAnchor.center => rust.TextVerticalAnchorView.center,
      ProjectTextVerticalAnchor.bottom => rust.TextVerticalAnchorView.bottom,
    },
    offsetXBasisPoints: value.offsetXBasisPoints,
    offsetYBasisPoints: value.offsetYBasisPoints,
    background: value.background == null
        ? null
        : rust.ProjectTextBackgroundView(
            color: rust.ProjectTextColorView(
              red: value.background!.color.red,
              green: value.background!.color.green,
              blue: value.background!.color.blue,
              alpha: value.background!.color.alpha,
            ),
            paddingMilliPoints: value.background!.paddingMilliPoints,
          ),
    opacityBasisPoints: value.opacityBasisPoints,
    lineHeightPermille: value.lineHeightPermille,
    letterSpacingMilliPoints: value.letterSpacingMilliPoints,
  );

  static rust.TimelineClipContentKindView _rustClipContentKind(
    ProjectTimelineClipContentKind kind,
  ) => switch (kind) {
    ProjectTimelineClipContentKind.media =>
      rust.TimelineClipContentKindView.media,
    ProjectTimelineClipContentKind.text =>
      rust.TimelineClipContentKindView.text,
    ProjectTimelineClipContentKind.caption =>
      rust.TimelineClipContentKindView.caption,
    ProjectTimelineClipContentKind.compound =>
      rust.TimelineClipContentKindView.compound,
  };

  static ProjectPreviewState _preview(rust.ProjectPreviewStateView value) =>
      ProjectPreviewState(
        position: _projectRationalTime(value.position),
        presentedTime: value.presentedTime == null
            ? null
            : _projectRationalTime(value.presentedTime!),
        sequenceFrameRate: value.sequenceFrameRate == null
            ? null
            : ProjectRationalRate(
                value.sequenceFrameRate!.numerator,
                value.sequenceFrameRate!.denominator,
              ),
        carriesSound: value.carriesSound,
        contentEnd: value.contentEnd == null
            ? null
            : _projectRationalTime(value.contentEnd!),
        playing: value.playing,
        generation: value.generation,
        frameSequence: value.frameSequence,
        width: value.width,
        height: value.height,
        errorCode: value.errorCode,
        errorMessage: value.errorMessage,
        scopes: value.scopes == null
            ? null
            : ProjectPreviewScopes(
                luma: value.scopes!.luma.toList(),
                red: value.scopes!.red.toList(),
                green: value.scopes!.green.toList(),
                blue: value.scopes!.blue.toList(),
                waveform: value.scopes!.waveform.toList(),
                waveformColumns: value.scopes!.waveformColumns,
                waveformBands: value.scopes!.waveformBands,
                vectorscope: value.scopes!.vectorscope.toList(),
                vectorscopeSize: value.scopes!.vectorscopeSize,
                pixels: value.scopes!.pixels,
                peakLevel: value.scopes!.peakLevel,
                peakCount: value.scopes!.peakCount,
                clippedLow: value.scopes!.clippedLow,
                clippedHigh: value.scopes!.clippedHigh,
              ),
        trackLevels: [
          for (final level in value.trackLevels)
            ProjectTrackLevel(
              trackId: level.trackId,
              peakDb: level.peakDb,
              rmsDb: level.rmsDb,
              clippedSamples: level.clippedSamples,
            ),
        ],
        busLevels: [
          for (final level in value.busLevels)
            ProjectTrackLevel(
              trackId: level.trackId,
              peakDb: level.peakDb,
              rmsDb: level.rmsDb,
              clippedSamples: level.clippedSamples,
            ),
        ],
        spectrumDb: value.spectrumDb.toList(),
        spectrumEdgesHz: value.spectrumEdgesHz.toList(),
        loudness: value.loudness == null
            ? null
            : ProjectLoudness(
                integratedLufs: value.loudness!.integratedLufs,
                broadcastDistanceLu: value.loudness!.broadcastDistanceLu,
                streamingDistanceLu: value.loudness!.streamingDistanceLu,
                peakDbfs: value.loudness!.peakDbfs,
                truePeakDbtp: value.loudness!.truePeakDbtp,
                measuredBlocks: value.loudness!.measuredBlocks,
              ),
        masterLevels: value.masterLevels == null
            ? null
            : ProjectTrackLevel(
                trackId: '',
                peakDb: value.masterLevels!.peakDb,
                rmsDb: value.masterLevels!.rmsDb,
                clippedSamples: value.masterLevels!.clippedSamples,
              ),
      );

  static rust.RationalTimeView _rustTime(ProjectRationalTime value) =>
      rust.RationalTimeView(
        numerator: value.numerator.toInt(),
        denominator: value.denominator,
      );

  /// Maps the app's audio model back to the bridge's view, stages included.
  @visibleForTesting
  static rust.ProjectTimelineAudioSettingsView rustAudioSettings(
    ProjectTimelineAudioSettings settings,
  ) {
    final eq = settings.eq;
    final compressor = settings.compressor;
    final echo = settings.echo;
    return rust.ProjectTimelineAudioSettingsView(
      gainCurve: settings.gainCurve,
      gainCurvePresent: settings.gainCurvePresent,
      updateGainCurve: settings.updateGainCurve,
      panCurve: settings.panCurve,
      panCurvePresent: settings.panCurvePresent,
      updatePanCurve: settings.updatePanCurve,
      gainMillidecibels: settings.gainMilliDecibels,
      panBasisPoints: settings.panBasisPoints,
      fadeIn: _rustTime(settings.fadeIn),
      fadeOut: _rustTime(settings.fadeOut),
      noiseReductionDecibels: settings.noiseReductionDecibels,
      eqPresent: eq != null && !eq.isFlat,
      eqLowFrequencyHz: eq?.lowFrequencyHz ?? 120,
      eqLowGainMillidecibels: eq?.lowGainMillidecibels ?? 0,
      eqMidFrequencyHz: eq?.midFrequencyHz ?? 1000,
      eqMidGainMillidecibels: eq?.midGainMillidecibels ?? 0,
      eqMidQHundredths: eq?.midQHundredths ?? 100,
      eqHighFrequencyHz: eq?.highFrequencyHz ?? 8000,
      eqHighGainMillidecibels: eq?.highGainMillidecibels ?? 0,
      updateEq: settings.updateEq,
      echoPresent: echo != null,
      echoDelayMilliseconds: echo?.delayMilliseconds ?? 250,
      echoFeedbackHundredths: echo?.feedbackHundredths ?? 3500,
      echoMixHundredths: echo?.mixHundredths ?? 3000,
      echoDampingHz: echo?.dampingHz ?? 4000,
      updateEcho: settings.updateEcho,
      compressorPresent: compressor != null,
      compressorThresholdMillidecibels:
          compressor?.thresholdMillidecibels ?? -18000,
      compressorRatioHundredths: compressor?.ratioHundredths ?? 400,
      compressorAttackMilliseconds: compressor?.attackMilliseconds ?? 10,
      compressorReleaseMilliseconds: compressor?.releaseMilliseconds ?? 200,
      compressorMakeupMillidecibels: compressor?.makeupMillidecibels ?? 0,
      updateCompressor: settings.updateCompressor,
      // Stating a voice setting IS the write (see ProjectTimelineVoiceEnhance),
      // so this follows whatever the model holds rather than a flag of its own.
      voiceEnhancePresent: settings.voiceEnhance != null,
      humHz: settings.voiceEnhance?.humHz ?? 0,
      deEssHundredths: settings.voiceEnhance?.deEssHundredths ?? 0,
      deReverbHundredths: settings.voiceEnhance?.deReverbHundredths ?? 0,
      updateVoiceEnhance: true,
      reverbPresent: settings.reverb != null,
      reverbDecayMilliseconds: settings.reverb?.decayMilliseconds ?? 1200,
      reverbMixHundredths: settings.reverb?.mixHundredths ?? 0,
      reverbSizeHundredths: settings.reverb?.sizeHundredths ?? 5000,
      reverbDampingHundredths: settings.reverb?.dampingHundredths ?? 4000,
      updateReverb: true,
      chorusPresent: settings.chorus != null,
      chorusRateMillihertz: settings.chorus?.rateMillihertz ?? 800,
      chorusDepthHundredthsMs: settings.chorus?.depthHundredthsMs ?? 1500,
      chorusMixHundredths: settings.chorus?.mixHundredths ?? 0,
      chorusVoices: settings.chorus?.voices ?? 0,
      updateChorus: true,
      pitchPresent: settings.pitch != null,
      pitchSemitonesHundredths: settings.pitch?.semitonesHundredths ?? 0,
      pitchMixHundredths: settings.pitch?.mixHundredths ?? 0,
      pitchPreserveFormants: settings.pitch?.preserveFormants ?? false,
      updatePitch: true,
    );
  }

  /// Maps the bridge's audio view to the app's model, stages included.
  ///
  /// The presence flags matter: `eq_present` false means the clip has no EQ, not
  /// a flat one, and the difference is whether a stage exists in the project at
  /// all.
  @visibleForTesting
  static ProjectTimelineAudioSettings projectAudioSettings(
    rust.ProjectTimelineAudioSettingsView settings,
  ) => ProjectTimelineAudioSettings(
    gainMilliDecibels: settings.gainMillidecibels,
    panBasisPoints: settings.panBasisPoints,
    fadeIn: _projectRationalTime(settings.fadeIn),
    fadeOut: _projectRationalTime(settings.fadeOut),
    noiseReductionDecibels: settings.noiseReductionDecibels,
    eq: settings.eqPresent
        ? ProjectTimelineEq(
            lowFrequencyHz: settings.eqLowFrequencyHz,
            lowGainMillidecibels: settings.eqLowGainMillidecibels,
            midFrequencyHz: settings.eqMidFrequencyHz,
            midGainMillidecibels: settings.eqMidGainMillidecibels,
            midQHundredths: settings.eqMidQHundredths,
            highFrequencyHz: settings.eqHighFrequencyHz,
            highGainMillidecibels: settings.eqHighGainMillidecibels,
          )
        : null,
    compressor: settings.compressorPresent
        ? ProjectTimelineCompressor(
            thresholdMillidecibels: settings.compressorThresholdMillidecibels,
            ratioHundredths: settings.compressorRatioHundredths,
            attackMilliseconds: settings.compressorAttackMilliseconds,
            releaseMilliseconds: settings.compressorReleaseMilliseconds,
            makeupMillidecibels: settings.compressorMakeupMillidecibels,
          )
        : null,
    echo: settings.echoPresent
        ? ProjectTimelineEcho(
            delayMilliseconds: settings.echoDelayMilliseconds,
            feedbackHundredths: settings.echoFeedbackHundredths,
            mixHundredths: settings.echoMixHundredths,
            dampingHz: settings.echoDampingHz,
          )
        : null,
    gainCurvePresent: settings.gainCurvePresent,
    gainCurve: settings.gainCurve,
    panCurvePresent: settings.panCurvePresent,
    panCurve: settings.panCurve,
    voiceEnhance: settings.voiceEnhancePresent
        ? ProjectTimelineVoiceEnhance(
            humHz: settings.humHz,
            deEssHundredths: settings.deEssHundredths,
            deReverbHundredths: settings.deReverbHundredths,
          )
        : null,
    reverb: settings.reverbPresent
        ? ProjectTimelineReverb(
            decayMilliseconds: settings.reverbDecayMilliseconds,
            mixHundredths: settings.reverbMixHundredths,
            sizeHundredths: settings.reverbSizeHundredths,
            dampingHundredths: settings.reverbDampingHundredths,
          )
        : null,
    chorus: settings.chorusPresent
        ? ProjectTimelineChorus(
            rateMillihertz: settings.chorusRateMillihertz,
            depthHundredthsMs: settings.chorusDepthHundredthsMs,
            mixHundredths: settings.chorusMixHundredths,
            voices: settings.chorusVoices,
          )
        : null,
    pitch: settings.pitchPresent
        ? ProjectTimelinePitch(
            semitonesHundredths: settings.pitchSemitonesHundredths,
            mixHundredths: settings.pitchMixHundredths,
            preserveFormants: settings.pitchPreserveFormants,
          )
        : null,
  );

  static ProjectTimelineTransition _projectTransition(int value) =>
      switch (value) {
        1 => ProjectTimelineTransition.crossDissolve,
        2 => ProjectTimelineTransition.fadeThroughBlack,
        3 => ProjectTimelineTransition.wipe,
        4 => ProjectTimelineTransition.fadeThroughWhite,
        5 => ProjectTimelineTransition.wipeDiagonal,
        6 => ProjectTimelineTransition.irisCircle,
        7 => ProjectTimelineTransition.barnDoor,
        8 => ProjectTimelineTransition.wipeRadial,
        9 => ProjectTimelineTransition.pushLeft,
        10 => ProjectTimelineTransition.glitch,
        11 => ProjectTimelineTransition.whipPan,
        12 => ProjectTimelineTransition.lightLeak,
        13 => ProjectTimelineTransition.filmBurn,
        14 => ProjectTimelineTransition.morph,
        _ => ProjectTimelineTransition.none,
      };

  static ProjectTimelineTransitionEasing _projectTransitionEasing(int code) =>
      switch (code) {
        1 => ProjectTimelineTransitionEasing.accelerating,
        2 => ProjectTimelineTransitionEasing.settling,
        3 => ProjectTimelineTransitionEasing.deliberate,
        _ => ProjectTimelineTransitionEasing.steady,
      };

  static int _rustTransition(ProjectTimelineTransition value) =>
      switch (value) {
        ProjectTimelineTransition.none => 0,
        ProjectTimelineTransition.crossDissolve => 1,
        ProjectTimelineTransition.fadeThroughBlack => 2,
        ProjectTimelineTransition.wipe => 3,
        ProjectTimelineTransition.fadeThroughWhite => 4,
        ProjectTimelineTransition.wipeDiagonal => 5,
        ProjectTimelineTransition.irisCircle => 6,
        ProjectTimelineTransition.barnDoor => 7,
        ProjectTimelineTransition.wipeRadial => 8,
        ProjectTimelineTransition.pushLeft => 9,
        ProjectTimelineTransition.glitch => 10,
        ProjectTimelineTransition.whipPan => 11,
        ProjectTimelineTransition.lightLeak => 12,
        ProjectTimelineTransition.filmBurn => 13,
        ProjectTimelineTransition.morph => 14,
      };

  /// One clip as the app's model, from the bridge's view.
  ///
  /// A shared function rather than two copies, because the inside of a sequence and the
  /// root timeline draw the same clips: a drill-in that converted them differently would
  /// show a compound clip's sequence id, or a reversed clip's arrow, only on one level.
  static ProjectTimelineClip _projectClip(rust.ProjectTimelineClipView clip) =>
      ProjectTimelineClip(
        clipId: clip.clipId,
        playbackRate: _projectRationalRate(clip.playbackRate),
        contentKind: switch (clip.contentKind) {
          rust.TimelineClipContentKindView.media =>
            ProjectTimelineClipContentKind.media,
          rust.TimelineClipContentKindView.text =>
            ProjectTimelineClipContentKind.text,
          rust.TimelineClipContentKindView.caption =>
            ProjectTimelineClipContentKind.caption,
          rust.TimelineClipContentKindView.compound =>
            ProjectTimelineClipContentKind.compound,
        },
        sequenceId: clip.sequenceId,
        sequenceName: clip.sequenceName,
        mediaId: clip.mediaId,
        mediaName: clip.mediaName,
        text: clip.text,
        formatting: clip.formatting == null
            ? null
            : _projectTextFormatting(clip.formatting!),
        reversed: clip.reversed,
        hasAudio: clip.hasAudio,
        animated: clip.animated,
        link: clip.link,
        frozen: clip.frozen,
        timelineStart: _projectRationalTime(clip.timelineStart),
        timelineDuration: _projectRationalTime(clip.timelineDuration),
        sourceStart: clip.sourceStart == null
            ? null
            : _projectRationalTime(clip.sourceStart!),
      );

  /// One track's state as the app's model, shared by the root and a sequence.
  static ProjectTimelineTrackState _projectTrackState(
    rust.ProjectTimelineTrackStateView state,
  ) => ProjectTimelineTrackState(
    locked: state.locked,
    visible: state.visible,
    muted: state.muted,
    solo: state.solo,
    gainMillidecibels: state.gainMillidecibels,
    panBasisPoints: state.panBasisPoints,
    effects: [
      for (final effect in state.effects)
        ProjectTrackEffect(
          id: effect.id,
          amountMilli: effect.amountMilli,
          radiusMilli: effect.radiusMilli,
          levels: effect.levels,
          bypassed: effect.bypassed,
        ),
    ],
  );

  static ProjectTimelineTrackKind _projectTimelineKind(
    rust.TimelineTrackKindView kind,
  ) => switch (kind) {
    rust.TimelineTrackKindView.video => ProjectTimelineTrackKind.video,
    rust.TimelineTrackKindView.audio => ProjectTimelineTrackKind.audio,
    rust.TimelineTrackKindView.text => ProjectTimelineTrackKind.text,
    rust.TimelineTrackKindView.caption => ProjectTimelineTrackKind.caption,
  };

  static rust.TimelineTrackKindView _rustTimelineKind(
    ProjectTimelineTrackKind kind,
  ) => switch (kind) {
    ProjectTimelineTrackKind.video => rust.TimelineTrackKindView.video,
    ProjectTimelineTrackKind.audio => rust.TimelineTrackKindView.audio,
    ProjectTimelineTrackKind.text => rust.TimelineTrackKindView.text,
    ProjectTimelineTrackKind.caption => rust.TimelineTrackKindView.caption,
  };
}

class _RustProjectSession
    implements
        ProjectSessionHandle,
        ProjectPresetHandle,
        ProjectTransitionHandle,
        ProjectLutHandle {
  const _RustProjectSession(this.host);

  final rust.ProjectHostHandle host;

  @override
  Future<List<String>> listLuts() async {
    final listing = await host.listLuts();
    return listing.map((lut) => lut.name).toList(growable: false);
  }

  @override
  Future<ProjectLutImport> importLut({
    required String path,
    String name = '',
  }) async {
    final imported = await host.importLut(path: path, name: name);
    return ProjectLutImport(
      ok: imported.ok,
      code: imported.code,
      message: imported.message,
      name: imported.name,
      size: imported.size,
      is3d: imported.is3D,
    );
  }

  @override
  Future<bool> removeLut(String name) => host.removeLut(name: name);

  @override
  Future<ProjectActionResult> addShader(
    ProjectSessionHandle session,
    ProjectReadModel current, {
    required String name,
    required String source,
  }) async => RustProjectGateway._action(
    await host.addShader(name: name, source: source),
  );

  @override
  Future<ProjectActionResult> updateShader(
    ProjectSessionHandle session,
    ProjectReadModel current, {
    required String shaderId,
    required String name,
    required String source,
  }) async => RustProjectGateway._action(
    await host.updateShader(shaderId: shaderId, name: name, source: source),
  );

  @override
  Future<ProjectActionResult> removeShader(
    ProjectSessionHandle session,
    ProjectReadModel current, {
    required String shaderId,
  }) async =>
      RustProjectGateway._action(await host.removeShader(shaderId: shaderId));

  @override
  Future<List<ProjectShaderSummary>> listShaders() async {
    final listing = await RustProjectGateway._converted(
      () => host.projectShaders(),
    );
    return listing.items
        .map(
          (shader) => ProjectShaderSummary(
            id: shader.id,
            name: shader.name,
            source: shader.source,
          ),
        )
        .toList(growable: false);
  }

  @override
  Future<ProjectPresetSave> savePreset({
    required String trackId,
    required String clipId,
    required String name,
    ProjectPresetLicence licence = const ProjectPresetLicence(),
  }) async {
    final result = await rust.saveEffectPreset(
      handle: host,
      trackId: trackId,
      clipId: clipId,
      name: name,
      terms: rust.PresetTermsInput(
        licence: licence.licence,
        author: licence.author,
        origin: licence.origin,
        source: licence.source,
      ),
    );
    return ProjectPresetSave(
      ok: result.ok,
      code: result.code,
      message: result.message,
    );
  }

  @override
  Future<List<ProjectTransitionPreset>> listTransitionPresets() async {
    final presets = await rust.listTransitionPresets();
    return presets
        .map(
          (preset) => ProjectTransitionPreset(
            name: preset.name,
            slug: preset.slug,
            kind: preset.kind,
            kindLabel: preset.kindLabel,
            duration: ProjectRationalTime(
              BigInt.from(preset.durationNumerator),
              preset.durationDenominator,
            ),
            summary: preset.summary,
            easing: RustProjectGateway._projectTransitionEasing(preset.easing),
            side: ProjectTransitionSide.fromWireName(preset.side),
            licence: preset.licence,
            needsCredit: preset.needsCredit,
            commercialUse: preset.commercialUse,
            author: preset.author,
            origin: preset.origin,
            source: preset.source,
            attribution: preset.attribution,
          ),
        )
        .toList(growable: false);
  }

  @override
  Future<ProjectTransitionSave> saveTransitionPreset({
    required String trackId,
    required String clipId,
    required String name,
    required bool outgoing,
    ProjectPresetLicence licence = const ProjectPresetLicence(),
  }) async {
    final result = await rust.saveTransitionPreset(
      handle: host,
      trackId: trackId,
      clipId: clipId,
      name: name,
      outgoing: outgoing,
      terms: rust.PresetTermsInput(
        licence: licence.licence,
        author: licence.author,
        origin: licence.origin,
        source: licence.source,
      ),
    );
    return ProjectTransitionSave(
      ok: result.ok,
      code: result.code,
      message: result.message,
    );
  }

  @override
  Future<bool> deleteTransitionPreset(String name) =>
      rust.deleteTransitionPreset(name: name);
}

/// The bridge's spelling of a delivery target.
extension ProjectLoudnessTargetWire on ProjectLoudnessTarget {
  rust.LoudnessTargetView toWire() => switch (this) {
    ProjectLoudnessTarget.broadcast => rust.LoudnessTargetView.broadcast,
    ProjectLoudnessTarget.streaming => rust.LoudnessTargetView.streaming,
  };
}
