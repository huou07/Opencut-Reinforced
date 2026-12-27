import 'dart:async';
import 'dart:math' as math;

import 'package:flutter/foundation.dart';
import 'package:flutter/material.dart';
import 'package:flutter/scheduler.dart';
import 'package:flutter/services.dart';
import 'package:or_viewer_texture/or_viewer_texture.dart';

import '../design/or_colors.dart';
import '../design/or_spacing.dart';
import '../design/or_typography.dart';
import '../support/byte_size.dart';
import '../support/editable_focus.dart';
import '../support/web_low_data.dart';
import '../support/web_audio_quality.dart';
import '../support/web_preview_cache.dart';
import '../support/web_preview_quality.dart';
import '../support/web_preview_ring_buffer.dart';
import '../support/web_visibility.dart';
import '../widgets/preview_still_image.dart';
import '../project/project_error_message.dart';
import '../project/project_gateway.dart';
import 'editor_frame_rate.dart';
import 'editor_labels.dart';
import 'editor_panel_header.dart';
import 'editor_rational_time.dart';
import 'preview_audio_guard.dart';
import 'preview_audio_sink.dart';
import 'viewer_caption_overlay.dart';
import 'viewer_corner_pin_overlay.dart';
import 'viewer_mask_overlay.dart';
import 'viewer_transform_overlay.dart';

/// The viewer's presentation zoom. Only `fit` changes the box the preview is
/// laid out in; the other levels scale the picture inside that box, so zoom is
/// view state and never touches the project or a revision.
enum ViewerZoomLevel { fit, x25, x50, x100, x200 }

extension ViewerZoomLevelInfo on ViewerZoomLevel {
  String get label => switch (this) {
    ViewerZoomLevel.fit => 'Fit',
    ViewerZoomLevel.x25 => '25%',
    ViewerZoomLevel.x50 => '50%',
    ViewerZoomLevel.x100 => '100%',
    ViewerZoomLevel.x200 => '200%',
  };

  /// One source pixel per logical pixel as a ratio; `fit` has none.
  double? get sourceRatio => switch (this) {
    ViewerZoomLevel.fit => null,
    ViewerZoomLevel.x25 => 0.25,
    ViewerZoomLevel.x50 => 0.5,
    ViewerZoomLevel.x100 => 1,
    ViewerZoomLevel.x200 => 2,
  };
}

double viewerZoomScale(
  ViewerZoomLevel zoom,
  double sourceWidth,
  double fittedWidth,
) {
  final ratio = zoom.sourceRatio;
  if (ratio == null || sourceWidth <= 0 || fittedWidth <= 0) return 1;
  final fitScale = fittedWidth / sourceWidth;
  return (ratio / fitScale).clamp(0.05, 8);
}

class EditorViewerPanel extends StatefulWidget {
  const EditorViewerPanel({
    super.key,
    required this.compact,
    required this.gateway,
    required this.session,
    required this.project,
    required this.previewSeekPosition,
    required this.onPreviewSeekConsumed,
    required this.onStateChanged,
    this.onPlayheadChanged,
    this.hasTimelineContent = false,
    this.selectedVisualSettings,
    this.onCommitTransform,
    this.selectedTextClip,
    this.onEditText,
    this.onProjectChanged,
    this.showGuides = false,
    this.onShowGuidesChanged,
    this.maskEditing = false,
    this.onMaskEditingChanged,
    this.pinEditing = false,
    this.onPinEditingChanged,
    this.onTransformInteractionChanged,
  });

  final bool compact;
  final ProjectGateway? gateway;
  final ProjectSessionHandle? session;
  final ProjectReadModel? project;

  /// Whether any clip exists. An empty viewer placeholder says what to do
  /// instead of naming an internal state.
  final bool hasTimelineContent;

  /// The selected clip's transform, or null when the selection is not a clip
  /// the viewer can manipulate. A non-null value puts handles on the stage.
  final ProjectTimelineVisualSettings? selectedVisualSettings;
  final ValueChanged<ProjectTimelineVisualSettings>? onCommitTransform;

  /// The selected title or caption, if the selection is one. A text selection
  /// shows its text block handles instead of the full-frame transform box.
  final ProjectTimelineClip? selectedTextClip;

  /// Opens the text editor for the selected title or caption on a double click.
  final VoidCallback? onEditText;

  /// Reports a project setting this panel changed (canvas, frame rate) so the
  /// shell adopts the new revision and later edits do not conflict.
  final ValueChanged<ProjectReadModel>? onProjectChanged;
  final ProjectRationalTime? previewSeekPosition;
  final VoidCallback? onPreviewSeekConsumed;
  final ValueChanged<ProjectPreviewState> onStateChanged;

  /// Fires on every playback state (including Web ticks that are throttled for
  /// the full editor tree) so the timeline playhead can follow smoothly.
  final ValueChanged<ProjectRationalTime?>? onPlayheadChanged;

  /// Title/action safe areas, thirds and the centre over the frame. A preview
  /// overlay only: the guides are drawn by Flutter and never reach the export.
  final bool showGuides;
  final ValueChanged<bool>? onShowGuidesChanged;

  /// Whether the viewer is placing the mask instead of the picture.
  ///
  /// A mask drag and a transform drag both want the interior of the box, so the
  /// viewer shows one set of handles at a time. The mode is a tool, not a
  /// preference: it is cleared when the selection changes, because a viewer
  /// that reopened in mask mode would refuse to move the clip and say nothing.
  final bool maskEditing;
  final ValueChanged<bool>? onMaskEditingChanged;

  /// Whether the viewer is placing the four corners instead of the picture.
  ///
  /// A third mode rather than a sub-mode of the mask: the mask has one shape and
  /// the pin has four independent corners, and a person placing a pin is not
  /// editing a matte. Cleared with the selection for the same reason the mask is
  /// — a tool that outlived its subject would swallow the next drag.
  final bool pinEditing;
  final ValueChanged<bool>? onPinEditingChanged;

  /// Reports canvas transform/mask/pin drag activity so playback follow can
  /// yield while the picture is being edited.
  final ValueChanged<bool>? onTransformInteractionChanged;

  @override
  State<EditorViewerPanel> createState() => EditorViewerPanelState();
}

/// The transport commands the editor's key layer dispatches through.
///
/// Implemented by the viewer panel, which owns the preview state, so a key and
/// the transport buttons call the same code.
mixin _EditorViewerCommands {
  void togglePlayPause();

  void stepFrame(bool backwards);

  void seekBy(double seconds);

  /// Moves the playhead to an exact time chosen by a timeline scrub gesture.
  ///
  /// Distinct from [seekBy] because a drag emits dozens of targets per second:
  /// the viewer coalesces them instead of queueing one preview render each.
  void scrubTo(ProjectRationalTime position);
}

class EditorViewerPanelState extends State<EditorViewerPanel>
    with
        _EditorViewerCommands,
        WidgetsBindingObserver,
        TickerProviderStateMixin {
  static const _rateChoices = editorSequenceRateChoices;

  ProjectPreviewState? _preview;

  /// Latest state for the browser still loop; the editor UI may apply it less
  /// often so a remote frame does not repaint the entire timeline every tick.
  ProjectPreviewState? _playbackState;
  DateTime? _lastUiStateAt;

  ProjectSequenceCanvas? _canvas;
  double _speed = 1;
  ViewerZoomLevel _zoom = ViewerZoomLevel.fit;
  bool _speedInFlight = false;
  final ValueNotifier<ProjectPreviewState?> _previewNotifier = ValueNotifier(
    null,
  );
  final ValueNotifier<double> _speedNotifier = ValueNotifier(1);
  final ValueNotifier<ViewerZoomLevel> _zoomNotifier = ValueNotifier(
    ViewerZoomLevel.fit,
  );
  final ValueNotifier<ProjectSequenceCanvas?> _canvasNotifier = ValueNotifier(
    null,
  );
  final ValueNotifier<PreviewStillFrame?> _stillNotifier = ValueNotifier(null);
  final ValueNotifier<ProjectRationalTime?> _playheadNotifier = ValueNotifier(
    null,
  );
  ProjectRationalTime? _scrubPosition;

  /// Newest scrub target that has not been sent to the preview yet.
  ProjectRationalTime? _pendingScrubTarget;
  bool _scrubSeekInFlight = false;
  String? _error;
  Timer? _timer;
  int? _textureId;

  /// Plays the programme sound beside the picture where the host does not
  /// (a browser page). A desktop build gets a no-op sink.
  final PreviewAudioSink _previewAudio = createPreviewAudioSink();

  /// The last still this panel drew, and the position it belongs to.
  ///
  /// A browser cannot read the window's texture, so the surface's own frame route is
  /// how it draws at all. Kept with its key so a repaint at the same playhead does not
  /// ask the host for the same picture twice.
  Uint8List? _still;
  String? _stillFor;
  bool _stillLoading = false;
  int _stillRun = 0;
  double? _viewerWidth;

  /// The one pending retry of a still the host was not ready to draw.
  ///
  /// Held so `dispose` can cancel it: a widget test that tears the panel down
  /// inside the retry window otherwise ends with a pending timer, which is an
  /// exception in every lane that opens and closes the editor.
  Timer? _stillRetry;

  int _epoch = 0;
  bool _busy = false;
  int _tickInFlight = 0;
  bool _revisionRefreshInFlight = false;
  bool _pendingRevisionRefresh = false;
  bool _applicationResumed = true;
  bool _lifecyclePauseAttempted = false;

  // Web playback jitter ring and latest-wins scrub mailbox.
  PreviewRingBuffer _playRing = PreviewRingBuffer(capacity: 5);
  final PreviewMailbox _scrubMailbox = PreviewMailbox();
  Timer? _paceTimer;
  PreviewImageHandle? _displayedPlaybackImage;
  final PreviewPlaybackClockGuard _playbackClockGuard =
      PreviewPlaybackClockGuard();
  final PreviewPlaybackBufferGuard _bufferGuard = PreviewPlaybackBufferGuard();
  bool _videoBuffering = false;
  double _lastDisplayedTimestamp = -double.infinity;
  double? _lastPublishedPlayheadSeconds;
  String? _lastRemotePreset;
  double _playbackAnchorSeconds = 0;
  DateTime _playbackAnchorAt = DateTime.now();
  late final Ticker _playheadTicker;
  late final void Function() _visibilityDisposer;

  bool get _connected => widget.gateway != null && widget.session != null;

  @override
  void initState() {
    super.initState();
    WidgetsBinding.instance.addObserver(this);
    _playRing = PreviewRingBuffer(capacity: webLowDataMode().enabled ? 4 : 5);
    _playheadTicker = createTicker(_onPlayheadTick);
    _lastRemotePreset = webPreviewQuality().preset.wireName;
    _visibilityDisposer = addWebVisibilityListener((visible) {
      if (!visible) _clearPlaybackPipeline();
    });
    if (kIsWeb) {
      webPreviewQuality().addListener(_onRemotePreviewOptionChanged);
      webAudioQuality().addListener(_onRemotePreviewOptionChanged);
    }
    _configurePreviewAudio();
    unawaited(_initialize());
  }

  void _onRemotePreviewOptionChanged() {
    if (!mounted) return;
    final preset = webPreviewQuality().preset.wireName;
    final presetChanged = preset != _lastRemotePreset;
    _lastRemotePreset = preset;
    if (presetChanged || kIsWeb) {
      _clearPlaybackPipeline();
      if (presetChanged) {
        final gateway = widget.gateway;
        if (gateway is ProjectPreviewCacheGateway) {
          (gateway as ProjectPreviewCacheGateway).invalidatePreviewCache();
        }
        if (kIsWeb && (_playbackState?.playing ?? false)) {
          unawaited(_refreshStill(_epoch));
        }
      }
    }
  }

  void _configurePreviewAudio() {
    final gateway = widget.gateway;
    final project = widget.project;
    if (project == null ||
        gateway == null ||
        gateway is! ProjectPreviewAudioGateway) {
      return;
    }
    final audioGateway = gateway as ProjectPreviewAudioGateway;
    final projectKey = project.projectInstanceId.isNotEmpty
        ? project.projectInstanceId
        : project.projectId;
    _previewAudio.configure(
      PreviewAudioConfig(
        projectKey: projectKey,
        revision: project.revision.toInt(),
        loadWindow: (request) => audioGateway.previewAudioWindow(request),
        storeDecodedBuffer: audioGateway.storePreviewAudioDecodedBuffer,
      ),
    );
  }

  @override
  void didChangeAppLifecycleState(AppLifecycleState state) {
    if (state == AppLifecycleState.resumed) {
      final wasAway = !_applicationResumed;
      _applicationResumed = true;
      _lifecyclePauseAttempted = false;
      if (wasAway && mounted && _connected && _preview != null) {
        // Returning to the desktop window must replace any Web-sized frame the
        // shared mailbox may be holding with a fresh full-resolution picture.
        if (_preview!.playing) {
          _startTimer(_epoch);
        } else {
          unawaited(_refreshAfterRevision());
        }
      }
      return;
    }
    if (_applicationResumed) _lifecyclePauseAttempted = false;
    _applicationResumed = false;
    _timer?.cancel();
    _timer = null;
    _clearPlaybackPipeline();
    final gateway = widget.gateway;
    if (gateway is ProjectPreviewCacheGateway) {
      (gateway as ProjectPreviewCacheGateway).clearPreviewDecodedCache();
    }
    unawaited(_pauseWhileInactive());
  }

  @override
  void didUpdateWidget(covariant EditorViewerPanel oldWidget) {
    super.didUpdateWidget(oldWidget);
    final oldProject = oldWidget.project;
    final project = widget.project;
    final previewInputChanged =
        oldWidget.previewSeekPosition != widget.previewSeekPosition &&
        widget.previewSeekPosition != null;
    final identityChanged =
        oldWidget.gateway != widget.gateway ||
        oldWidget.session != widget.session ||
        oldProject?.projectId != project?.projectId ||
        oldProject?.projectInstanceId != project?.projectInstanceId;
    if (identityChanged || project == null) {
      _configurePreviewAudio();
      unawaited(_initialize());
      return;
    }
    // A project revision change is the common case: one clip was edited, so the
    // same texture must show the same playhead against the new state. Tearing
    // the viewer down here blanked the stage, re-bound the platform texture and
    // made two IPC round trips for every edit. Keep the picture and the texture
    // and ask for the replacement frame in one call.
    if (previewInputChanged) {
      unawaited(_seekToRequestedPosition());
      return;
    }
    if (oldProject?.revision != project.revision) {
      _configurePreviewAudio();
      unawaited(_refreshAfterRevision());
    }
  }

  /// Re-renders the current playhead for a new project revision without a
  /// teardown. A newer revision that arrives while a refresh is in flight is
  /// coalesced into one follow-up call on the latest state.
  Future<void> _refreshAfterRevision() async {
    final gateway = widget.gateway;
    final session = widget.session;
    final project = widget.project;
    if (gateway == null || session == null || project == null) return;
    if (_revisionRefreshInFlight) {
      _pendingRevisionRefresh = true;
      return;
    }
    _revisionRefreshInFlight = true;
    final epoch = _epoch;
    _clearPlaybackPipeline();
    try {
      do {
        _pendingRevisionRefresh = false;
        final position =
            _scrubPosition ??
            _preview?.position ??
            ProjectRationalTime(BigInt.zero, 1);
        final wasPlaying = _preview?.playing ?? false;
        final state = await gateway.previewSeek(session, position);
        if (!_isCurrent(epoch)) return;
        _acceptState(state, epoch, acceptRewind: true);
        if (wasPlaying && mounted && !state.playing) {
          final resumed = await gateway.previewPlay(session);
          if (_isCurrent(epoch)) {
            _acceptState(resumed, epoch, acceptRewind: true);
          }
        }
      } while (_pendingRevisionRefresh);
    } catch (error) {
      if (_isCurrent(epoch)) setState(() => _error = _errorMessage(error));
    } finally {
      _revisionRefreshInFlight = false;
    }
  }

  /// Consumes an explicit seek request from the editor without rebinding the
  /// texture. The full initialise path is still used before the first frame.
  Future<void> _seekToRequestedPosition() async {
    final gateway = widget.gateway;
    final session = widget.session;
    final target = widget.previewSeekPosition;
    if (gateway == null || session == null || target == null) return;
    if (_preview == null || _textureId == null) {
      await _initialize();
      return;
    }
    final epoch = _epoch;
    _clearPlaybackPipeline();
    final requestId = _scrubMailbox.begin();
    try {
      final combined =
          _textureId == null && gateway is ProjectPreviewSeekFrameGateway
          ? await (gateway as ProjectPreviewSeekFrameGateway).previewSeekFrame(
              session,
              target,
            )
          : null;
      final state =
          combined?.state ?? await gateway.previewSeek(session, target);
      if (!_isCurrent(epoch) || !_scrubMailbox.isLatest(requestId)) return;
      _acceptState(
        state,
        epoch,
        acceptRewind: true,
        suppliedStill: combined?.bytes,
      );
      widget.onPreviewSeekConsumed?.call();
    } catch (error) {
      if (_isCurrent(epoch)) setState(() => _error = _errorMessage(error));
    }
  }

  @override
  void dispose() {
    _stillRun++;
    if (kIsWeb) {
      webPreviewQuality().removeListener(_onRemotePreviewOptionChanged);
      webAudioQuality().removeListener(_onRemotePreviewOptionChanged);
    }
    _visibilityDisposer();
    _playheadTicker.dispose();
    _clearPlaybackPipeline(keepStill: false);
    _paceTimer?.cancel();
    _paceTimer = null;
    _stillRetry?.cancel();
    _previewAudio.dispose();
    _previewNotifier.dispose();
    _playheadNotifier.dispose();
    _stillNotifier.dispose();
    _speedNotifier.dispose();
    _zoomNotifier.dispose();
    _canvasNotifier.dispose();
    _epoch++;
    WidgetsBinding.instance.removeObserver(this);
    _timer?.cancel();
    super.dispose();
  }

  Future<void> _initialize() async {
    final epoch = ++_epoch;
    _timer?.cancel();
    _timer = null;
    _stillRetry?.cancel();
    _stillRun++;
    _stillLoading = false;
    _tickInFlight = 0;
    _clearPlaybackPipeline(keepStill: false);
    if (!mounted) return;
    setState(() {
      _preview = null;
      _playbackState = null;
      _lastUiStateAt = null;
      _scrubPosition = null;
      _textureId = null;
      _still = null;
      _stillFor = null;
      _stillNotifier.value = null;
      _error = null;
      _canvas = null;
      _canvasNotifier.value = null;
      _speed = 1;
      _speedNotifier.value = 1;
      _busy = _connected;
    });
    final gateway = widget.gateway;
    final session = widget.session;
    if (gateway == null || session == null) {
      if (mounted) setState(() => _busy = false);
      return;
    }

    try {
      final textureIdFuture = OrViewerTexture.textureId();
      final state = await gateway.previewState(session);
      final settings = await gateway.timelineSequenceSettings(session);
      if (!_isCurrent(epoch)) return;
      setState(() => _canvas = settings.sequenceCanvas);
      final requestedPosition = widget.previewSeekPosition;
      // Seek before asking for a still: accepting the read-only state first
      // started a frame request while the seek was still in flight, which the
      // host could refuse with 409 WEB_PREVIEW_NOT_READY.
      final rendered = await gateway.previewSeek(
        session,
        requestedPosition ?? state.position,
      );
      _acceptState(rendered, epoch);
      if (requestedPosition != null) widget.onPreviewSeekConsumed?.call();
      if (_isCurrent(epoch)) setState(() => _busy = false);
      final textureId = await textureIdFuture;
      if (!_isCurrent(epoch)) return;
      setState(() => _textureId = textureId);
      if (textureId == null) unawaited(_refreshStill(epoch));
      final preview = _preview;
      if (textureId != null &&
          preview != null &&
          preview.frameSequence > BigInt.zero) {
        WidgetsBinding.instance.addPostFrameCallback((_) {
          if (_isCurrent(epoch) && _textureId == textureId) {
            unawaited(OrViewerTexture.frameAvailable());
          }
        });
      }
    } catch (error) {
      if (_isCurrent(epoch)) {
        setState(() {
          _busy = false;
          _error = _errorMessage(error);
        });
      }
    }
  }

  bool _isCurrent(int epoch) => mounted && epoch == _epoch;

  void _acceptState(
    ProjectPreviewState state,
    int epoch, {
    bool acceptRewind = false,
    Uint8List? suppliedStill,
  }) {
    if (!_isCurrent(epoch)) return;
    if (acceptRewind ? _isStaleGeneration(state) : _isOlder(state)) return;
    final previous = _preview;
    if (previous != null && _samePreviewState(previous, state)) return;
    final wasPlaying = previous?.playing ?? false;
    _playbackState = state;
    if (!state.playing) {
      _videoBuffering = false;
      _previewAudio.setBuffering(false);
    } else if (!wasPlaying) {
      _startPlaybackDisplayWindow();
    }
    _syncPlaybackAnchor(state, restart: state.playing && !wasPlaying);
    setState(() {
      _preview = state;
      _scrubPosition = null;
      _error = previewErrorMessage(state.errorCode, state.errorMessage);
    });
    _previewNotifier.value = state;
    _publishPlayhead(state.position);
    if (!state.playing) {
      _clearPlaybackPipeline();
    }
    _previewAudio.sync(
      playing: state.playing,
      positionSeconds: state.position.secondsForDisplay,
      contentEndSeconds: state.contentEnd?.secondsForDisplay ?? double.infinity,
    );
    if (kIsWeb) {
      if (state.playing) {
        _startPlayheadTicker();
      } else {
        _stopPlayheadTicker();
      }
    }
    if (kIsWeb && state.playing && _textureId == null && !_videoBuffering) {
      _ensurePaceTimer();
    }
    widget.onStateChanged(state);
    if (_textureId != null &&
        (previous == null ||
            state.generation != previous.generation ||
            state.frameSequence > previous.frameSequence)) {
      unawaited(OrViewerTexture.frameAvailable());
    } else if (_textureId == null) {
      if (suppliedStill != null) {
        final key = _stillKey(state);
        _stillRetry?.cancel();
        _still = suppliedStill;
        _stillFor = key;
        _stillNotifier.value = PreviewStillFrame(
          bytes: suppliedStill,
          key: key,
        );
      } else if (!(kIsWeb && state.playing)) {
        // Web playback fetches its frame from the stream snapshot the tick
        // loop already holds; asking for the bare frame route here raced the
        // play verb and got 409 WEB_PREVIEW_NOT_READY.
        unawaited(_refreshStill(epoch));
      }
    }
    if (state.playing) {
      _startTimer(epoch);
    } else {
      _timer?.cancel();
      _timer = null;
    }
  }

  /// Asks the host for one still, unless a texture is how this host draws.
  ///
  /// Every failure is silent on purpose: this is the fallback path of the fallback
  /// path, and the placeholder below the preview already names the state the viewer is
  /// in. Reporting a second sentence here would put an error over a project whose
  /// picture is merely unavailable.
  Future<void> _refreshStill(int epoch) async {
    if (!_isCurrent(epoch) || _textureId != null || _stillLoading) return;
    final run = ++_stillRun;
    _stillLoading = true;
    var failed = false;
    try {
      var loops = 0;
      while (_isCurrent(epoch) &&
          run == _stillRun &&
          _textureId == null &&
          loops++ < 8) {
        final gateway = widget.gateway;
        final session = widget.session;
        final preview = _playbackState ?? _preview;
        if (gateway == null || session == null || preview == null) break;
        final initialKey = _stillKey(preview);
        if (initialKey == _stillFor) break;
        final Uint8List bytes;
        ProjectPreviewState frameState = preview;
        PreviewImageHandle? frameImage;
        try {
          if (gateway is ProjectPreviewFrameGateway) {
            final payload = await (gateway as ProjectPreviewFrameGateway)
                .previewFrameWithState(
                  session,
                  preview.position,
                  maxWidth: _stillMaxWidth(preview),
                  cache: !preview.playing,
                );
            bytes = payload.bytes;
            frameState = payload.state;
            frameImage = payload.image;
          } else {
            bytes = await gateway.previewFramePng(
              session,
              preview.position,
              maxWidth: _stillMaxWidth(preview),
              cache: !preview.playing,
            );
          }
        } catch (_) {
          failed = true;
          if (_isCurrent(epoch) &&
              _textureId == null &&
              _stillFor != initialKey) {
            _scheduleStillRetry(epoch);
          }
          break;
        }
        if (!_isCurrent(epoch) || run != _stillRun || _textureId != null) {
          frameImage?.release();
          return;
        }
        final latestAfter = _playbackState ?? _preview;
        if (latestAfter == null ||
            latestAfter.playing != frameState.playing ||
            latestAfter.generation != frameState.generation ||
            (!frameState.playing &&
                _stillKey(latestAfter) != _stillKey(preview))) {
          // The seek/pause/playback state moved on while this request was in
          // flight; drawing it now would show a frame from another scene.
          frameImage?.release();
          continue;
        }
        final key = frameState.playing
            ? _stillKey(frameState)
            : _stillKey(preview);
        _stillRetry?.cancel();
        if (kIsWeb && frameState.playing && _textureId == null) {
          _still = bytes;
          _stillFor = key;
          unawaited(
            _enqueuePlaybackFrame(
              epoch,
              frameState,
              bytes,
              key,
              image: frameImage,
            ),
          );
          frameImage = null;
          break;
        }
        frameImage?.release();
        if (identical(bytes, _still)) {
          // A throttled request answered with the frame already on screen.
          // Record the key without scheduling another canvas repaint.
          _stillFor = key;
        } else {
          _still = bytes;
          _stillFor = key;
          _stillNotifier.value = PreviewStillFrame(bytes: bytes, key: key);
        }
        final latest = _playbackState ?? _preview;
        if (latest == null) break;
        final latestKey = _stillKey(latest);
        if (latestKey == key) break;
      }
    } finally {
      if (run == _stillRun) {
        _stillLoading = false;
        if (!failed && _isCurrent(epoch) && _textureId == null) {
          final latest = _playbackState ?? _preview;
          if (latest != null && _stillKey(latest) != _stillFor) {
            unawaited(_refreshStill(epoch));
          }
        }
      }
    }
  }

  void _scheduleStillRetry(int epoch) {
    _stillRetry?.cancel();
    _stillRetry = Timer(const Duration(milliseconds: 250), () {
      if (!_isCurrent(epoch) || _textureId != null) return;
      unawaited(_refreshStill(epoch));
    });
  }

  int _stillMaxWidth(ProjectPreviewState preview) {
    final sourceWidth = preview.width > 0 ? preview.width : 1280;
    final viewport = _viewerWidth;
    if (viewport == null || viewport <= 0) {
      return sourceWidth.clamp(320, 1280);
    }
    final ratio = MediaQuery.maybeDevicePixelRatioOf(context) ?? 1.0;
    final physical = (viewport * ratio).ceil();
    return physical.clamp(320, math.min(sourceWidth, 1280));
  }

  /// While playing, a frame is named by the host's published sequence: the
  /// request route returns the latest picture and ignores the requested clock
  /// time. While paused, the exact playhead matters.
  String _stillKey(ProjectPreviewState preview) => preview.playing
      ? '${preview.generation}:${preview.frameSequence}'
      : '${preview.position.numerator}/${preview.position.denominator}'
            '@${preview.frameSequence}';

  String _transferStatsLabel(
    ProjectPreviewStats stats, {
    bool compact = false,
  }) {
    final shown = stats.displayedFps ?? stats.fps;
    final fps = shown >= 10
        ? shown.toStringAsFixed(0)
        : shown.toStringAsFixed(1);
    final rate = stats.kbps >= 1000
        ? '${(stats.kbps / 1000).toStringAsFixed(2)} Mbps'
        : '${stats.kbps.toStringAsFixed(0)} kbps';
    final cacheHits = stats.cacheHits;
    final cacheTotal = stats.cacheHits + stats.cacheMisses;
    if (compact) {
      final cache = cacheHits > 0 ? ' · cache $cacheHits/$cacheTotal' : '';
      return '${stats.preset} · ${stats.width}×${stats.height} · $fps fps · '
          '$rate$cache';
    }
    final cache = cacheHits > 0
        ? ' · cache $cacheHits/$cacheTotal'
              ' (-${byteSizeLabel(stats.cacheSavedBytes)})'
        : '';
    return '${stats.preset} · ${stats.width}×${stats.height} · $fps fps · '
        '$rate · ${byteSizeLabel(stats.totalBytes)}$cache';
  }

  bool _samePreviewState(ProjectPreviewState a, ProjectPreviewState b) =>
      a.generation == b.generation &&
      a.frameSequence == b.frameSequence &&
      a.playing == b.playing &&
      a.position.compareTo(b.position) == 0 &&
      a.width == b.width &&
      a.height == b.height &&
      a.carriesSound == b.carriesSound &&
      a.errorCode == b.errorCode &&
      a.errorMessage == b.errorMessage &&
      _sameTime(a.contentEnd, b.contentEnd) &&
      a.sequenceFrameRate?.numerator == b.sequenceFrameRate?.numerator &&
      a.sequenceFrameRate?.denominator == b.sequenceFrameRate?.denominator &&
      identical(a.scopes, b.scopes) &&
      identical(a.trackLevels, b.trackLevels) &&
      identical(a.busLevels, b.busLevels) &&
      identical(a.masterLevels, b.masterLevels) &&
      a.loudness == b.loudness &&
      identical(a.spectrumDb, b.spectrumDb) &&
      identical(a.spectrumEdgesHz, b.spectrumEdgesHz);

  bool _sameTime(ProjectRationalTime? a, ProjectRationalTime? b) {
    if (a == null || b == null) return a == b;
    return a.compareTo(b) == 0;
  }

  bool _isOlder(ProjectPreviewState incoming) {
    final current = _preview;
    if (current == null) return false;
    final generationOrder = incoming.generation.compareTo(current.generation);
    if (generationOrder != 0) return generationOrder < 0;
    if (incoming.frameSequence < current.frameSequence ||
        incoming.position.compareTo(current.position) < 0) {
      return true;
    }
    return !current.playing && incoming.playing;
  }

  /// A deliberate seek answers an obsolete request even when its position is
  /// earlier than the one on screen; only a stale generation may be dropped.
  bool _isStaleGeneration(ProjectPreviewState incoming) {
    final current = _preview;
    if (current == null) return false;
    return incoming.generation.compareTo(current.generation) < 0;
  }

  void _startTimer(int epoch) {
    if (!_applicationResumed) return;
    if (kIsWeb) {
      // One browser vsync clock drives the gateway tick, frame presentation
      // and the playhead. 8/16 ms Timers are quantised by expensive software
      // frames and capped 24 fps playback at ~15 fps.
      _startPlayheadTicker();
      return;
    }
    if (_timer != null) return;
    _timer = Timer.periodic(const Duration(milliseconds: 16), (_) {
      if (!_isCurrent(epoch) || _tickInFlight >= 2 || _busy) return;
      unawaited(_tick(epoch));
    });
  }

  Future<void> _tick(int epoch) async {
    final gateway = widget.gateway;
    final session = widget.session;
    if (gateway == null || session == null || _tickInFlight >= 4) return;
    _tickInFlight += 1;
    try {
      final state = await gateway.previewTick(session);
      if (!_isCurrent(epoch)) return;
      if (_isStaleGeneration(state)) return;
      if (_preview?.playing == false && state.playing) return;
      final previous = _playbackState;
      _playbackState = state;
      final startedPlaying = previous?.playing != true && state.playing;
      if (startedPlaying) _startPlaybackDisplayWindow();
      _syncPlaybackAnchor(state, restart: startedPlaying);
      if (kIsWeb) {
        if (state.playing) {
          _startPlayheadTicker();
        } else {
          _stopPlayheadTicker();
        }
        _publishPlayhead(state.position);
      }
      if (kIsWeb && state.playing && _textureId == null) {
        final advanced =
            previous == null ||
            previous.generation != state.generation ||
            previous.frameSequence != state.frameSequence;
        if (advanced) unawaited(_refreshStill(epoch));
        if (!_videoBuffering) _ensurePaceTimer();
        _previewAudio.sync(
          playing: state.playing,
          positionSeconds: state.position.secondsForDisplay,
          contentEndSeconds:
              state.contentEnd?.secondsForDisplay ?? double.infinity,
        );
        final now = DateTime.now();
        final last = _lastUiStateAt;
        final needsUi =
            previous == null ||
            previous.playing != state.playing ||
            previous.generation != state.generation ||
            _preview == null ||
            last == null ||
            now.difference(last) >= remotePreviewEditorUiInterval();
        if (needsUi) {
          _lastUiStateAt = now;
          _acceptState(state, epoch);
        }
        return;
      }
      _lastUiStateAt = DateTime.now();
      _acceptState(state, epoch);
    } catch (error) {
      if (_isCurrent(epoch)) setState(() => _error = _errorMessage(error));
    } finally {
      _tickInFlight -= 1;
      if (_tickInFlight < 0) _tickInFlight = 0;
      if (!_applicationResumed) unawaited(_pauseWhileInactive());
    }
  }

  /// The transport surface a keyboard command dispatches through.
  ///
  /// Implemented by the viewer panel so the key handler calls exactly the
  /// code the transport buttons call, and nothing else.
  @override
  void togglePlayPause() {
    if (widget.gateway == null ||
        widget.session == null ||
        _busy ||
        _preview == null) {
      return;
    }
    if (_preview!.playing) {
      unawaited(_run((gateway, session) => gateway.previewPause(session)));
    } else if (_preview!.contentEnd != null) {
      _previewAudio.unlock();
      unawaited(_run((gateway, session) => gateway.previewPlay(session)));
    }
  }

  /// Step one frame. Presentation only.
  @override
  void stepFrame(bool backwards) {
    if (widget.gateway == null || widget.session == null || _busy) return;
    unawaited(
      _run(
        (gateway, session) => gateway.previewStep(
          session,
          backwards
              ? ProjectPreviewFrameStep.previous
              : ProjectPreviewFrameStep.next,
        ),
      ),
    );
  }

  /// Seek by a signed number of seconds, clamped to the loaded content.
  ///
  /// Presentation only: no project revision is involved.
  @override
  void seekBy(double seconds) {
    if (widget.gateway == null ||
        widget.session == null ||
        _busy ||
        _preview == null) {
      return;
    }
    final end = _preview!.contentEnd;
    if (end == null) return;
    final target = _preview!.position.secondsForDisplay + seconds;
    if (target.isNaN || target.isInfinite) return;
    final clamped = target.clamp(0.0, end.secondsForDisplay).toDouble();
    unawaited(
      _run(
        (gateway, session) => gateway.previewSeek(
          session,
          ProjectRationalTime(BigInt.from((clamped * 1000).round()), 1000),
        ),
      ),
    );
  }

  /// Seek to an exact scrubbed time. Presentation only, like [seekBy].
  ///
  /// A pointer drag outruns the decoder, so the newest target replaces any
  /// target still waiting instead of queueing: the renderer always works on the
  /// frame the pointer is at now, and a released drag ends on the final frame.
  @override
  void scrubTo(ProjectRationalTime position) {
    if (widget.gateway == null || widget.session == null) return;
    _pendingScrubTarget = position.numerator < BigInt.zero
        ? ProjectRationalTime(BigInt.zero, 1)
        : position;
    _scrubMailbox.reset();
    _clearPlaybackPipeline();
    if (_scrubSeekInFlight) return;
    unawaited(_drainScrubSeeks());
  }

  Future<void> _drainScrubSeeks() async {
    final gateway = widget.gateway;
    final session = widget.session;
    if (gateway == null || session == null) return;
    _scrubSeekInFlight = true;
    final epoch = _epoch;
    try {
      while (_pendingScrubTarget != null) {
        final target = _pendingScrubTarget!;
        _pendingScrubTarget = null;
        final requestId = _scrubMailbox.begin();
        final combined =
            _textureId == null && gateway is ProjectPreviewSeekFrameGateway
            ? await (gateway as ProjectPreviewSeekFrameGateway)
                  .previewSeekFrame(session, target)
            : null;
        if (!_isCurrent(epoch) || !_scrubMailbox.isLatest(requestId)) {
          continue;
        }
        if (combined != null) {
          _acceptState(combined.state, epoch, suppliedStill: combined.bytes);
          continue;
        }
        final state = await gateway.previewSeek(session, target);
        if (!_isCurrent(epoch) || !_scrubMailbox.isLatest(requestId)) {
          continue;
        }
        _acceptState(state, epoch);
      }
    } catch (error) {
      if (_isCurrent(epoch)) setState(() => _error = _errorMessage(error));
    } finally {
      _scrubSeekInFlight = false;
    }
  }

  void _syncPlaybackAnchor(ProjectPreviewState state, {bool restart = false}) {
    final seconds = state.position.secondsForDisplay;
    if (!seconds.isFinite) return;
    if (_videoBuffering && !restart) return;
    if (restart || !state.playing) {
      _playbackClockGuard.reset();
      _playbackAnchorSeconds = seconds;
      _playbackAnchorAt = DateTime.now();
    } else if ((seconds - _playbackAnchorSeconds).abs() > 0.75) {
      _playbackAnchorSeconds = seconds;
      _playbackAnchorAt = DateTime.now();
    }
  }

  double _localPlaybackSeconds() {
    final elapsed =
        DateTime.now().difference(_playbackAnchorAt).inMicroseconds / 1000000.0;
    return _playbackAnchorSeconds + elapsed * _speed;
  }

  int _desiredPreviewFps() {
    final quality = webPreviewQuality();
    return quality.effectiveFps(quality.preset.maxFps);
  }

  void _ensurePaceTimer() {
    if (kIsWeb) {
      _startPlayheadTicker();
      return;
    }
    if (_paceTimer != null) return;
    final fps = _desiredPreviewFps().clamp(1, 120);
    final interval = Duration(microseconds: (1000000 / fps).round());
    _paceTimer = Timer.periodic(interval, (_) => _presentDuePlaybackFrame());
  }

  void _startPlaybackDisplayWindow() {
    _videoBuffering = false;
    _lastDisplayedTimestamp = -double.infinity;
    _lastPublishedPlayheadSeconds = null;
    _bufferGuard.reset(nowMs: DateTime.now().millisecondsSinceEpoch);
    _previewAudio.setBuffering(false);
  }

  void _startPlayheadTicker() {
    if (!_playheadTicker.isActive) _playheadTicker.start();
  }

  void _stopPlayheadTicker() {
    if (_playheadTicker.isActive) _playheadTicker.stop();
  }

  void _onPlayheadTick(Duration _) {
    if (!mounted) return;
    final preview = _playbackState ?? _preview;
    if (preview == null || !preview.playing) {
      _stopPlayheadTicker();
      return;
    }
    if (kIsWeb) {
      if (!_busy && _tickInFlight < 4) unawaited(_tick(_epoch));
      _presentDuePlaybackFrame();
      if (preview != (_playbackState ?? _preview)) return;
    }
    if (_videoBuffering) return;
    var seconds = _localPlaybackSeconds();
    if (!seconds.isFinite || seconds < 0) return;
    final end = preview.contentEnd?.secondsForDisplay;
    if (end != null && end.isFinite && seconds > end) seconds = end;
    _publishPlayhead(
      ProjectRationalTime(BigInt.from((seconds * 1000).round()), 1000),
    );
  }

  void _publishPlayhead(ProjectRationalTime? position, {bool force = false}) {
    if (position == null) return;
    final seconds = position.secondsForDisplay;
    if (!force) {
      if (_videoBuffering) return;
      final last = _lastPublishedPlayheadSeconds;
      if (kIsWeb &&
          last != null &&
          (_playbackState?.playing ?? false) &&
          seconds < last - 1e-6) {
        return;
      }
    }
    _lastPublishedPlayheadSeconds = seconds;
    _playheadNotifier.value = position;
    widget.onPlayheadChanged?.call(position);
  }

  void _disposeDeferred(PreviewImageHandle handle) {
    WidgetsBinding.instance.addPostFrameCallback((_) {
      WidgetsBinding.instance.addPostFrameCallback((_) {
        handle.release();
      });
    });
  }

  Future<void> _enqueuePlaybackFrame(
    int epoch,
    ProjectPreviewState state,
    Uint8List bytes,
    String key, {
    PreviewImageHandle? image,
  }) async {
    // The Web still layer paints JPEG bytes through its native <img> element.
    // Decoding every playback frame into a CanvasKit ui.Image on the main
    // thread capped cached replay at ~8 fps; keep the bytes and let the
    // browser's image decoder do the work off the Flutter paint path.
    image?.release();
    if (!_isCurrent(epoch)) return;
    final current = _playbackState ?? _preview;
    if (current == null ||
        !current.playing ||
        current.generation != state.generation) {
      return;
    }
    final timestamp = state.position.secondsForDisplay;
    if (timestamp < _lastDisplayedTimestamp - 1e-9) {
      return;
    }
    final frame = PreviewPlaybackFrame(
      key: key,
      bytes: bytes,
      timestampSeconds: timestamp,
      frameIndex: previewFrameIndexForSeconds(timestamp, _desiredPreviewFps()),
      image: null,
    );
    final dropped = _playRing.add(frame);
    if (dropped != null) _disposeRingFrame(dropped);
    if (!_videoBuffering) _ensurePaceTimer();
  }

  void _disposeRingFrame(PreviewPlaybackFrame frame) {
    final handle = frame.image;
    if (handle is PreviewImageHandle &&
        !identical(handle, _displayedPlaybackImage)) {
      handle.release();
    }
  }

  void _presentDuePlaybackFrame() {
    if (!mounted) return;
    final preview = _playbackState ?? _preview;
    if (preview == null || !preview.playing) {
      _exitBuffering(restart: false);
      _clearPlaybackPipeline();
      return;
    }
    final nowMs = DateTime.now().millisecondsSinceEpoch;
    if (_videoBuffering) {
      _tryResumeFromBuffering(preview, nowMs);
      return;
    }
    final localClock = _localPlaybackSeconds();
    final clock = _playbackClockGuard.select(
      audioSeconds: _previewAudio.playbackSeconds,
      localSeconds: localClock,
      nowMs: nowMs,
    );
    final frame = _playRing.takeDue(clock, onDrop: _disposeRingFrame);
    if (frame == null) {
      if (_playRing.isEmpty) {
        if (_bufferGuard.noteStarved(nowMs)) _enterBuffering();
      } else {
        _bufferGuard.noteFrame(nowMs);
      }
      return;
    }
    _bufferGuard.noteFrame(nowMs);
    _displayPlaybackFrame(frame);
  }

  void _enterBuffering() {
    if (_videoBuffering) return;
    _videoBuffering = true;
    _bufferGuard.hold();
    _previewAudio.setBuffering(true);
  }

  void _exitBuffering({required bool restart}) {
    final wasBuffering = _videoBuffering;
    _videoBuffering = false;
    _bufferGuard.reset(
      nowMs: DateTime.now().millisecondsSinceEpoch,
      buffering: false,
    );
    if (wasBuffering || restart) _previewAudio.setBuffering(false);
  }

  void _tryResumeFromBuffering(ProjectPreviewState preview, int nowMs) {
    final target = preview.position.secondsForDisplay;
    PreviewPlaybackFrame? chosen;
    var bestDelta = double.infinity;
    for (final frame in _playRing.frames) {
      final delta = (frame.timestampSeconds - target).abs();
      if (delta <= 0.35 && delta < bestDelta) {
        bestDelta = delta;
        chosen = frame;
      }
    }
    if (chosen == null) return;
    final key = chosen.key;
    final timestamp = chosen.timestampSeconds;
    _playRing.dropBefore(timestamp - 1e-6, onDrop: _disposeRingFrame);
    final taken = _playRing.takeByKey(key, onDrop: _disposeRingFrame);
    if (taken == null) return;
    _videoBuffering = false;
    _bufferGuard.noteFrame(nowMs);
    _previewAudio.setBuffering(false);
    _playbackClockGuard.reset();
    _playbackAnchorSeconds = timestamp;
    _playbackAnchorAt = DateTime.now();
    _previewAudio.sync(
      playing: true,
      positionSeconds: timestamp,
      contentEndSeconds:
          preview.contentEnd?.secondsForDisplay ?? double.infinity,
    );
    _displayPlaybackFrame(taken);
  }

  void _displayPlaybackFrame(PreviewPlaybackFrame frame) {
    final seconds = frame.timestampSeconds;
    if (seconds < _lastDisplayedTimestamp - 1e-9) {
      _disposeRingFrame(frame);
      return;
    }
    _lastDisplayedTimestamp = seconds;
    final handle = frame.image is PreviewImageHandle
        ? frame.image as PreviewImageHandle
        : null;
    final previous = _displayedPlaybackImage;
    _displayedPlaybackImage = handle;
    _still = frame.bytes;
    _stillFor = frame.key;
    _stillNotifier.value = PreviewStillFrame(
      bytes: frame.bytes,
      key: frame.key,
      image: handle?.uiImage,
    );
    if (previous != null && !identical(previous, handle)) {
      _disposeDeferred(previous);
    }
    final playhead = ProjectRationalTime(
      BigInt.from((frame.timestampSeconds * 1000).round()),
      1000,
    );
    _publishPlayhead(playhead);
    final gateway = widget.gateway;
    if (gateway is ProjectPreviewDisplayGateway &&
        (handle != null || !kIsWeb)) {
      (gateway as ProjectPreviewDisplayGateway).recordPreviewFrameDisplayed(
        frame.key,
      );
    }
  }

  void _clearPlaybackPipeline({
    bool keepStill = true,
    bool disposeDisplayed = true,
  }) {
    _stopPlayheadTicker();
    _stillRun++;
    _stillLoading = false;
    _paceTimer?.cancel();
    _paceTimer = null;
    _playbackClockGuard.reset();
    _bufferGuard.reset(nowMs: DateTime.now().millisecondsSinceEpoch);
    _videoBuffering = false;
    _lastDisplayedTimestamp = -double.infinity;
    _lastPublishedPlayheadSeconds = null;
    _playRing.clear(onDrop: _disposeRingFrame);
    _previewAudio.reset();
    _previewAudio.setBuffering(false);
    final displayed = _displayedPlaybackImage;
    _displayedPlaybackImage = null;
    if (keepStill && _still != null && _stillFor != null) {
      _stillNotifier.value = PreviewStillFrame(bytes: _still!, key: _stillFor!);
    }
    if (displayed != null && disposeDisplayed) {
      _disposeDeferred(displayed);
    }
  }

  Future<void> _pauseWhileInactive() async {
    if (_applicationResumed ||
        _lifecyclePauseAttempted ||
        _preview?.playing != true) {
      return;
    }
    if (_busy || _tickInFlight > 0) return;
    _lifecyclePauseAttempted = true;
    await _run((gateway, session) => gateway.previewPause(session));
  }

  Future<void> _run(
    Future<ProjectPreviewState> Function(
      ProjectGateway gateway,
      ProjectSessionHandle session,
    )
    action,
  ) async {
    final gateway = widget.gateway;
    final session = widget.session;
    if (gateway == null || session == null || _busy) return;
    final epoch = _epoch;
    setState(() {
      _busy = true;
      _error = null;
    });
    try {
      _acceptState(await action(gateway, session), epoch);
    } catch (error) {
      if (_isCurrent(epoch)) setState(() => _error = _errorMessage(error));
    } finally {
      if (_isCurrent(epoch)) {
        setState(() => _busy = false);
        if (!_applicationResumed) unawaited(_pauseWhileInactive());
      }
    }
  }

  /// What a failed viewer action reads as.
  ///
  /// The canvas picker and the rate picker are the two controls here that write a
  /// project setting, and both refusals carry a code the app table has a sentence
  /// for — `INVALID_SEQUENCE_CANVAS` ("choose an even canvas size between 16 and
  /// 7680 within a 4:1 ratio") and `INVALID_SEQUENCE_FRAME_RATE` ("frame rate
  /// must be a whole number ratio"). Reading the exception's own message showed a
  /// person the engine's lower-case fragment while the sentence existed, which is
  /// the same defect the inspector and the export dialog were fixed for.
  String _errorMessage(Object error) => failureSentence(error);

  void _onScrubChanged(double seconds) {
    final position = rationalTimeFromSeconds(seconds);
    setState(() => _scrubPosition = position);
    _publishPlayhead(position, force: true);
    final state = _preview;
    if (state != null) {
      widget.onStateChanged(
        ProjectPreviewState(
          position: position,
          presentedTime: state.presentedTime,
          sequenceFrameRate: state.sequenceFrameRate,
          contentEnd: state.contentEnd,
          playing: state.playing,
          generation: state.generation,
          frameSequence: state.frameSequence,
          width: state.width,
          height: state.height,
          errorCode: state.errorCode,
          errorMessage: state.errorMessage,
        ),
      );
    }
  }

  /// Applies a composition canvas. `null` returns to sizing from the first
  /// clip, which is what projects made before canvases existed use.
  Future<void> _setCanvas(ProjectSequenceCanvas? canvas) async {
    final gateway = widget.gateway;
    final session = widget.session;
    final project = widget.project;
    if (gateway == null ||
        session == null ||
        project == null ||
        _busy ||
        canvas == _canvas) {
      return;
    }
    final epoch = _epoch;
    setState(() {
      _busy = true;
      _error = null;
    });
    try {
      final result = await gateway.setTimelineSequenceCanvas(
        session,
        project,
        canvas,
      );
      if (!result.succeeded) {
        throw ProjectGatewayException(result.errorCode, result.message);
      }
      final view = result.view;
      if (view != null) widget.onProjectChanged?.call(view);
      final settings = await gateway.timelineSequenceSettings(session);
      final state = await gateway.previewState(session);
      if (!_isCurrent(epoch)) return;
      setState(() => _canvas = settings.sequenceCanvas);
      _canvasNotifier.value = settings.sequenceCanvas;
      _acceptState(state, epoch, acceptRewind: true);
    } catch (error) {
      if (_isCurrent(epoch)) setState(() => _error = _errorMessage(error));
    } finally {
      if (_isCurrent(epoch)) setState(() => _busy = false);
    }
  }

  Future<void> _setSpeed(double speed) async {
    final gateway = widget.gateway;
    final session = widget.session;
    if (gateway == null || session == null || _speedInFlight || _busy) return;
    if (speed == _speed) return;
    _speedInFlight = true;
    final epoch = _epoch;
    final previous = _speed;
    setState(() {
      _speed = speed;
      _error = null;
    });
    _speedNotifier.value = speed;
    try {
      final state = await gateway.previewSetSpeed(session, speed);
      if (!_isCurrent(epoch)) return;
      _acceptState(state, epoch, acceptRewind: true);
    } catch (error) {
      if (_isCurrent(epoch)) {
        setState(() {
          _speed = previous;
          _error = _errorMessage(error);
        });
        _speedNotifier.value = previous;
      }
    } finally {
      _speedInFlight = false;
    }
  }

  Future<void> _setFrameRate(ProjectRationalRate? rate) async {
    final gateway = widget.gateway;
    final session = widget.session;
    final project = widget.project;
    if (gateway == null || session == null || project == null || _busy) return;
    final epoch = _epoch;
    setState(() {
      _busy = true;
      _error = null;
    });
    try {
      final result = await gateway.setTimelineSequenceFrameRate(
        session,
        project,
        rate,
      );
      if (!result.succeeded) {
        throw ProjectGatewayException(result.errorCode, result.message);
      }
      final view = result.view;
      if (view != null) widget.onProjectChanged?.call(view);
      final state = await gateway.previewState(session);
      if (!_isCurrent(epoch)) return;
      _acceptState(state, epoch, acceptRewind: true);
    } catch (error) {
      if (_isCurrent(epoch)) setState(() => _error = _errorMessage(error));
    } finally {
      if (_isCurrent(epoch)) setState(() => _busy = false);
    }
  }

  /// Placeholder content for the viewer surface.
  ///
  /// A short compact viewport can squeeze the surface below the height the
  /// icon-and-text column needs. Keep the icon and expose the message through
  /// semantics instead of letting the column overflow.
  Widget _viewerPlaceholder({required IconData icon, required String message}) {
    return Center(
      child: LayoutBuilder(
        builder: (context, constraints) {
          if (constraints.maxHeight < 56 || constraints.maxWidth < 120) {
            return Semantics(
              label: message,
              liveRegion: true,
              child: Icon(icon, size: 18, color: OrColors.textMuted),
            );
          }
          return Column(
            mainAxisSize: MainAxisSize.min,
            children: [
              Icon(icon, size: 22, color: OrColors.textMuted),
              const SizedBox(height: OrSpacing.x2),
              Text(
                message,
                maxLines: 1,
                overflow: TextOverflow.ellipsis,
                style: const TextStyle(
                  color: OrColors.textSecondary,
                  fontSize: OrType.metadataSize,
                ),
              ),
            ],
          );
        },
      ),
    );
  }

  /// The project canvas, named by what people publish to and by its size.
  ///
  /// The old badge showed the texture size, which looked editable and was not;
  /// it also changed when the window did. This button is the real control.
  /// Composition guides are a viewing aid, so they live beside the zoom and
  /// canvas controls rather than in a menu: a beginner finds them while
  /// looking at the frame they are composing.
  Widget _guidesButton() {
    final enabled = widget.onShowGuidesChanged != null;
    return IconButton(
      key: const ValueKey('preview-guides'),
      tooltip: widget.showGuides
          ? 'Hide composition guides (G)'
          : 'Show composition guides (G)',
      visualDensity: VisualDensity.compact,
      isSelected: widget.showGuides,
      onPressed: enabled
          ? () => widget.onShowGuidesChanged!(!widget.showGuides)
          : null,
      icon: const Icon(Icons.grid_3x3, size: 18),
      color: widget.showGuides ? OrColors.selection : null,
    );
  }

  /// Places the selected clip's mask on the picture instead of typing it.
  ///
  /// The button is absent rather than disabled when the clip has no mask: a
  /// disabled control that never becomes usable in the current selection is
  /// noise, and the inspector's shape chips are where a mask starts. It sits
  /// beside the guides because both are things you look at the frame to decide.
  Widget _maskButton() {
    final settings = widget.selectedVisualSettings;
    final mask = settings?.mask;
    if (mask == null || widget.onMaskEditingChanged == null) {
      return const SizedBox.shrink();
    }
    return IconButton(
      key: const ValueKey('preview-mask'),
      tooltip: widget.maskEditing
          ? 'Stop placing the mask (M)'
          : 'Place the mask on the picture (M)',
      visualDensity: VisualDensity.compact,
      isSelected: widget.maskEditing,
      onPressed: () => widget.onMaskEditingChanged!(!widget.maskEditing),
      icon: const Icon(Icons.crop_free, size: 18),
      color: widget.maskEditing ? OrColors.selection : null,
    );
  }

  /// Places the selected clip's four corners on the picture instead of typing
  /// eight percentages.
  ///
  /// Absent rather than disabled when the clip has no pin, for the same reason
  /// the mask button is: the inspector's "Pin the corners" chip is where a pin
  /// starts, and a control that can never light up in this selection is noise.
  Widget _pinButton() {
    final settings = widget.selectedVisualSettings;
    if (settings?.cornerPin == null || widget.onPinEditingChanged == null) {
      return const SizedBox.shrink();
    }
    return IconButton(
      key: const ValueKey('preview-pin'),
      tooltip: widget.pinEditing
          ? 'Stop placing the corners (P)'
          : 'Place the corners on the picture (P)',
      visualDensity: VisualDensity.compact,
      isSelected: widget.pinEditing,
      onPressed: () => widget.onPinEditingChanged!(!widget.pinEditing),
      icon: const Icon(Icons.open_with, size: 18),
      color: widget.pinEditing ? OrColors.selection : null,
    );
  }

  Widget _canvasButton() => _CanvasPicker(
    buttonKey: const ValueKey('preview-canvas'),
    labelKey: const ValueKey('preview-canvas-label'),
    canvas: _canvas,
    enabled: _connected && widget.project != null && !_busy,
    onSelected: (canvas) => unawaited(_setCanvas(canvas)),
  );

  /// The viewer zoom is presentation only: it never changes a project value,
  /// the revision or the frame the transport asks the runtime for.
  void _setZoom(ViewerZoomLevel zoom) {
    if (_zoom == zoom) return;
    setState(() => _zoom = zoom);
    _zoomNotifier.value = zoom;
  }

  Widget _zoomButton({bool fullscreen = false}) =>
      PopupMenuButton<ViewerZoomLevel>(
        key: ValueKey(fullscreen ? 'fullscreen-zoom' : 'preview-zoom'),
        tooltip: 'Preview zoom',
        initialValue: _zoom,
        onSelected: _setZoom,
        icon: const Icon(Icons.zoom_out_map, size: 18),
        itemBuilder: (context) => [
          for (final level in ViewerZoomLevel.values)
            PopupMenuItem<ViewerZoomLevel>(
              value: level,
              child: Row(
                children: [
                  Icon(
                    level == _zoom
                        ? Icons.radio_button_checked
                        : Icons.radio_button_unchecked,
                    size: 16,
                  ),
                  const SizedBox(width: 8),
                  Text(level.label),
                ],
              ),
            ),
        ],
      );

  Future<void> _openFullscreen() async {
    final preview = _preview;
    final textureId = _textureId;
    if (preview == null || textureId == null) return;
    await showDialog<void>(
      context: context,
      barrierColor: Colors.black,
      builder: (dialogContext) => Dialog.fullscreen(
        backgroundColor: Colors.black,
        child: _FullscreenPreview(
          textureId: textureId,
          preview: _previewNotifier,
          speed: _speedNotifier,
          canvas: _canvasNotifier,
          zoom: _zoomNotifier,
          onZoom: _setZoom,
          onClose: () => Navigator.of(dialogContext).pop(),
          onPlayPause: togglePlayPause,
          onSeekBy: seekBy,
          onScrub: (seconds) {
            final position = rationalTimeFromSeconds(seconds);
            setState(() => _scrubPosition = position);
            scrubTo(position);
          },
          onScrubEnd: _seekToSeconds,
          onSpeed: (speed) => unawaited(_setSpeed(speed)),
          onCanvas: (canvas) => unawaited(_setCanvas(canvas)),
          showGuides: widget.showGuides,
        ),
      ),
    );
  }

  void _seekToSeconds(double seconds) {
    setState(() => _scrubPosition = null);
    unawaited(
      _run(
        (gateway, session) =>
            gateway.previewSeek(session, rationalTimeFromSeconds(seconds)),
      ),
    );
  }

  double get _transportControlSize =>
      widget.compact ? OrTouchTargets.comfortable : 40.0;

  ButtonStyle get _transportButtonStyle => IconButton.styleFrom(
    minimumSize: Size.square(_transportControlSize),
    fixedSize: Size.square(_transportControlSize),
    padding: EdgeInsets.zero,
    tapTargetSize: MaterialTapTargetSize.shrinkWrap,
  );

  /// The frame-rate menu, with or without the words.
  ///
  /// The label is what makes the transport row wide, so on a panel too narrow
  /// for the whole row the menu keeps a compact box and loses the text: the
  /// choice is still one press away and the menu's own items still say what the
  /// rates are.
  Widget _frameRateButton(
    ProjectRationalRate? frameRate, {
    required bool showLabel,
  }) {
    return PopupMenuButton<EditorFrameRateChoice>(
      key: const ValueKey('preview-frame-rate'),
      tooltip: frameRate == null
          ? 'Choose a sequence frame rate to enable playback'
          : 'Sequence frame rate (playback and export)',
      enabled: _connected && widget.project != null && !_busy,
      onSelected: (choice) => unawaited(_setFrameRate(choice.rate)),
      itemBuilder: (context) => [
        for (final choice in _rateChoices)
          PopupMenuItem(value: choice, child: Text(choice.label)),
      ],
      child: SizedBox(
        height: _transportControlSize,
        child: Padding(
          padding: const EdgeInsets.symmetric(horizontal: 6),
          child: Center(
            widthFactor: 1,
            child: showLabel
                ? Text(
                    frameRate == null
                        ? 'Set frame rate'
                        : frameRateLabel(frameRate),
                    key: const ValueKey('preview-rate-label'),
                    style: TextStyle(
                      color: frameRate == null
                          ? OrColors.selection
                          : OrColors.textSecondary,
                      fontSize: OrType.tinySize,
                      fontWeight: frameRate == null
                          ? FontWeight.w600
                          : FontWeight.w400,
                    ),
                  )
                // A square, not a shrink-wrapped icon: the compact
                // presentation is the touch one and its target floor is 44 px on
                // BOTH sides, which a `Center(widthFactor: 1)` around an 18 px
                // icon answers at 30.
                : SizedBox.square(
                    dimension: _transportControlSize,
                    child: const Icon(Icons.speed_outlined, size: 18),
                  ),
          ),
        ),
      ),
    );
  }

  Widget _buildViewerSurface() {
    final textureId = _textureId;
    final preview = _preview;
    final hasSession = _connected;
    final statsSource = widget.gateway;
    ProjectPreviewStats? transferStats;
    if (statsSource is ProjectPreviewStatsGateway) {
      transferStats = (statsSource as ProjectPreviewStatsGateway).previewStats;
    }
    final width = preview?.width ?? 0;
    final height = preview?.height ?? 0;
    final aspectRatio = width > 0 && height > 0 ? width / height : 16 / 9;
    return Container(
      key: const ValueKey('editor-viewer-surface'),
      alignment: Alignment.center,
      color: OrColors.background,
      child: LayoutBuilder(
        builder: (context, constraints) {
          // Fit the preview box to *both* available dimensions. `AspectRatio`
          // inside an `Expanded` receives a tight height and sizes itself from
          // the width, so at a narrow short viewport it overflows: measured
          // 2026-10-18, the 320x440 compact editor overflowed the viewer by 25 px
          // as soon as the scrub strip appeared, and the same shape overflows at
          // any short viewport. Fitting explicitly letterboxes the preview
          // instead, which is what a viewer should do.
          // A desktop viewer uses the space it is given. The old 660x420 cap
          // left a 1440-wide window previewing at less than a third of its
          // panel, which reads as a thumbnail rather than as the edit surface.
          final limitWidth = widget.compact ? 520.0 : constraints.maxWidth;
          final limitHeight = widget.compact ? 360.0 : constraints.maxHeight;
          final availableWidth = constraints.maxWidth.isFinite
              ? constraints.maxWidth
              : limitWidth;
          final availableHeight = constraints.maxHeight.isFinite
              ? constraints.maxHeight
              : limitHeight;
          var fittedWidth = math.min(availableWidth, limitWidth);
          var fittedHeight = fittedWidth / aspectRatio;
          if (fittedHeight > math.min(availableHeight, limitHeight)) {
            fittedHeight = math.min(availableHeight, limitHeight);
            fittedWidth = fittedHeight * aspectRatio;
          }
          _viewerWidth = fittedWidth;
          final zoomScale = viewerZoomScale(
            _zoom,
            width.toDouble(),
            fittedWidth,
          );
          return SizedBox(
            key: const ValueKey('editor-viewer-preview'),
            width: fittedWidth,
            height: fittedHeight,
            child: Container(
              decoration: BoxDecoration(
                color: OrColors.backgroundRecessed,
                border: Border.all(color: OrColors.borderStrong),
                borderRadius: BorderRadius.circular(OrRadii.small),
              ),
              clipBehavior: Clip.antiAlias,
              child: Transform.scale(
                key: const ValueKey('editor-viewer-zoom'),
                scale: zoomScale,
                alignment: Alignment.center,
                child: Stack(
                  fit: StackFit.expand,
                  children: [
                    if (preview?.contentEnd == null)
                      _viewerPlaceholder(
                        icon: Icons.movie_outlined,
                        message: widget.hasTimelineContent
                            ? 'No clip at the playhead'
                            : 'Drag a clip to the timeline to preview it',
                      )
                    else if (textureId != null)
                      Texture(
                        key: ValueKey('or-viewer-texture-$textureId'),
                        textureId: textureId,
                        filterQuality: FilterQuality.medium,
                      )
                    else
                      buildPreviewStillImage(
                        bytes: _stillNotifier,
                        placeholder: _viewerPlaceholder(
                          icon: hasSession
                              ? Icons.error_outline
                              : Icons.movie_outlined,
                          message: hasSession
                              ? 'Viewer texture unavailable'
                              : 'Open a project to preview',
                        ),
                        onFrameDisplayed: (frameKey) {
                          final gateway = widget.gateway;
                          if (gateway is ProjectPreviewDisplayGateway) {
                            (gateway as ProjectPreviewDisplayGateway)
                                .recordPreviewFrameDisplayed(frameKey);
                          }
                        },
                        imageBuilder: (still) => RepaintBoundary(
                          child: Image.memory(
                            still,
                            key: const ValueKey('or-viewer-still'),
                            fit: BoxFit.contain,
                            gaplessPlayback: true,
                            filterQuality: FilterQuality.medium,
                            errorBuilder: (context, error, stackTrace) =>
                                _viewerPlaceholder(
                                  icon: Icons.image_not_supported_outlined,
                                  message:
                                      'The host sent a picture this build '
                                      'cannot decode',
                                ),
                          ),
                        ),
                      ),
                    if (transferStats != null &&
                        transferStats.width > 0 &&
                        transferStats.height > 0)
                      Positioned(
                        left: OrSpacing.x2,
                        top: OrSpacing.x2,
                        right: OrSpacing.x2,
                        child: IgnorePointer(
                          child: Align(
                            alignment: Alignment.topLeft,
                            child: DecoratedBox(
                              key: const ValueKey('preview-transfer-stats'),
                              decoration: BoxDecoration(
                                color: OrColors.background.withValues(
                                  alpha: 0.72,
                                ),
                                borderRadius: BorderRadius.circular(
                                  OrRadii.small,
                                ),
                              ),
                              child: Padding(
                                padding: const EdgeInsets.symmetric(
                                  horizontal: OrSpacing.x2,
                                  vertical: 2,
                                ),
                                child: Text(
                                  _transferStatsLabel(
                                    transferStats,
                                    compact: fittedWidth < 420,
                                  ),
                                  key: const ValueKey(
                                    'preview-transfer-stats-text',
                                  ),
                                  maxLines: 2,
                                  softWrap: true,
                                  overflow: TextOverflow.ellipsis,
                                  style: const TextStyle(
                                    color: OrColors.textSecondary,
                                    fontSize: OrType.tinySize,
                                    fontFamily: 'monospace',
                                  ),
                                ),
                              ),
                            ),
                          ),
                        ),
                      ),
                    if (widget.showGuides)
                      const Positioned.fill(
                        child: IgnorePointer(
                          child: CustomPaint(
                            key: ValueKey('viewer-guides'),
                            painter: _CompositionGuidesPainter(),
                          ),
                        ),
                      ),
                    if (widget.selectedTextClip != null &&
                        widget.selectedVisualSettings != null &&
                        widget.onCommitTransform != null)
                      ViewerCaptionOverlay(
                        key: const ValueKey('viewer-caption-overlay'),
                        canvasSize: Size(
                          (preview?.width ?? 0).toDouble(),
                          (preview?.height ?? 0).toDouble(),
                        ),
                        clip: widget.selectedTextClip!,
                        settings: widget.selectedVisualSettings!,
                        onCommit: widget.onCommitTransform!,
                        onEditText: widget.onEditText,
                        enabled: !_busy,
                        onInteractionChanged:
                            widget.onTransformInteractionChanged,
                      )
                    else if (widget.selectedVisualSettings != null &&
                        widget.onCommitTransform != null)
                      // One set of handles at a time. Both overlays want the
                      // interior of the box, so mask mode replaces the transform
                      // box rather than stacking on top of it, and a clip with
                      // no mask keeps the transform box: the mask mode has
                      // nothing to place until the inspector adds a shape.
                      if (widget.maskEditing &&
                          widget.selectedVisualSettings?.mask != null)
                        ViewerMaskOverlay(
                          key: const ValueKey('viewer-mask-overlay'),
                          canvasSize: Size(
                            (preview?.width ?? 0).toDouble(),
                            (preview?.height ?? 0).toDouble(),
                          ),
                          settings: widget.selectedVisualSettings!,
                          onCommit: widget.onCommitTransform!,
                          enabled: !_busy,
                          onInteractionChanged:
                              widget.onTransformInteractionChanged,
                        )
                      else if (widget.pinEditing &&
                          widget.selectedVisualSettings?.cornerPin != null)
                        ViewerCornerPinOverlay(
                          key: const ValueKey('viewer-corner-pin-overlay'),
                          canvasSize: Size(
                            (preview?.width ?? 0).toDouble(),
                            (preview?.height ?? 0).toDouble(),
                          ),
                          settings: widget.selectedVisualSettings!,
                          onCommit: widget.onCommitTransform!,
                          enabled: !_busy,
                          onInteractionChanged:
                              widget.onTransformInteractionChanged,
                        )
                      else
                        ViewerTransformOverlay(
                          key: const ValueKey('viewer-transform-overlay'),
                          canvasSize: Size(
                            (preview?.width ?? 0).toDouble(),
                            (preview?.height ?? 0).toDouble(),
                          ),
                          settings: widget.selectedVisualSettings!,
                          onCommit: widget.onCommitTransform!,
                          enabled: !_busy,
                          onInteractionChanged:
                              widget.onTransformInteractionChanged,
                        ),
                    if (_busy)
                      const Center(
                        child: DecoratedBox(
                          decoration: BoxDecoration(
                            color: OrColors.backgroundRaised,
                            border: Border.fromBorderSide(
                              BorderSide(color: OrColors.border),
                            ),
                            borderRadius: BorderRadius.all(
                              Radius.circular(OrRadii.small),
                            ),
                          ),
                          child: Padding(
                            padding: EdgeInsets.symmetric(
                              horizontal: OrSpacing.x2,
                              vertical: OrSpacing.x1,
                            ),
                            child: Text(
                              'Updating preview',
                              style: TextStyle(
                                color: OrColors.textSecondary,
                                fontSize: OrType.tinySize,
                              ),
                            ),
                          ),
                        ),
                      ),
                  ],
                ),
              ),
            ),
          );
        },
      ),
    );
  }

  @override
  Widget build(BuildContext context) {
    final preview = _preview;
    final endSeconds = preview?.contentEnd?.secondsForDisplay ?? 0;
    final hasRange = endSeconds.isFinite && endSeconds > 0;
    final shownPosition = _scrubPosition ?? preview?.position;
    final frameRate = preview?.sequenceFrameRate;
    final hasPlayableFrames = hasRange;
    final canStep =
        _connected && frameRate != null && hasPlayableFrames && !_busy;
    final canPlay =
        _connected && frameRate != null && hasPlayableFrames && !_busy;
    final canSeek = _connected && hasRange && !_busy;
    final rulerMaximum = hasRange ? endSeconds : 1.0;

    return ColoredBox(
      key: const ValueKey('editor-viewer-panel'),
      color: OrColors.background,
      child: LayoutBuilder(
        builder: (context, constraints) {
          // A short panel cannot hold the header, the surface, the ruler, the
          // ruler's clock labels, the scrub row and the transport row. Measured
          // 2026-10-18 at 320x440: the viewer received 149 px, the surface
          // collapsed to zero height and the column still overflowed by 25 px.
          // A short panel keeps what the user acts with — the surface, the scrub
          // control and the transport — and drops the ruler and its clock labels,
          // which the live position readout and the timeline's own ruler still
          // convey. It never clips and never squeezes away a control.
          final shortPanel = constraints.maxHeight < 200;
          // Below this the panel can hold the picture and the frame buttons and
          // nothing else. Measured 2026-12-07 at 320x440 with a 200 % text
          // setting: the workspace was left 197 px for the viewer and the
          // timeline together, the viewer was given 65, and the scrub row alone
          // overflowed it by 20 px — `A RenderFlex overflowed by 20 pixels on the
          // bottom.` from this column. Scrubbing is not lost: the timeline's own
          // ruler drags the playhead, and the position readout still states where
          // it is.
          final tinyPanel = constraints.maxHeight < 120;
          // And below this it cannot hold the transport row either: at 200 %
          // text that row alone is 53 px. What is left is the picture, which is
          // the one thing the viewer is for; play, step and seek live on the
          // timeline's transport and in the full-screen view.
          final surfaceOnly = constraints.maxHeight < 90;
          return Column(
            children: [
              if (!widget.compact)
                EditorPanelHeader(
                  key: const ValueKey('editor-viewer-header'),
                  title: 'Viewer',
                  // The short panel keeps two pixels for the surface's remainder: with
                  // the strip at its minimum the sum came to one pixel more than the
                  // panel, and a one-pixel overflow is still a clipped control.
                  height: shortPanel ? 32 : (widget.compact ? 34 : 38),
                  trailing: Row(
                    mainAxisSize: MainAxisSize.min,
                    children: [
                      _maskButton(),
                      _pinButton(),
                      _guidesButton(),
                      _zoomButton(),
                      _canvasButton(),
                      IconButton(
                        key: const ValueKey('preview-fullscreen'),
                        tooltip: 'Full screen preview',
                        visualDensity: VisualDensity.compact,
                        onPressed: preview == null || preview.width == 0
                            ? null
                            : _openFullscreen,
                        icon: const Icon(Icons.fullscreen, size: 18),
                      ),
                    ],
                  ),
                ),
              Expanded(child: RepaintBoundary(child: _buildViewerSurface())),
              if (!surfaceOnly)
                Container(
                  key: const ValueKey('editor-viewer-transport'),
                  decoration: const BoxDecoration(
                    color: OrColors.backgroundRaised,
                    border: Border(top: BorderSide(color: OrColors.border)),
                  ),
                  padding: const EdgeInsets.fromLTRB(
                    OrSpacing.x3,
                    OrSpacing.x1,
                    OrSpacing.x3,
                    OrSpacing.x1,
                  ),
                  child: Column(
                    mainAxisSize: MainAxisSize.min,
                    children: [
                      if (hasRange) ...[
                        if (!shortPanel)
                          SizedBox(
                            height: 8,
                            child: CustomPaint(
                              painter: _PreviewRulerPainter(),
                              size: Size.infinite,
                            ),
                          ),
                        if (!tinyPanel)
                          SizedBox(
                            height: 32,
                            child: ValueListenableBuilder<ProjectRationalTime?>(
                              valueListenable: _playheadNotifier,
                              builder: (context, livePosition, _) {
                                final position =
                                    _scrubPosition ??
                                    livePosition ??
                                    preview?.position;
                                final value = (position?.secondsForDisplay ?? 0)
                                    .clamp(0.0, rulerMaximum)
                                    .toDouble();
                                return SliderTheme(
                                  data: SliderTheme.of(context).copyWith(
                                    trackHeight: 2,
                                    activeTrackColor: OrColors.selection,
                                    inactiveTrackColor: OrColors.borderStrong,
                                    thumbColor: OrColors.text,
                                    overlayShape: const RoundSliderOverlayShape(
                                      overlayRadius: 10,
                                    ),
                                  ),
                                  child: Slider(
                                    key: const ValueKey('preview-scrub-ruler'),
                                    min: 0,
                                    max: rulerMaximum,
                                    value: value,
                                    onChanged: _busy || !_connected
                                        ? null
                                        : _onScrubChanged,
                                    onChangeEnd: _busy || !_connected
                                        ? null
                                        : (seconds) {
                                            setState(
                                              () => _scrubPosition = null,
                                            );
                                            unawaited(
                                              _run(
                                                (gateway, session) =>
                                                    gateway.previewSeek(
                                                      session,
                                                      rationalTimeFromSeconds(
                                                        seconds,
                                                      ),
                                                    ),
                                              ),
                                            );
                                          },
                                  ),
                                );
                              },
                            ),
                          ),
                        if (!shortPanel)
                          // Two clock labels are about 316 px at a 200 % text
                          // setting — wider than a phone's whole viewer. Measured
                          // 2026-12-07 at 320x440 with 200 % text, the panel was
                          // 296 px and the pair overflowed it by 105: `A
                          // RenderFlex overflowed by 105 pixels on the right.`
                          // They are a SECOND statement of two numbers the ruler
                          // and the position readout already give.
                          LayoutBuilder(
                            builder: (context, rulerConstraints) =>
                                rulerConstraints.maxWidth < 340
                                ? const SizedBox.shrink()
                                : Row(
                                    mainAxisAlignment:
                                        MainAxisAlignment.spaceBetween,
                                    children: [
                                      Text(
                                        clockLabel(0),
                                        style: const TextStyle(
                                          color: OrColors.textMuted,
                                          fontFamily: 'monospace',
                                          fontSize: OrType.tinySize,
                                        ),
                                      ),
                                      Text(
                                        clockLabel(endSeconds),
                                        style: const TextStyle(
                                          color: OrColors.textMuted,
                                          fontFamily: 'monospace',
                                          fontSize: OrType.tinySize,
                                        ),
                                      ),
                                    ],
                                  ),
                          ),
                      ],
                      // A narrow viewer keeps the controls it cannot live
                      // without (step, play, time, rate). Skip and speed are
                      // extras that would squeeze the time readout to nothing;
                      // the full-screen transport still offers both.
                      LayoutBuilder(
                        builder: (context, rowConstraints) {
                          final wide = rowConstraints.maxWidth >= 360;
                          // With four 44 px touch targets, a rate label and a
                          // position readout this row needs about 400 px. Below
                          // that it drew 105 px past its own edge, which put the
                          // play control itself outside the panel. What goes is
                          // the readout (the application bar states the position)
                          // and the rate's words (the menu is still the menu); the
                          // controls a person presses stay.
                          final tight = rowConstraints.maxWidth < 400;
                          return Row(
                            children: [
                              if (wide && !widget.compact)
                                IconButton(
                                  key: const ValueKey('preview-skip-back'),
                                  tooltip: 'Back 5 seconds ([)',
                                  style: _transportButtonStyle,
                                  onPressed: canSeek ? () => seekBy(-5) : null,
                                  icon: const Icon(Icons.replay_5, size: 18),
                                ),
                              IconButton(
                                key: const ValueKey('preview-previous-frame'),
                                tooltip: 'Previous frame',
                                style: _transportButtonStyle,
                                onPressed: canStep
                                    ? () => unawaited(
                                        _run(
                                          (
                                            gateway,
                                            session,
                                          ) => gateway.previewStep(
                                            session,
                                            ProjectPreviewFrameStep.previous,
                                          ),
                                        ),
                                      )
                                    : null,
                                icon: const Icon(
                                  Icons.skip_previous_outlined,
                                  size: 18,
                                ),
                              ),
                              IconButton(
                                key: const ValueKey('preview-play'),
                                tooltip: preview?.playing == true
                                    ? 'Pause'
                                    : 'Play',
                                style: _transportButtonStyle,
                                onPressed: preview?.playing == true
                                    ? () => unawaited(
                                        _run((gateway, session) {
                                          return gateway.previewPause(session);
                                        }),
                                      )
                                    : canPlay
                                    ? () {
                                        _previewAudio.unlock();
                                        unawaited(
                                          _run((gateway, session) {
                                            return gateway.previewPlay(session);
                                          }),
                                        );
                                      }
                                    : null,
                                icon: Icon(
                                  preview?.playing == true
                                      ? Icons.pause_outlined
                                      : Icons.play_arrow_outlined,
                                  size: 20,
                                ),
                              ),
                              IconButton(
                                key: const ValueKey('preview-next-frame'),
                                tooltip: 'Next frame',
                                style: _transportButtonStyle,
                                onPressed: canStep
                                    ? () => unawaited(
                                        _run(
                                          (gateway, session) =>
                                              gateway.previewStep(
                                                session,
                                                ProjectPreviewFrameStep.next,
                                              ),
                                        ),
                                      )
                                    : null,
                                icon: const Icon(
                                  Icons.skip_next_outlined,
                                  size: 18,
                                ),
                              ),
                              if (wide && !widget.compact)
                                IconButton(
                                  key: const ValueKey('preview-skip-forward'),
                                  tooltip: 'Forward 5 seconds (])',
                                  style: _transportButtonStyle,
                                  onPressed: canSeek ? () => seekBy(5) : null,
                                  icon: const Icon(Icons.forward_5, size: 18),
                                ),
                              if (widget.compact)
                                IconButton(
                                  key: const ValueKey('preview-fullscreen'),
                                  tooltip: 'Full screen preview',
                                  style: _transportButtonStyle,
                                  onPressed:
                                      preview == null || preview.width == 0
                                      ? null
                                      : _openFullscreen,
                                  icon: const Icon(Icons.fullscreen, size: 18),
                                ),
                              if (!tight)
                                Expanded(
                                  child:
                                      ValueListenableBuilder<
                                        ProjectRationalTime?
                                      >(
                                        valueListenable: _playheadNotifier,
                                        builder: (context, livePosition, _) {
                                          final position =
                                              _scrubPosition ??
                                              livePosition ??
                                              shownPosition;
                                          return Tooltip(
                                            message: position == null
                                                ? 'Playhead position'
                                                : 'Exact ${position.canonical}'
                                                      '${preview?.presentedTime == null ? '' : ' · presented ${preview!.presentedTime!.canonical}'}',
                                            child: Text(
                                              position == null
                                                  ? '00:00:00:00'
                                                  : _timeFeedback(
                                                      position,
                                                      preview?.presentedTime,
                                                      frameRate,
                                                    ),
                                              key: const ValueKey(
                                                'preview-time-readout',
                                              ),
                                              maxLines: 1,
                                              overflow: TextOverflow.ellipsis,
                                              textAlign: TextAlign.center,
                                              style: const TextStyle(
                                                color: OrColors.textSecondary,
                                                fontFamily: 'monospace',
                                                fontSize: OrType.tinySize,
                                              ),
                                            ),
                                          );
                                        },
                                      ),
                                ),
                              // A 246 px viewer cannot hold three transport buttons
                              // plus a rate label. Flexible keeps the row on the
                              // panel instead of painting the label off its edge.
                              if (tight)
                                _frameRateButton(frameRate, showLabel: false)
                              else
                                Flexible(
                                  child: PopupMenuButton<EditorFrameRateChoice>(
                                    key: const ValueKey('preview-frame-rate'),
                                    tooltip: frameRate == null
                                        ? 'Choose a sequence frame rate to enable playback'
                                        : 'Sequence frame rate (playback and export)',
                                    enabled:
                                        _connected &&
                                        widget.project != null &&
                                        !_busy,
                                    onSelected: (choice) =>
                                        unawaited(_setFrameRate(choice.rate)),
                                    itemBuilder: (context) => [
                                      for (final choice in _rateChoices)
                                        PopupMenuItem(
                                          value: choice,
                                          child: Text(choice.label),
                                        ),
                                    ],
                                    child: SizedBox(
                                      height: _transportControlSize,
                                      child: Padding(
                                        padding: const EdgeInsets.symmetric(
                                          horizontal: 6,
                                        ),
                                        child: Center(
                                          widthFactor: 1,
                                          child: Text(
                                            frameRate == null
                                                ? 'Set frame rate'
                                                : frameRateLabel(frameRate),
                                            key: const ValueKey(
                                              'preview-rate-label',
                                            ),
                                            style: TextStyle(
                                              color: frameRate == null
                                                  ? OrColors.selection
                                                  : OrColors.textSecondary,
                                              fontSize: OrType.tinySize,
                                              fontWeight: frameRate == null
                                                  ? FontWeight.w600
                                                  : FontWeight.w400,
                                            ),
                                          ),
                                        ),
                                      ),
                                    ),
                                  ),
                                ),
                              if (wide && !widget.compact)
                                PopupMenuButton<double>(
                                  key: const ValueKey('preview-speed'),
                                  tooltip: 'Playback speed',
                                  enabled: _connected && !_busy,
                                  onSelected: (speed) =>
                                      unawaited(_setSpeed(speed)),
                                  itemBuilder: (context) =>
                                      _speedMenuItems('preview', _speed),
                                  child: SizedBox(
                                    height: _transportControlSize,
                                    child: Padding(
                                      padding: const EdgeInsets.symmetric(
                                        horizontal: 6,
                                      ),
                                      child: Center(
                                        widthFactor: 1,
                                        child: Text(
                                          '${_speedLabel(_speed)}×',
                                          key: const ValueKey(
                                            'preview-speed-label',
                                          ),
                                          style: TextStyle(
                                            color: _speed == 1
                                                ? OrColors.textSecondary
                                                : OrColors.selection,
                                            fontSize: OrType.tinySize,
                                            fontWeight: _speed == 1
                                                ? FontWeight.w400
                                                : FontWeight.w600,
                                          ),
                                        ),
                                      ),
                                    ),
                                  ),
                                ),
                            ],
                          );
                        },
                      ),
                      if (_error != null)
                        Padding(
                          padding: const EdgeInsets.only(bottom: OrSpacing.x1),
                          child: Text(
                            _error!,
                            key: const ValueKey('preview-error'),
                            maxLines: 2,
                            overflow: TextOverflow.ellipsis,
                            textAlign: TextAlign.center,
                            style: const TextStyle(
                              color: OrColors.danger,
                              fontSize: OrType.tinySize,
                            ),
                          ),
                        ),
                    ],
                  ),
                ),
            ],
          );
        },
      ),
    );
  }
}

class _PreviewRulerPainter extends CustomPainter {
  @override
  void paint(Canvas canvas, Size size) {
    final line = Paint()
      ..color = OrColors.borderStrong
      ..strokeWidth = 1;
    for (var index = 0; index <= 8; index++) {
      final x = size.width * index / 8;
      canvas.drawLine(Offset(x, 0), Offset(x, index.isEven ? 7 : 4), line);
    }
  }

  @override
  bool shouldRepaint(covariant _PreviewRulerPainter oldDelegate) => false;
}

/// Transport readout. A configured sequence rate renders SMPTE-style
/// `HH:MM:SS:FF`; without one it falls back to the clock so the exact rational
/// pair (`0/1 · 0/1`) never leaks into the primary label.
String _timeFeedback(
  ProjectRationalTime position,
  ProjectRationalTime? presentedTime,
  ProjectRationalRate? rate,
) {
  final time = position.secondsForDisplay;
  if (rate != null && rate.numerator > 0 && rate.denominator > 0) {
    return _timecodeLabel(time, rate.numerator / rate.denominator);
  }
  return clockLabel(time);
}

String _timecodeLabel(double seconds, double fps) {
  final rate = fps.round().clamp(1, 1000);
  final frames = (seconds * fps + 1e-6).floor();
  final totalSeconds = frames ~/ rate;
  final ff = frames % rate;
  final hh = totalSeconds ~/ 3600;
  final mm = totalSeconds ~/ 60 % 60;
  final ss = totalSeconds % 60;
  String two(int value) => value.toString().padLeft(2, '0');
  return '${two(hh)}:${two(mm)}:${two(ss)}:${two(ff)}';
}

/// One canvas preset, named by where people publish it and by its pixel size.
/// Title-safe and action-safe areas, rule-of-thirds, and the centre mark.
///
/// The same fractions broadcast and film guides use: action safe keeps 5% off
/// each edge, title safe 10%. They are drawn on top of the video and under the
/// direct-manipulation handles, so a user composing a title sees both the safe
/// area and the text box it must fit in.
class _CompositionGuidesPainter extends CustomPainter {
  const _CompositionGuidesPainter();

  static const _shadow = Color(0x59000000);
  static const _safeLine = Color(0x99F5F5F5);
  static const _thirdsLine = Color(0x40F5F5F5);
  static const _centreLine = Color(0x8C3FC7FF);

  @override
  void paint(Canvas canvas, Size size) {
    if (size.isEmpty) return;
    final shadow = Paint()
      ..color = _shadow
      ..style = PaintingStyle.stroke
      ..strokeWidth = 2;
    final safe = Paint()
      ..color = _safeLine
      ..style = PaintingStyle.stroke
      ..strokeWidth = 1;
    final thirds = Paint()
      ..color = _thirdsLine
      ..style = PaintingStyle.stroke
      ..strokeWidth = 1;
    final centre = Paint()
      ..color = _centreLine
      ..style = PaintingStyle.stroke
      ..strokeWidth = 1.5;

    void frame(Rect rect, Paint paint) {
      if (rect.width <= 0 || rect.height <= 0) return;
      canvas.drawRect(rect, shadow);
      canvas.drawRect(rect, paint);
    }

    frame(Rect.fromLTWH(0, 0, size.width, size.height).deflate(0.5), shadow);
    frame(
      Rect.fromLTWH(
        size.width * 0.05,
        size.height * 0.05,
        size.width * 0.9,
        size.height * 0.9,
      ),
      safe,
    );
    frame(
      Rect.fromLTWH(
        size.width * 0.1,
        size.height * 0.1,
        size.width * 0.8,
        size.height * 0.8,
      ),
      safe,
    );

    for (final fraction in const [1 / 3, 2 / 3]) {
      final x = size.width * fraction;
      final y = size.height * fraction;
      canvas.drawLine(Offset(x, 0), Offset(x, size.height), thirds);
      canvas.drawLine(Offset(0, y), Offset(size.width, y), thirds);
    }

    final centrePoint = Offset(size.width / 2, size.height / 2);
    final arm = (size.shortestSide * 0.02).clamp(6.0, 18.0);
    canvas.drawLine(
      centrePoint.translate(-arm, 0),
      centrePoint.translate(arm, 0),
      centre,
    );
    canvas.drawLine(
      centrePoint.translate(0, -arm),
      centrePoint.translate(0, arm),
      centre,
    );
  }

  @override
  bool shouldRepaint(covariant _CompositionGuidesPainter oldDelegate) => false;
}

class _CanvasOption {
  const _CanvasOption(this.label, this.detail, this.width, this.height);

  final String label;
  final String detail;
  final int width;
  final int height;
}

class _CanvasGroup {
  const _CanvasGroup(this.label, this.options);

  final String label;
  final List<_CanvasOption> options;
}

const _matchFirstClip = _CanvasOption(
  'Match the first clip',
  'Automatic size from the first video clip',
  0,
  0,
);

const _canvasGroups = <_CanvasGroup>[
  _CanvasGroup('Landscape', [
    _CanvasOption('YouTube', '1920 × 1080 · 16:9', 1920, 1080),
    _CanvasOption('HD', '1280 × 720 · 16:9', 1280, 720),
    _CanvasOption('Classic TV', '1440 × 1080 · 4:3', 1440, 1080),
  ]),
  _CanvasGroup('Portrait', [
    _CanvasOption('TikTok, Reels, Shorts', '1080 × 1920 · 9:16', 1080, 1920),
    _CanvasOption('Instagram feed', '1080 × 1350 · 4:5', 1080, 1350),
  ]),
  _CanvasGroup('Square', [
    _CanvasOption('Square post', '1080 × 1080 · 1:1', 1080, 1080),
  ]),
];

const _previewSpeeds = <double>[0.25, 0.5, 0.75, 1, 1.5, 2];

/// `0.5×`, `1.5×`, `2×`: a speed badge reads better as a decimal than as the
/// canonical `3/2` the model stores.
String _speedLabel(double speed) =>
    speed == speed.roundToDouble() ? speed.toInt().toString() : '$speed';

/// The note both speed menus end with.
///
/// One constant, because the two menus offered the same speeds and only one of
/// them carried this note: a person in full screen chose 2x and discovered the
/// behaviour by hearing it. A shared item is the smallest thing that cannot
/// disagree with itself.
///
/// The note used to read "Audio plays at 1× only". It now says what the mixer
/// actually does — the sound is stretched, not resampled, so it keeps its pitch —
/// because a note that describes a limitation this build no longer has is worse
/// than no note: it teaches the person to expect silence and not report the bug
/// when they hear it.
const _speedAudioNote = 'Audio is stretched, so it keeps its pitch';

/// Builds the items both speed menus share.
///
/// [keyPrefix] names each entry for the lanes, and the keys stay `preview-speed*`
/// and `fullscreen-speed*` so existing lanes keep finding what they look for.
List<PopupMenuEntry<double>> _speedMenuItems(
  String keyPrefix,
  double current,
) => [
  for (final option in _previewSpeeds)
    PopupMenuItem<double>(
      key: ValueKey('$keyPrefix-speed-${_speedLabel(option)}'),
      value: option,
      child: Row(
        mainAxisSize: MainAxisSize.min,
        children: [
          SizedBox(
            width: 20,
            child: option == current
                ? const Icon(Icons.check, size: 16, color: OrColors.selection)
                : null,
          ),
          Text('${_speedLabel(option)}×'),
        ],
      ),
    ),
  const PopupMenuDivider(),
  PopupMenuItem<double>(
    enabled: false,
    height: 30,
    child: Text(
      _speedAudioNote,
      style: TextStyle(color: OrColors.textMuted, fontSize: OrType.tinySize),
    ),
  ),
];

/// Canvas control shared by the viewer header and the full-screen transport.
class _CanvasPicker extends StatelessWidget {
  const _CanvasPicker({
    required this.canvas,
    required this.enabled,
    required this.onSelected,
    required this.buttonKey,
    this.labelKey,
    this.tint,
    this.background,
  });

  final ProjectSequenceCanvas? canvas;
  final bool enabled;
  final ValueChanged<ProjectSequenceCanvas?> onSelected;
  final Key buttonKey;
  final Key? labelKey;
  final Color? tint;
  final Color? background;

  @override
  Widget build(BuildContext context) {
    final label = canvas == null
        ? 'Auto'
        : '${canvas!.width} × ${canvas!.height}';
    return PopupMenuButton<_CanvasOption>(
      key: buttonKey,
      tooltip: canvas == null
          ? 'Canvas: match the first clip'
          : 'Canvas: ${canvas!.width} × ${canvas!.height}',
      enabled: enabled,
      onSelected: (option) => onSelected(
        option.width == 0
            ? null
            : ProjectSequenceCanvas(option.width, option.height),
      ),
      itemBuilder: (context) => [
        for (final group in _canvasGroups) ...[
          PopupMenuItem<_CanvasOption>(
            enabled: false,
            height: 26,
            child: Text(
              group.label,
              style: const TextStyle(
                color: OrColors.textMuted,
                fontSize: OrType.tinySize,
                fontWeight: FontWeight.w600,
              ),
            ),
          ),
          for (final option in group.options)
            PopupMenuItem<_CanvasOption>(
              key: ValueKey('preview-canvas-${option.width}x${option.height}'),
              value: option,
              child: _canvasOptionRow(option),
            ),
        ],
        const PopupMenuDivider(),
        PopupMenuItem<_CanvasOption>(
          value: _matchFirstClip,
          child: _canvasOptionRow(_matchFirstClip),
        ),
      ],
      child: Container(
        height: 28,
        padding: const EdgeInsets.symmetric(horizontal: 8),
        margin: const EdgeInsets.only(right: OrSpacing.x1),
        decoration: BoxDecoration(
          color: background ?? OrColors.surface,
          border: Border.all(
            color: canvas == null ? OrColors.borderStrong : OrColors.selection,
          ),
          borderRadius: BorderRadius.circular(OrRadii.small),
        ),
        child: Row(
          mainAxisSize: MainAxisSize.min,
          children: [
            Icon(
              Icons.aspect_ratio,
              size: 14,
              color: tint ?? OrColors.textSecondary,
            ),
            const SizedBox(width: 6),
            Text(
              label,
              key: labelKey,
              style: TextStyle(
                color: tint ?? OrColors.text,
                fontSize: OrType.tinySize,
                fontFeatures: const [FontFeature.tabularFigures()],
              ),
            ),
          ],
        ),
      ),
    );
  }

  Widget _canvasOptionRow(_CanvasOption option) {
    final selected = option.width == 0
        ? canvas == null
        : canvas?.width == option.width && canvas?.height == option.height;
    return SizedBox(
      width: 248,
      child: Row(
        children: [
          SizedBox(
            width: 20,
            child: selected
                ? const Icon(Icons.check, size: 16, color: OrColors.selection)
                : null,
          ),
          Flexible(
            child: Column(
              mainAxisSize: MainAxisSize.min,
              crossAxisAlignment: CrossAxisAlignment.start,
              children: [
                Text(
                  option.label,
                  maxLines: 1,
                  overflow: TextOverflow.ellipsis,
                  style: const TextStyle(fontSize: OrType.metadataSize),
                ),
                Text(
                  option.detail,
                  maxLines: 1,
                  overflow: TextOverflow.ellipsis,
                  style: const TextStyle(
                    color: OrColors.textMuted,
                    fontSize: OrType.tinySize,
                  ),
                ),
              ],
            ),
          ),
        ],
      ),
    );
  }
}

/// Full-screen preview with a transport that fades out while watching.
///
/// The old full-screen view had one close button: no pause, no scrub, no speed
/// and no time. Every control here calls the same viewer methods as the docked
/// transport, so the two can never disagree.
class _FullscreenPreview extends StatefulWidget {
  const _FullscreenPreview({
    required this.textureId,
    required this.preview,
    required this.speed,
    required this.canvas,
    required this.zoom,
    required this.onZoom,
    required this.onClose,
    required this.onPlayPause,
    required this.onSeekBy,
    required this.onScrub,
    required this.onScrubEnd,
    required this.onSpeed,
    required this.onCanvas,
    this.showGuides = false,
  });

  final int textureId;
  final ValueListenable<ProjectPreviewState?> preview;
  final ValueListenable<double> speed;
  final ValueListenable<ProjectSequenceCanvas?> canvas;
  final ValueListenable<ViewerZoomLevel> zoom;
  final ValueChanged<ViewerZoomLevel> onZoom;
  final VoidCallback onClose;
  final VoidCallback onPlayPause;
  final ValueChanged<double> onSeekBy;
  final ValueChanged<double> onScrub;
  final ValueChanged<double> onScrubEnd;
  final ValueChanged<double> onSpeed;
  final ValueChanged<ProjectSequenceCanvas?> onCanvas;
  final bool showGuides;

  @override
  State<_FullscreenPreview> createState() => _FullscreenPreviewState();
}

class _FullscreenPreviewState extends State<_FullscreenPreview> {
  static const _hideDelay = Duration(milliseconds: 2200);

  bool _visible = true;
  bool _scrubbing = false;
  double? _scrubSeconds;
  Timer? _hideTimer;

  @override
  void initState() {
    super.initState();
    widget.preview.addListener(_onPreviewChanged);
    _scheduleHide();
  }

  @override
  void dispose() {
    widget.preview.removeListener(_onPreviewChanged);
    _hideTimer?.cancel();
    super.dispose();
  }

  /// Controls stay put while playback is paused: a paused player with no
  /// visible transport reads as a frozen picture.
  void _onPreviewChanged() {
    if (widget.preview.value?.playing == true) {
      _scheduleHide();
    } else {
      _show();
    }
  }

  void _scheduleHide() {
    _hideTimer?.cancel();
    _hideTimer = Timer(_hideDelay, () {
      if (!mounted || _scrubbing) return;
      if (widget.preview.value?.playing != true) return;
      setState(() => _visible = false);
    });
  }

  void _show() {
    _hideTimer?.cancel();
    if (!_visible) setState(() => _visible = true);
    _scheduleHide();
  }

  void _toggleControls() {
    _hideTimer?.cancel();
    if (_visible) {
      setState(() => _visible = false);
    } else {
      _show();
    }
  }

  @override
  Widget build(BuildContext context) {
    bool allowed() => !orEditableHasFocus();
    return CallbackShortcuts(
      bindings: {
        const SingleActivator(LogicalKeyboardKey.space): () {
          if (allowed()) widget.onPlayPause();
        },
        const SingleActivator(LogicalKeyboardKey.escape): () {
          if (allowed()) widget.onClose();
        },
        const SingleActivator(LogicalKeyboardKey.arrowLeft): () {
          if (allowed()) widget.onSeekBy(-1);
        },
        const SingleActivator(LogicalKeyboardKey.arrowRight): () {
          if (allowed()) widget.onSeekBy(1);
        },
        const SingleActivator(LogicalKeyboardKey.arrowLeft, shift: true): () {
          if (allowed()) widget.onSeekBy(-5);
        },
        const SingleActivator(LogicalKeyboardKey.arrowRight, shift: true): () {
          if (allowed()) widget.onSeekBy(5);
        },
      },
      child: Focus(
        autofocus: true,
        child: MouseRegion(
          onHover: (_) => _show(),
          child: Listener(
            onPointerDown: (_) => _show(),
            child: ColoredBox(
              color: Colors.black,
              child: ValueListenableBuilder<ProjectPreviewState?>(
                valueListenable: widget.preview,
                builder: (context, preview, _) {
                  final end = preview?.contentEnd?.secondsForDisplay ?? 0;
                  final hasRange = end.isFinite && end > 0;
                  final position = preview?.position.secondsForDisplay ?? 0;
                  final shown = (_scrubSeconds ?? position).clamp(0.0, end);
                  final rate = preview?.sequenceFrameRate;
                  final endLabel = hasRange && rate != null
                      ? _timecodeLabel(end, rate.numerator / rate.denominator)
                      : clockLabel(hasRange ? end : 0);
                  // Four 44 px targets, a time readout, an end label and a speed
                  // chip need about 436 px. Measured 2026-12-07 at 320 wide with
                  // a 200 % text setting, the transport row drew `A RenderFlex
                  // overflowed by 148 pixels on the right.` — and in full screen
                  // there is no second surface to fall back on, so what went over
                  // the edge was the way out. The end label and the readout go
                  // first: the scrubber above already says where the playhead is,
                  // and every control a person presses stays.
                  final tight = MediaQuery.sizeOf(context).width < 400;
                  return Stack(
                    fit: StackFit.expand,
                    children: [
                      if (preview != null && preview.width > 0)
                        LayoutBuilder(
                          builder: (context, constraints) {
                            final fitScale = math.min(
                              constraints.maxWidth / preview.width,
                              constraints.maxHeight / preview.height,
                            );
                            return ValueListenableBuilder<ViewerZoomLevel>(
                              valueListenable: widget.zoom,
                              builder: (context, zoom, _) {
                                final ratio = zoom.sourceRatio;
                                final scale = ratio == null || fitScale <= 0
                                    ? 1.0
                                    : (ratio / fitScale).clamp(0.05, 8.0);
                                return Center(
                                  child: Transform.scale(
                                    scale: scale,
                                    alignment: Alignment.center,
                                    child: FittedBox(
                                      fit: BoxFit.contain,
                                      child: SizedBox(
                                        width: preview.width.toDouble(),
                                        height: preview.height.toDouble(),
                                        child: Stack(
                                          fit: StackFit.expand,
                                          children: [
                                            Texture(
                                              key: ValueKey(
                                                'fullscreen-viewer-texture-${widget.textureId}',
                                              ),
                                              textureId: widget.textureId,
                                              filterQuality:
                                                  FilterQuality.medium,
                                            ),
                                            if (widget.showGuides)
                                              const IgnorePointer(
                                                child: CustomPaint(
                                                  key: ValueKey(
                                                    'fullscreen-viewer-guides',
                                                  ),
                                                  painter:
                                                      _CompositionGuidesPainter(),
                                                ),
                                              ),
                                          ],
                                        ),
                                      ),
                                    ),
                                  ),
                                );
                              },
                            );
                          },
                        )
                      else
                        const Center(
                          child: Text(
                            'Preparing preview…',
                            style: TextStyle(color: OrColors.textSecondary),
                          ),
                        ),
                      Positioned.fill(
                        child: GestureDetector(
                          behavior: HitTestBehavior.opaque,
                          onTap: _toggleControls,
                        ),
                      ),
                      Positioned(
                        top: OrSpacing.x2,
                        right: OrSpacing.x2,
                        child: AnimatedOpacity(
                          opacity: _visible ? 1 : 0,
                          duration: const Duration(milliseconds: 150),
                          child: IgnorePointer(
                            ignoring: !_visible,
                            child: Row(
                              children: [
                                ValueListenableBuilder<ViewerZoomLevel>(
                                  valueListenable: widget.zoom,
                                  builder: (context, zoom, _) =>
                                      PopupMenuButton<ViewerZoomLevel>(
                                        key: const ValueKey('fullscreen-zoom'),
                                        tooltip: 'Preview zoom',
                                        initialValue: zoom,
                                        onSelected: widget.onZoom,
                                        iconColor: OrColors.text,
                                        icon: const Icon(Icons.zoom_out_map),
                                        itemBuilder: (context) => [
                                          for (final level
                                              in ViewerZoomLevel.values)
                                            PopupMenuItem<ViewerZoomLevel>(
                                              value: level,
                                              child: Row(
                                                children: [
                                                  Icon(
                                                    level == zoom
                                                        ? Icons
                                                              .radio_button_checked
                                                        : Icons
                                                              .radio_button_unchecked,
                                                    size: 16,
                                                  ),
                                                  const SizedBox(width: 8),
                                                  Text(level.label),
                                                ],
                                              ),
                                            ),
                                        ],
                                      ),
                                ),
                                ValueListenableBuilder<ProjectSequenceCanvas?>(
                                  valueListenable: widget.canvas,
                                  builder: (context, canvas, _) =>
                                      _CanvasPicker(
                                        buttonKey: const ValueKey(
                                          'fullscreen-canvas',
                                        ),
                                        labelKey: const ValueKey(
                                          'fullscreen-canvas-label',
                                        ),
                                        canvas: canvas,
                                        enabled: true,
                                        tint: OrColors.text,
                                        background: OrColors.backgroundRaised
                                            .withValues(alpha: 0.9),
                                        onSelected: widget.onCanvas,
                                      ),
                                ),
                                IconButton(
                                  key: const ValueKey(
                                    'preview-fullscreen-close',
                                  ),
                                  tooltip: 'Exit full screen',
                                  onPressed: widget.onClose,
                                  style: IconButton.styleFrom(
                                    backgroundColor: OrColors.backgroundRaised
                                        .withValues(alpha: 0.9),
                                    foregroundColor: OrColors.text,
                                  ),
                                  icon: const Icon(Icons.close_fullscreen),
                                ),
                              ],
                            ),
                          ),
                        ),
                      ),
                      Positioned(
                        left: 0,
                        right: 0,
                        bottom: 0,
                        child: AnimatedOpacity(
                          opacity: _visible ? 1 : 0,
                          duration: const Duration(milliseconds: 150),
                          child: IgnorePointer(
                            ignoring: !_visible,
                            child: Container(
                              decoration: BoxDecoration(
                                gradient: LinearGradient(
                                  begin: Alignment.topCenter,
                                  end: Alignment.bottomCenter,
                                  colors: [
                                    Colors.transparent,
                                    Colors.black.withValues(alpha: 0.88),
                                  ],
                                ),
                              ),
                              padding: const EdgeInsets.fromLTRB(
                                OrSpacing.x4,
                                OrSpacing.x8,
                                OrSpacing.x4,
                                OrSpacing.x3,
                              ),
                              child: Column(
                                mainAxisSize: MainAxisSize.min,
                                children: [
                                  SliderTheme(
                                    data: SliderTheme.of(context).copyWith(
                                      trackHeight: 3,
                                      activeTrackColor: OrColors.selection,
                                      inactiveTrackColor: OrColors.borderStrong,
                                      thumbColor: OrColors.text,
                                      overlayShape:
                                          const RoundSliderOverlayShape(
                                            overlayRadius: 12,
                                          ),
                                    ),
                                    child: Slider(
                                      key: const ValueKey('fullscreen-scrub'),
                                      min: 0,
                                      max: hasRange ? end : 1,
                                      value: hasRange ? shown : 0,
                                      onChangeStart: hasRange
                                          ? (_) {
                                              _hideTimer?.cancel();
                                              setState(() => _scrubbing = true);
                                            }
                                          : null,
                                      onChanged: hasRange
                                          ? (seconds) {
                                              setState(() {
                                                _scrubbing = true;
                                                _scrubSeconds = seconds;
                                              });
                                              widget.onScrub(seconds);
                                            }
                                          : null,
                                      onChangeEnd: hasRange
                                          ? (seconds) {
                                              setState(() {
                                                _scrubbing = false;
                                                _scrubSeconds = null;
                                              });
                                              widget.onScrubEnd(seconds);
                                              _scheduleHide();
                                            }
                                          : null,
                                    ),
                                  ),
                                  Row(
                                    children: [
                                      _fullscreenButton(
                                        key: const ValueKey(
                                          'fullscreen-skip-back',
                                        ),
                                        tooltip: 'Back 5 seconds',
                                        icon: Icons.replay_5,
                                        onPressed: () => widget.onSeekBy(-5),
                                      ),
                                      _fullscreenButton(
                                        key: const ValueKey('fullscreen-play'),
                                        tooltip: preview?.playing == true
                                            ? 'Pause (Space)'
                                            : 'Play (Space)',
                                        icon: preview?.playing == true
                                            ? Icons.pause
                                            : Icons.play_arrow,
                                        iconSize: 26,
                                        onPressed: widget.onPlayPause,
                                      ),
                                      _fullscreenButton(
                                        key: const ValueKey(
                                          'fullscreen-skip-forward',
                                        ),
                                        tooltip: 'Forward 5 seconds',
                                        icon: Icons.forward_5,
                                        onPressed: () => widget.onSeekBy(5),
                                      ),
                                      if (!tight) ...[
                                        const SizedBox(width: OrSpacing.x3),
                                        Flexible(
                                          child: Text(
                                            preview == null
                                                ? '00:00:00:00'
                                                : _timeFeedback(
                                                    preview.position,
                                                    preview.presentedTime,
                                                    preview.sequenceFrameRate,
                                                  ),
                                            key: const ValueKey(
                                              'fullscreen-time-readout',
                                            ),
                                            maxLines: 1,
                                            overflow: TextOverflow.ellipsis,
                                            style: const TextStyle(
                                              color: Colors.white,
                                              fontFamily: 'monospace',
                                              fontSize: OrType.metadataSize,
                                            ),
                                          ),
                                        ),
                                        Text(
                                          hasRange ? ' / $endLabel' : '',
                                          style: const TextStyle(
                                            color: OrColors.textSecondary,
                                            fontFamily: 'monospace',
                                            fontSize: OrType.tinySize,
                                          ),
                                        ),
                                      ],
                                      const Spacer(),
                                      ValueListenableBuilder<double>(
                                        valueListenable: widget.speed,
                                        builder: (context, speed, _) =>
                                            PopupMenuButton<double>(
                                              key: const ValueKey(
                                                'fullscreen-speed',
                                              ),
                                              tooltip: 'Playback speed',
                                              onSelected: widget.onSpeed,
                                              itemBuilder: (context) =>
                                                  _speedMenuItems(
                                                    'fullscreen',
                                                    speed,
                                                  ),
                                              child: Container(
                                                height: 28,
                                                padding:
                                                    const EdgeInsets.symmetric(
                                                      horizontal: 8,
                                                    ),
                                                decoration: BoxDecoration(
                                                  color: OrColors
                                                      .backgroundRaised
                                                      .withValues(alpha: 0.9),
                                                  border: Border.all(
                                                    color: speed == 1
                                                        ? OrColors.borderStrong
                                                        : OrColors.selection,
                                                  ),
                                                  borderRadius:
                                                      BorderRadius.circular(
                                                        OrRadii.small,
                                                      ),
                                                ),
                                                child: Center(
                                                  child: Text(
                                                    '${_speedLabel(speed)}×',
                                                    key: const ValueKey(
                                                      'fullscreen-speed-label',
                                                    ),
                                                    style: TextStyle(
                                                      color: speed == 1
                                                          ? OrColors.text
                                                          : OrColors.selection,
                                                      fontSize: OrType.tinySize,
                                                    ),
                                                  ),
                                                ),
                                              ),
                                            ),
                                      ),
                                      const SizedBox(width: OrSpacing.x2),
                                      _fullscreenButton(
                                        key: const ValueKey('fullscreen-close'),
                                        tooltip: 'Exit full screen (Esc)',
                                        icon: Icons.close_fullscreen,
                                        onPressed: widget.onClose,
                                      ),
                                    ],
                                  ),
                                ],
                              ),
                            ),
                          ),
                        ),
                      ),
                    ],
                  );
                },
              ),
            ),
          ),
        ),
      ),
    );
  }

  Widget _fullscreenButton({
    required Key key,
    required String tooltip,
    required IconData icon,
    required VoidCallback onPressed,
    double iconSize = 22,
  }) {
    return IconButton(
      key: key,
      tooltip: tooltip,
      onPressed: onPressed,
      style: IconButton.styleFrom(
        minimumSize: const Size.square(44),
        foregroundColor: Colors.white,
      ),
      icon: Icon(icon, size: iconSize),
    );
  }
}
