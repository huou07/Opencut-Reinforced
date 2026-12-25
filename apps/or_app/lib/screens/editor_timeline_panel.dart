import 'dart:async';
import 'dart:math' as math;

import 'package:flutter/foundation.dart';
import 'package:flutter/gestures.dart';
import 'package:flutter/material.dart';
import 'package:flutter/services.dart';

import '../design/or_colors.dart';
import '../design/or_spacing.dart';
import '../design/or_typography.dart';
import '../motion/motion_library_models.dart';
import '../project/project_diagnostics.dart';
import '../project/project_error_message.dart';
import '../project/project_gateway.dart';
import '../widgets/or_widgets.dart';
import 'clip_motion_presets.dart';
import 'clip_stagger.dart';
import 'editor_labels.dart';
import 'editor_media_preview.dart';
import 'editor_panel_header.dart';
import 'editor_rational_time.dart';
import 'editor_timeline_actions.dart';
import 'editor_timeline_dialogs.dart';
import 'project_diagnostics_dialog.dart';
import 'timeline_edit_target.dart';
import 'timeline_menu_rule.dart';
import 'timeline_project_identity.dart';
import 'editor_timeline_painters.dart';
import '../support/editable_pointer.dart';
import '../support/or_scroll_behavior.dart';
import '../support/pan_inertia.dart';
import '../support/timeline_labels.dart';
import '../support/timeline_layers.dart';
import '../support/timeline_snap.dart';
import '../support/uuid_v4.dart';
import 'editor_timeline_shared.dart';

/// Number of `EditorTimelinePanel` builds, for rebuild-cost tests.
int timelinePanelBuilds = 0;

class EditorTimelinePanel extends StatefulWidget {
  const EditorTimelinePanel({
    super.key,
    this.gateway,
    this.session,
    required this.compact,
    this.guidance,
    this.onMotionAssetDropped,
    required this.previewState,
    this.playheadListenable,
    this.onScrubTo,
    required this.isProjectWorkspace,
    required this.project,
    this.editTarget = TimelineEditTarget.root,
    required this.tracks,
    required this.clipPages,
    required this.markerPage,
    required this.loadingMoreTracks,
    required this.loadingMoreMarkers,
    required this.loading,
    required this.error,
    required this.busy,
    required this.onImportMedia,
    required this.onAddVideoTrack,
    required this.onAddAudioTrack,
    required this.onAddTextTrack,
    required this.onAddCaptionTrack,
    required this.onRemoveTrack,
    required this.onSetTrackState,
    required this.onCreateBus,
    this.onSetBusRoom,
    this.onSetBusLevel,
    this.onSetBusState,
    required this.onMoveTrack,
    required this.onLoadMore,
    required this.onLoadMoreMarkers,
    required this.onRefresh,
    required this.onMoveClip,
    this.onMoveClips,
    required this.onDuplicateClip,
    required this.onResolveSnap,
    required this.onDeleteClip,
    required this.onTrimClip,
    this.onResizeClip,
    required this.onSplitClip,
    this.bladeMode = false,
    this.onCopyClip,
    this.onPasteClip,
    this.onToggleBladeMode,
    this.onShowSequenceContents,
    required this.onSlipClip,
    required this.onRollClip,
    required this.onSlideClip,
    required this.onRippleDeleteClip,
    this.onSetClipReversed,
    this.onSetClipFrozen,
    this.onUpdatePlaybackRate,
    this.onAdjustClipVolume,
    required this.onUpdateTextClip,
    required this.onMoveMarker,
    required this.onRenameMarker,
    required this.onDeleteMarker,
    required this.snapEnabled,
    this.onSnapChanged,
    this.onImportCaptions,
    this.onExportCaptions,
    this.onAddTitle,
    this.onAddCaption,
    this.onInsertSequenceClip,
    this.onRequestMarker,
    required this.onTimelineEditError,
    required this.mediaItems,
    required this.mediaPreviews,
    required this.onAddMediaToTimeline,
    this.onClipSelectionChanged,
    this.onViewChanged,
    this.followPlayheadSuppressed,
  });

  final bool compact;

  /// Reports the timeline's zoom and scroll whenever either one changes.
  ///
  /// The shell remembers a tab's view, and until this existed the panel kept its
  /// zoom in a private field and its scroll in a controller: nothing outside could
  /// see either, so `TabViewState.scroll_pixels` and `zoom_per_mille` were
  /// serialised, bridged and validated and never once written. Reported on change
  /// rather than read at save time because the panel is the only object that knows
  /// when a value MOVED, and a save that polled would have to ask every frame.
  final void Function(double zoom, double scrollPixels)? onViewChanged;

  /// While true (for example during a canvas transform drag), playback follow
  /// yields completely instead of moving the timeline.
  final ValueListenable<bool>? followPlayheadSuppressed;

  /// The guided next step, rendered as the first toolbar item so it can
  /// never change a pane's height.
  final Widget? guidance;

  /// Accepts a dragged motion asset anywhere on the timeline and appends the
  /// materialised clip. Placement is deliberately the track end, not the drop
  /// pixel: a drop cannot silently rewrite existing clip boundaries.
  final Future<void> Function(MotionAssetDragData)? onMotionAssetDropped;

  final ValueListenable<ProjectPreviewState?> previewState;

  /// Optional lightweight playhead clock for smooth Web playback updates
  /// without rebuilding the whole editor shell at the frame rate.
  final ValueListenable<ProjectRationalTime?>? playheadListenable;

  /// Moves the playhead from a ruler scrub gesture.
  ///
  /// Null when no project session owns a preview, which is how the ruler knows
  /// to leave the pointer alone instead of showing a drag affordance that
  /// cannot move anything. A scrub is presentation only: it never opens a
  /// project command, never changes the revision and never enters undo.
  final void Function(ProjectRationalTime position)? onScrubTo;
  final bool isProjectWorkspace;
  final ProjectReadModel? project;

  /// The timeline this panel is showing, and therefore the timeline its edits address.
  ///
  /// ONE value for the whole panel rather than a parameter on each mutation callback: the
  /// panel draws one timeline, and a per-callback scope would let a control address a
  /// timeline the panel is not drawing — with no type error, because every scope is valid
  /// at every call site. The data below ([tracks], [clipPages], [markerPage]) is ALREADY
  /// that timeline's, so the target and the data cannot disagree.
  ///
  /// It is used to decide what to OFFER, not to route the edit: the shell owns the routing
  /// (`_runTimelineEdit`), because routing needs the session and this is a widget.
  final TimelineEditTarget editTarget;

  final ProjectTimelineTracks? tracks;
  final Map<String, ProjectTimelineClipPage> clipPages;
  final ProjectTimelineMarkerPage? markerPage;
  final Set<String> loadingMoreTracks;
  final bool loadingMoreMarkers;
  final bool loading;
  final String? error;
  final bool busy;
  final VoidCallback? onImportMedia;
  final VoidCallback? onAddVideoTrack;
  final VoidCallback? onAddAudioTrack;
  final VoidCallback? onAddTextTrack;
  final VoidCallback? onAddCaptionTrack;
  final Future<void> Function(ProjectReadModel, ProjectTimelineTrack)?
  onRemoveTrack;
  final Future<void> Function(
    ProjectReadModel,
    ProjectTimelineTrack,
    ProjectTimelineTrackState,
  )?
  onSetTrackState;

  /// Creates a named bus and returns it, so the mixer can select the group it just
  /// made instead of asking which entry is new.
  final Future<ProjectAudioBus?> Function(ProjectReadModel, String)?
  onCreateBus;

  /// Changes the room on a group tracks already feed.
  final Future<void> Function(ProjectReadModel, String, int, int)? onSetBusRoom;

  /// Changes a group's own fader/pan while keeping its stages and mute/solo.
  final Future<void> Function(ProjectReadModel, String, int, int)?
  onSetBusLevel;

  /// Silences a group, or auditions it, keeping everything else it holds.
  final Future<void> Function(ProjectReadModel, String, bool, bool)?
  onSetBusState;
  final Future<void> Function(ProjectReadModel, ProjectTimelineTrack, int)?
  onMoveTrack;
  final ValueChanged<String>? onLoadMore;
  final VoidCallback? onLoadMoreMarkers;
  final VoidCallback? onRefresh;
  final Future<void> Function(
    ProjectReadModel,
    ProjectTimelineClip,
    String,
    ProjectRationalTime,
  )?
  onMoveClip;

  /// Moves the whole selection on [String] track by one delta in one command.
  final Future<void> Function(
    ProjectReadModel,
    String,
    List<String>,
    ProjectRationalTime,
  )?
  onMoveClips;
  final Future<void> Function(
    ProjectReadModel,
    ProjectTimelineTrack,
    ProjectTimelineClip,
  )?
  onDuplicateClip;
  final Future<ProjectTimelineSnapResult> Function(
    ProjectReadModel project,
    ProjectTimelineSnapOperation operation,
    String clipId,
    String? targetTrackId,
    ProjectRationalTime targetTime,
  )?
  onResolveSnap;
  final Future<void> Function(ProjectReadModel, ProjectTimelineClip)?
  onDeleteClip;
  final Future<void> Function(
    ProjectReadModel,
    ProjectTimelineClip,
    ProjectTimelineTrimEdge,
    ProjectRationalTime,
    bool ripple,
  )?
  onTrimClip;
  final Future<void> Function(
    ProjectReadModel,
    ProjectTimelineClip,
    ProjectTimelineTrimEdge,
    ProjectRationalTime,
  )?
  onResizeClip;
  final Future<void> Function(
    ProjectReadModel,
    ProjectTimelineClip,
    ProjectRationalTime,
  )?
  onSplitClip;

  /// Blade mode turns a click on a clip into a split at the pointer.
  final bool bladeMode;
  final void Function(
    ProjectReadModel project,
    ProjectTimelineTrack track,
    ProjectTimelineClip clip,
  )?
  onCopyClip;
  final void Function(
    ProjectReadModel project,
    ProjectTimelineTrack track,
    ProjectRationalTime position,
  )?
  onPasteClip;
  final VoidCallback? onToggleBladeMode;

  /// Shows what a compound clip's sequence holds.
  ///
  /// Absent rather than inert with no session: a menu item that opens nothing is how a
  /// person learns to distrust the menu.
  final ValueChanged<ProjectTimelineClip>? onShowSequenceContents;
  final Future<void> Function(
    ProjectReadModel,
    ProjectTimelineClip,
    ProjectRationalTime,
  )?
  onSlipClip;
  final Future<void> Function(
    ProjectReadModel,
    ProjectTimelineClip,
    ProjectRationalTime,
  )?
  onRollClip;
  final Future<void> Function(
    ProjectReadModel,
    ProjectTimelineClip,
    ProjectRationalTime,
  )?
  onSlideClip;
  final Future<void> Function(ProjectReadModel, ProjectTimelineClip)?
  onRippleDeleteClip;

  /// Flips the direction of one media clip; the clip menu offers it beside
  /// Duplicate so reversal does not require opening the inspector.
  final Future<ProjectReadModel?> Function(
    ProjectReadModel expected,
    String trackId,
    String clipId,
    bool reversed,
  )?
  onSetClipReversed;
  final Future<void> Function(
    ProjectReadModel project,
    String trackId,
    String clipId,
    bool frozen,
  )?
  onSetClipFrozen;
  final Future<ProjectReadModel?> Function(
    ProjectReadModel project,
    String trackId,
    String clipId,
    ProjectRationalRate rate,
  )?
  onUpdatePlaybackRate;
  final Future<void> Function(ProjectReadModel, String, String)?
  onAdjustClipVolume;
  final Future<void> Function(
    ProjectReadModel,
    ProjectTimelineTrack,
    ProjectTimelineClip,
    ProjectRationalTime,
    ProjectTimelineTextContent,
  )?
  onUpdateTextClip;
  final Future<void> Function(
    ProjectReadModel,
    ProjectTimelineMarker,
    ProjectRationalTime,
  )?
  onMoveMarker;
  final Future<void> Function(ProjectReadModel, ProjectTimelineMarker, String)?
  onRenameMarker;
  final Future<void> Function(ProjectReadModel, ProjectTimelineMarker)?
  onDeleteMarker;
  final bool snapEnabled;
  final ValueChanged<String>? onTimelineEditError;
  final List<ProjectMediaItem> mediaItems;
  final Map<String, ProjectMediaPreview> mediaPreviews;
  final Future<void> Function(
    ProjectReadModel,
    ProjectMediaItem,
    String,
    ProjectRationalTime,
    ProjectRationalTime,
    ProjectRationalTime,
    String,
  )?
  onAddMediaToTimeline;
  final void Function(
    String? trackId,
    String? clipId,
    ProjectTimelineTrackKind? kind,
  )?
  onClipSelectionChanged;

  /// The gateway and session the stagger action writes through.
  ///
  /// Both are optional so the many layout tests can build the panel without a
  /// project host; the action is only offered when they are present.
  final ProjectGateway? gateway;
  final ProjectSessionHandle? session;

  /// Snapping and the creation menu live in this zone's single control row.
  final ValueChanged<bool>? onSnapChanged;
  final VoidCallback? onImportCaptions;
  final VoidCallback? onExportCaptions;
  final VoidCallback? onAddTitle;
  final VoidCallback? onAddCaption;

  /// Places a compound clip: a clip whose picture is a sequence the project holds.
  ///
  /// Absent when the screen cannot place one (no gateway, or a read-only
  /// viewer), which is why the menu entry is conditional rather than disabled.
  final VoidCallback? onInsertSequenceClip;

  /// Opens the labelled marker dialog; the panel does not invent marker names.
  final VoidCallback? onRequestMarker;

  @override
  State<EditorTimelinePanel> createState() => EditorTimelinePanelState();
}

class EditorTimelinePanelState extends State<EditorTimelinePanel>
    with WidgetsBindingObserver {
  /// What the add menu offers at the level this panel is drawing.
  ///
  /// Derived rather than stored, for the reason the edit target is: it is a function of what
  /// the screen handed this panel, and a stored copy would go stale the first time a session
  /// appeared and a handler went from null to a function.
  TimelineMenuItems get _menuItems => menuItemsFor(widget);
  final Map<String, GlobalKey> _laneKeys = {};
  final FocusNode _timelineFocusNode = FocusNode(debugLabel: 'Timeline');

  final ScrollController _horizontalController = ScrollController();
  final ScrollController _verticalController = ScrollController();
  _TimelinePointerGesture? _gesture;
  _TimelineSnapGuide? _snapGuide;
  final PanVelocitySampler _panVelocitySampler = PanVelocitySampler();
  Stopwatch? _panStopwatch;

  /// Notifies only the clip layers when a move/trim drag advances, so pointer
  /// moves do not rebuild the whole timeline panel (headers, toolbar, ruler).
  final ValueNotifier<int> _gestureTick = ValueNotifier(0);
  final _ClipPreviewImageCache _clipPreviewImages = _ClipPreviewImageCache();
  Timer? _viewReportTimer;

  /// Mobile portrait hides the full track header column by default and shows
  /// compact sticky lane pills instead; this toggle restores the full column.
  bool _compactHeaderExpanded = false;

  /// Session-local track display names chosen from the compact track sheet.
  final Map<String, String> _trackAliases = {};

  /// True while a drag on empty lane space is panning the timeline viewport.
  bool _panning = false;
  String? _selectedClipId;

  /// The track the owner last selected. Distinct from the track that holds the
  /// selected clip: an empty track can be the paste target while no clip is
  /// selected, so keyboard paste needs a track of its own to land on.
  String? _activeTrackId;

  /// The full selection. `_selectedClipId` stays the primary clip (the one the
  /// inspector edits); this set is what bulk verbs act on.
  final Set<String> _selectedClipIds = <String>{};
  double _timelineZoom = 1;
  double _pixelsPerSecond = 64;

  /// True while a staggered entrance is being written clip by clip.
  bool _staggering = false;
  bool _batchBusy = false;
  bool _fitTimelineToView = false;
  int _gestureToken = 0;

  /// The time the pointer is scrubbing to, while it is dragging.
  ///
  /// The preview round-tripped every earlier target, so the playhead follows
  /// the pointer directly and only falls back to the committed preview position
  /// once that position has caught up (see [_onPreviewStateChanged]).
  ProjectRationalTime? _scrubPosition;
  bool _scrubbing = false;
  final ValueNotifier<ProjectRationalTime?> _playhead = ValueNotifier(null);

  /// Last non-null preview content end, retained across a transient null state
  /// so a revision refresh cannot shrink the canvas for one frame and clamp the
  /// horizontal scroll to another place. Reset only when the project identity
  /// changes.
  double? _lastPreviewContentEnd;

  /// Width of the horizontal viewport excluding the track header column when it
  /// is visible. This is the denominator for the playhead follow margins.
  double _timelineViewportWidth = 0;

  /// Edge-anchored continuous follow state. Engaged only while the preview is
  /// actually playing; pause/manual pan/scrub/clip drag disengage it.
  bool _followingPlayhead = false;
  double _followAnchorFraction = 0.72;
  static const double _followRightTrigger = 0.78;
  static const double _followRightAnchor = 0.72;
  static const double _followLeftTrigger = 0.10;
  static const double _followLeftAnchor = 0.18;
  static const double _followSmoothing = 0.25;

  @override
  void initState() {
    super.initState();
    WidgetsBinding.instance.addObserver(this);
    _playhead.value =
        widget.playheadListenable?.value ?? widget.previewState.value?.position;
    _lastPreviewContentEnd =
        widget.previewState.value?.contentEnd?.secondsForDisplay;
    widget.previewState.addListener(_onPreviewStateChanged);
    widget.playheadListenable?.addListener(_onPlayheadNotifierChanged);
    _horizontalController.addListener(_onHorizontalScroll);
  }

  @override
  void didChangeMetrics() {
    _stopPanBallistic();
  }

  void _stopPanBallistic() {
    for (final controller in [_horizontalController, _verticalController]) {
      if (!controller.hasClients) continue;
      final position = controller.position;
      if (position is ScrollPositionWithSingleContext) {
        position.jumpTo(position.pixels);
      }
    }
  }

  void _handleTimelinePointerSignal(PointerSignalEvent event) {
    if (event is! PointerScrollEvent) return;
    final scroll = event.scrollDelta;
    if (scroll == Offset.zero) return;
    final keyboard = HardwareKeyboard.instance;
    final zoomModifier = keyboard.isControlPressed || keyboard.isMetaPressed;
    GestureBinding.instance.pointerSignalResolver.register(event, (
      PointerSignalEvent resolved,
    ) {
      if (resolved is! PointerScrollEvent) return;
      final delta = resolved.scrollDelta.dy != 0
          ? resolved.scrollDelta.dy
          : resolved.scrollDelta.dx;
      if (delta == 0) return;
      _followingPlayhead = false;
      _stopPanBallistic();
      if (zoomModifier) {
        final factor = math.exp(-delta / 360.0);
        _changeTimelineZoom(_timelineZoom * factor);
      } else {
        _panControllerBy(_horizontalController, delta);
      }
      resolved.respond(allowPlatformDefault: false);
    });
  }

  void _onPreviewStateChanged() {
    final state = widget.previewState.value;
    if (state == null) {
      // A transient null (identity change or a refresh passing through empty)
      // must not blank the playhead or shrink the canvas for a frame.
      _followingPlayhead = false;
      return;
    }
    final end = state.contentEnd?.secondsForDisplay;
    if (end != null && end.isFinite && end > 0) {
      _lastPreviewContentEnd = end;
    }
    final scrub = _scrubPosition;
    if (scrub == null || _scrubbing) {
      _syncPlayhead();
      _followPlayheadIfPlaying();
      return;
    }
    final position = state.position;
    // Playback moving on is a newer intent than the finished scrub, so the
    // preview wins just as soon as it is at the scrubbed time.
    if (state.playing || compareProjectRational(position, scrub) == 0) {
      if (mounted) setState(() => _scrubPosition = null);
    }
    _syncPlayhead();
    _followPlayheadIfPlaying();
  }

  /// Keeps the playhead inside the horizontal viewport while preview playback
  /// is running. The timeline only moves once the playhead crosses the right
  /// edge threshold (or is off-screen), then eases toward an edge anchor each
  /// preview tick — no animation per tick, no rebuild, and nothing while
  /// paused, scrubbing, panning or dragging a clip.
  void _followPlayheadIfPlaying() {
    final state = widget.previewState.value;
    if (state?.playing != true) {
      _followingPlayhead = false;
      return;
    }
    if (widget.followPlayheadSuppressed?.value == true) {
      _followingPlayhead = false;
      return;
    }
    if (_scrubbing || _panning || _gesture != null) return;
    final position = _playhead.value;
    final seconds = position?.secondsForDisplay;
    final pixelsPerSecond = _pixelsPerSecond;
    final viewportWidth = _timelineViewportWidth;
    if (seconds == null ||
        !seconds.isFinite ||
        seconds < 0 ||
        pixelsPerSecond <= 0 ||
        viewportWidth <= 0 ||
        !_horizontalController.hasClients) {
      return;
    }
    final scroll = _horizontalController.position;
    final maxOffset = scroll.maxScrollExtent;
    if (maxOffset <= 0) return;
    final offset = scroll.pixels;
    final playheadX = seconds * pixelsPerSecond;
    final rightEdge = offset + viewportWidth;
    if (!_followingPlayhead) {
      final pastRight =
          playheadX > offset + viewportWidth * _followRightTrigger;
      final offLeft = playheadX < offset;
      final pastLeftTrigger =
          playheadX < offset + viewportWidth * _followLeftTrigger;
      if (!pastRight && !offLeft && !pastLeftTrigger) return;
      _followingPlayhead = true;
      _followAnchorFraction = pastRight
          ? _followRightAnchor
          : _followLeftAnchor;
    } else if (playheadX < offset - 1) {
      // Loop/replay or a preview seek back behind the viewport: re-anchor near
      // the left edge instead of dragging the timeline backward for the whole
      // sequence.
      _followAnchorFraction = _followLeftAnchor;
    } else if (playheadX > rightEdge + viewportWidth) {
      _followAnchorFraction = _followRightAnchor;
    }
    var target = playheadX - viewportWidth * _followAnchorFraction;
    target = target.clamp(0.0, maxOffset).toDouble();
    final delta = target - offset;
    if (delta.abs() < 0.25) return;
    final maxStep = viewportWidth * 0.20;
    final step = (delta * _followSmoothing).clamp(-maxStep, maxStep);
    if (step.abs() < 0.05) return;
    final next = (offset + step).clamp(0.0, maxOffset).toDouble();
    scroll.jumpTo(next);
  }

  void _onPlayheadNotifierChanged() {
    _syncPlayhead();
    _followPlayheadIfPlaying();
  }

  void _syncPlayhead() {
    final next =
        _scrubPosition ??
        widget.playheadListenable?.value ??
        widget.previewState.value?.position;
    final current = _playhead.value;
    if (current == null && next == null) return;
    if (current != null &&
        next != null &&
        compareProjectRational(current, next) == 0) {
      return;
    }
    _playhead.value = next;
  }

  @override
  void didUpdateWidget(covariant EditorTimelinePanel oldWidget) {
    super.didUpdateWidget(oldWidget);
    if (oldWidget.playheadListenable != widget.playheadListenable) {
      oldWidget.playheadListenable?.removeListener(_onPlayheadNotifierChanged);
      widget.playheadListenable?.addListener(_onPlayheadNotifierChanged);
      _syncPlayhead();
    }
    if (oldWidget.previewState != widget.previewState) {
      oldWidget.previewState.removeListener(_onPreviewStateChanged);
      widget.previewState.addListener(_onPreviewStateChanged);
      _lastPreviewContentEnd =
          widget.previewState.value?.contentEnd?.secondsForDisplay;
      _syncPlayhead();
    }
    if (oldWidget.onViewChanged != widget.onViewChanged) {
      _reportedZoom = null;
      _reportedPixels = null;
      _reportTimelineView(immediate: true);
    }
    final previousProject = oldWidget.project;
    final nextProject = widget.project;
    final projectChanged = previousProject?.revision != nextProject?.revision;
    final projectIdentityChanged = timelineProjectIdentityChanged(
      previousProject,
      nextProject,
    );
    if (projectChanged) {
      // A revision change can be a canvas transform commit. Cancel an in-flight
      // timeline drag so it cannot commit against a stale snapshot, but never
      // clear the scrub/playhead state or touch either scroll controller: the
      // transform is not a timeline relocation.
      _cancelGesture();
    }
    if (projectIdentityChanged) {
      // Clip ids are project-scoped, so a different project must not inherit
      // the previous one's multi-selection.
      _selectedClipId = null;
      _selectedClipIds.clear();
      _activeTrackId = null;
      _scrubPosition = null;
      _scrubbing = false;
      _lastPreviewContentEnd = null;
      _followingPlayhead = false;
      _syncPlayhead();
      _timelineZoom = 1;
      _fitTimelineToView = false;
      if (_horizontalController.hasClients) _horizontalController.jumpTo(0);
    }
  }

  @override
  void dispose() {
    WidgetsBinding.instance.removeObserver(this);
    _viewReportTimer?.cancel();
    _viewReportTimer = null;
    widget.previewState.removeListener(_onPreviewStateChanged);
    widget.playheadListenable?.removeListener(_onPlayheadNotifierChanged);
    _playhead.dispose();
    _gestureTick.dispose();
    _gestureToken++;
    _timelineFocusNode.dispose();
    _horizontalController.dispose();
    _verticalController.dispose();
    super.dispose();
  }

  @override
  Widget build(BuildContext context) {
    assert(() {
      timelinePanelBuilds += 1;
      return true;
    }());

    final timeline = RepaintBoundary(
      key: const ValueKey('timeline-repaint-boundary'),
      child: ScrollConfiguration(
        behavior: const OrPanScrollBehavior(),
        child: _buildTimeline(context),
      ),
    );
    final drop = widget.onMotionAssetDropped;
    if (drop == null) return timeline;
    return DragTarget<MotionAssetDragData>(
      key: const ValueKey('timeline-motion-drop'),
      // The release pixel is turned into a timeline time HERE, where the lanes and
      // their scroll offsets live, and carried on the payload. The handler that
      // renders the clip is downstream of this panel and has no way to measure a
      // gesture that has already ended.
      onAcceptWithDetails: (details) => unawaited(
        drop(_motionDropAt(details.data, details.offset) ?? details.data),
      ),
      builder: (context, candidates, rejected) => Stack(
        children: [
          timeline,
          if (candidates.isNotEmpty)
            Positioned.fill(
              child: IgnorePointer(
                child: Container(
                  color: OrColors.focus.withValues(alpha: 0.08),
                  alignment: Alignment.center,
                  child: Container(
                    padding: const EdgeInsets.symmetric(
                      horizontal: OrSpacing.x3,
                      vertical: OrSpacing.x2,
                    ),
                    decoration: BoxDecoration(
                      color: OrColors.surfaceSelected,
                      borderRadius: BorderRadius.circular(OrRadii.control),
                      border: Border.all(color: OrColors.focus),
                    ),
                    child: const Text(
                      'Drop to add the motion clip',
                      style: TextStyle(
                        color: OrColors.text,
                        fontSize: OrType.tinySize,
                      ),
                    ),
                  ),
                ),
              ),
            ),
        ],
      ),
    );
  }

  Widget _buildTimeline(BuildContext context) {
    final preview = widget.previewState.value;
    return Container(
      key: const ValueKey('editor-timeline-region'),
      width: double.infinity,
      decoration: const BoxDecoration(
        color: OrColors.backgroundRaised,
        border: Border(bottom: BorderSide(color: OrColors.border)),
      ),
      child: Column(
        children: [
          if (widget.isProjectWorkspace && !widget.compact)
            const EditorPanelHeader(
              key: ValueKey('editor-timeline-header'),
              title: 'Timeline',
              height: 32,
            ),
          if (!widget.isProjectWorkspace)
            Expanded(
              child: Column(
                children: [
                  // The frozen preview names every zone; the project
                  // workspace does not, because a working editor is identified
                  // by its content rather than by labels.
                  const EditorPanelHeader(
                    title: 'Timeline',
                    height: 32,
                    trailing: OrBadge('Developer Preview'),
                  ),
                  TimelineEmptyRuler(compact: widget.compact),
                  const Expanded(
                    child: Column(
                      children: [
                        Expanded(child: TimelineEmptyLane()),
                        Divider(height: 1),
                        Expanded(child: TimelineEmptyLane()),
                        Divider(height: 1),
                        Expanded(child: TimelineEmptyLane()),
                      ],
                    ),
                  ),
                  Padding(
                    padding: const EdgeInsets.symmetric(vertical: OrSpacing.x2),
                    child: Text(
                      'Timeline engine not implemented',
                      style: TextStyle(
                        color: OrColors.textMuted,
                        fontSize: OrType.tinySize,
                      ),
                    ),
                  ),
                ],
              ),
            )
          else
            Expanded(child: _buildProjectTimeline(context, preview)),
        ],
      ),
    );
  }

  /// Moves the playhead to [position] from a ruler or lane gesture.
  ///
  /// The pointer emits far more targets than a frame can be rendered for, so a
  /// move smaller than half a pixel changes nothing the user can see and is
  /// dropped before it reaches the preview.
  /// The pointer's playhead position, snapping to a timeline marker when
  /// snapping is on.
  ///
  /// Cuts are made at the playhead, so beat-aligned cuts need the playhead to
  /// catch a detected beat marker the same way a clip edge does. The 250 ms
  /// tolerance is `timeline.snap`'s own threshold; the marker's exact rational
  /// time is used rather than a rounded millisecond so the cut lands on the
  /// marker without drift.
  void _scrubAt(ProjectRationalTime position) {
    final onScrubTo = widget.onScrubTo;
    if (onScrubTo == null) return;
    _followingPlayhead = false;
    final end = widget.previewState.value?.contentEnd;
    var target = position;
    if (target.numerator < BigInt.zero) {
      target = ProjectRationalTime(BigInt.zero, 1);
    } else if (end != null && compareProjectRational(target, end) > 0) {
      // Seeking past the last frame leaves the preview with nothing to show,
      // so every scrub surface stops at the sequence end.
      target = end;
    }
    var snappedMarker = widget.snapEnabled
        ? snapPlayheadToMarker(
            target,
            widget.markerPage?.items ?? const <ProjectTimelineMarker>[],
          ).marker
        : null;
    if (snappedMarker != null) {
      target = snappedMarker.timelineTime;
    }
    final firstTrackId = widget.tracks?.items.isNotEmpty == true
        ? widget.tracks!.items.first.trackId
        : '';
    final snapGuide = snappedMarker == null
        ? (_snapGuide?.targetKind == ProjectTimelineSnapTargetKind.marker
              ? null
              : _snapGuide)
        : _TimelineSnapGuide(
            trackId: firstTrackId,
            time: snappedMarker.timelineTime,
            targetKind: ProjectTimelineSnapTargetKind.marker,
            markerId: snappedMarker.markerId,
          );
    final previous = _scrubPosition;
    final snapChanged = !identical(snapGuide, _snapGuide);
    if (_scrubbing &&
        previous != null &&
        (target.secondsForDisplay - previous.secondsForDisplay).abs() <
            0.5 / math.max(1.0, _pixelsPerSecond)) {
      if (snapChanged) {
        setState(() => _snapGuide = snapGuide);
      }
      return;
    }
    // The playhead itself is a ValueListenable; only a snap-guide change
    // needs to rebuild the panel, so scrubbing does not rebuild every lane.
    _scrubbing = true;
    _scrubPosition = target;
    if (snapChanged) {
      setState(() => _snapGuide = snapGuide);
    } else {
      _snapGuide = snapGuide;
    }
    _syncPlayhead();
    onScrubTo(target);
  }

  void _endScrub() {
    if (!_scrubbing) return;
    setState(() {
      _scrubbing = false;
      if (_snapGuide?.targetKind == ProjectTimelineSnapTargetKind.marker) {
        _snapGuide = null;
      }
    });
    _syncPlayhead();
  }

  Widget _buildProjectTimeline(
    BuildContext context,
    ProjectPreviewState? preview,
  ) {
    final snapshot = widget.tracks;
    if (widget.loading && snapshot == null) {
      return const Center(child: CircularProgressIndicator(strokeWidth: 2));
    }
    if (snapshot == null) {
      return Center(
        child: Column(
          mainAxisSize: MainAxisSize.min,
          children: [
            Text(
              widget.error ?? 'The timeline is unavailable.',
              textAlign: TextAlign.center,
              style: const TextStyle(color: OrColors.textSecondary),
            ),
            TextButton.icon(
              onPressed: widget.onRefresh,
              icon: const Icon(Icons.refresh, size: 16),
              label: const Text('Refresh timeline'),
            ),
          ],
        ),
      );
    }
    if (snapshot.items.isEmpty && (widget.markerPage?.items.isEmpty ?? true)) {
      // This panel gets a small share of a short screen, so the empty state
      // must scroll: it previously overflowed by 154 px at 320x640 and 86 px at
      // 390x844, which is the emulator viewport.
      //
      // The control row is DROPPED when the region cannot hold it, by the same
      // rule the populated branch below already used. It is a fixed 46 px, and
      // the region is not: measured 2026-12-07 at 640x360 — a small laptop
      // window in landscape — the empty timeline was given 37 px and the row
      // overflowed it by 9 px, `A RenderFlex overflowed by 9.0 pixels on the
      // bottom.` Every empty project on such a window opened with a warning
      // stripe instead of a first step. The controls are still reachable
      // through the `+` menu and the panel's own toolbar once anything exists.
      return LayoutBuilder(
        builder: (context, constraints) => Column(
          crossAxisAlignment: CrossAxisAlignment.stretch,
          children: [
            if (constraints.maxHeight >= 60) _timelineViewControls(),
            Expanded(
              child: SingleChildScrollView(
                child: Center(
                  child: Column(
                    mainAxisSize: MainAxisSize.min,
                    children: [
                      const Text(
                        'No timeline tracks',
                        style: TextStyle(
                          color: OrColors.textSecondary,
                          fontSize: OrType.metadataSize,
                          fontWeight: FontWeight.w500,
                        ),
                      ),
                      const SizedBox(height: OrSpacing.x2),
                      if (widget.mediaItems.isEmpty &&
                          widget.isProjectWorkspace &&
                          widget.onImportMedia != null) ...[
                        const Text(
                          'Import a video or audio file to start editing.',
                          textAlign: TextAlign.center,
                          style: TextStyle(
                            color: OrColors.textMuted,
                            fontSize: OrType.metadataCompactSize,
                          ),
                        ),
                        const SizedBox(height: OrSpacing.x2),
                        FilledButton.icon(
                          key: const ValueKey('timeline-empty-import-media'),
                          onPressed: widget.busy ? null : widget.onImportMedia,
                          icon: const Icon(Icons.add, size: 16),
                          label: const Text('Import Media'),
                        ),
                        const SizedBox(height: OrSpacing.x2),
                      ],
                      // One filled action, then quiet text links. Five bordered
                      // buttons competed for the same click and the `+` menu
                      // already lists the rest of the track kinds.
                      Wrap(
                        spacing: OrSpacing.x2,
                        alignment: WrapAlignment.center,
                        children: [
                          TextButton.icon(
                            key: const ValueKey('timeline-empty-add-video'),
                            onPressed: widget.busy
                                ? null
                                : widget.onAddVideoTrack,
                            icon: const Icon(Icons.movie_outlined, size: 16),
                            label: const Text('Add video track'),
                          ),
                          TextButton.icon(
                            key: const ValueKey('timeline-empty-add-audio'),
                            onPressed: widget.busy
                                ? null
                                : widget.onAddAudioTrack,
                            icon: const Icon(
                              Icons.graphic_eq_outlined,
                              size: 16,
                            ),
                            label: const Text('Add audio track'),
                          ),
                        ],
                      ),
                      Text(
                        'More track kinds, titles, captions and markers are in '
                        'the + menu above.',
                        textAlign: TextAlign.center,
                        style: TextStyle(
                          color: OrColors.textMuted,
                          fontSize: OrType.metadataCompactSize,
                        ),
                      ),
                    ],
                  ),
                ),
              ),
            ),
          ],
        ),
      );
    }

    return Focus(
      focusNode: _timelineFocusNode,
      autofocus: true,
      child: LayoutBuilder(
        builder: (context, constraints) {
          final baseLabels = timelineTrackLabels(snapshot.items);
          final labels = _withTrackAliases(baseLabels);
          final compactPortrait = constraints.maxWidth < 600;
          final hideHeaderColumn = compactPortrait && !_compactHeaderExpanded;
          var endSeconds = 0.0;
          for (final page in widget.clipPages.values) {
            for (final clip in page.items) {
              final start = clip.timelineStart.secondsForDisplay;
              final duration = clip.timelineDuration.secondsForDisplay;
              final end = start + duration;
              if (start.isFinite && duration.isFinite && end.isFinite) {
                endSeconds = math.max(endSeconds, end);
              }
            }
          }
          final previewEnd = preview?.contentEnd?.secondsForDisplay;
          if (previewEnd != null && previewEnd.isFinite) {
            endSeconds = math.max(endSeconds, previewEnd);
          } else if (_lastPreviewContentEnd != null) {
            endSeconds = math.max(endSeconds, _lastPreviewContentEnd!);
          }
          for (final marker in widget.markerPage?.items ?? const []) {
            final seconds = marker.timelineTime.secondsForDisplay;
            if (seconds.isFinite) endSeconds = math.max(endSeconds, seconds);
          }
          final displayDuration = math.max(20.0, endSeconds);
          const maximumWidth = 100000.0;
          final trackHeaderWidth = hideHeaderColumn
              ? 0.0
              : _timelineTrackHeaderWidthFor(constraints.maxWidth);
          final viewportWidth = math.max(
            1.0,
            constraints.maxWidth - trackHeaderWidth,
          );
          _timelineViewportWidth = viewportWidth;
          final preferredScale = _fitTimelineToView
              ? viewportWidth / displayDuration
              : 64.0 * _timelineZoom;
          final scale = math.min(
            preferredScale,
            maximumWidth / displayDuration,
          );
          _pixelsPerSecond = scale;
          final canvasWidth = math.max(
            viewportWidth,
            math.min(maximumWidth, displayDuration * scale),
          );
          final tickSeconds = _timelineTickSeconds(
            displayDuration,
            canvasWidth,
          );
          final trackRows = <Widget>[];
          final compactPills = <Widget>[];
          final mediaById = <String, ProjectMediaItem>{};
          for (final media in widget.mediaItems) {
            mediaById.putIfAbsent(media.mediaId, () => media);
          }
          // Where each lane starts, measured from the top of the scrolling
          // canvas. The lane column is a plain stack of fixed heights, so a
          // group join can be drawn across lanes without asking for a render
          // box: the alternative is a layout callback that runs after paint,
          // and a connector that appears one frame late is a connector that
          // flickers every time a clip is dropped.
          final laneTops = <String, double>{};
          var laneTop = _timelineRulerHeight;
          for (var walk = 0; walk < snapshot.items.length; walk += 1) {
            final track = snapshot.items[walk];
            final page = widget.clipPages[track.trackId];
            final laneStart = laneTop;
            laneTops[track.trackId] = laneStart;
            laneTop += _timelineLaneHeight;
            if (page?.nextOffset != null) laneTop += _timelineLoadMoreHeight;
            final loadedCount = page?.items.length ?? 0;
            final countLabel = loadedCount < track.clipCount
                ? '$loadedCount / ${track.clipCount}'
                : '${track.clipCount}';
            final layerNumber = timelineTrackLayerNumber(
              snapshot.items,
              track.trackId,
            );
            final layerUpIndex = timelineTrackLayerTargetIndex(
              snapshot.items,
              track.trackId,
              1,
            );
            final layerDownIndex = timelineTrackLayerTargetIndex(
              snapshot.items,
              track.trackId,
              -1,
            );
            final anySolo = track.kind == ProjectTimelineTrackKind.audio
                ? snapshot.items.any(
                    (item) =>
                        item.kind == ProjectTimelineTrackKind.audio &&
                        item.state.solo,
                  )
                : snapshot.items.any(
                    (item) =>
                        item.kind != ProjectTimelineTrackKind.audio &&
                        item.state.solo,
                  );
            if (hideHeaderColumn) {
              final visual = track.kind != ProjectTimelineTrackKind.audio;
              final active = anySolo
                  ? track.state.solo
                  : (visual ? track.state.visible : !track.state.muted);
              compactPills.add(
                Positioned(
                  left: 2,
                  top: laneStart + 5,
                  width: _compactTrackPillWidth,
                  height: _timelineLaneHeight - 10,
                  child: _CompactTrackPill(
                    track: track,
                    label: labels[track.trackId]!,
                    layerNumber: layerNumber,
                    selected: _activeTrackId == track.trackId,
                    active: active,
                    anySolo: anySolo,
                    onTap: () => unawaited(
                      _showCompactTrackSheet(
                        context,
                        track,
                        baseLabels[track.trackId]!,
                        labels[track.trackId]!,
                        walk,
                        snapshot.items.length,
                        snapshot.items,
                        anySolo,
                      ),
                    ),
                  ),
                ),
              );
            } else {
              trackRows.add(
                _TimelineTrackHeader(
                  track: track,
                  label: labels[track.trackId]!,
                  countLabel: countLabel,
                  layerNumber: layerNumber,
                  layerUpIndex: layerUpIndex,
                  layerDownIndex: layerDownIndex,
                  trackIndex: walk,
                  trackCount: snapshot.items.length,
                  selected: _activeTrackId == track.trackId,
                  onSelect: () => _selectTrack(track.trackId),
                  anySolo: anySolo,
                  busy: widget.busy,
                  project: widget.project,
                  onRemove: widget.onRemoveTrack,
                  onSetState: widget.onSetTrackState,
                  onCreateBus: widget.onCreateBus,
                  onSetBusRoom: widget.onSetBusRoom,
                  onSetBusLevel: widget.onSetBusLevel,
                  onSetBusState: widget.onSetBusState,
                  onMove: widget.onMoveTrack,
                  buses: snapshot.buses,
                ),
              );
              if (page?.nextOffset != null) {
                trackRows.add(
                  _TimelineLoadMoreHeader(
                    trackId: track.trackId,
                    width: trackHeaderWidth,
                    loading: widget.loadingMoreTracks.contains(track.trackId),
                    busy: widget.busy,
                    onLoadMore: widget.onLoadMore,
                  ),
                );
              }
            }
          }

          return Column(
            children: [
              // The fixed-height view controls cannot fit a region this
              // short; drop them rather than overflow an unusable strip.
              if (constraints.maxHeight >= 60) _timelineViewControls(),
              Expanded(
                child: Scrollbar(
                  // The vertical scroll needs its own controller. A Scrollbar
                  // without one reaches for the PrimaryScrollController on
                  // desktop, finds no attached position, and then either
                  // asserts on the next notification or silently paints no
                  // thumb — which is what a user sees as a timeline that
                  // cannot be scrolled with the bar.
                  controller: _verticalController,
                  child: SingleChildScrollView(
                    key: const ValueKey('timeline-vertical-scroll'),
                    controller: _verticalController,
                    child: Listener(
                      behavior: HitTestBehavior.translucent,
                      onPointerDown: (_) => _stopPanBallistic(),
                      onPointerSignal: _handleTimelinePointerSignal,
                      child: Row(
                        crossAxisAlignment: CrossAxisAlignment.start,
                        children: [
                          if (!hideHeaderColumn)
                            SizedBox(
                              width: trackHeaderWidth,
                              child: Column(
                                children: [
                                  const SizedBox(height: _timelineRulerHeight),
                                  ...trackRows,
                                ],
                              ),
                            ),
                          Expanded(
                            child: SizedBox(
                              height: laneTop,
                              child: Stack(
                                children: [
                                  Positioned.fill(
                                    child: Scrollbar(
                                      controller: _horizontalController,
                                      child: SingleChildScrollView(
                                        controller: _horizontalController,
                                        scrollDirection: Axis.horizontal,
                                        child: SizedBox(
                                          width: canvasWidth,
                                          // The joins are drawn ABOVE the lane column
                                          // rather than inside a clip's own stack,
                                          // because the ordinary link is a picture and
                                          // its sound on two different tracks: nothing
                                          // drawn inside one lane can reach the other
                                          // one, which is why the only evidence of a
                                          // group used to be a badge per clip and a
                                          // promise in a tooltip.
                                          child: Stack(
                                            children: [
                                              Column(
                                                children: [
                                                  SizedBox(
                                                    height:
                                                        _timelineRulerHeight,
                                                    child: _TimelineMarkerRuler(
                                                      markers:
                                                          widget
                                                              .markerPage
                                                              ?.items ??
                                                          const [],
                                                      playhead: _playhead,
                                                      contentEnd:
                                                          preview?.contentEnd,
                                                      pixelsPerSecond: scale,
                                                      tickSeconds: tickSeconds,
                                                      width: canvasWidth,
                                                      onScrubTo:
                                                          widget.onScrubTo ==
                                                              null
                                                          ? null
                                                          : _scrubAt,
                                                      onScrubEnd: _endScrub,
                                                      loadingMore: widget
                                                          .loadingMoreMarkers,
                                                      onLoadMore:
                                                          widget
                                                                  .markerPage
                                                                  ?.nextOffset ==
                                                              null
                                                          ? null
                                                          : widget
                                                                .onLoadMoreMarkers,
                                                      busy: widget.busy,
                                                      snapGuide: _snapGuide,
                                                      onOpenMarker: (marker) =>
                                                          unawaited(
                                                            _showTimelineMarkerActions(
                                                              context: context,
                                                              project: widget
                                                                  .project,
                                                              marker: marker,
                                                              onMove: widget
                                                                  .onMoveMarker,
                                                              onRename: widget
                                                                  .onRenameMarker,
                                                              onDelete: widget
                                                                  .onDeleteMarker,
                                                              busy: widget.busy,
                                                            ),
                                                          ),
                                                      onMoveMarker:
                                                          widget.onMoveMarker ==
                                                              null
                                                          ? null
                                                          : (
                                                              marker,
                                                              timelineTime,
                                                            ) =>
                                                                widget
                                                                    .onMoveMarker!(
                                                                  widget
                                                                      .project!,
                                                                  marker,
                                                                  timelineTime,
                                                                ),
                                                    ),
                                                  ),
                                                  for (final track
                                                      in snapshot.items) ...[
                                                    _TimelineTrackLane(
                                                      laneKey: _laneKeys
                                                          .putIfAbsent(
                                                            track.trackId,
                                                            GlobalKey.new,
                                                          ),
                                                      track: track,
                                                      clips:
                                                          widget
                                                              .clipPages[track
                                                                  .trackId]
                                                              ?.items ??
                                                          const [],
                                                      mediaById: mediaById,
                                                      mediaPreviews:
                                                          widget.mediaPreviews,
                                                      width: canvasWidth,
                                                      pixelsPerSecond: scale,
                                                      tickSeconds: tickSeconds,
                                                      playhead: _playhead,
                                                      previewCache:
                                                          _clipPreviewImages,
                                                      gestureTick: _gestureTick,
                                                      readGesture: () =>
                                                          _gesture,
                                                      snapGuide: _snapGuide,
                                                      selectedClipId:
                                                          _selectedClipId,
                                                      selectedClipIds:
                                                          _selectedClipIds,
                                                      bladeMode:
                                                          widget.bladeMode,
                                                      panning: _panning,
                                                      onPanStart: _beginPan,
                                                      onPanUpdate: _panBy,
                                                      onPanEnd: _endPan,
                                                      onPanCancel:
                                                          _endPanCancel,
                                                      // Pressing empty lane space moves the
                                                      // playhead, and the playhead line is
                                                      // itself a drag surface in every lane.
                                                      onScrubTo:
                                                          widget.onScrubTo ==
                                                              null
                                                          ? null
                                                          : _scrubAt,
                                                      onScrubEnd: _endScrub,
                                                      onBladeSplit:
                                                          widget.project ==
                                                                  null ||
                                                              widget.onSplitClip ==
                                                                  null
                                                          ? null
                                                          : (
                                                              clip,
                                                              time,
                                                            ) => unawaited(
                                                              widget
                                                                  .onSplitClip!(
                                                                widget.project!,
                                                                clip,
                                                                time,
                                                              ),
                                                            ),
                                                      onDropMedia:
                                                          widget.onAddMediaToTimeline ==
                                                                  null ||
                                                              widget.project ==
                                                                  null ||
                                                              widget.busy
                                                          ? null
                                                          : (media, position) =>
                                                                _dropMediaOnTrack(
                                                                  track,
                                                                  media,
                                                                  position,
                                                                  scale,
                                                                ),
                                                      onOpenClip: (clip) =>
                                                          _selectClip(
                                                            track,
                                                            clip,
                                                          ),
                                                      onOpenSequenceContents: widget
                                                          .onShowSequenceContents,
                                                      onEditClipText:
                                                          widget.onUpdateTextClip ==
                                                              null
                                                          ? null
                                                          : (clip) => unawaited(
                                                              _editClipText(
                                                                track,
                                                                clip,
                                                              ),
                                                            ),
                                                      onOpenClipMenu:
                                                          (clip, position) =>
                                                              unawaited(
                                                                _showClipMenu(
                                                                  track,
                                                                  clip,
                                                                  position,
                                                                ),
                                                              ),
                                                      onMoveStart:
                                                          track.state.locked
                                                          ? null
                                                          : (clip, details) =>
                                                                _beginMoveGesture(
                                                                  track,
                                                                  clip,
                                                                  details,
                                                                ),
                                                      onMoveUpdate:
                                                          (clip, details) =>
                                                              _updateMoveGesture(
                                                                clip,
                                                                details,
                                                              ),
                                                      onMoveEnd:
                                                          (clip, details) =>
                                                              _endMoveGesture(
                                                                clip,
                                                                details,
                                                              ),
                                                      onMoveCancel:
                                                          _cancelPointerGesture,
                                                      onTrimStart:
                                                          track.state.locked
                                                          ? null
                                                          : (
                                                              clip,
                                                              details,
                                                            ) => _beginTrimGesture(
                                                              track,
                                                              clip,
                                                              ProjectTimelineTrimEdge
                                                                  .start,
                                                              details,
                                                            ),
                                                      onTrimEnd:
                                                          track.state.locked
                                                          ? null
                                                          : (
                                                              clip,
                                                              details,
                                                            ) => _beginTrimGesture(
                                                              track,
                                                              clip,
                                                              ProjectTimelineTrimEdge
                                                                  .end,
                                                              details,
                                                            ),
                                                      onTrimUpdate:
                                                          (clip, details) =>
                                                              _updateTrimGesture(
                                                                clip,
                                                                details,
                                                              ),
                                                      onTrimFinish:
                                                          (clip, details) =>
                                                              _endTrimGesture(
                                                                clip,
                                                                details,
                                                              ),
                                                      onTrimCancel:
                                                          _cancelPointerGesture,
                                                    ),
                                                    if (widget
                                                            .clipPages[track
                                                                .trackId]
                                                            ?.nextOffset !=
                                                        null)
                                                      _TimelineLoadMoreLane(
                                                        width: canvasWidth,
                                                      ),
                                                  ],
                                                ],
                                              ),
                                              Positioned(
                                                key: const ValueKey(
                                                  'timeline-playhead-overlay',
                                                ),
                                                left: 0,
                                                top: _timelineRulerHeight,
                                                bottom: 0,
                                                width: 2,
                                                child: IgnorePointer(
                                                  child: ValueListenableBuilder<ProjectRationalTime?>(
                                                    valueListenable: _playhead,
                                                    builder: (context, playhead, _) {
                                                      final seconds = playhead
                                                          ?.secondsForDisplay;
                                                      if (seconds == null ||
                                                          !seconds.isFinite ||
                                                          seconds < 0 ||
                                                          seconds * scale >
                                                              canvasWidth) {
                                                        return const SizedBox.shrink();
                                                      }
                                                      return Transform.translate(
                                                        offset: Offset(
                                                          seconds * scale,
                                                          0,
                                                        ),
                                                        child:
                                                            const RepaintBoundary(
                                                              child: ColoredBox(
                                                                color: OrColors
                                                                    .selection,
                                                              ),
                                                            ),
                                                      );
                                                    },
                                                  ),
                                                ),
                                              ),
                                              ..._linkedGroupJoins(
                                                snapshot.items,
                                                laneTops,
                                                scale,
                                                canvasWidth,
                                              ),
                                            ],
                                          ),
                                        ),
                                      ),
                                    ),
                                  ),
                                  ...compactPills,
                                ],
                              ),
                            ),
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
    );
  }

  double get _compactTarget =>
      widget.compact ? OrTouchTargets.comfortable : 40.0;

  ButtonStyle get _compactIconStyle => IconButton.styleFrom(
    minimumSize: Size.square(_compactTarget),
    fixedSize: Size.square(_compactTarget),
    padding: EdgeInsets.zero,
    tapTargetSize: MaterialTapTargetSize.shrinkWrap,
  );

  /// One bracket per link group, drawn across the lanes its members live on.
  ///
  /// The badge on a clip says the clip is in a group; this says WHICH clips are
  /// in it. Without it a group of a picture and its sound has two badges and no
  /// visible pairing, so a person has to drag one to find out what moves with
  /// it — and a drag is a change to the project, which is a lot to spend on a
  /// question a line can answer.
  ///
  /// A bracket rather than a line joining the two clip bodies: the members are
  /// usually at different times as well as on different lanes (a picture and a
  /// sound trimmed to it), and a diagonal between two clip centres would cross
  /// every clip in between and read as a relationship with those too.
  List<Widget> _linkedGroupJoins(
    List<ProjectTimelineTrack> tracks,
    Map<String, double> laneTops,
    double pixelsPerSecond,
    double canvasWidth,
  ) {
    final groups = <String, List<(double, double, double, double)>>{};
    for (final track in tracks) {
      final laneTop = laneTops[track.trackId];
      final clips = widget.clipPages[track.trackId]?.items ?? const [];
      if (laneTop == null) continue;
      for (final clip in clips) {
        final link = clip.link;
        if (link == null) continue;
        final start = clip.timelineStart.secondsForDisplay;
        final end = clip.timelineEnd.secondsForDisplay;
        if (!start.isFinite || !end.isFinite || end <= start) continue;
        groups.putIfAbsent(link, () => []).add((
          start * pixelsPerSecond,
          end * pixelsPerSecond,
          laneTop + 5,
          laneTop + 5 + (_timelineLaneHeight - 10),
        ));
      }
    }
    final joins = <Widget>[];
    for (final entry in groups.entries) {
      final members = entry.value;
      // A group of one is a file the engine refuses to read, but a page that
      // has loaded one member of a two-member group is ordinary: drawing a
      // bracket for it would claim a pairing the strip cannot show.
      if (members.length < 2) continue;
      var left = members.first.$1;
      var right = members.first.$2;
      var top = members.first.$3;
      var bottom = members.first.$4;
      for (final member in members) {
        left = math.min(left, member.$1);
        right = math.max(right, member.$2);
        top = math.min(top, member.$3);
        bottom = math.max(bottom, member.$4);
      }
      left = left.clamp(0.0, canvasWidth).toDouble();
      right = right.clamp(0.0, math.max(0.0, canvasWidth)).toDouble();
      if (right - left < 2) continue;
      final runY = bottom + 2;
      joins.add(
        Positioned(
          key: ValueKey('timeline-link-join-${entry.key}'),
          left: left,
          top: top,
          width: right - left,
          height: runY - top + 2,
          child: const IgnorePointer(
            child: CustomPaint(painter: _LinkJoinPainter()),
          ),
        ),
      );
    }
    return joins;
  }

  Map<String, String> _withTrackAliases(Map<String, String> base) {
    if (_trackAliases.isEmpty) return base;
    return {
      for (final entry in base.entries)
        entry.key: _trackAliases[entry.key] ?? entry.value,
    };
  }

  Future<void> _showCompactTrackSheet(
    BuildContext hostContext,
    ProjectTimelineTrack track,
    String codeLabel,
    String label,
    int trackIndex,
    int trackCount,
    List<ProjectTimelineTrack> tracks,
    bool anySolo,
  ) async {
    final project = widget.project;
    final handler = widget.onSetTrackState;
    final removeHandler = widget.onRemoveTrack;
    final canWriteState = !widget.busy && project != null && handler != null;
    final removable =
        track.clipCount == 0 &&
        !widget.busy &&
        project != null &&
        removeHandler != null;
    var localState = track.state;
    var localLabel = label;
    var localAlias = _trackAliases[track.trackId];
    var localTracks = List<ProjectTimelineTrack>.of(tracks);
    var movingLayer = false;
    await showModalBottomSheet<void>(
      context: hostContext,
      useSafeArea: true,
      isScrollControlled: true,
      backgroundColor: OrColors.backgroundRaised,
      shape: const RoundedRectangleBorder(
        borderRadius: BorderRadius.vertical(
          top: Radius.circular(OrRadii.sheet),
        ),
      ),
      builder: (sheetContext) => StatefulBuilder(
        builder: (context, setSheetState) {
          final visual = track.kind != ProjectTimelineTrackKind.audio;
          final active = anySolo
              ? localState.solo
              : (visual ? localState.visible : !localState.muted);
          final kind = trackKindLabel(track.kind);
          void applyState(ProjectTimelineTrackState next) {
            setSheetState(() => localState = next);
            if (canWriteState) {
              unawaited(handler(project, track, next));
            }
          }

          final layerNumber = timelineTrackLayerNumber(
            localTracks,
            track.trackId,
          );
          final layerUpIndex = timelineTrackLayerTargetIndex(
            localTracks,
            track.trackId,
            1,
          );
          final layerDownIndex = timelineTrackLayerTargetIndex(
            localTracks,
            track.trackId,
            -1,
          );
          Future<void> moveLayer(int delta) async {
            if (movingLayer ||
                widget.busy ||
                project == null ||
                widget.onMoveTrack == null) {
              return;
            }
            final target = timelineTrackLayerTargetIndex(
              localTracks,
              track.trackId,
              delta,
            );
            if (target == null) return;
            setSheetState(() => movingLayer = true);
            try {
              await widget.onMoveTrack!(project, track, target);
              if (!sheetContext.mounted) return;
              setSheetState(() {
                localTracks = timelineTracksMoved(
                  localTracks,
                  track.trackId,
                  target,
                );
                movingLayer = false;
              });
            } catch (_) {
              if (sheetContext.mounted) {
                setSheetState(() => movingLayer = false);
              }
            }
          }

          Widget action({
            required Key key,
            required IconData icon,
            required String title,
            String? subtitle,
            VoidCallback? onTap,
            bool danger = false,
          }) {
            final enabled = onTap != null;
            return InkWell(
              key: key,
              onTap: onTap,
              child: ConstrainedBox(
                constraints: const BoxConstraints(minHeight: 48),
                child: Padding(
                  padding: const EdgeInsets.symmetric(
                    horizontal: OrSpacing.x2,
                    vertical: OrSpacing.x1,
                  ),
                  child: Row(
                    children: [
                      Icon(
                        icon,
                        size: 19,
                        color: !enabled
                            ? OrColors.textMuted
                            : danger
                            ? OrColors.danger
                            : OrColors.textSecondary,
                      ),
                      const SizedBox(width: OrSpacing.x3),
                      Expanded(
                        child: Column(
                          mainAxisSize: MainAxisSize.min,
                          crossAxisAlignment: CrossAxisAlignment.start,
                          children: [
                            Text(
                              title,
                              style: TextStyle(
                                color: enabled
                                    ? (danger ? OrColors.danger : OrColors.text)
                                    : OrColors.textMuted,
                                fontSize: OrType.metadataSize,
                                fontWeight: FontWeight.w500,
                              ),
                            ),
                            if (subtitle != null && subtitle.isNotEmpty)
                              Text(
                                subtitle,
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
                ),
              ),
            );
          }

          return SafeArea(
            top: false,
            child: ConstrainedBox(
              constraints: BoxConstraints(
                maxHeight: MediaQuery.sizeOf(context).height * 0.8,
              ),
              child: SingleChildScrollView(
                key: ValueKey('track-pill-sheet-${track.trackId}'),
                padding: const EdgeInsets.fromLTRB(
                  OrSpacing.x2,
                  OrSpacing.x2,
                  OrSpacing.x2,
                  OrSpacing.x3,
                ),
                child: Column(
                  mainAxisSize: MainAxisSize.min,
                  crossAxisAlignment: CrossAxisAlignment.stretch,
                  children: [
                    Row(
                      children: [
                        Container(
                          width: _compactTrackPillWidth,
                          height: 32,
                          alignment: Alignment.center,
                          decoration: BoxDecoration(
                            color: OrColors.surface,
                            borderRadius: BorderRadius.circular(OrRadii.small),
                            border: Border.all(color: OrColors.borderStrong),
                          ),
                          child: Text(
                            localLabel,
                            maxLines: 1,
                            overflow: TextOverflow.ellipsis,
                            style: const TextStyle(
                              fontSize: OrType.tinySize,
                              fontWeight: FontWeight.w700,
                            ),
                          ),
                        ),
                        const SizedBox(width: OrSpacing.x2),
                        Expanded(
                          child: Column(
                            crossAxisAlignment: CrossAxisAlignment.start,
                            children: [
                              Text(
                                localLabel,
                                style: const TextStyle(
                                  color: OrColors.text,
                                  fontSize: OrType.metadataSize,
                                  fontWeight: FontWeight.w600,
                                ),
                              ),
                              Text(
                                '$kind track · ${track.clipCount} clips'
                                ' · ${trackIndex + 1} of $trackCount'
                                '${layerNumber == null ? '' : ' · L$layerNumber'}',
                                style: const TextStyle(
                                  color: OrColors.textMuted,
                                  fontSize: OrType.tinySize,
                                ),
                              ),
                            ],
                          ),
                        ),
                        IconButton(
                          key: ValueKey(
                            'track-pill-sheet-close-${track.trackId}',
                          ),
                          tooltip: 'Close track controls',
                          constraints: const BoxConstraints.tightFor(
                            width: 44,
                            height: 44,
                          ),
                          onPressed: () => Navigator.of(sheetContext).pop(),
                          icon: const Icon(Icons.close, size: 18),
                        ),
                      ],
                    ),
                    const Divider(height: 1),
                    action(
                      key: ValueKey(
                        'track-pill-toggle-enabled-${track.trackId}',
                      ),
                      icon: visual
                          ? (localState.visible
                                ? Icons.visibility_outlined
                                : Icons.visibility_off_outlined)
                          : (localState.muted
                                ? Icons.volume_off_outlined
                                : Icons.volume_up_outlined),
                      title: visual
                          ? (localState.visible ? 'Hide track' : 'Show track')
                          : (localState.muted ? 'Unmute track' : 'Mute track'),
                      subtitle: active
                          ? 'Visible to the preview'
                          : (anySolo ? 'Silenced by solo' : 'Disabled'),
                      onTap: !canWriteState
                          ? null
                          : () => applyState(
                              visual
                                  ? localState.copyWith(
                                      visible: !localState.visible,
                                    )
                                  : localState.copyWith(
                                      muted: !localState.muted,
                                    ),
                            ),
                    ),
                    action(
                      key: ValueKey('track-pill-toggle-lock-${track.trackId}'),
                      icon: localState.locked
                          ? Icons.lock_outline
                          : Icons.lock_open_outlined,
                      title: localState.locked ? 'Unlock track' : 'Lock track',
                      subtitle: localState.locked
                          ? 'Clips cannot be moved or trimmed'
                          : 'Prevent accidental edits',
                      onTap: !canWriteState
                          ? null
                          : () => applyState(
                              localState.copyWith(locked: !localState.locked),
                            ),
                    ),
                    action(
                      key: ValueKey('track-pill-toggle-solo-${track.trackId}'),
                      icon: localState.solo ? Icons.headphones : Icons.hearing,
                      title: localState.solo ? 'Unsolo track' : 'Solo track',
                      subtitle: localState.solo
                          ? 'Playing only the soloed tracks'
                          : 'Audition this track alone',
                      onTap: !canWriteState
                          ? null
                          : () => applyState(
                              localState.copyWith(solo: !localState.solo),
                            ),
                    ),
                    if (track.kind == ProjectTimelineTrackKind.video)
                      action(
                        key: ValueKey(
                          'track-pill-toggle-mutesound-${track.trackId}',
                        ),
                        icon: localState.muted
                            ? Icons.volume_off_outlined
                            : Icons.volume_up_outlined,
                        title: localState.muted ? 'Unmute sound' : 'Mute sound',
                        subtitle: 'Keep the picture, silence its audio',
                        onTap: !canWriteState
                            ? null
                            : () => applyState(
                                localState.copyWith(muted: !localState.muted),
                              ),
                      ),
                    action(
                      key: ValueKey('track-pill-rename-${track.trackId}'),
                      icon: Icons.drive_file_rename_outline,
                      title: 'Rename track…',
                      subtitle: localAlias == null
                          ? 'Currently $codeLabel'
                          : 'Currently $localLabel',
                      onTap: () async {
                        final result = await showDialog<String>(
                          context: sheetContext,
                          builder: (dialogContext) => _TrackRenameDialog(
                            initial: localAlias ?? codeLabel,
                            codeLabel: codeLabel,
                          ),
                        );
                        if (result == null || !mounted) return;
                        final nextAlias =
                            (result.isEmpty || result == codeLabel)
                            ? null
                            : result;
                        setState(() {
                          if (nextAlias == null) {
                            _trackAliases.remove(track.trackId);
                          } else {
                            _trackAliases[track.trackId] = nextAlias;
                          }
                        });
                        setSheetState(() {
                          localAlias = nextAlias;
                          localLabel = nextAlias ?? codeLabel;
                        });
                      },
                    ),
                    if (visual) ...[
                      const Divider(height: 1),
                      Padding(
                        key: ValueKey('track-pill-layer-${track.trackId}'),
                        padding: const EdgeInsets.symmetric(
                          horizontal: OrSpacing.x2,
                          vertical: OrSpacing.x1,
                        ),
                        child: Row(
                          children: [
                            const Icon(
                              Icons.layers_outlined,
                              size: 19,
                              color: OrColors.textSecondary,
                            ),
                            const SizedBox(width: OrSpacing.x3),
                            Expanded(
                              child: Column(
                                mainAxisSize: MainAxisSize.min,
                                crossAxisAlignment: CrossAxisAlignment.start,
                                children: const [
                                  Text(
                                    'Layer',
                                    style: TextStyle(
                                      color: OrColors.text,
                                      fontSize: OrType.metadataSize,
                                      fontWeight: FontWeight.w500,
                                    ),
                                  ),
                                  Text(
                                    'Higher layer renders on top',
                                    maxLines: 1,
                                    overflow: TextOverflow.ellipsis,
                                    style: TextStyle(
                                      color: OrColors.textMuted,
                                      fontSize: OrType.tinySize,
                                    ),
                                  ),
                                ],
                              ),
                            ),
                            _TrackLayerStepper(
                              layerNumber: layerNumber ?? 1,
                              decreaseKey: ValueKey(
                                'track-pill-layer-down-${track.trackId}',
                              ),
                              increaseKey: ValueKey(
                                'track-pill-layer-up-${track.trackId}',
                              ),
                              labelKey: ValueKey(
                                'track-pill-layer-value-${track.trackId}',
                              ),
                              onDecrease:
                                  !movingLayer &&
                                      layerDownIndex != null &&
                                      !widget.busy &&
                                      project != null &&
                                      widget.onMoveTrack != null
                                  ? () => unawaited(moveLayer(-1))
                                  : null,
                              onIncrease:
                                  !movingLayer &&
                                      layerUpIndex != null &&
                                      !widget.busy &&
                                      project != null &&
                                      widget.onMoveTrack != null
                                  ? () => unawaited(moveLayer(1))
                                  : null,
                            ),
                          ],
                        ),
                      ),
                    ],
                    action(
                      key: ValueKey('track-pill-move-up-${track.trackId}'),
                      icon: Icons.arrow_upward,
                      title: 'Move track up',
                      onTap:
                          widget.busy ||
                              widget.onMoveTrack == null ||
                              project == null ||
                              trackIndex <= 0
                          ? null
                          : () {
                              Navigator.of(sheetContext).pop();
                              unawaited(
                                widget.onMoveTrack!(
                                  project,
                                  track,
                                  trackIndex - 1,
                                ),
                              );
                            },
                    ),
                    action(
                      key: ValueKey('track-pill-move-down-${track.trackId}'),
                      icon: Icons.arrow_downward,
                      title: 'Move track down',
                      onTap:
                          widget.busy ||
                              widget.onMoveTrack == null ||
                              project == null ||
                              trackIndex + 1 >= trackCount
                          ? null
                          : () {
                              Navigator.of(sheetContext).pop();
                              unawaited(
                                widget.onMoveTrack!(
                                  project,
                                  track,
                                  trackIndex + 1,
                                ),
                              );
                            },
                    ),
                    const Divider(height: 1),
                    const Padding(
                      padding: EdgeInsets.symmetric(
                        horizontal: OrSpacing.x2,
                        vertical: OrSpacing.x1,
                      ),
                      child: Text(
                        'Add track',
                        style: TextStyle(
                          color: OrColors.textMuted,
                          fontSize: OrType.tinySize,
                          fontWeight: FontWeight.w600,
                        ),
                      ),
                    ),
                    if (widget.onAddVideoTrack != null)
                      action(
                        key: const ValueKey('track-pill-add-video'),
                        icon: Icons.movie_outlined,
                        title: 'Add video track',
                        onTap: widget.busy
                            ? null
                            : () {
                                Navigator.of(sheetContext).pop();
                                widget.onAddVideoTrack?.call();
                              },
                      ),
                    if (widget.onAddAudioTrack != null)
                      action(
                        key: const ValueKey('track-pill-add-audio'),
                        icon: Icons.graphic_eq_outlined,
                        title: 'Add audio track',
                        onTap: widget.busy
                            ? null
                            : () {
                                Navigator.of(sheetContext).pop();
                                widget.onAddAudioTrack?.call();
                              },
                      ),
                    if (widget.onAddTextTrack != null)
                      action(
                        key: const ValueKey('track-pill-add-text'),
                        icon: Icons.title,
                        title: 'Add text track',
                        onTap: widget.busy
                            ? null
                            : () {
                                Navigator.of(sheetContext).pop();
                                widget.onAddTextTrack?.call();
                              },
                      ),
                    if (widget.onAddCaptionTrack != null)
                      action(
                        key: const ValueKey('track-pill-add-caption'),
                        icon: Icons.subtitles_outlined,
                        title: 'Add caption track',
                        onTap: widget.busy
                            ? null
                            : () {
                                Navigator.of(sheetContext).pop();
                                widget.onAddCaptionTrack?.call();
                              },
                      ),
                    if (removable) ...[
                      const Divider(height: 1),
                      action(
                        key: ValueKey('track-pill-remove-${track.trackId}'),
                        icon: Icons.remove_circle_outline,
                        title: 'Remove track',
                        subtitle: 'This track has no clips',
                        danger: true,
                        onTap: () {
                          Navigator.of(sheetContext).pop();
                          unawaited(removeHandler(project, track));
                        },
                      ),
                    ],
                  ],
                ),
              ),
            ),
          );
        },
      ),
    );
  }

  Widget _timelineViewControls() {
    final toolbarSize = MediaQuery.sizeOf(context);
    final narrowToolbar = toolbarSize.width < 400;
    final compactPortrait = toolbarSize.width < 600;
    final selectedClip = _selectedClip;
    final selectedTrack = _selectedTrack;
    final canDuplicate =
        selectedClip != null &&
        selectedTrack != null &&
        !selectedTrack.state.locked &&
        !widget.busy &&
        widget.project != null &&
        widget.onDuplicateClip != null;
    // Split is the most frequent trim operation; it used to live only inside
    // the clip dialog and the ⌘B shortcut. Offer it on the selection strip and
    // disable it honestly when the playhead is outside the selected clip.
    final previewPosition = widget.previewState.value?.position;
    final canSplit =
        selectedClip != null &&
        selectedTrack != null &&
        previewPosition != null &&
        !selectedTrack.state.locked &&
        !widget.busy &&
        widget.project != null &&
        widget.onSplitClip != null &&
        compareProjectRational(previewPosition, selectedClip.timelineStart) >
            0 &&
        compareProjectRational(previewPosition, selectedClip.timelineEnd) < 0;
    final canDelete =
        selectedClip != null &&
        selectedTrack != null &&
        !selectedTrack.state.locked &&
        !widget.busy &&
        widget.project != null &&
        widget.onDeleteClip != null;
    final selectedEntries = _selectedClipEntries();
    final hasSelectedMedia = selectedEntries.any(
      (entry) => entry.$2.contentKind == ProjectTimelineClipContentKind.media,
    );
    final hasSelectedAudioMedia = selectedEntries.any(
      (entry) =>
          entry.$2.contentKind == ProjectTimelineClipContentKind.media &&
          (entry.$2.hasAudio ||
              entry.$1.kind == ProjectTimelineTrackKind.audio),
    );
    final hasSelectedVisualMedia = selectedEntries.any(
      (entry) =>
          entry.$2.contentKind == ProjectTimelineClipContentKind.media &&
          entry.$1.kind != ProjectTimelineTrackKind.audio,
    );
    final hasLiveGateway =
        widget.gateway != null &&
        widget.session != null &&
        widget.project != null;
    var speedLabelRate =
        selectedClip?.playbackRate ?? const ProjectRationalRate(1, 1);
    for (final entry in selectedEntries) {
      if (entry.$2.contentKind == ProjectTimelineClipContentKind.media) {
        speedLabelRate = entry.$2.playbackRate;
        break;
      }
    }
    return Container(
      key: const ValueKey('timeline-toolbar'),
      height: widget.compact ? 46 : 42,
      padding: const EdgeInsets.symmetric(horizontal: OrSpacing.x1),
      decoration: const BoxDecoration(
        color: OrColors.backgroundRaised,
        border: Border(bottom: BorderSide(color: OrColors.border)),
      ),
      child: SingleChildScrollView(
        scrollDirection: Axis.horizontal,
        child: Row(
          mainAxisSize: MainAxisSize.min,
          children: [
            if (selectedClip != null) ...[
              if (_selectedClipIds.length > 1)
                Padding(
                  padding: const EdgeInsets.only(left: OrSpacing.x1),
                  child: Text(
                    '${_selectedClipIds.length} clips',
                    key: const ValueKey('timeline-selection-count'),
                    style: const TextStyle(
                      fontSize: OrType.tinySize,
                      fontWeight: FontWeight.w600,
                      color: OrColors.selection,
                    ),
                  ),
                ),
              Padding(
                padding: const EdgeInsets.only(left: OrSpacing.x1),
                child: Text(
                  _selectedClipStripLabel(selectedClip),
                  key: const ValueKey('timeline-selection-label'),
                  maxLines: 1,
                  overflow: TextOverflow.ellipsis,
                  style: const TextStyle(
                    color: OrColors.text,
                    fontSize: OrType.tinySize,
                    fontWeight: FontWeight.w500,
                  ),
                ),
              ),
              const SizedBox(width: OrSpacing.x2),
              Tooltip(
                message: 'Split at playhead (${shortcutLabel('B')})',
                child: TextButton.icon(
                  key: const ValueKey('timeline-selection-split'),
                  onPressed: canSplit
                      ? () => unawaited(
                          widget.onSplitClip!(
                            widget.project!,
                            selectedClip,
                            previewPosition,
                          ),
                        )
                      : null,
                  icon: const Icon(Icons.content_cut, size: 15),
                  label: const Text('Split at playhead'),
                ),
              ),
              IconButton(
                key: const ValueKey('timeline-selection-duplicate'),
                tooltip: _selectedClipIds.length > 1
                    ? 'Duplicate selected clips'
                    : 'Duplicate clip (${shortcutLabel('D')})',
                visualDensity: VisualDensity.compact,
                onPressed: canDuplicate && !_batchBusy
                    ? () {
                        if (_selectedClipIds.length > 1) {
                          unawaited(_duplicateSelectedClips());
                        } else {
                          _duplicateSelectedClip();
                        }
                      }
                    : null,
                icon: const Icon(Icons.content_copy_outlined, size: 15),
              ),
              IconButton(
                key: const ValueKey('timeline-selection-delete'),
                tooltip: _selectedClipIds.length > 1
                    ? 'Delete selected clips (${deleteShortcutLabel()})'
                    : 'Delete clip (${deleteShortcutLabel()})',
                visualDensity: VisualDensity.compact,
                onPressed: canDelete && !_batchBusy
                    ? () => unawaited(
                        _selectedClipIds.length > 1
                            ? _deleteSelectedClips()
                            : widget.onDeleteClip!(
                                widget.project!,
                                selectedClip,
                              ),
                      )
                    : null,
                icon: const Icon(Icons.delete_outline, size: 16),
              ),
              if (_selectedClipIds.length > 1 && hasLiveGateway)
                TextButton.icon(
                  key: const ValueKey('timeline-selection-ripple-delete'),
                  onPressed: _batchBusy
                      ? null
                      : () => unawaited(_rippleDeleteSelectedClips()),
                  icon: const Icon(Icons.delete_sweep_outlined, size: 15),
                  label: const Text('Ripple delete'),
                ),
              if (_selectedClipIds.length > 1 && hasLiveGateway)
                TextButton.icon(
                  key: const ValueKey('timeline-selection-trim'),
                  onPressed: _batchBusy
                      ? null
                      : () => unawaited(_trimSelectedClips()),
                  icon: const Icon(Icons.straighten, size: 15),
                  label: const Text('Trim'),
                ),
              if (_selectedClipIds.length > 1 &&
                  hasSelectedVisualMedia &&
                  hasLiveGateway)
                TextButton.icon(
                  key: const ValueKey('timeline-selection-background-removal'),
                  onPressed: _batchBusy
                      ? null
                      : () => unawaited(_batchBackgroundRemoval()),
                  icon: const Icon(Icons.person_remove_outlined, size: 15),
                  label: const Text('Background'),
                ),
              if (_selectedClipIds.length > 1 &&
                  widget.gateway != null &&
                  widget.session != null)
                TextButton.icon(
                  key: const ValueKey('timeline-selection-link'),
                  onPressed: widget.busy
                      ? null
                      : () => unawaited(_linkSelection()),
                  icon: const Icon(Icons.link, size: 15),
                  label: const Text('Link'),
                ),
              if (_selectedClipIds.length > 1 &&
                  widget.gateway != null &&
                  widget.session != null)
                TextButton.icon(
                  key: const ValueKey('timeline-selection-unlink'),
                  onPressed: widget.busy
                      ? null
                      : () => unawaited(_unlinkSelection()),
                  icon: const Icon(Icons.link_off, size: 15),
                  label: const Text('Unlink'),
                ),
              if (_selectedClipIds.length > 1 &&
                  widget.gateway != null &&
                  widget.session != null)
                TextButton.icon(
                  key: const ValueKey('timeline-selection-stagger'),
                  onPressed: widget.busy || _staggering
                      ? null
                      : () => unawaited(_staggerSelection()),
                  icon: const Icon(Icons.animation, size: 15),
                  label: const Text('Stagger'),
                ),
              if (hasSelectedAudioMedia &&
                  (hasLiveGateway ||
                      (selectedTrack?.kind == ProjectTimelineTrackKind.audio &&
                          widget.project != null &&
                          widget.onAdjustClipVolume != null)))
                TextButton.icon(
                  key: const ValueKey('timeline-selection-volume'),
                  onPressed: widget.busy || _batchBusy
                      ? null
                      : () => unawaited(_changeSelectedVolume()),
                  icon: const Icon(Icons.volume_up_outlined, size: 15),
                  label: const Text('Volume'),
                ),
              if (hasSelectedMedia &&
                  (hasLiveGateway ||
                      (selectedTrack != null &&
                          widget.project != null &&
                          widget.onUpdatePlaybackRate != null)))
                TextButton.icon(
                  key: const ValueKey('timeline-selection-speed'),
                  onPressed: widget.busy || _batchBusy
                      ? null
                      : () => unawaited(_changeSelectedSpeed()),
                  icon: const Icon(Icons.speed, size: 15),
                  label: Text(playbackSpeedLabel(speedLabelRate)),
                ),
              // The clip menu opens a compound clip's contents, and a double-tap
              // does too. The selection strip keeps a primary-tap route so the
              // drill-in does not depend on either gesture.
              if (selectedTrack != null &&
                  selectedClip.contentKind ==
                      ProjectTimelineClipContentKind.compound &&
                  widget.onShowSequenceContents != null)
                TextButton.icon(
                  key: const ValueKey('timeline-selection-contents'),
                  onPressed: widget.busy
                      ? null
                      : () => widget.onShowSequenceContents!(selectedClip),
                  icon: const Icon(Icons.account_tree_outlined, size: 15),
                  label: const Text('Sequence contents'),
                ),
              // A browser exposes a tooltip as a message on an unnamed node, so the
              // strip's menu button had no name for a screen reader or a probe.
              // Label the control the way the drill-in's way out is labelled, so one
              // primary tap reaches the menu on every surface.
              Semantics(
                button: true,
                label: 'Clip actions',
                child: Builder(
                  builder: (buttonContext) => IconButton(
                    key: const ValueKey('timeline-selection-actions'),
                    tooltip: 'Clip actions',
                    visualDensity: VisualDensity.compact,
                    onPressed: selectedTrack == null
                        ? null
                        : () {
                            final box =
                                buttonContext.findRenderObject() as RenderBox?;
                            final position = box == null
                                ? Offset.zero
                                : box.localToGlobal(
                                    box.size.center(Offset.zero),
                                  );
                            unawaited(
                              _showClipMenu(
                                selectedTrack,
                                selectedClip,
                                position,
                              ),
                            );
                          },
                    icon: const Icon(Icons.more_horiz, size: 16),
                  ),
                ),
              ),
              IconButton(
                key: const ValueKey('timeline-selection-clear'),
                tooltip: 'Clear selection',
                visualDensity: VisualDensity.compact,
                onPressed: _clearSelection,
                icon: const Icon(Icons.close, size: 15),
              ),
            ],
            const SizedBox(width: OrSpacing.x2),
            if (widget.isProjectWorkspace)
              Padding(
                padding: const EdgeInsets.only(right: OrSpacing.x1),
                child: Tooltip(
                  message: widget.bladeMode
                      ? 'Blade tool on · click a clip to cut it (V selects)'
                      : 'Blade tool (C) · click a clip to cut it',
                  child: IconButton(
                    key: const ValueKey('timeline-blade-toggle'),
                    isSelected: widget.bladeMode,
                    style: IconButton.styleFrom(
                      minimumSize: Size.square(_compactTarget),
                      fixedSize: Size.square(_compactTarget),
                      padding: EdgeInsets.zero,
                      tapTargetSize: MaterialTapTargetSize.shrinkWrap,
                      backgroundColor: widget.bladeMode
                          ? OrColors.surfaceSelected
                          : null,
                      foregroundColor: widget.bladeMode
                          ? OrColors.selection
                          : OrColors.textSecondary,
                    ),
                    onPressed: widget.onToggleBladeMode,
                    icon: const Icon(Icons.content_cut, size: 16),
                  ),
                ),
              ),
            if (compactPortrait) ...[
              IconButton(
                key: const ValueKey('timeline-track-header-toggle'),
                tooltip: _compactHeaderExpanded
                    ? 'Hide full track controls'
                    : 'Show full track controls',
                isSelected: _compactHeaderExpanded,
                style: IconButton.styleFrom(
                  minimumSize: Size.square(_compactTarget),
                  fixedSize: Size.square(_compactTarget),
                  padding: EdgeInsets.zero,
                  tapTargetSize: MaterialTapTargetSize.shrinkWrap,
                  backgroundColor: _compactHeaderExpanded
                      ? OrColors.surfaceSelected
                      : null,
                  foregroundColor: _compactHeaderExpanded
                      ? OrColors.selection
                      : OrColors.textSecondary,
                ),
                onPressed: () => setState(
                  () => _compactHeaderExpanded = !_compactHeaderExpanded,
                ),
                icon: const Icon(Icons.view_sidebar_outlined, size: 16),
              ),
            ],
            IconButton(
              key: const ValueKey('timeline-zoom-out'),
              tooltip: 'Zoom out',
              style: _compactIconStyle,
              onPressed: _fitTimelineToView || _timelineZoom <= 0.125
                  ? null
                  : () => _changeTimelineZoom(_timelineZoom / 1.25),
              icon: const Icon(Icons.zoom_out, size: 16),
            ),
            SizedBox(
              key: const ValueKey('timeline-zoom-label'),
              width: 42,
              child: Text(
                _fitTimelineToView
                    ? 'Fit'
                    : '${(_timelineZoom * 100).round()}%',
                textAlign: TextAlign.center,
                style: const TextStyle(
                  color: OrColors.textSecondary,
                  fontSize: OrType.tinySize,
                ),
              ),
            ),
            IconButton(
              key: const ValueKey('timeline-zoom-in'),
              tooltip: 'Zoom in',
              style: _compactIconStyle,
              onPressed: !_fitTimelineToView && _timelineZoom >= 8
                  ? null
                  : () => _changeTimelineZoom(
                      _fitTimelineToView ? 1.25 : _timelineZoom * 1.25,
                    ),
              icon: const Icon(Icons.zoom_in, size: 16),
            ),
            TextButton(
              key: const ValueKey('timeline-fit-zoom'),
              style: TextButton.styleFrom(
                minimumSize: Size(_compactTarget, _compactTarget),
                tapTargetSize: MaterialTapTargetSize.shrinkWrap,
              ),
              onPressed: _fitTimelineToView
                  ? null
                  : () {
                      setState(() => _fitTimelineToView = true);
                      WidgetsBinding.instance.addPostFrameCallback((_) {
                        if (_horizontalController.hasClients) {
                          _horizontalController.jumpTo(0);
                        }
                      });
                    },
              child: const Text('Fit'),
            ),
            if (widget.onSnapChanged != null) ...[
              Container(
                width: 1,
                height: 16,
                margin: const EdgeInsets.symmetric(horizontal: OrSpacing.x1),
                color: OrColors.border,
              ),
              // A FilterChip states its own selection to a screen reader and
              // to a test, which an ad-hoc InkWell does not.
              ConstrainedBox(
                constraints: BoxConstraints(
                  minWidth: _compactTarget,
                  minHeight: _compactTarget,
                ),
                child: FilterChip(
                  key: const ValueKey('timeline-snap-toggle'),
                  selected: widget.snapEnabled,
                  onSelected: widget.busy
                      ? null
                      : (value) => widget.onSnapChanged!(value),
                  tooltip: widget.snapEnabled
                      ? 'Snapping on · hold Option to bypass'
                      : 'Snapping off',
                  avatar: Icon(
                    Icons.straighten_outlined,
                    size: 14,
                    color: widget.snapEnabled
                        ? OrColors.selection
                        : OrColors.textMuted,
                  ),
                  label: narrowToolbar
                      ? const SizedBox.shrink()
                      : const Text('Snap'),
                  labelPadding: narrowToolbar ? EdgeInsets.zero : null,
                  labelStyle: TextStyle(
                    fontSize: OrType.tinySize,
                    color: widget.snapEnabled
                        ? OrColors.text
                        : OrColors.textMuted,
                  ),
                  visualDensity: VisualDensity.compact,
                  materialTapTargetSize: MaterialTapTargetSize.shrinkWrap,
                  showCheckmark: false,
                  side: BorderSide(
                    color: widget.snapEnabled
                        ? OrColors.selection
                        : OrColors.border,
                  ),
                  backgroundColor: Colors.transparent,
                  selectedColor: OrColors.surface,
                  shape: RoundedRectangleBorder(
                    borderRadius: BorderRadius.circular(OrRadii.small),
                  ),
                ),
              ),
            ],
            if (widget.gateway is ProjectDiagnosticsGateway &&
                widget.session != null &&
                widget.project != null) ...[
              IconButton(
                key: const ValueKey('timeline-diagnostics'),
                tooltip: 'Check project (validation and timeline problems)',
                style: _compactIconStyle,
                onPressed: widget.busy
                    ? null
                    : () => unawaited(_checkProject()),
                icon: const Icon(Icons.fact_check_outlined, size: 16),
              ),
            ],
            if (widget.isProjectWorkspace && !_menuItems.isEmpty) ...[
              const SizedBox(width: OrSpacing.x1),
              PopupMenuButton<String>(
                key: const ValueKey('timeline-create-menu'),
                tooltip: 'Add a track, title, caption or marker',
                enabled: !widget.busy,
                icon: const Icon(Icons.add, size: 17),
                onSelected: (choice) {
                  switch (choice) {
                    case 'video':
                      widget.onAddVideoTrack?.call();
                    case 'audio':
                      widget.onAddAudioTrack?.call();
                    case 'text':
                      widget.onAddTextTrack?.call();
                    case 'caption':
                      widget.onAddCaptionTrack?.call();
                    case 'title':
                      widget.onAddTitle?.call();
                    case 'caption-clip':
                      widget.onAddCaption?.call();
                    case 'sequence-clip':
                      widget.onInsertSequenceClip?.call();
                    case 'marker':
                      widget.onRequestMarker?.call();
                    case 'import-captions':
                      widget.onImportCaptions?.call();
                    case 'export-captions':
                      widget.onExportCaptions?.call();
                  }
                },
                itemBuilder: (context) => [
                  if (_menuItems.addVideoTrack)
                    PopupMenuItem(
                      value: 'video',
                      child: Semantics(
                        label: 'Add video track',
                        excludeSemantics: true,
                        child: Text('Add video track'),
                      ),
                    ),
                  if (_menuItems.addAudioTrack)
                    PopupMenuItem(
                      value: 'audio',
                      child: Semantics(
                        label: 'Add audio track',
                        excludeSemantics: true,
                        child: Text('Add audio track'),
                      ),
                    ),
                  if (_menuItems.addTextTrack)
                    PopupMenuItem(
                      value: 'text',
                      child: Semantics(
                        label: 'Add text track',
                        excludeSemantics: true,
                        child: Text('Add text track'),
                      ),
                    ),
                  if (_menuItems.addCaptionTrack)
                    PopupMenuItem(
                      value: 'caption',
                      child: Semantics(
                        label: 'Add caption track',
                        excludeSemantics: true,
                        child: Text('Add caption track'),
                      ),
                    ),
                  if (_menuItems.hasTrack && _menuItems.hasBelowTracks)
                    const PopupMenuDivider(),
                  // A title and a caption are written into the timeline this panel is
                  // DRAWING. Outside a sequence those handlers address the root timeline, and
                  // inside one they reach scoped verbs that write into the shot — so both
                  // levels can honour the control and both offer it. Offering it at only one
                  // level was the same mistake the marker control made, in the other
                  // direction: a caption track is one a sequence may hold, and the panel hid
                  // the way to put anything on it while the contents panel offered one.
                  if (_menuItems.addTitle)
                    PopupMenuItem(
                      value: 'title',
                      child: Semantics(
                        label: 'Add title',
                        excludeSemantics: true,
                        child: Text('Add title'),
                      ),
                    ),
                  if (_menuItems.addCaption)
                    PopupMenuItem(
                      value: 'caption-clip',
                      child: Semantics(
                        label: 'Add caption',
                        excludeSemantics: true,
                        child: Text('Add caption'),
                      ),
                    ),
                  // A sequence cannot hold a compound clip that names another sequence
                  // (nested sequences stop at MAX_COMPOUND_DEPTH and a compound may not sit
                  // on an audio track), so that control is absent at that level.
                  if (_menuItems.addSequenceClip)
                    PopupMenuItem(
                      value: 'sequence-clip',
                      child: Semantics(
                        label: 'Add sequence clip…',
                        excludeSemantics: true,
                        child: Text('Add sequence clip…'),
                      ),
                    ),
                  // A marker IS allowed inside a sequence — `timeline.marker.add` is one of
                  // the verbs a sequence may run — and this control used to be hidden here on
                  // the strength of a comment saying `record` refuses it. That was true of the
                  // BRIDGE, which had no scoped verb, and false of the engine: a shot could
                  // not be marked from the window while the same operation worked from the
                  // terminal. The scoped verb exists now, so the control does.
                  if (_menuItems.addMarker)
                    PopupMenuItem(
                      value: 'marker',
                      child: Semantics(
                        label: 'Add marker at playhead',
                        excludeSemantics: true,
                        child: Text('Add marker at playhead'),
                      ),
                    ),
                  // Both read and write the PROJECT's captions, not the timeline on screen:
                  // importing inside a sequence would file a subtitle track against the
                  // project while the rows showed the shot, and exporting would write a file
                  // describing something else. The scoped verbs are per-track, not
                  // per-subtitle-file, so there is nothing at that level to offer.
                  if (_menuItems.importCaptions) ...[
                    const PopupMenuDivider(),
                    PopupMenuItem(
                      value: 'import-captions',
                      child: Semantics(
                        label: 'Import captions (SRT)…',
                        excludeSemantics: true,
                        child: Text('Import captions (SRT)…'),
                      ),
                    ),
                    PopupMenuItem(
                      value: 'export-captions',
                      child: Semantics(
                        label: 'Export captions (SRT)…',
                        excludeSemantics: true,
                        child: Text('Export captions (SRT)…'),
                      ),
                    ),
                  ],
                ],
              ),
            ],
            // The guided step trails the tools so it can never push an
            // existing control out of reach or change a pane's height.
            if (widget.guidance != null) ...[
              const SizedBox(width: OrSpacing.x2),
              Container(width: 1, height: 18, color: OrColors.border),
              const SizedBox(width: OrSpacing.x2),
              widget.guidance!,
            ],
          ],
        ),
      ),
    );
  }

  /// Current zoom, so a zoom key steps from where the timeline already is.
  double get timelineZoom => _timelineZoom;

  /// The timeline time a drag released at [globalPosition] names, in seconds.
  ///
  /// Exposed so a lane can ask the panel where a drop landed without driving a
  /// platform drag: the arithmetic IS the feature, and a fake that reimplemented
  /// it would agree with itself.
  double? motionDropSecondsAt(Offset globalPosition) {
    final track = _trackAt(globalPosition);
    if (track == null) return null;
    final renderObject = _laneKeys[track.trackId]?.currentContext
        ?.findRenderObject();
    if (renderObject is! RenderBox) return null;
    return _laneTimeAt(renderObject, globalPosition, _pixelsPerSecond);
  }

  /// How far the timeline is scrolled, in pixels.
  ///
  /// Read from the controller rather than kept beside it: a scroll offset the panel
  /// tracked itself would be a second answer to a question the scroll view already
  /// answers, and the two would disagree the first time a gesture moved it.
  double get timelineScrollPixels =>
      _horizontalController.hasClients ? _horizontalController.offset : 0.0;

  /// The playhead time the timeline is currently drawing.
  ProjectRationalTime? get playheadTime => _playhead.value;

  /// Puts the timeline back where a remembered tab left it.
  ///
  /// The jump happens after the next frame because the scroll view has no extent
  /// until it has laid out: a `jumpTo` in the same frame is clamped to zero, which
  /// is how a restore silently returns to the start of the timeline. The offset is
  /// still clamped to what the view can reach, because a project that got shorter
  /// while the window was closed must not ask for a position it cannot show.
  /// A view a restore asked for that the timeline could not yet take.
  ///
  /// The restore runs while the project is still opening, and the horizontal
  /// scrollable is not attached until the tracks arrive and lay out. A one-shot
  /// post-frame callback therefore found no scroll position at all and the zoom
  /// landed while the scroll silently did not, which is the exact half-restore
  /// this change exists to remove.
  ({double zoom, double scrollPixels, int attempts})? _pendingView;

  /// How many frames a restore waits for the timeline to be able to scroll.
  ///
  /// Two seconds at 60 Hz: the wait is a layout the next frame will do anyway, and
  /// a track list that never arrives costs nothing visible past it.
  static const int _restoreFrameAttempts = 120;

  void restoreView({required double zoom, required double scrollPixels}) {
    if (zoom <= 0 || !zoom.isFinite) return;
    _followingPlayhead = false;
    setState(() {
      _timelineZoom = zoom.clamp(0.125, 8).toDouble();
      _fitTimelineToView = false;
    });
    // Reset first so the zoom change does not report the OLD offset as the view the
    // person just restored: the pair about to be applied is the one worth writing.
    _reportedZoom = null;
    _reportedPixels = null;
    _pendingView = (zoom: zoom, scrollPixels: scrollPixels, attempts: 0);
    _applyPendingView();
  }

  void _applyPendingView() {
    final pending = _pendingView;
    if (pending == null) return;
    WidgetsBinding.instance.addPostFrameCallback((_) {
      if (!mounted) return;
      final position = _horizontalController.hasClients
          ? _horizontalController.position
          : null;
      // Nothing to scroll into yet, or the canvas is still the width the old zoom
      // gave it: both mean the next frame can still answer yes, so wait for it
      // rather than clamping the remembered offset against a stale extent.
      final ready =
          position != null &&
          (position.maxScrollExtent > 0 || pending.scrollPixels <= 0);
      if (!ready) {
        if (pending.attempts >= _restoreFrameAttempts) {
          _pendingView = null;
          return;
        }
        _pendingView = (
          zoom: pending.zoom,
          scrollPixels: pending.scrollPixels,
          attempts: pending.attempts + 1,
        );
        _applyPendingView();
        return;
      }
      _pendingView = null;
      final offset = pending.scrollPixels
          .clamp(0.0, position.maxScrollExtent)
          .toDouble();
      if (offset > 0) _horizontalController.jumpTo(offset);
      _reportTimelineView();
    });
  }

  void changeZoom(double zoom) => _changeTimelineZoom(zoom);

  void fitToView() {
    if (_fitTimelineToView) return;
    _followingPlayhead = false;
    setState(() => _fitTimelineToView = true);
    if (_horizontalController.hasClients) {
      _horizontalController.jumpTo(0);
    }
  }

  void copySelectedClip() {
    final project = widget.project;
    final clip = _selectedClip;
    final track = _selectedTrack;
    if (project == null || clip == null || track == null) return;
    final onCopy = widget.onCopyClip;
    if (onCopy == null) return;
    onCopy(project, track, clip);
  }

  /// Paste at the playhead on the selected track, which is where the eye is:
  /// the owner moved the playhead to the place the clip belongs.
  void pasteClipboardClip() {
    final project = widget.project;
    final track = _activeTrack;
    final onPaste = widget.onPasteClip;
    final position = widget.previewState.value?.position;
    if (project == null ||
        track == null ||
        position == null ||
        widget.busy ||
        onPaste == null) {
      return;
    }
    if (track.state.locked) {
      _showLockedTrackNotice();
      return;
    }
    onPaste(project, track, position);
  }

  /// Selects one clip by id, from outside the timeline.
  ///
  /// The composition panel knows which clip a render went into and can name it;
  /// until this existed the timeline had no way to be told, so a person reading
  /// "this render's clip moved on" had to find that clip by eye. Selection is the
  /// one thing it needs — the inspector, the viewer and the timeline all follow
  /// the selected clip already, so selecting IS opening.
  ///
  /// Answers whether the clip was found. A clip on a track whose page has not
  /// been loaded is NOT found, and the caller must say so rather than pretend the
  /// selection happened.
  bool selectClipById(String clipId) {
    final clip = _clipById(clipId);
    final track = _trackForClipId(clipId);
    if (clip == null || track == null) return false;
    setState(() {
      _selectedClipIds
        ..clear()
        ..add(clipId);
      _selectedClipId = clipId;
      _activeTrackId = track.trackId;
    });
    widget.onClipSelectionChanged?.call(track.trackId, clipId, track.kind);
    // The clip may be off screen on a long timeline, so bring its lane into
    // view. The lane key is the only per-track widget handle the timeline keeps.
    final lane = _laneKeys[track.trackId];
    if (lane?.currentContext != null) {
      unawaited(
        Scrollable.ensureVisible(
          lane!.currentContext!,
          alignment: 0.5,
          duration: const Duration(milliseconds: 150),
        ),
      );
    }
    return true;
  }

  /// The clip the strip names, for tests and for a caller that already asked.
  String? get selectedClipId => _selectedClipId;

  /// Selects the next or previous clip in the timeline's own order.
  ///
  /// A pointer selects a clip by tapping it; a keyboard user and a script had no
  /// order to walk, so the page could only change the selection by hitting a pixel.
  /// The order is the clips': start time first, then id, skipping locked tracks and
  /// tracks whose page has not loaded. Answers whether anything was selected.
  bool selectAdjacentClip(int direction) {
    final tracks = widget.tracks?.items ?? const <ProjectTimelineTrack>[];
    final ordered = <ProjectTimelineClip>[];
    for (final track in tracks) {
      if (track.state.locked) continue;
      final page = widget.clipPages[track.trackId];
      if (page == null) continue;
      ordered.addAll(page.items);
    }
    if (ordered.isEmpty) return false;
    ordered.sort((a, b) {
      final byStart = a.timelineStart.compareTo(b.timelineStart);
      return byStart != 0 ? byStart : a.clipId.compareTo(b.clipId);
    });
    final current = _selectedClipId;
    final index = current == null
        ? -1
        : ordered.indexWhere((clip) => clip.clipId == current);
    final next = index < 0
        ? (direction >= 0 ? 0 : ordered.length - 1)
        : (index + direction).clamp(0, ordered.length - 1);
    return selectClipById(ordered[next].clipId);
  }

  void duplicateSelectedClip() {
    if (_selectedClipIds.length > 1) {
      unawaited(_duplicateSelectedClips());
      return;
    }
    final project = widget.project;
    final clip = _selectedClip;
    final track = _selectedTrack;
    if (project == null ||
        clip == null ||
        track == null ||
        widget.busy ||
        widget.onDuplicateClip == null) {
      return;
    }
    if (track.state.locked) {
      _showLockedTrackNotice();
      return;
    }
    unawaited(widget.onDuplicateClip!(project, track, clip));
  }

  ProjectTimelineClip? _clipById(String clipId) {
    for (final page in widget.clipPages.values) {
      for (final clip in page.items) {
        if (clip.clipId == clipId) return clip;
      }
    }
    return null;
  }

  ProjectTimelineTrack? _trackForClipId(String clipId) {
    for (final track
        in widget.tracks?.items ?? const <ProjectTimelineTrack>[]) {
      final page = widget.clipPages[track.trackId];
      if (page == null) continue;
      if (page.items.any((clip) => clip.clipId == clipId)) return track;
    }
    return null;
  }

  List<(ProjectTimelineTrack, ProjectTimelineClip)> _selectedClipEntries() {
    final result = <(ProjectTimelineTrack, ProjectTimelineClip)>[];
    for (final track
        in widget.tracks?.items ?? const <ProjectTimelineTrack>[]) {
      final page = widget.clipPages[track.trackId];
      if (page == null) continue;
      for (final clip in page.items) {
        if (_selectedClipIds.contains(clip.clipId)) {
          result.add((track, clip));
        }
      }
    }
    return result;
  }

  void _reportBatchFailure(Object error) {
    if (!mounted) return;
    final message = error is ProjectGatewayException
        ? projectErrorMessage(error)
        : 'The timeline action could not be completed.';
    widget.onTimelineEditError?.call(message);
  }

  void _ensureActionResult(ProjectActionResult result) {
    if (!result.succeeded) {
      throw ProjectGatewayException(result.errorCode, result.message);
    }
  }

  static ProjectRationalTime _timeFromSeconds(double seconds) =>
      ProjectRationalTime(
        BigInt.from((seconds * 1_000_000).round()),
        1_000_000,
      );

  static ProjectRationalTime? _parseSignedTime(String text) {
    final trimmed = text.trim();
    final direct = ProjectRationalTime.tryParse(trimmed);
    if (direct != null) return direct;
    final seconds = double.tryParse(trimmed);
    if (seconds == null || !seconds.isFinite) return null;
    return _timeFromSeconds(seconds);
  }

  /// Deletes every selected clip, in order, without a dialog per clip: the owner
  /// already said what they meant by selecting the set.
  Future<void> _deleteSelectedClips() async {
    final project = widget.project;
    final gateway = widget.gateway;
    final session = widget.session;
    if (project == null) return;
    if (gateway == null || session == null) {
      final onDelete = widget.onDeleteClip;
      if (onDelete == null) return;
      var refusedByLock = false;
      for (final id in _selectedClipIds.toList(growable: false)) {
        final clip = _clipById(id);
        final track = _trackForClipId(id);
        if (clip == null || track == null) continue;
        if (track.state.locked) {
          refusedByLock = true;
          continue;
        }
        await onDelete(project, clip);
      }
      if (refusedByLock && mounted) _showLockedTrackNotice();
      if (!mounted) return;
      setState(() {
        _selectedClipIds.clear();
        _selectedClipId = null;
      });
      widget.onClipSelectionChanged?.call(null, null, null);
      return;
    }
    final entries = _selectedClipEntries();
    final locked = entries.any((entry) => entry.$1.state.locked);
    final deletable = [
      for (final entry in entries)
        if (!entry.$1.state.locked) entry,
    ];
    if (deletable.isEmpty) {
      _showLockedTrackNotice();
      return;
    }
    setState(() => _batchBusy = true);
    try {
      final ordered = [...deletable]
        ..sort(
          (a, b) =>
              compareProjectRational(b.$2.timelineStart, a.$2.timelineStart),
        );
      for (final entry in ordered) {
        final current = await gateway.summary(session);
        final result = await gateway.deleteTimelineClip(
          session,
          current,
          entry.$2.clipId,
        );
        _ensureActionResult(result);
      }
      if (locked && mounted) _showLockedTrackNotice();
      if (!mounted) return;
      setState(() {
        _selectedClipIds.clear();
        _selectedClipId = null;
      });
      widget.onClipSelectionChanged?.call(null, null, null);
      widget.onRefresh?.call();
    } catch (error) {
      _reportBatchFailure(error);
      widget.onRefresh?.call();
    } finally {
      if (mounted) setState(() => _batchBusy = false);
    }
  }

  Future<void> _duplicateSelectedClips() async {
    final entries = _selectedClipEntries();
    if (entries.length < 2) {
      _duplicateSelectedClip();
      return;
    }
    final gateway = widget.gateway;
    final session = widget.session;
    final project = widget.project;
    if (gateway == null || session == null || project == null) return;
    final locked = entries.any((entry) => entry.$1.state.locked);
    if (locked) {
      _showLockedTrackNotice();
      return;
    }
    setState(() => _batchBusy = true);
    try {
      final snapshots =
          <
            (
              ProjectTimelineTrack,
              ProjectTimelineClip,
              ProjectTimelineClipSnapshot,
            )
          >[];
      for (final (track, clip) in entries) {
        final snapshot = await gateway.getTimelineClipSnapshot(
          session,
          project,
          trackId: track.trackId,
          clipId: clip.clipId,
        );
        snapshots.add((track, clip, snapshot));
      }
      var minStart = entries.first.$2.timelineStart;
      var maxEnd = entries.first.$2.timelineEnd;
      for (final (_, clip) in entries) {
        if (clip.timelineStart.compareTo(minStart) < 0) {
          minStart = clip.timelineStart;
        }
        if (clip.timelineEnd.compareTo(maxEnd) > 0) maxEnd = clip.timelineEnd;
      }
      final offset = _timeFromSeconds(
        maxEnd.secondsForDisplay - minStart.secondsForDisplay,
      );
      snapshots.sort(
        (a, b) =>
            compareProjectRational(a.$2.timelineStart, b.$2.timelineStart),
      );
      for (final (track, clip, snapshot) in snapshots) {
        final current = await gateway.summary(session);
        final target = clip.timelineStart.add(offset);
        final result = await gateway.insertTimelineClipSnapshot(
          session,
          current,
          trackId: track.trackId,
          clipId: uuidV4(),
          timelineStart: target,
          timelineDuration: snapshot.timelineDuration,
          contentJson: snapshot.contentJson,
          settingsJson: snapshot.settingsJson,
        );
        _ensureActionResult(result);
      }
      widget.onRefresh?.call();
    } catch (error) {
      _reportBatchFailure(error);
      widget.onRefresh?.call();
    } finally {
      if (mounted) setState(() => _batchBusy = false);
    }
  }

  Future<void> _rippleDeleteSelectedClips() async {
    final entries = _selectedClipEntries();
    if (entries.isEmpty) return;
    final gateway = widget.gateway;
    final session = widget.session;
    if (gateway == null || session == null) return;
    if (entries.any((entry) => entry.$1.state.locked)) {
      _showLockedTrackNotice();
      return;
    }
    setState(() => _batchBusy = true);
    try {
      final ordered = [...entries]
        ..sort(
          (a, b) =>
              compareProjectRational(b.$2.timelineStart, a.$2.timelineStart),
        );
      for (final entry in ordered) {
        final current = await gateway.summary(session);
        final result = await gateway.rippleDeleteTimelineClip(
          session,
          current,
          entry.$2.clipId,
        );
        _ensureActionResult(result);
      }
      if (!mounted) return;
      setState(() {
        _selectedClipIds.clear();
        _selectedClipId = null;
      });
      widget.onClipSelectionChanged?.call(null, null, null);
      widget.onRefresh?.call();
    } catch (error) {
      _reportBatchFailure(error);
      widget.onRefresh?.call();
    } finally {
      if (mounted) setState(() => _batchBusy = false);
    }
  }

  Future<void> _changeSelectedSpeed() async {
    final entries = _selectedClipEntries();
    final media = [
      for (final entry in entries)
        if (entry.$2.contentKind == ProjectTimelineClipContentKind.media) entry,
    ];
    if (media.isEmpty) return;
    if (media.length == 1 &&
        widget.project != null &&
        widget.onUpdatePlaybackRate != null) {
      final (track, clip) = media.single;
      final rate = await showPlaybackSpeedDialog(context, clip.playbackRate);
      if (rate == null || !mounted) return;
      await widget.onUpdatePlaybackRate!(
        widget.project!,
        track.trackId,
        clip.clipId,
        rate,
      );
      return;
    }
    final gateway = widget.gateway;
    final session = widget.session;
    if (gateway == null || session == null) return;
    if (media.any((entry) => entry.$1.state.locked)) {
      _showLockedTrackNotice();
      return;
    }
    final rate = await showPlaybackSpeedDialog(
      context,
      media.first.$2.playbackRate,
    );
    if (rate == null || !mounted) return;
    setState(() => _batchBusy = true);
    try {
      for (final (track, clip) in media) {
        final current = await gateway.summary(session);
        final result = await gateway.updateTimelineClipPlaybackRate(
          session,
          current,
          trackId: track.trackId,
          clipId: clip.clipId,
          rate: rate,
        );
        _ensureActionResult(result);
      }
      widget.onRefresh?.call();
    } catch (error) {
      _reportBatchFailure(error);
      widget.onRefresh?.call();
    } finally {
      if (mounted) setState(() => _batchBusy = false);
    }
  }

  Future<void> _changeSelectedVolume() async {
    final entries = _selectedClipEntries();
    final media = [
      for (final entry in entries)
        if (entry.$2.contentKind == ProjectTimelineClipContentKind.media &&
            (entry.$2.hasAudio ||
                entry.$1.kind == ProjectTimelineTrackKind.audio))
          entry,
    ];
    if (media.isEmpty) return;
    if (media.length == 1 &&
        media.single.$1.kind == ProjectTimelineTrackKind.audio &&
        widget.project != null &&
        widget.onAdjustClipVolume != null) {
      final (track, clip) = media.single;
      await widget.onAdjustClipVolume!(
        widget.project!,
        track.trackId,
        clip.clipId,
      );
      return;
    }
    final gateway = widget.gateway;
    final session = widget.session;
    if (gateway == null || session == null) return;
    if (media.any((entry) => entry.$1.state.locked)) {
      _showLockedTrackNotice();
      return;
    }
    setState(() => _batchBusy = true);
    try {
      final current = await gateway.summary(session);
      final (firstTrack, firstClip) = media.first;
      final firstSettings = await gateway.getTimelineClipAudioSettings(
        session,
        current,
        trackId: firstTrack.trackId,
        clipId: firstClip.clipId,
      );
      if (!mounted) return;
      final chosen = await showClipVolumeDialog(
        context,
        firstSettings.gainMilliDecibels / 1000,
      );
      if (chosen == null || !mounted) return;
      for (final (track, clip) in media) {
        final latest = await gateway.summary(session);
        final settings = await gateway.getTimelineClipAudioSettings(
          session,
          latest,
          trackId: track.trackId,
          clipId: clip.clipId,
        );
        final result = await gateway.updateTimelineClipAudioSettings(
          session,
          latest,
          trackId: track.trackId,
          clipId: clip.clipId,
          settings: settings.copyWith(
            gainMilliDecibels: (chosen * 1000).round(),
          ),
        );
        _ensureActionResult(result);
      }
      widget.onRefresh?.call();
    } catch (error) {
      _reportBatchFailure(error);
      widget.onRefresh?.call();
    } finally {
      if (mounted) setState(() => _batchBusy = false);
    }
  }

  Future<void> _batchBackgroundRemoval() async {
    final entries = [
      for (final entry in _selectedClipEntries())
        if (entry.$2.contentKind == ProjectTimelineClipContentKind.media &&
            entry.$1.kind != ProjectTimelineTrackKind.audio)
          entry,
    ];
    if (entries.isEmpty) return;
    final gateway = widget.gateway;
    final session = widget.session;
    if (gateway == null || session == null) return;
    if (entries.any((entry) => entry.$1.state.locked)) {
      _showLockedTrackNotice();
      return;
    }
    var choice = 'u2netp';
    final chosen = await showDialog<String>(
      context: context,
      builder: (dialogContext) => StatefulBuilder(
        builder: (dialogContext, setDialogState) => AlertDialog(
          key: const ValueKey('timeline-batch-background-dialog'),
          scrollable: true,
          title: Text('Background on ${entries.length} clips'),
          content: SizedBox(
            width: 380,
            child: Column(
              mainAxisSize: MainAxisSize.min,
              crossAxisAlignment: CrossAxisAlignment.stretch,
              children: [
                const Text(
                  'Applies the same background-removal model to every selected '
                  'video or image clip. Edge shift and feather stay at zero; '
                  'tune a clip in the Inspector afterwards.',
                  style: TextStyle(color: OrColors.textSecondary, fontSize: 12),
                ),
                const SizedBox(height: OrSpacing.x2),
                Wrap(
                  spacing: OrSpacing.x1,
                  runSpacing: OrSpacing.x1,
                  children: [
                    for (final (value, label) in const [
                      ('u2netp', 'U2-Netp'),
                      ('isnet-general', 'IS-Net'),
                      ('off', 'Off'),
                    ])
                      ChoiceChip(
                        key: ValueKey('batch-background-$value'),
                        label: Text(label),
                        selected: choice == value,
                        onSelected: (_) => setDialogState(() => choice = value),
                      ),
                  ],
                ),
              ],
            ),
          ),
          actions: [
            TextButton(
              onPressed: () => Navigator.of(dialogContext).pop(),
              child: const Text('Cancel'),
            ),
            FilledButton(
              key: const ValueKey('timeline-batch-background-apply'),
              onPressed: () => Navigator.of(dialogContext).pop(choice),
              child: const Text('Apply'),
            ),
          ],
        ),
      ),
    );
    if (chosen == null || !mounted) return;
    setState(() => _batchBusy = true);
    try {
      for (final (track, clip) in entries) {
        final current = await gateway.summary(session);
        final settings = await gateway.getTimelineClipVisualSettings(
          session,
          current,
          trackId: track.trackId,
          clipId: clip.clipId,
        );
        final updated = settings.copyWith(
          backgroundRemoval: chosen == 'off'
              ? null
              : ProjectTimelineBackgroundRemoval(
                  modelId: chosen,
                  edgeShiftBasisPoints: 0,
                  featherBasisPoints: 0,
                ),
          clearBackgroundRemoval: chosen == 'off',
          updateBackgroundRemoval: true,
        );
        final result = await gateway.updateTimelineClipVisualSettings(
          session,
          current,
          trackId: track.trackId,
          clipId: clip.clipId,
          settings: updated,
        );
        _ensureActionResult(result);
      }
      widget.onRefresh?.call();
    } catch (error) {
      _reportBatchFailure(error);
      widget.onRefresh?.call();
    } finally {
      if (mounted) setState(() => _batchBusy = false);
    }
  }

  Future<void> _trimSelectedClips() async {
    final entries = _selectedClipEntries();
    if (entries.isEmpty) return;
    final gateway = widget.gateway;
    final session = widget.session;
    if (gateway == null || session == null) return;
    if (entries.any((entry) => entry.$1.state.locked)) {
      _showLockedTrackNotice();
      return;
    }
    var edge = ProjectTimelineTrimEdge.end;
    var ripple = true;
    final controller = TextEditingController(text: '1');
    final request =
        await showDialog<
          ({
            ProjectTimelineTrimEdge edge,
            ProjectRationalTime delta,
            bool ripple,
          })
        >(
          context: context,
          builder: (dialogContext) => StatefulBuilder(
            builder: (dialogContext, setDialogState) {
              final delta = _parseSignedTime(controller.text);
              return AlertDialog(
                key: const ValueKey('timeline-multi-trim-dialog'),
                scrollable: true,
                title: Text('Trim ${entries.length} selected clips'),
                content: SizedBox(
                  width: 380,
                  child: Column(
                    mainAxisSize: MainAxisSize.min,
                    crossAxisAlignment: CrossAxisAlignment.stretch,
                    children: [
                      DropdownButtonFormField<ProjectTimelineTrimEdge>(
                        key: const ValueKey('timeline-multi-trim-edge'),
                        initialValue: edge,
                        decoration: const InputDecoration(
                          labelText: 'Edge',
                          isDense: true,
                        ),
                        items: const [
                          DropdownMenuItem(
                            value: ProjectTimelineTrimEdge.start,
                            child: Text('Start'),
                          ),
                          DropdownMenuItem(
                            value: ProjectTimelineTrimEdge.end,
                            child: Text('End'),
                          ),
                        ],
                        onChanged: (value) {
                          if (value != null) setDialogState(() => edge = value);
                        },
                      ),
                      const SizedBox(height: OrSpacing.x1),
                      TextField(
                        key: const ValueKey('timeline-multi-trim-delta'),
                        controller: controller,
                        autofocus: true,
                        decoration: const InputDecoration(
                          labelText:
                              'Move edge by (seconds, negative trims inward)',
                          isDense: true,
                        ),
                        onChanged: (_) => setDialogState(() {}),
                      ),
                      const SizedBox(height: OrSpacing.x1),
                      CheckboxListTile(
                        key: const ValueKey('timeline-multi-trim-ripple'),
                        contentPadding: EdgeInsets.zero,
                        dense: true,
                        title: const Text('Close the gap (ripple)'),
                        value: ripple,
                        onChanged: (value) =>
                            setDialogState(() => ripple = value ?? false),
                      ),
                    ],
                  ),
                ),
                actions: [
                  TextButton(
                    onPressed: () => Navigator.of(dialogContext).pop(),
                    child: const Text('Cancel'),
                  ),
                  FilledButton(
                    key: const ValueKey('timeline-multi-trim-apply'),
                    onPressed: delta == null || delta.numerator == BigInt.zero
                        ? null
                        : () => Navigator.of(dialogContext)
                              .pop((edge: edge, delta: delta, ripple: ripple)),
                    child: const Text('Trim clips'),
                  ),
                ],
              );
            },
          ),
        );
    controller.dispose();
    if (request == null || !mounted) return;
    setState(() => _batchBusy = true);
    var trimmed = 0;
    String? failure;
    try {
      final ordered = [...entries]
        ..sort(
          (a, b) =>
              compareProjectRational(b.$2.timelineStart, a.$2.timelineStart),
        );
      for (final (_, clip) in ordered) {
        final target = request.edge == ProjectTimelineTrimEdge.start
            ? clip.timelineStart.add(request.delta)
            : clip.timelineEnd.add(request.delta);
        if (request.edge == ProjectTimelineTrimEdge.start) {
          if (target.numerator < BigInt.zero ||
              target.compareTo(clip.timelineEnd) >= 0) {
            failure ??= 'One or more clips are too short for that trim.';
            continue;
          }
        } else if (target.compareTo(clip.timelineStart) <= 0) {
          failure ??= 'One or more clips are too short for that trim.';
          continue;
        }
        final current = await gateway.summary(session);
        final result = await gateway.trimTimelineClip(
          session,
          current,
          clipId: clip.clipId,
          edge: request.edge,
          timelineTime: target,
          ripple: request.ripple ? true : null,
        );
        if (!result.succeeded) {
          throw ProjectGatewayException(result.errorCode, result.message);
        }
        trimmed += 1;
      }
      if (failure != null && trimmed == 0) {
        _reportBatchFailure(ProjectGatewayException('TRIM_INVALID', failure));
      }
      widget.onRefresh?.call();
    } catch (error) {
      _reportBatchFailure(error);
      widget.onRefresh?.call();
    } finally {
      if (mounted) setState(() => _batchBusy = false);
    }
  }

  /// The selected clips on visual tracks, in the order a cascade follows.
  ///
  /// Track order breaks ties at the same time so two titles starting together
  /// still animate top-down instead of in map-iteration order.
  List<(ProjectTimelineClip, ProjectTimelineTrack)> _selectedVisualClips() {
    final tracks = widget.tracks?.items ?? const <ProjectTimelineTrack>[];
    final order = <String, int>{
      for (var index = 0; index < tracks.length; index++)
        tracks[index].trackId: index,
    };
    final result = <(ProjectTimelineClip, ProjectTimelineTrack)>[];
    for (final track in tracks) {
      if (track.kind == ProjectTimelineTrackKind.audio) continue;
      final page = widget.clipPages[track.trackId];
      if (page == null) continue;
      for (final clip in page.items) {
        if (_selectedClipIds.contains(clip.clipId)) result.add((clip, track));
      }
    }
    result.sort((left, right) {
      final byTime = compareProjectRational(
        left.$1.timelineStart,
        right.$1.timelineStart,
      );
      if (byTime != 0) return byTime;
      return (order[left.$2.trackId] ?? 0).compareTo(
        order[right.$2.trackId] ?? 0,
      );
    });
    return result;
  }

  /// Opens the stagger dialog for the current selection (the `A` shortcut).
  void openStaggerSelection() {
    unawaited(_staggerSelection());
  }

  /// Asks the engine to make the selected clips one group.
  ///
  /// The engine decides whether the group is legal — a locked track refuses it,
  /// a clip id the project has lost refuses it — and its refusal is shown rather
  /// than swallowed, because a link that silently did nothing is a drag that
  /// later moves one clip and leaves the other, which is the bug links exist to
  /// prevent.
  Future<void> _linkSelection() async {
    await _writeSelectionLink(unlink: false);
  }

  /// Asks the engine to take the selected clips out of their groups.
  Future<void> _unlinkSelection() async {
    await _writeSelectionLink(unlink: true);
  }

  Future<void> _writeSelectionLink({required bool unlink}) async {
    final gateway = widget.gateway;
    final session = widget.session;
    final project = widget.project;
    if (gateway == null || session == null || project == null) return;
    final ids = _selectedClipIds.toList(growable: false);
    if (ids.length < 2 && !unlink) {
      OrSnackBar.show(context, 'Select two or more clips to link.');
      return;
    }
    final result = await gateway.linkTimelineClips(
      session,
      project,
      clipIds: ids,
      unlink: unlink,
    );
    if (!mounted) return;
    if (!result.succeeded) {
      // The refusal asks the window's sentence table before it is shown. Printing
      // `result.message` put the engine's fragment on screen -- "the sequence holds
      // no clip ..." for a stale selection -- even where the table had a sentence
      // for the code, and forwarded the same fragment a second time through
      // `onTimelineEditError`, so one refusal read two ways in one gesture.
      final sentence = projectErrorMessage(
        ProjectGatewayException(result.errorCode, result.message),
      );
      OrSnackBar.show(context, sentence);
      widget.onTimelineEditError?.call(sentence);
      return;
    }
    OrSnackBar.show(
      context,
      unlink
          ? 'Unlinked ${ids.length} clips.'
          : 'Linked ${ids.length} clips: they move together now.',
    );
    widget.onRefresh?.call();
  }

  /// Writes one entrance across the selection, each clip a little later.
  ///
  /// The offsets are ordinary keyframes on each clip, so the result stays
  /// editable in the inspector and every clip remains one undo step.
  Future<void> _staggerSelection() async {
    final gateway = widget.gateway;
    final session = widget.session;
    final project = widget.project;
    if (gateway == null || session == null || project == null) return;
    final selected = _selectedVisualClips();
    if (selected.length < 2) {
      OrSnackBar.show(
        context,
        'Select two or more video or text clips to stagger.',
      );
      return;
    }
    final request = await showStaggerDialog(
      context: context,
      clipCount: selected.length,
    );
    if (request == null || !mounted) return;
    setState(() => _staggering = true);
    final outcome = await applyStagger(
      gateway: gateway,
      session: session,
      project: project,
      clips: [for (final entry in selected) entry.$1],
      trackIdByClipId: {
        for (final entry in selected) entry.$1.clipId: entry.$2.trackId,
      },
      preset: request.preset,
      delaySeconds: request.delaySeconds,
    );
    if (!mounted) return;
    setState(() => _staggering = false);
    OrSnackBar.show(context, _staggerSummary(outcome, request.preset));
    if (outcome.failure != null) {
      widget.onTimelineEditError?.call(outcome.failure!);
      widget.onRefresh?.call();
    }
  }

  String _staggerSummary(StaggerOutcome outcome, MotionPreset preset) {
    final applied = outcome.appliedClipIds.length;
    final skipped = outcome.skippedClipIds.length;
    if (outcome.failure != null) {
      return 'Staggered $applied of ${outcome.clipCount} clips: '
          '${outcome.failure}';
    }
    if (skipped == 0) {
      return '${preset.label} staggered across $applied clips.';
    }
    return '${preset.label} staggered across $applied clips; $skipped too '
        'short and left unchanged.';
  }

  void confirmDeleteSelectedClip() {
    if (_selectedClipIds.length > 1) {
      unawaited(_deleteSelectedClips());
      return;
    }
    final clip = _selectedClip;
    final track = _selectedTrack;
    final project = widget.project;
    final onDelete = widget.onDeleteClip;
    if (clip == null ||
        track == null ||
        project == null ||
        onDelete == null ||
        widget.busy) {
      return;
    }
    if (track.state.locked) {
      // Delete is bound to a key as well as to a button, and the strip's button is
      // disabled on a locked track. The key used to land nowhere at all.
      _showLockedTrackNotice();
      return;
    }
    unawaited(
      confirmDeleteTimelineClip(
        context: context,
        project: project,
        clip: clip,
        onDelete: onDelete,
      ),
    );
  }

  void clearSelection() {
    if (_selectedClipId == null) return;
    _clearSelection();
  }

  /// Split at the playhead. Shares the enablement rules with the selection
  /// strip so the keyboard and the button cannot disagree.
  void splitSelectedClipAtPlayhead() {
    final project = widget.project;
    final clip = _selectedClip;
    final track = _selectedTrack;
    final position = widget.previewState.value?.position;
    if (project == null ||
        clip == null ||
        track == null ||
        position == null ||
        widget.busy ||
        widget.onSplitClip == null) {
      return;
    }
    if (track.state.locked) {
      _showLockedTrackNotice();
      return;
    }
    if (compareProjectRational(position, clip.timelineStart) <= 0 ||
        compareProjectRational(position, clip.timelineEnd) >= 0) {
      return;
    }
    unawaited(widget.onSplitClip!(project, clip, position));
  }

  /// Ripple delete: removes the clip and closes the gap in one command.
  void rippleDeleteSelectedClip() {
    if (_selectedClipIds.length > 1) {
      unawaited(_rippleDeleteSelectedClips());
      return;
    }
    final project = widget.project;
    final clip = _selectedClip;
    final track = _selectedTrack;
    if (project == null ||
        clip == null ||
        track == null ||
        widget.busy ||
        widget.onRippleDeleteClip == null) {
      return;
    }
    if (track.state.locked) {
      _showLockedTrackNotice();
      return;
    }
    unawaited(widget.onRippleDeleteClip!(project, clip));
  }

  /// The last pair this panel reported, so a scroll notification that changed
  /// nothing does not write the session file again.
  ///
  /// A scroll controller notifies on every frame of a drag and again on every
  /// layout, and a save per notification would rewrite the row ten times a second
  /// for a gesture nobody has finished making.
  double? _reportedZoom;
  double? _reportedPixels;

  void _onHorizontalScroll() => _reportTimelineView();

  /// Scroll notifications arrive every frame — including from our own pan and
  /// inertia jumps — so coalesce them into one report after scrolling settles
  /// rather than letting each frame cancel and recreate the shell's save timer.
  void _reportTimelineView({bool immediate = false}) {
    if (widget.onViewChanged == null || !mounted) return;
    if (immediate) {
      _viewReportTimer?.cancel();
      _viewReportTimer = null;
      _emitTimelineViewReport();
      return;
    }
    _viewReportTimer?.cancel();
    _viewReportTimer = Timer(const Duration(milliseconds: 150), () {
      _viewReportTimer = null;
      if (!mounted) return;
      _emitTimelineViewReport();
    });
  }

  void _emitTimelineViewReport() {
    final report = widget.onViewChanged;
    if (report == null || !mounted) return;
    final zoom = _timelineZoom;
    final pixels = timelineScrollPixels;
    if (_reportedZoom == zoom && _reportedPixels == pixels) return;
    _reportedZoom = zoom;
    _reportedPixels = pixels;
    report(zoom, pixels);
  }

  void _changeTimelineZoom(double zoom) {
    _followingPlayhead = false;
    final leftTime = _horizontalController.hasClients && _pixelsPerSecond > 0
        ? _horizontalController.offset / _pixelsPerSecond
        : 0.0;
    setState(() {
      _fitTimelineToView = false;
      _timelineZoom = zoom.clamp(0.125, 8).toDouble();
    });
    _reportTimelineView();
    WidgetsBinding.instance.addPostFrameCallback((_) {
      if (!mounted || !_horizontalController.hasClients) return;
      final offset = (leftTime * _pixelsPerSecond)
          .clamp(0.0, _horizontalController.position.maxScrollExtent)
          .toDouble();
      _horizontalController.jumpTo(offset);
    });
  }

  ProjectTimelineClip? get _selectedClip {
    final id = _selectedClipId;
    if (id == null) return null;
    for (final page in widget.clipPages.values) {
      for (final clip in page.items) {
        if (clip.clipId == id) return clip;
      }
    }
    return null;
  }

  ProjectTimelineTrack? get _selectedTrack {
    final id = _selectedClipId;
    if (id == null) return null;
    for (final track
        in widget.tracks?.items ?? const <ProjectTimelineTrack>[]) {
      if (widget.clipPages[track.trackId]?.items.any(
            (clip) => clip.clipId == id,
          ) ??
          false) {
        return track;
      }
    }
    return null;
  }

  /// The full clip dialog, kept for the operations that need exact numbers.
  ///
  /// Reached from the context menu's "Advanced clip actions…" item.
  Future<void> _openClipDialog(
    ProjectTimelineTrack track,
    ProjectTimelineClip clip,
  ) async {
    final tracks = widget.tracks?.items ?? const <ProjectTimelineTrack>[];
    await showTimelineClipActions(
      context: context,
      project: widget.project,
      tracks: tracks,
      track: track,
      clip: clip,
      playhead: widget.previewState.value?.position,
      onMove: widget.onMoveClip,
      onDuplicate: widget.onDuplicateClip,
      onDelete: widget.onDeleteClip,
      onTrim: widget.onTrimClip,
      onSplit: widget.onSplitClip,
      onSlip: widget.onSlipClip,
      onRoll: widget.onRollClip,
      onSlide: widget.onSlideClip,
      onRippleDelete: widget.onRippleDeleteClip,
      onEditTextClip: widget.onUpdateTextClip,
      busy: widget.busy,
    );
    if (mounted) _timelineFocusNode.requestFocus();
  }

  /// Context menu for the frequent clip operations. Right-clicking a clip or
  /// the selection strip's "…" button opens it; the old modal-on-tap is gone.
  Future<void> _showClipMenu(
    ProjectTimelineTrack track,
    ProjectTimelineClip clip,
    Offset globalPosition,
  ) async {
    final project = widget.project;
    if (project == null) return;
    if (track.state.locked) {
      _showLockedTrackNotice();
      return;
    }
    final playhead = widget.previewState.value?.position;
    final canSplit =
        playhead != null &&
        compareProjectRational(playhead, clip.timelineStart) > 0 &&
        compareProjectRational(playhead, clip.timelineEnd) < 0 &&
        widget.onSplitClip != null &&
        !widget.busy;
    final overlay =
        Overlay.of(context).context.findRenderObject()! as RenderBox;
    final choice = await showMenu<_ClipMenuChoice>(
      context: context,
      position: RelativeRect.fromRect(
        Rect.fromPoints(globalPosition, globalPosition),
        Offset.zero & overlay.size,
      ),
      color: OrColors.backgroundRaised,
      items: [
        PopupMenuItem<_ClipMenuChoice>(
          enabled: false,
          height: 34,
          child: Text(
            _selectedClipStripLabel(clip),
            maxLines: 1,
            overflow: TextOverflow.ellipsis,
            style: const TextStyle(
              color: OrColors.textMuted,
              fontSize: OrType.tinySize,
            ),
          ),
        ),
        const PopupMenuDivider(),
        PopupMenuItem<_ClipMenuChoice>(
          value: _ClipMenuChoice.split,
          enabled: canSplit,
          child: _ClipMenuItem('Split at playhead', shortcutLabel('B')),
        ),
        PopupMenuItem<_ClipMenuChoice>(
          value: _ClipMenuChoice.duplicate,
          enabled: widget.onDuplicateClip != null && !widget.busy,
          child: _ClipMenuItem('Duplicate', shortcutLabel('D')),
        ),
        PopupMenuItem<_ClipMenuChoice>(
          value: _ClipMenuChoice.copyClip,
          enabled: widget.onCopyClip != null && !widget.busy,
          child: _ClipMenuItem('Copy clip', shortcutLabel('C')),
        ),
        PopupMenuItem<_ClipMenuChoice>(
          value: _ClipMenuChoice.pasteClip,
          enabled:
              widget.onPasteClip != null &&
              !widget.busy &&
              !track.state.locked &&
              playhead != null,
          child: _ClipMenuItem('Paste clip', shortcutLabel('V')),
        ),
        PopupMenuItem<_ClipMenuChoice>(
          value: _ClipMenuChoice.editText,
          enabled:
              (clip.contentKind == ProjectTimelineClipContentKind.caption ||
                  clip.contentKind == ProjectTimelineClipContentKind.text) &&
              !track.state.locked &&
              widget.onUpdateTextClip != null &&
              !widget.busy,
          child: const _ClipMenuItem('Edit text', ''),
        ),
        PopupMenuItem<_ClipMenuChoice>(
          value: _ClipMenuChoice.reverse,
          enabled:
              widget.editTarget.isRoot &&
              widget.onSetClipReversed != null &&
              !widget.busy &&
              clip.contentKind == ProjectTimelineClipContentKind.media,
          child: _ClipMenuItem(
            clip.reversed
                ? 'Play forwards'
                : clip.hasAudio
                ? 'Play backwards (silent)'
                : 'Play backwards',
            '',
          ),
        ),
        PopupMenuItem<_ClipMenuChoice>(
          value: _ClipMenuChoice.freeze,
          enabled:
              widget.editTarget.isRoot &&
              widget.onSetClipFrozen != null &&
              !widget.busy &&
              clip.contentKind == ProjectTimelineClipContentKind.media,
          child: _ClipMenuItem(
            clip.frozen ? 'Release this frame' : 'Hold this frame',
            '',
          ),
        ),
        PopupMenuItem<_ClipMenuChoice>(
          value: _ClipMenuChoice.delete,
          enabled: widget.onDeleteClip != null && !widget.busy,
          child: _ClipMenuItem(
            'Delete',
            deleteShortcutLabel(),
            destructive: true,
          ),
        ),
        PopupMenuItem<_ClipMenuChoice>(
          value: _ClipMenuChoice.rippleDelete,
          enabled: widget.onRippleDeleteClip != null && !widget.busy,
          child: _ClipMenuItem(
            'Ripple delete',
            deleteShortcutLabel(shift: true),
            destructive: true,
          ),
        ),
        const PopupMenuDivider(),
        // A compound clip's block says nothing about what it draws, so the one thing a
        // person wants from it is missing: what is inside. Offered only for a compound
        // clip, because a media clip's contents are its file and a title's are its words,
        // both of which the clip already shows.
        if (clip.contentKind == ProjectTimelineClipContentKind.compound) ...[
          PopupMenuItem<_ClipMenuChoice>(
            value: _ClipMenuChoice.contents,
            enabled: widget.onShowSequenceContents != null,
            child: const _ClipMenuItem('Show sequence contents', ''),
          ),
        ],
        PopupMenuItem<_ClipMenuChoice>(
          value: _ClipMenuChoice.advanced,
          child: const _ClipMenuItem('Advanced clip actions…', ''),
        ),
      ],
    );
    switch (choice) {
      case null:
        return;
      case _ClipMenuChoice.split:
        if (playhead != null) {
          await widget.onSplitClip!(project, clip, playhead);
        }
      case _ClipMenuChoice.duplicate:
        await widget.onDuplicateClip!(project, track, clip);
      case _ClipMenuChoice.copyClip:
        widget.onCopyClip!(project, track, clip);
      case _ClipMenuChoice.pasteClip:
        final at = playhead;
        if (at != null) widget.onPasteClip!(project, track, at);
      case _ClipMenuChoice.editText:
        await _editClipText(track, clip);
      case _ClipMenuChoice.reverse:
        final onSet = widget.onSetClipReversed!;
        final reversing = !clip.reversed;
        if (reversing && clip.hasAudio) {
          // Reversing silences the clip, so say so before the edit lands. The
          // dialog is presentation only: cancelling writes nothing and does not
          // move the revision, and confirming is one ordinary command.
          if (!mounted) return;
          await confirmReverseTimelineClip(
            context: context,
            clip: clip,
            onReverse: () => onSet(project, track.trackId, clip.clipId, true),
          );
          return;
        }
        await onSet(project, track.trackId, clip.clipId, reversing);
      case _ClipMenuChoice.freeze:
        await widget.onSetClipFrozen!(
          project,
          track.trackId,
          clip.clipId,
          !clip.frozen,
        );
      case _ClipMenuChoice.delete:
        await widget.onDeleteClip!(project, clip);
      case _ClipMenuChoice.rippleDelete:
        await widget.onRippleDeleteClip!(project, clip);
      case _ClipMenuChoice.contents:
        widget.onShowSequenceContents?.call(clip);
      case _ClipMenuChoice.advanced:
        await _openClipDialog(track, clip);
    }
  }

  void _showLockedTrackNotice() {
    OrSnackBar.show(
      context,
      'This track is locked. Unlock it to edit its clips.',
      bottomInset: 0,
    );
  }

  /// Opens the text editor for one title or caption clip.
  Future<void> _editClipText(
    ProjectTimelineTrack track,
    ProjectTimelineClip clip,
  ) async {
    final project = widget.project;
    final onUpdate = widget.onUpdateTextClip;
    if (project == null || onUpdate == null) return;
    if (track.state.locked) {
      _showLockedTrackNotice();
      return;
    }
    await editTimelineTextClip(
      context: context,
      project: project,
      track: track,
      clip: clip,
      onUpdate: onUpdate,
    );
  }

  String _selectedClipStripLabel(ProjectTimelineClip clip) {
    final text = clip.text?.trim() ?? '';
    var name = '';
    if (text.isNotEmpty) {
      name = text.length > 40 ? '${text.substring(0, 40)}…' : text;
    }
    if (name.isEmpty) {
      name = switch (clip.contentKind) {
        ProjectTimelineClipContentKind.text => 'Text clip',
        ProjectTimelineClipContentKind.caption => 'Caption clip',
        ProjectTimelineClipContentKind.media =>
          clip.mediaName ?? _loadedMediaName(clip) ?? 'Clip',
        ProjectTimelineClipContentKind.compound => 'Sequence clip',
      };
    }
    final start = clockLabel(rationalSeconds(clip.timelineStart));
    final end = clockLabel(rationalSeconds(clip.timelineEnd));
    return '$name · $start – $end';
  }

  /// The name of a clip's media, when the library page on screen holds it.
  String? _loadedMediaName(ProjectTimelineClip clip) {
    final mediaId = clip.mediaId;
    if (mediaId == null) return null;
    final media = _findMedia(widget.mediaItems, mediaId);
    return media == null ? null : mediaDisplayName(media.sourceUri);
  }

  void _duplicateSelectedClip() {
    final project = widget.project;
    final clip = _selectedClip;
    final track = _selectedTrack;
    final onDuplicate = widget.onDuplicateClip;
    if (project == null ||
        clip == null ||
        track == null ||
        onDuplicate == null) {
      return;
    }
    unawaited(onDuplicate(project, track, clip));
  }

  Future<void> _checkProject() async {
    final gateway = widget.gateway;
    final session = widget.session;
    if (gateway is! ProjectDiagnosticsGateway || session == null) return;
    final diagnosticsGateway = gateway as ProjectDiagnosticsGateway;
    try {
      final diagnostics = await diagnosticsGateway.loadProjectDiagnostics(
        session,
      );
      if (!mounted) return;
      await showProjectDiagnosticsDialog(
        context: context,
        diagnostics: diagnostics,
        onRefresh: () => diagnosticsGateway.loadProjectDiagnostics(session),
      );
    } on ProjectGatewayException catch (error) {
      if (mounted) OrSnackBar.show(context, projectErrorMessage(error));
    } catch (_) {
      if (mounted) {
        OrSnackBar.show(context, 'The project check could not run.');
      }
    }
  }

  /// The track the paste command targets: the explicitly selected track, or
  /// the track holding the selected clip when none was clicked.
  ProjectTimelineTrack? get _activeTrack {
    final id = _activeTrackId;
    if (id != null) {
      for (final track
          in widget.tracks?.items ?? const <ProjectTimelineTrack>[]) {
        if (track.trackId == id) return track;
      }
    }
    return _selectedTrack;
  }

  /// Selects a track header, clearing a clip selection from another track so
  /// the two selections cannot point at different lanes.
  void _selectTrack(String trackId) {
    final sameTrack = _selectedTrack?.trackId == trackId;
    setState(() {
      _activeTrackId = trackId;
      if (!sameTrack) {
        _selectedClipIds.clear();
        _selectedClipId = null;
      }
    });
    if (!sameTrack) {
      widget.onClipSelectionChanged?.call(null, null, null);
    }
  }

  void _beginMoveGesture(
    ProjectTimelineTrack track,
    ProjectTimelineClip clip,
    DragStartDetails details,
  ) {
    _followingPlayhead = false;
    final project = widget.project;
    if (project == null || widget.busy || widget.onMoveClip == null) return;
    final token = ++_gestureToken;
    setState(() {
      _selectedClipId = clip.clipId;
      _activeTrackId = track.trackId;
      _gesture = _TimelinePointerGesture.move(
        token: token,
        project: project,
        sourceTrack: track,
        clip: clip,
        startGlobalPosition: details.globalPosition,
        pixelsPerSecond: _pixelsPerSecondForGesture(),
      );
    });
    _gestureTick.value++;
    widget.onClipSelectionChanged?.call(track.trackId, clip.clipId, track.kind);
  }

  void _updateMoveGesture(ProjectTimelineClip clip, DragUpdateDetails details) {
    final gesture = _gesture;
    if (gesture == null ||
        gesture.kind != _TimelinePointerEditKind.move ||
        gesture.clip.clipId != clip.clipId) {
      return;
    }
    gesture.deltaPixels =
        details.globalPosition.dx - gesture.startGlobalPosition.dx;
    final target = _trackAt(details.globalPosition);
    if (target == null) {
      gesture.targetTrackId = gesture.sourceTrack.trackId;
      gesture.invalidLane = false;
    } else if (target.kind == gesture.sourceTrack.kind) {
      gesture.targetTrackId = target.trackId;
      gesture.invalidLane = false;
    } else {
      gesture.targetTrackId = gesture.sourceTrack.trackId;
      gesture.invalidLane = true;
    }
    _gestureTick.value++;
  }

  void _endMoveGesture(ProjectTimelineClip clip, DragEndDetails details) {
    final gesture = _gesture;
    if (gesture == null ||
        gesture.kind != _TimelinePointerEditKind.move ||
        gesture.clip.clipId != clip.clipId) {
      return;
    }
    _gesture = null;
    _gestureTick.value++;
    setState(() {});
    if (gesture.invalidLane) return;
    unawaited(_commitPointerGesture(gesture));
  }

  void _beginTrimGesture(
    ProjectTimelineTrack track,
    ProjectTimelineClip clip,
    ProjectTimelineTrimEdge edge,
    DragStartDetails details,
  ) {
    _followingPlayhead = false;
    final project = widget.project;
    if (project == null ||
        widget.busy ||
        (widget.onResizeClip == null && widget.onTrimClip == null)) {
      return;
    }
    final token = ++_gestureToken;
    setState(() {
      _selectedClipId = clip.clipId;
      _activeTrackId = track.trackId;
      _gesture = _TimelinePointerGesture.trim(
        token: token,
        project: project,
        sourceTrack: track,
        clip: clip,
        edge: edge,
        startGlobalPosition: details.globalPosition,
        pixelsPerSecond: _pixelsPerSecondForGesture(),
      );
    });
    _gestureTick.value++;
    widget.onClipSelectionChanged?.call(track.trackId, clip.clipId, track.kind);
  }

  void _selectClip(ProjectTimelineTrack track, ProjectTimelineClip clip) {
    final extend = HardwareKeyboard.instance.isShiftPressed;
    setState(() {
      _activeTrackId = track.trackId;
      if (extend) {
        if (!_selectedClipIds.remove(clip.clipId)) {
          _selectedClipIds.add(clip.clipId);
        }
        _selectedClipId = _selectedClipIds.contains(clip.clipId)
            ? clip.clipId
            : (_selectedClipIds.isEmpty ? null : _selectedClipIds.last);
      } else {
        _selectedClipIds
          ..clear()
          ..add(clip.clipId);
        _selectedClipId = clip.clipId;
      }
    });
    widget.onClipSelectionChanged?.call(
      track.trackId,
      _selectedClipId,
      _selectedClipId == null ? null : track.kind,
    );
  }

  Duration _panSampleTime(Duration? source) {
    if (source != null) return source;
    return (_panStopwatch ??= Stopwatch()..start()).elapsed;
  }

  void _beginPan(DragStartDetails details) {
    if (_panning) return;
    _followingPlayhead = false;
    _stopPanBallistic();
    _panVelocitySampler.clear();
    _panStopwatch = Stopwatch()..start();
    _panVelocitySampler.add(
      _panSampleTime(details.sourceTimeStamp),
      details.globalPosition,
    );
    setState(() => _panning = true);
  }

  /// Moves the timeline viewport with the pointer, like grabbing a canvas:
  /// dragging right reveals earlier time and dragging down reveals higher
  /// tracks. Zoom, snapping and the clip selection are untouched.
  void _panBy(DragUpdateDetails details) {
    _panVelocitySampler.add(
      _panSampleTime(details.sourceTimeStamp),
      details.globalPosition,
    );
    final delta = details.delta;
    if (delta == Offset.zero) return;
    _panControllerBy(_horizontalController, -delta.dx);
    _panControllerBy(_verticalController, -delta.dy);
  }

  bool _panControllerBy(ScrollController controller, double delta) {
    if (!controller.hasClients || delta == 0) return false;
    final position = controller.position;
    final next = (position.pixels + delta)
        .clamp(position.minScrollExtent, position.maxScrollExtent)
        .toDouble();
    if (next == position.pixels) return false;
    controller.jumpTo(next);
    return true;
  }

  void _endPan(DragEndDetails details) {
    if (!_panning) return;
    final now = _panSampleTime(null);
    final pointerVelocity = _panVelocitySampler.velocity(now: now);
    final horizontalVelocity = -pointerVelocity.dx;
    final verticalVelocity = -pointerVelocity.dy;
    if (horizontalVelocity.abs() >= minPanReleaseVelocity &&
        _horizontalController.hasClients) {
      final position = _horizontalController.position;
      if (position is ScrollPositionWithSingleContext) {
        position.goBallistic(horizontalVelocity);
      }
    }
    if (verticalVelocity.abs() >= minPanReleaseVelocity &&
        _verticalController.hasClients) {
      final position = _verticalController.position;
      if (position is ScrollPositionWithSingleContext) {
        position.goBallistic(verticalVelocity);
      }
    }
    setState(() => _panning = false);
  }

  void _endPanCancel() {
    if (!_panning) return;
    setState(() => _panning = false);
    _panVelocitySampler.clear();
  }

  void _clearSelection() {
    setState(() {
      _selectedClipId = null;
      _selectedClipIds.clear();
    });
    widget.onClipSelectionChanged?.call(null, null, null);
  }

  void _updateTrimGesture(ProjectTimelineClip clip, DragUpdateDetails details) {
    final gesture = _gesture;
    if (gesture == null ||
        gesture.kind == _TimelinePointerEditKind.move ||
        gesture.clip.clipId != clip.clipId) {
      return;
    }
    gesture.deltaPixels =
        details.globalPosition.dx - gesture.startGlobalPosition.dx;
    _gestureTick.value++;
  }

  void _endTrimGesture(ProjectTimelineClip clip, DragEndDetails details) {
    final gesture = _gesture;
    if (gesture == null ||
        gesture.kind == _TimelinePointerEditKind.move ||
        gesture.clip.clipId != clip.clipId) {
      return;
    }
    _gesture = null;
    _gestureTick.value++;
    setState(() {});
    unawaited(_commitPointerGesture(gesture));
  }

  void _cancelPointerGesture(ProjectTimelineClip clip) {
    if (_gesture?.clip.clipId != clip.clipId) return;
    setState(_cancelGesture);
  }

  Future<void> _commitPointerGesture(_TimelinePointerGesture gesture) async {
    final rawTargetTime = gesture.rawTargetTime;
    var resolvedTargetTime = rawTargetTime;
    try {
      // Snapping follows the drag's direction compared with the clip's original
      // duration: extending may snap, shortening never does. A start-edge drag
      // left extends and a drag right shortens, whichever side of the clip the
      // playhead sits on.
      final allowsSnap =
          gesture.kind == _TimelinePointerEditKind.move ||
          gesture.isTrimExtending;
      if (widget.snapEnabled && allowsSnap && widget.onResolveSnap != null) {
        final snap = await widget.onResolveSnap!(
          gesture.project,
          gesture.snapOperation,
          gesture.clip.clipId,
          gesture.kind == _TimelinePointerEditKind.move
              ? gesture.targetTrackId
              : null,
          rawTargetTime,
        );
        if (!_snapResultIsCurrent(gesture, snap)) {
          if (mounted) widget.onRefresh?.call();
          return;
        }
        if (snap.snapped) {
          resolvedTargetTime = snap.resolvedTargetTime;
          _showSnapGuide(gesture, snap);
        }
      }
      if (!_gestureCommitIsCurrent(gesture)) {
        if (mounted) widget.onRefresh?.call();
        return;
      }
      if (gesture.kind == _TimelinePointerEditKind.move) {
        final onMoveClips = widget.onMoveClips;
        final selection = _selectedClipIds.toList(growable: false);
        // A drag that started on one of several selected clips moves the whole
        // set in one command, so one gesture still costs one undo.
        if (onMoveClips != null &&
            selection.length > 1 &&
            selection.contains(gesture.clip.clipId) &&
            gesture.targetTrackId == gesture.sourceTrack.trackId) {
          final delta = resolvedTargetTime.add(
            ProjectRationalTime(
              -gesture.clip.timelineStart.numerator,
              gesture.clip.timelineStart.denominator,
            ),
          );
          if (delta.numerator != BigInt.zero) {
            await onMoveClips(
              gesture.project,
              gesture.sourceTrack.trackId,
              selection,
              delta,
            );
            return;
          }
        }
        final onMove = widget.onMoveClip;
        if (onMove == null) return;
        await onMove(
          gesture.project,
          gesture.clip,
          gesture.targetTrackId,
          resolvedTargetTime,
        );
      } else {
        final onResize = widget.onResizeClip;
        if (onResize != null) {
          await onResize(
            gesture.project,
            gesture.clip,
            gesture.edge,
            resolvedTargetTime,
          );
          return;
        }
        final onTrim = widget.onTrimClip;
        if (onTrim == null) return;
        await onTrim(
          gesture.project,
          gesture.clip,
          gesture.edge,
          resolvedTargetTime,
          false,
        );
      }
    } on ProjectGatewayException catch (error) {
      if (!mounted) return;
      widget.onTimelineEditError?.call(projectErrorMessage(error));
      widget.onRefresh?.call();
    } catch (_) {
      if (!mounted) return;
      widget.onTimelineEditError?.call('The timeline edit failed.');
      widget.onRefresh?.call();
    }
  }

  bool _snapResultIsCurrent(
    _TimelinePointerGesture gesture,
    ProjectTimelineSnapResult result,
  ) =>
      _gestureCommitIsCurrent(gesture) &&
      result.projectId == gesture.project.projectId &&
      result.projectInstanceId == gesture.project.projectInstanceId &&
      result.projectRevision == gesture.project.revision &&
      result.rawTargetTime.canonical == gesture.rawTargetTime.canonical;

  bool _gestureCommitIsCurrent(_TimelinePointerGesture gesture) =>
      mounted &&
      _gestureToken == gesture.token &&
      widget.project?.projectId == gesture.project.projectId &&
      widget.project?.projectInstanceId == gesture.project.projectInstanceId &&
      widget.project?.revision == gesture.project.revision;

  void _showSnapGuide(
    _TimelinePointerGesture gesture,
    ProjectTimelineSnapResult snap,
  ) {
    if (!mounted || !_gestureCommitIsCurrent(gesture)) return;
    setState(() {
      _snapGuide = _TimelineSnapGuide(
        trackId: gesture.targetTrackId,
        time: snap.targetTime,
        targetKind: snap.targetKind,
        markerId: snap.targetMarkerId,
      );
    });
    final token = gesture.token;
    Future<void>.delayed(const Duration(milliseconds: 650), () {
      if (!mounted || _gestureToken != token) return;
      setState(() => _snapGuide = null);
    });
  }

  void _cancelGesture() {
    _gestureToken++;
    _gesture = null;
    _snapGuide = null;
    _gestureTick.value++;
  }

  void _dropMediaOnTrack(
    ProjectTimelineTrack track,
    ProjectMediaItem media,
    Offset globalPosition,
    double pixelsPerSecond,
  ) {
    final project = widget.project;
    final tracks = widget.tracks;
    final insert = widget.onAddMediaToTimeline;
    if (project == null ||
        tracks == null ||
        insert == null ||
        widget.busy ||
        track.state.locked ||
        !_mediaSupportsTrack(media, track.kind) ||
        tracks.projectId != project.projectId ||
        tracks.projectInstanceId != project.projectInstanceId ||
        tracks.projectRevision != project.revision ||
        pixelsPerSecond <= 0) {
      widget.onRefresh?.call();
      return;
    }
    final renderObject = _laneKeys[track.trackId]?.currentContext
        ?.findRenderObject();
    if (renderObject is! RenderBox) return;
    final localX = renderObject.globalToLocal(globalPosition).dx;
    if (!localX.isFinite) return;
    final milliseconds =
        (_laneTimeAt(renderObject, globalPosition, pixelsPerSecond)! * 1000)
            .round();
    final timelineStart = ProjectRationalTime.tryParse('$milliseconds/1000');
    final duration = _defaultTimelineDuration(media, track.kind);
    if (timelineStart == null || duration == null) return;
    unawaited(
      insert(
        project,
        media,
        track.trackId,
        timelineStart,
        ProjectRationalTime(BigInt.zero, 1),
        duration,
        'insert',
      ),
    );
  }

  /// The payload with the timeline time its release pixel names.
  ///
  /// Null when the gesture ended outside every lane, which the caller reads as
  /// "the timeline does not know where this went" and appends instead of guessing.
  /// A lane's own x already excludes the track-header gutter, so the time is the
  /// local pixel divided by the same scale the ruler and the clips use.
  MotionAssetDragData? _motionDropAt(
    MotionAssetDragData data,
    Offset globalPosition,
  ) {
    final seconds = motionDropSecondsAt(globalPosition);
    if (seconds == null) return null;
    return data.atSeconds(seconds);
  }

  /// The timeline time a global position names inside one lane.
  ///
  /// Shared with the media drop so the two gestures cannot disagree about which
  /// pixel is which second.
  double? _laneTimeAt(
    RenderBox lane,
    Offset globalPosition,
    double pixelsPerSecond,
  ) {
    if (pixelsPerSecond <= 0) return null;
    final localX = lane.globalToLocal(globalPosition).dx;
    if (!localX.isFinite) return null;
    return localX.clamp(0.0, lane.size.width) / pixelsPerSecond;
  }

  ProjectTimelineTrack? _trackAt(Offset globalPosition) {
    final tracks = widget.tracks?.items ?? const <ProjectTimelineTrack>[];
    for (final track in tracks) {
      final context = _laneKeys[track.trackId]?.currentContext;
      final renderObject = context?.findRenderObject();
      if (renderObject is! RenderBox) continue;
      final origin = renderObject.localToGlobal(Offset.zero);
      final rect = origin & renderObject.size;
      if (rect.contains(globalPosition)) return track;
    }
    return null;
  }

  double _pixelsPerSecondForGesture() {
    return _pixelsPerSecond;
  }
}

const double _compactTrackPillWidth = 30;

/// Caches the [MemoryImage] provider for each media clip's preview artifact so
/// rebuilding a clip does not allocate a new provider every time and miss the
/// image cache, re-decoding the waveform/thumbnail on mobile.
class _ClipPreviewImageCache {
  final Map<String, ({Uint8List bytes, MemoryImage image})> _entries = {};

  MemoryImage imageFor(String mediaId, Uint8List bytes) {
    final existing = _entries[mediaId];
    if (existing != null && identical(existing.bytes, bytes)) {
      return existing.image;
    }
    final image = MemoryImage(bytes);
    _entries[mediaId] = (bytes: bytes, image: image);
    return image;
  }
}

class _TrackRenameDialog extends StatefulWidget {
  const _TrackRenameDialog({required this.initial, required this.codeLabel});

  final String initial;
  final String codeLabel;

  @override
  State<_TrackRenameDialog> createState() => _TrackRenameDialogState();
}

class _TrackRenameDialogState extends State<_TrackRenameDialog> {
  late final TextEditingController _controller = TextEditingController(
    text: widget.initial,
  );

  @override
  void dispose() {
    _controller.dispose();
    super.dispose();
  }

  @override
  Widget build(BuildContext context) {
    return AlertDialog(
      title: const Text('Rename track'),
      content: TextField(
        key: const ValueKey('track-rename-field'),
        controller: _controller,
        autofocus: true,
        maxLength: 32,
        decoration: InputDecoration(
          labelText: 'Display name',
          hintText: widget.codeLabel,
        ),
        onSubmitted: (value) => Navigator.of(context).pop(value.trim()),
      ),
      actions: [
        TextButton(
          key: const ValueKey('track-rename-cancel'),
          onPressed: () => Navigator.of(context).pop(),
          child: const Text('Cancel'),
        ),
        FilledButton(
          key: const ValueKey('track-rename-save'),
          onPressed: () => Navigator.of(context).pop(_controller.text.trim()),
          child: const Text('Save'),
        ),
      ],
    );
  }
}

/// Touch-friendly `− / Layer N / +` stepper shared by the track sheet (and any
/// other layer surface), using the same 1-based layer numbering as the labels.
class _TrackLayerStepper extends StatelessWidget {
  const _TrackLayerStepper({
    required this.layerNumber,
    required this.onDecrease,
    required this.onIncrease,
    required this.decreaseKey,
    required this.increaseKey,
    required this.labelKey,
  });

  final int layerNumber;
  final VoidCallback? onDecrease;
  final VoidCallback? onIncrease;
  final Key decreaseKey;
  final Key increaseKey;
  final Key labelKey;

  @override
  Widget build(BuildContext context) {
    return DecoratedBox(
      decoration: BoxDecoration(
        color: OrColors.surface,
        borderRadius: BorderRadius.circular(OrRadii.small),
        border: Border.all(color: OrColors.borderStrong),
      ),
      child: Row(
        mainAxisSize: MainAxisSize.min,
        children: [
          IconButton(
            key: decreaseKey,
            tooltip: 'Decrease layer',
            onPressed: onDecrease,
            padding: EdgeInsets.zero,
            constraints: const BoxConstraints.tightFor(width: 44, height: 44),
            icon: const Icon(Icons.remove, size: 17),
          ),
          ConstrainedBox(
            constraints: const BoxConstraints(minWidth: 62, minHeight: 44),
            child: Center(
              child: Text(
                'Layer $layerNumber',
                key: labelKey,
                maxLines: 1,
                style: const TextStyle(
                  color: OrColors.text,
                  fontSize: OrType.metadataCompactSize,
                  fontWeight: FontWeight.w600,
                ),
              ),
            ),
          ),
          IconButton(
            key: increaseKey,
            tooltip: 'Increase layer',
            onPressed: onIncrease,
            padding: EdgeInsets.zero,
            constraints: const BoxConstraints.tightFor(width: 44, height: 44),
            icon: const Icon(Icons.add, size: 17),
          ),
        ],
      ),
    );
  }
}

/// The compact sticky lane pill shown when the full track header is hidden on
/// a phone in portrait: just the track label and a small state dot.
class _CompactTrackPill extends StatelessWidget {
  const _CompactTrackPill({
    required this.track,
    required this.label,
    this.layerNumber,
    required this.selected,
    required this.active,
    required this.anySolo,
    required this.onTap,
  });

  final ProjectTimelineTrack track;
  final String label;
  final int? layerNumber;
  final bool selected;
  final bool active;
  final bool anySolo;
  final VoidCallback onTap;

  @override
  Widget build(BuildContext context) {
    final status = <String>[
      if (!active) anySolo ? 'silenced by solo' : 'disabled',
      if (track.state.locked) 'locked',
      if (track.state.solo) 'solo',
      if (track.state.muted) 'muted',
    ];
    final Color? dot = !active
        ? OrColors.warning
        : track.state.locked
        ? OrColors.textMuted
        : track.state.solo
        ? OrColors.selection
        : track.state.muted
        ? OrColors.warning
        : null;
    return Semantics(
      button: true,
      selected: selected,
      label:
          'Track $label'
          '${layerNumber == null ? '' : ', layer $layerNumber'}'
          '${status.isEmpty ? '' : ', ${status.join(', ')}, '}'
          'tap for track controls',
      hint: 'Opens visibility, mute, lock, rename and track actions',
      child: Tooltip(
        message:
            '${trackKindLabel(track.kind)} $label'
            '${layerNumber == null ? '' : ' · L$layerNumber'}'
            '${status.isEmpty ? '' : ' · ${status.join(' · ')}'}',
        child: Material(
          color: Colors.transparent,
          child: InkWell(
            key: ValueKey('timeline-track-pill-${track.trackId}'),
            onTap: onTap,
            borderRadius: BorderRadius.circular(OrRadii.small),
            child: Container(
              decoration: BoxDecoration(
                color: selected
                    ? OrColors.selection.withValues(alpha: 0.24)
                    : OrColors.backgroundRaised.withValues(alpha: 0.86),
                borderRadius: BorderRadius.circular(OrRadii.small),
                border: Border.all(
                  color: selected ? OrColors.selection : OrColors.borderStrong,
                  width: selected ? 1.4 : 1,
                ),
              ),
              alignment: Alignment.center,
              child: MediaQuery.withClampedTextScaling(
                maxScaleFactor: 1.0,
                child: Column(
                  mainAxisSize: MainAxisSize.min,
                  children: [
                    Text(
                      label,
                      maxLines: 1,
                      overflow: TextOverflow.clip,
                      textAlign: TextAlign.center,
                      style: const TextStyle(
                        color: OrColors.text,
                        fontSize: OrType.metadataCompactSize,
                        fontWeight: FontWeight.w700,
                        height: 1.1,
                      ),
                    ),
                    if (layerNumber != null)
                      Text(
                        'L$layerNumber',
                        key: ValueKey(
                          'timeline-track-layer-pill-${track.trackId}',
                        ),
                        maxLines: 1,
                        overflow: TextOverflow.clip,
                        textAlign: TextAlign.center,
                        style: TextStyle(
                          color: OrColors.text.withValues(alpha: 0.6),
                          fontSize: OrType.tinySize,
                          fontWeight: FontWeight.w600,
                          height: 1.05,
                        ),
                      ),
                    if (dot != null)
                      Container(
                        width: 5,
                        height: 5,
                        margin: const EdgeInsets.only(top: 2),
                        decoration: BoxDecoration(
                          color: dot,
                          shape: BoxShape.circle,
                        ),
                      ),
                  ],
                ),
              ),
            ),
          ),
        ),
      ),
    );
  }
}

/// Width of the track-header gutter beside each timeline lane.
///
/// The gutter has to hold two 11 px labels plus the track controls inside a
/// fixed-height lane, and the label column carries a "loaded / total" count
/// that wraps when it is squeezed, overflowing the lane. The wide layout gets
/// enough room for a three-digit count on one line; compact keeps the legacy
/// width so the gutter still fits a small screen.
/// The track header must hold its name, its clip count and its four controls: the
/// enabled, lock and solo toggles and the move menu. The desktop width grew by the
/// move control's footprint, because squeezing the count is worse than giving the
/// timeline 32 fewer pixels; the compact width fits the same controls at compact
/// density and is guarded at 320x440 and 320x480.
double _timelineTrackHeaderWidthFor(double availableWidth) {
  if (availableWidth < _timelineNarrowHeaderBreakpoint) return 136;
  return OrBreakpoints.isCompact(availableWidth) ? 272 : 368;
}

const double _timelineNarrowHeaderBreakpoint = 480;

// A track header is a FIXED 272 px on a compact width and 368 otherwise, and it
// is NOT narrowed to give the lane room. Narrowing it was tried on 2026-12-09 to
// give a 320 px window a lane wider than 48 px, and every step of it overflowed
// the header's own Row (`:3481`) at a 200 % text setting: 160 px raised
// `A RenderFlex overflowed by 54 pixels on the right` (`compact-editor-journey`),
// 216 px raised 14 and 244 px raised 18 (`a phone with large text spends its
// height on the timeline`, `short compact viewer does not overflow once frames
// exist`). The five 40 px targets do not shrink and the label that ellipsizes
// cannot buy back 60 px. The lane is what gives way instead, by SCROLLING, which
// it already could; a phone-width lane is 48 px and that is recorded as an open
// limit rather than paid for with a control.
const double _timelineRulerHeight = 38;
const double _timelineLaneHeight = 58;

/// Height of the strip that says a lane has more clips to load.
const double _timelineLoadMoreHeight = 32;

/// The largest text scale a track header's lines can honour.
///
/// The lane is a fixed [_timelineLaneHeight] because every clip on it is drawn
/// against that height: the ruler, the drag maths and the clip bodies all agree
/// on it. A visual track can carry three lines — name, layer and clip count —
/// so the clamp is derived from that worst case instead of the audio two-line
/// case: the label cannot grow, so it grows as far as the lane allows instead
/// of painting over the clip below it.
const double _trackHeaderMaxTextScale =
    (_timelineLaneHeight - 2) / (3 * OrType.tinySize * 1.3 + 4);

/// How wide the playhead's grab band is in the lanes. Wide enough for a
/// pointer, narrow enough that a clip press beside the line still selects.
const double _playheadGrabWidth = 12;

double _timelineTickSeconds(double duration, double width) {
  final marks = (width / 100).ceil().clamp(1, 1000);
  final needed = duration / marks;
  return math.max(5, (needed / 5).ceil() * 5).toDouble();
}

enum _TimelinePointerEditKind { move, trim }

class _TimelinePointerGesture {
  _TimelinePointerGesture.move({
    required this.token,
    required this.project,
    required this.sourceTrack,
    required this.clip,
    required this.startGlobalPosition,
    required this.pixelsPerSecond,
  }) : kind = _TimelinePointerEditKind.move,
       edge = ProjectTimelineTrimEdge.start,
       targetTrackId = sourceTrack.trackId;

  _TimelinePointerGesture.trim({
    required this.token,
    required this.project,
    required this.sourceTrack,
    required this.clip,
    required this.edge,
    required this.startGlobalPosition,
    required this.pixelsPerSecond,
  }) : kind = _TimelinePointerEditKind.trim,
       targetTrackId = sourceTrack.trackId;

  final int token;
  final ProjectReadModel project;
  final ProjectTimelineTrack sourceTrack;
  final ProjectTimelineClip clip;
  final _TimelinePointerEditKind kind;
  final ProjectTimelineTrimEdge edge;
  final Offset startGlobalPosition;
  final double pixelsPerSecond;
  String targetTrackId;
  double deltaPixels = 0;
  bool invalidLane = false;

  static final ProjectRationalTime _minimumClipSpan = ProjectRationalTime(
    BigInt.one,
    1000,
  );
  static final ProjectRationalTime _timelineStart = ProjectRationalTime(
    BigInt.zero,
    1,
  );

  double get deltaSeconds => deltaPixels / pixelsPerSecond;

  ProjectRationalTime get pointerDelta {
    final milliseconds = (deltaSeconds * 1000).round();
    return ProjectRationalTime(BigInt.from(milliseconds), 1000);
  }

  /// A trim can never make a clip empty or start before the timeline does.
  ProjectRationalTime get rawTargetTime {
    final delta = pointerDelta;
    return switch (kind) {
      _TimelinePointerEditKind.move => clip.timelineStart.add(delta),
      _TimelinePointerEditKind.trim => switch (edge) {
        ProjectTimelineTrimEdge.start => () {
          final proposed = clip.timelineStart.add(delta);
          if (proposed.compareTo(_timelineStart) <= 0) return _timelineStart;
          final latest = clip.timelineEnd.add(
            ProjectRationalTime(
              -_minimumClipSpan.numerator,
              _minimumClipSpan.denominator,
            ),
          );
          return proposed.compareTo(latest) >= 0 ? latest : proposed;
        }(),
        ProjectTimelineTrimEdge.end => () {
          final proposed = clip.timelineEnd.add(delta);
          final earliest = clip.timelineStart.add(_minimumClipSpan);
          return proposed.compareTo(earliest) <= 0 ? earliest : proposed;
        }(),
      },
    };
  }

  /// The duration the clip would have at [rawTargetTime].
  ProjectRationalTime get targetDuration {
    final target = rawTargetTime;
    return switch (kind) {
      _TimelinePointerEditKind.move => clip.timelineDuration,
      _TimelinePointerEditKind.trim => switch (edge) {
        ProjectTimelineTrimEdge.start => clip.timelineEnd.add(
          ProjectRationalTime(-target.numerator, target.denominator),
        ),
        ProjectTimelineTrimEdge.end => target.add(
          ProjectRationalTime(
            -clip.timelineStart.numerator,
            clip.timelineStart.denominator,
          ),
        ),
      },
    };
  }

  /// Whether a trim drag extends the clip beyond its original duration.
  ///
  /// Direction is decided against the original duration, so dragging the start
  /// handle left extends while dragging it right shortens.
  bool get isTrimExtending =>
      kind == _TimelinePointerEditKind.trim &&
      targetDuration.compareTo(clip.timelineDuration) > 0;

  ProjectTimelineSnapOperation get snapOperation => switch (kind) {
    _TimelinePointerEditKind.move => ProjectTimelineSnapOperation.move,
    _TimelinePointerEditKind.trim =>
      edge == ProjectTimelineTrimEdge.start
          ? ProjectTimelineSnapOperation.trimStart
          : ProjectTimelineSnapOperation.trimEnd,
  };

  double get visualStartSeconds => switch (kind) {
    _TimelinePointerEditKind.move =>
      clip.timelineStart.secondsForDisplay + deltaSeconds,
    _TimelinePointerEditKind.trim =>
      edge == ProjectTimelineTrimEdge.start
          ? rawTargetTime.secondsForDisplay
          : clip.timelineStart.secondsForDisplay,
  };

  double get visualDurationSeconds => switch (kind) {
    _TimelinePointerEditKind.move => clip.timelineDuration.secondsForDisplay,
    _TimelinePointerEditKind.trim =>
      edge == ProjectTimelineTrimEdge.start
          ? clip.timelineEnd.secondsForDisplay - rawTargetTime.secondsForDisplay
          : rawTargetTime.secondsForDisplay -
                clip.timelineStart.secondsForDisplay,
  };
}

class _TimelineSnapGuide {
  const _TimelineSnapGuide({
    required this.trackId,
    required this.time,
    required this.targetKind,
    this.markerId,
  });

  final String trackId;
  final ProjectRationalTime time;
  final ProjectTimelineSnapTargetKind targetKind;
  final String? markerId;
}

class _TimelineMarkerRuler extends StatefulWidget {
  const _TimelineMarkerRuler({
    required this.markers,
    required this.playhead,
    required this.pixelsPerSecond,
    required this.tickSeconds,
    required this.width,
    required this.loadingMore,
    required this.onLoadMore,
    required this.busy,
    required this.snapGuide,
    required this.onOpenMarker,
    required this.onMoveMarker,
    this.contentEnd,
    this.onScrubTo,
    this.onScrubEnd,
  });

  final List<ProjectTimelineMarker> markers;
  final ValueListenable<ProjectRationalTime?> playhead;

  /// The last scrubbable time. The ruler stops there, like the viewer slider.
  final ProjectRationalTime? contentEnd;
  final double pixelsPerSecond;
  final double tickSeconds;
  final double width;
  final bool loadingMore;
  final VoidCallback? onLoadMore;
  final bool busy;
  final _TimelineSnapGuide? snapGuide;
  final ValueChanged<ProjectTimelineMarker> onOpenMarker;
  final Future<void> Function(ProjectTimelineMarker, ProjectRationalTime)?
  onMoveMarker;

  /// Presses and drags anywhere on the ruler move the playhead, the gesture
  /// CapCut uses. Null when no preview can seek, so the ruler stays inert.
  final ValueChanged<ProjectRationalTime>? onScrubTo;
  final VoidCallback? onScrubEnd;

  @override
  State<_TimelineMarkerRuler> createState() => _TimelineMarkerRulerState();
}

class _TimelineMarkerRulerState extends State<_TimelineMarkerRuler> {
  ProjectTimelineMarker? _draggingMarker;
  Offset? _dragStart;
  double _dragDeltaPixels = 0;
  bool _scrubbing = false;

  @override
  Widget build(BuildContext context) {
    final markerWidgets = <Widget>[
      Positioned.fill(
        child: CustomPaint(
          painter: TimelineRulerPainter(
            pixelsPerSecond: widget.pixelsPerSecond,
            tickSeconds: widget.tickSeconds,
          ),
        ),
      ),
      // Pressing or dragging the ruler moves the playhead, the gesture CapCut
      // uses. The layer sits under the markers and the "Markers" button so a
      // marker keeps its own press; the timeline body still scrolls from the
      // wheel and the scrollbar.
      if (widget.onScrubTo != null)
        Positioned.fill(
          child: MouseRegion(
            cursor: SystemMouseCursors.resizeLeftRight,
            child: Semantics(
              label: 'Timeline ruler',
              hint: 'Press or drag to move the playhead',
              child: GestureDetector(
                key: const ValueKey('timeline-ruler-scrub'),
                behavior: HitTestBehavior.translucent,
                onTapDown: (details) => _scrubTo(details.localPosition.dx),
                onTapUp: (_) => _endScrub(),
                onTapCancel: _endScrub,
                onHorizontalDragStart: (details) =>
                    _scrubTo(details.localPosition.dx),
                onHorizontalDragUpdate: (details) =>
                    _scrubTo(details.localPosition.dx),
                onHorizontalDragEnd: (_) => _endScrub(),
                onHorizontalDragCancel: _endScrub,
              ),
            ),
          ),
        ),
      for (final marker in widget.markers) ..._markerWidgets(marker),
      if (widget.snapGuide?.targetKind == ProjectTimelineSnapTargetKind.marker)
        Positioned(
          key: const ValueKey('timeline-snap-feedback'),
          left: _xFor(widget.snapGuide!.time),
          top: 0,
          bottom: 0,
          width: 2,
          child: ColoredBox(color: OrColors.selection),
        ),
      if (widget.snapGuide?.targetKind == ProjectTimelineSnapTargetKind.marker)
        Positioned(
          top: 1,
          right: widget.onLoadMore == null ? 4 : 92,
          child: DecoratedBox(
            decoration: BoxDecoration(
              color: OrColors.selection,
              borderRadius: BorderRadius.circular(OrRadii.small),
            ),
            child: Padding(
              padding: const EdgeInsets.symmetric(horizontal: 5, vertical: 2),
              child: Text(
                'Snap: marker',
                style: const TextStyle(
                  color: OrColors.primaryText,
                  fontSize: OrType.tinySize,
                  fontWeight: FontWeight.w600,
                ),
              ),
            ),
          ),
        ),
      if (widget.onLoadMore != null)
        Positioned(
          top: 0,
          right: 2,
          child: TextButton.icon(
            key: const ValueKey('timeline-marker-load-more'),
            onPressed: widget.busy || widget.loadingMore
                ? null
                : widget.onLoadMore,
            icon: widget.loadingMore
                ? const SizedBox.square(
                    dimension: 11,
                    child: CircularProgressIndicator(strokeWidth: 1.5),
                  )
                : const Icon(Icons.expand_more, size: 13),
            label: const Text('Markers'),
            style: TextButton.styleFrom(
              minimumSize: const Size(0, 28),
              padding: const EdgeInsets.symmetric(horizontal: 4),
              textStyle: const TextStyle(fontSize: OrType.tinySize),
            ),
          ),
        ),
    ];
    return DecoratedBox(
      decoration: const BoxDecoration(
        color: OrColors.surface,
        border: Border(bottom: BorderSide(color: OrColors.border)),
      ),
      child: Stack(
        clipBehavior: Clip.hardEdge,
        children: [
          Positioned.fill(
            child: RepaintBoundary(
              child: Stack(
                clipBehavior: Clip.hardEdge,
                children: markerWidgets,
              ),
            ),
          ),
          Positioned(
            left: 0,
            top: 0,
            bottom: 0,
            width: 2,
            child: IgnorePointer(
              child: ValueListenableBuilder<ProjectRationalTime?>(
                valueListenable: widget.playhead,
                builder: (context, playhead, _) {
                  if (playhead == null) return const SizedBox.shrink();
                  return Transform.translate(
                    offset: Offset(_xFor(playhead), 0),
                    child: const RepaintBoundary(
                      key: ValueKey('timeline-playhead-ruler'),
                      child: ColoredBox(color: OrColors.selection),
                    ),
                  );
                },
              ),
            ),
          ),
          Positioned(
            left: 0,
            top: 1,
            width: 12,
            height: 9,
            child: IgnorePointer(
              child: ValueListenableBuilder<ProjectRationalTime?>(
                valueListenable: widget.playhead,
                builder: (context, playhead, _) {
                  if (playhead == null) return const SizedBox.shrink();
                  final x = _xFor(playhead);
                  final left = (x - 6)
                      .clamp(0.0, math.max(0.0, widget.width - 12))
                      .toDouble();
                  return Transform.translate(
                    offset: Offset(left, 0),
                    child: RepaintBoundary(
                      child: CustomPaint(
                        key: const ValueKey('timeline-playhead-handle'),
                        painter: TimelinePlayheadHandlePainter(
                          color: OrColors.selection,
                          apex: (x - left).clamp(0.0, 12.0).toDouble(),
                        ),
                      ),
                    ),
                  );
                },
              ),
            ),
          ),
        ],
      ),
    );
  }

  List<Widget> _markerWidgets(ProjectTimelineMarker marker) {
    final moving = _draggingMarker?.markerId == marker.markerId;
    final time = moving ? _dragTargetTime(marker) : marker.timelineTime;
    final x = _xFor(time);
    final labelWidth = math.min(110.0, math.max(54.0, widget.width - 8));
    final labelLeft = (x - labelWidth / 2).clamp(
      2.0,
      math.max(2.0, widget.width - labelWidth - 2),
    );
    final label = marker.label.isEmpty ? 'Marker' : marker.label;
    final handle = Semantics(
      button: true,
      label: 'Marker $label at ${time.canonical}',
      hint: 'Drag to move. Activate for marker actions.',
      child: GestureDetector(
        key: ValueKey('timeline-marker-${marker.markerId}'),
        behavior: HitTestBehavior.opaque,
        onTap: () => widget.onOpenMarker(marker),
        onPanStart: widget.busy || widget.onMoveMarker == null
            ? null
            : (details) {
                setState(() {
                  _draggingMarker = marker;
                  _dragStart = details.globalPosition;
                  _dragDeltaPixels = 0;
                });
              },
        onPanUpdate: widget.busy || widget.onMoveMarker == null
            ? null
            : (details) {
                if (_draggingMarker?.markerId != marker.markerId ||
                    _dragStart == null) {
                  return;
                }
                setState(() {
                  _dragDeltaPixels = details.globalPosition.dx - _dragStart!.dx;
                });
              },
        onPanEnd: widget.busy || widget.onMoveMarker == null
            ? null
            : (_) {
                if (_draggingMarker?.markerId != marker.markerId) return;
                final target = _dragTargetTime(marker);
                setState(() {
                  _draggingMarker = null;
                  _dragStart = null;
                  _dragDeltaPixels = 0;
                });
                unawaited(widget.onMoveMarker!(marker, target));
              },
        onPanCancel: widget.busy || widget.onMoveMarker == null
            ? null
            : () {
                if (_draggingMarker?.markerId != marker.markerId) return;
                setState(() {
                  _draggingMarker = null;
                  _dragStart = null;
                  _dragDeltaPixels = 0;
                });
              },
        child: Container(
          width: labelWidth,
          height: _timelineRulerHeight,
          alignment: Alignment.topCenter,
          padding: const EdgeInsets.only(top: 2),
          child: DecoratedBox(
            decoration: BoxDecoration(
              color: moving ? OrColors.selection : OrColors.backgroundRaised,
              border: Border.all(
                color: moving ? OrColors.selection : OrColors.borderStrong,
              ),
              borderRadius: BorderRadius.circular(OrRadii.small),
            ),
            child: Padding(
              padding: const EdgeInsets.symmetric(horizontal: 4, vertical: 1),
              child: Text(
                label,
                maxLines: 1,
                overflow: TextOverflow.ellipsis,
                style: TextStyle(
                  color: moving ? OrColors.primaryText : OrColors.text,
                  fontSize: OrType.tinySize,
                  fontWeight: FontWeight.w600,
                ),
              ),
            ),
          ),
        ),
      ),
    );
    return [
      Positioned(
        left: x - 1,
        top: 0,
        bottom: 0,
        width: 2,
        child: IgnorePointer(
          child: ColoredBox(
            color: moving ? OrColors.selection : OrColors.borderStrong,
          ),
        ),
      ),
      Positioned(left: labelLeft.toDouble(), top: 0, child: handle),
    ];
  }

  double _xFor(ProjectRationalTime time) =>
      (time.secondsForDisplay * widget.pixelsPerSecond)
          .clamp(0.0, math.max(0.0, widget.width - 1))
          .toDouble();

  /// Turns a ruler-local pointer position into a playhead time.
  ///
  /// Pressing past the end of the sequence lands on the end rather than on a
  /// time the preview has no frame for, which keeps the drag reversible: the
  /// playhead stays where the last rendered frame is.
  void _scrubTo(double dx) {
    final onScrubTo = widget.onScrubTo;
    if (onScrubTo == null) return;
    final pixels = dx.clamp(0.0, math.max(0.0, widget.width)).toDouble();
    var time = rationalTimeFromSeconds(pixels / widget.pixelsPerSecond);
    final end = widget.contentEnd;
    if (end != null && compareProjectRational(time, end) > 0) {
      time = end;
    }
    _scrubbing = true;
    onScrubTo(time);
  }

  void _endScrub() {
    if (!_scrubbing) return;
    setState(() => _scrubbing = false);
    widget.onScrubEnd?.call();
  }

  ProjectRationalTime _dragTargetTime(ProjectTimelineMarker marker) {
    final milliseconds = (_dragDeltaPixels / widget.pixelsPerSecond * 1000)
        .round();
    final target = marker.timelineTime.add(
      ProjectRationalTime(BigInt.from(milliseconds), 1000),
    );
    return target.numerator < BigInt.zero
        ? ProjectRationalTime(BigInt.zero, 1)
        : target;
  }
}

enum _TrackHeaderAction {
  lock,
  solo,
  mix,
  layerUp,
  layerDown,
  moveUp,
  moveDown,
  muteSound,
  effects,
  remove,
}

class _TimelineTrackHeader extends StatelessWidget {
  const _TimelineTrackHeader({
    required this.track,
    required this.label,
    required this.countLabel,
    this.layerNumber,
    this.layerUpIndex,
    this.layerDownIndex,
    required this.trackIndex,
    required this.trackCount,
    required this.selected,
    required this.onSelect,
    required this.anySolo,
    required this.busy,
    required this.project,
    required this.onRemove,
    required this.onSetState,
    required this.onCreateBus,
    required this.onMove,
    required this.buses,
    this.onSetBusRoom,
    this.onSetBusLevel,
    this.onSetBusState,
  });

  final ProjectTimelineTrack track;

  /// Every bus this project holds, for the mixer's group picker.
  final List<ProjectAudioBus> buses;
  final String label;
  final String countLabel;
  final int? layerNumber;
  final int? layerUpIndex;
  final int? layerDownIndex;
  final int trackIndex;
  final int trackCount;
  final bool selected;
  final VoidCallback onSelect;
  final bool anySolo;
  final bool busy;
  final ProjectReadModel? project;
  final Future<void> Function(ProjectReadModel, ProjectTimelineTrack)? onRemove;
  final Future<void> Function(
    ProjectReadModel,
    ProjectTimelineTrack,
    ProjectTimelineTrackState,
  )?
  onSetState;
  final Future<ProjectAudioBus?> Function(ProjectReadModel, String)?
  onCreateBus;

  /// Changes the room on a group tracks already feed.
  final Future<void> Function(ProjectReadModel, String, int, int)? onSetBusRoom;

  /// Changes a group's own fader/pan while keeping its stages and mute/solo.
  final Future<void> Function(ProjectReadModel, String, int, int)?
  onSetBusLevel;

  /// Silences a group, or auditions it, keeping everything else it holds.
  final Future<void> Function(ProjectReadModel, String, bool, bool)?
  onSetBusState;
  final Future<void> Function(ProjectReadModel, ProjectTimelineTrack, int)?
  onMove;

  @override
  Widget build(BuildContext context) {
    final visual = track.kind != ProjectTimelineTrackKind.audio;
    final kind = trackKindLabel(track.kind);
    final icon = switch (track.kind) {
      ProjectTimelineTrackKind.video => Icons.movie_outlined,
      ProjectTimelineTrackKind.audio => Icons.graphic_eq_outlined,
      ProjectTimelineTrackKind.text => Icons.title,
      ProjectTimelineTrackKind.caption => Icons.subtitles_outlined,
    };
    // A soloed track silences its unsoloed siblings, so "enabled" must read
    // through the solo state or assistive tech hears the wrong thing.
    final active = anySolo
        ? track.state.solo
        : (visual ? track.state.visible : !track.state.muted);
    final activeLabel = active
        ? 'active'
        : (anySolo ? 'silenced by solo' : 'disabled');
    final removable = track.clipCount == 0 && !busy && project != null;
    void submit(ProjectTimelineTrackState state) {
      final handler = onSetState;
      final currentProject = project;
      if (busy || handler == null || currentProject == null) return;
      unawaited(handler(currentProject, track, state));
    }

    final narrow =
        MediaQuery.sizeOf(context).width < _timelineNarrowHeaderBreakpoint;

    return Semantics(
      container: true,
      selected: selected,
      label:
          '$kind track $label, ${track.clipCount} clips, $activeLabel, ${track.state.locked ? 'locked' : 'unlocked'}, ${track.state.solo ? 'solo' : 'not solo'}, position ${trackIndex + 1} of $trackCount'
          '${layerNumber == null ? '' : ', layer $layerNumber'}',
      child: GestureDetector(
        key: ValueKey('timeline-track-select-${track.trackId}'),
        behavior: HitTestBehavior.opaque,
        onTap: onSelect,
        child: Container(
          height: _timelineLaneHeight,
          padding: const EdgeInsets.only(left: OrSpacing.x2),
          decoration: BoxDecoration(
            color: selected
                ? OrColors.selection.withValues(alpha: 0.14)
                : OrColors.backgroundRaised,
            border: Border(
              right: BorderSide(
                color: selected ? OrColors.selection : OrColors.border,
                width: selected ? 2 : 1,
              ),
              bottom: const BorderSide(color: OrColors.border),
            ),
          ),
          child: Row(
            children: [
              // The kind icon is the first thing that can go: the label beside it
              // already says "Audio track A1", and the 272 px compact header has to
              // hold five controls. Dropping it there is what buys the room, instead
              // of hiding a control.
              if (!OrBreakpoints.isCompact(
                MediaQuery.sizeOf(context).width,
              )) ...[
                Icon(icon, size: 15, color: OrColors.textSecondary),
                const SizedBox(width: OrSpacing.x1),
              ],
              Expanded(
                child: MediaQuery.withClampedTextScaling(
                  maxScaleFactor: _trackHeaderMaxTextScale,
                  child: Column(
                    mainAxisAlignment: MainAxisAlignment.center,
                    crossAxisAlignment: CrossAxisAlignment.start,
                    children: [
                      Text(
                        label,
                        maxLines: 1,
                        overflow: TextOverflow.ellipsis,
                        style: const TextStyle(
                          fontSize: OrType.tinySize,
                          fontWeight: FontWeight.w600,
                        ),
                      ),
                      if (layerNumber != null)
                        Text(
                          'L$layerNumber',
                          key: ValueKey(
                            'timeline-track-layer-header-${track.trackId}',
                          ),
                          maxLines: 1,
                          overflow: TextOverflow.ellipsis,
                          style: TextStyle(
                            fontSize: OrType.tinySize,
                            color: OrColors.text.withValues(alpha: 0.6),
                            fontWeight: FontWeight.w600,
                            height: 1.15,
                          ),
                        ),
                      Text(
                        countLabel,
                        maxLines: 1,
                        overflow: TextOverflow.ellipsis,
                        style: const TextStyle(
                          fontSize: OrType.tinySize,
                          color: OrColors.textMuted,
                        ),
                      ),
                    ],
                  ),
                ),
              ),
              if (narrow) ...[
                IconButton(
                  key: ValueKey('timeline-track-enabled-${track.trackId}'),
                  tooltip: visual
                      ? (track.state.visible ? 'Hide track' : 'Show track')
                      : (track.state.muted ? 'Unmute track' : 'Mute track'),
                  onPressed: busy || project == null || onSetState == null
                      ? null
                      : () => submit(
                          visual
                              ? track.state.copyWith(
                                  visible: !track.state.visible,
                                )
                              : track.state.copyWith(muted: !track.state.muted),
                        ),
                  padding: EdgeInsets.zero,
                  constraints: const BoxConstraints.tightFor(
                    width: 40,
                    height: 40,
                  ),
                  visualDensity: VisualDensity.standard,
                  icon: Icon(
                    visual
                        ? (track.state.visible
                              ? Icons.visibility_outlined
                              : Icons.visibility_off_outlined)
                        : (track.state.muted
                              ? Icons.volume_off_outlined
                              : Icons.volume_up_outlined),
                    size: 15,
                  ),
                ),
                PopupMenuButton<_TrackHeaderAction>(
                  key: ValueKey('timeline-track-more-${track.trackId}'),
                  tooltip: 'Track actions $label',
                  padding: EdgeInsets.zero,
                  enabled: project != null,
                  onSelected: (action) {
                    switch (action) {
                      case _TrackHeaderAction.lock:
                        submit(
                          track.state.copyWith(locked: !track.state.locked),
                        );
                        break;
                      case _TrackHeaderAction.solo:
                        submit(track.state.copyWith(solo: !track.state.solo));
                        break;
                      case _TrackHeaderAction.mix:
                        if (onSetState != null &&
                            onCreateBus != null &&
                            onSetBusRoom != null &&
                            onSetBusState != null) {
                          unawaited(
                            showTrackMixDialog(
                              context: context,
                              project: project!,
                              track: track,
                              label: label,
                              buses: buses,
                              onCreateBus: onCreateBus,
                              onSetBusRoom: onSetBusRoom,
                              onSetBusLevel: onSetBusLevel,
                              onSetBusState: onSetBusState,
                              onSetState: onSetState,
                            ),
                          );
                        }
                        break;
                      case _TrackHeaderAction.layerUp:
                        if (onMove != null && layerUpIndex != null) {
                          unawaited(onMove!(project!, track, layerUpIndex!));
                        }
                        break;
                      case _TrackHeaderAction.layerDown:
                        if (onMove != null && layerDownIndex != null) {
                          unawaited(onMove!(project!, track, layerDownIndex!));
                        }
                        break;
                      case _TrackHeaderAction.moveUp:
                        if (onMove != null && trackIndex > 0) {
                          unawaited(onMove!(project!, track, trackIndex - 1));
                        }
                        break;
                      case _TrackHeaderAction.moveDown:
                        if (onMove != null && trackIndex + 1 < trackCount) {
                          unawaited(onMove!(project!, track, trackIndex + 1));
                        }
                        break;
                      case _TrackHeaderAction.muteSound:
                        submit(track.state.copyWith(muted: !track.state.muted));
                        break;
                      case _TrackHeaderAction.effects:
                        if (onSetState != null) {
                          unawaited(
                            showTrackEffectsDialog(
                              context: context,
                              project: project!,
                              track: track,
                              label: label,
                              onSetState: onSetState,
                            ),
                          );
                        }
                        break;
                      case _TrackHeaderAction.remove:
                        if (removable && onRemove != null) {
                          unawaited(onRemove!(project!, track));
                        }
                        break;
                    }
                  },
                  itemBuilder: (context) => [
                    PopupMenuItem(
                      value: _TrackHeaderAction.lock,
                      enabled: !busy && project != null && onSetState != null,
                      child: Text(
                        track.state.locked ? 'Unlock track' : 'Lock track',
                      ),
                    ),
                    PopupMenuItem(
                      value: _TrackHeaderAction.solo,
                      enabled: !busy && project != null && onSetState != null,
                      child: Text(
                        track.state.solo ? 'Unsolo track' : 'Solo track',
                      ),
                    ),
                    if (!visual)
                      PopupMenuItem(
                        value: _TrackHeaderAction.mix,
                        enabled: !busy && project != null && onSetState != null,
                        child: const Text('Mix track…'),
                      ),
                    const PopupMenuDivider(),
                    if (layerNumber != null) ...[
                      PopupMenuItem(
                        key: ValueKey(
                          'timeline-track-layer-up-${track.trackId}',
                        ),
                        value: _TrackHeaderAction.layerUp,
                        enabled:
                            layerUpIndex != null &&
                            !busy &&
                            project != null &&
                            onMove != null,
                        child: Text('Layer up (L${layerNumber! + 1})'),
                      ),
                      PopupMenuItem(
                        key: ValueKey(
                          'timeline-track-layer-down-${track.trackId}',
                        ),
                        value: _TrackHeaderAction.layerDown,
                        enabled:
                            layerDownIndex != null &&
                            !busy &&
                            project != null &&
                            onMove != null,
                        child: Text('Layer down (L${layerNumber! - 1})'),
                      ),
                      const PopupMenuDivider(),
                    ],
                    PopupMenuItem(
                      value: _TrackHeaderAction.moveUp,
                      enabled: trackIndex > 0 && !busy && onMove != null,
                      child: const Text('Move up'),
                    ),
                    PopupMenuItem(
                      value: _TrackHeaderAction.moveDown,
                      enabled:
                          trackIndex + 1 < trackCount &&
                          !busy &&
                          onMove != null,
                      child: const Text('Move down'),
                    ),
                    if (track.kind == ProjectTimelineTrackKind.video) ...[
                      const PopupMenuDivider(),
                      PopupMenuItem(
                        value: _TrackHeaderAction.muteSound,
                        enabled: !busy && project != null && onSetState != null,
                        child: Text(
                          track.state.muted ? 'Unmute sound' : 'Mute sound',
                        ),
                      ),
                    ],
                    if (visual) ...[
                      const PopupMenuDivider(),
                      PopupMenuItem(
                        value: _TrackHeaderAction.effects,
                        enabled: !busy && project != null && onSetState != null,
                        child: Text(
                          track.state.effects.isEmpty
                              ? 'Track effects…'
                              : 'Track effects (${track.state.effects.length})…',
                        ),
                      ),
                    ],
                    if (removable) ...[
                      const PopupMenuDivider(),
                      PopupMenuItem(
                        value: _TrackHeaderAction.remove,
                        child: const Text('Remove track'),
                      ),
                    ],
                  ],
                  child: const SizedBox(
                    width: 40,
                    height: 40,
                    child: Icon(Icons.more_horiz, size: 18),
                  ),
                ),
              ],
              if (!narrow) ...[
                IconButton(
                  key: ValueKey('timeline-track-enabled-${track.trackId}'),
                  tooltip: visual
                      ? (track.state.visible ? 'Hide track' : 'Show track')
                      : (track.state.muted ? 'Unmute track' : 'Mute track'),
                  onPressed: busy || project == null || onSetState == null
                      ? null
                      : () => submit(
                          visual
                              ? track.state.copyWith(
                                  visible: !track.state.visible,
                                )
                              : track.state.copyWith(muted: !track.state.muted),
                        ),
                  padding: EdgeInsets.zero,
                  constraints: const BoxConstraints.tightFor(
                    width: 40,
                    height: 40,
                  ),
                  visualDensity: VisualDensity.standard,
                  icon: Icon(
                    visual
                        ? (track.state.visible
                              ? Icons.visibility_outlined
                              : Icons.visibility_off_outlined)
                        : (track.state.muted
                              ? Icons.volume_off_outlined
                              : Icons.volume_up_outlined),
                    size: 15,
                  ),
                ),
                // One control carrying both moves: two more icon buttons overflowed
                // the 272 px compact header, which the compact guards caught.
                // A tooltip on a custom child does not reach the semantics tree, so the
                // control announces which track it moves.
                Semantics(
                  // Its own node: the header is a semantics container, so without this
                  // the control's label merges into the track's and nothing can address
                  // the menu (a screen reader reads one long track node).
                  container: true,
                  label: 'Move track $label',
                  button: true,
                  child: PopupMenuButton<int>(
                    key: ValueKey('timeline-track-move-${track.trackId}'),
                    // The tooltip names the track, so the control is unambiguous to a
                    // screen reader and to scripts/or_ui.py without a generated id.
                    tooltip: 'Move track $label',
                    // The menu carries the mute as well as the moves, so it must be
                    // reachable on a one-track project: gating the whole menu on
                    // `trackCount > 1` made the mute a control no one could press.
                    enabled:
                        !busy &&
                        project != null &&
                        ((onMove != null && trackCount > 1) ||
                            track.kind == ProjectTimelineTrackKind.video ||
                            track.state.effects.isNotEmpty),
                    itemBuilder: (context) => [
                      if (layerNumber != null) ...[
                        PopupMenuItem(
                          key: ValueKey(
                            'timeline-track-layer-up-${track.trackId}',
                          ),
                          value: -4,
                          enabled:
                              layerUpIndex != null &&
                              !busy &&
                              project != null &&
                              onMove != null,
                          child: Text('Layer up (L${layerNumber! + 1})'),
                        ),
                        PopupMenuItem(
                          key: ValueKey(
                            'timeline-track-layer-down-${track.trackId}',
                          ),
                          value: -5,
                          enabled:
                              layerDownIndex != null &&
                              !busy &&
                              project != null &&
                              onMove != null,
                          child: Text('Layer down (L${layerNumber! - 1})'),
                        ),
                        const PopupMenuDivider(),
                      ],
                      PopupMenuItem(
                        value: trackIndex - 1,
                        enabled: trackIndex > 0,
                        child: const Text('Move up'),
                      ),
                      PopupMenuItem(
                        value: trackIndex + 1,
                        enabled: trackIndex + 1 < trackCount,
                        child: const Text('Move down'),
                      ),
                      // A video track's own soundtrack is sound like any other, and
                      // it needs a mute that is not its visibility. The header has no
                      // room for a sixth control (a 101-clip count already ellipsized
                      // at 272 px), so the mute lives here, where it costs no width.
                      if (track.kind == ProjectTimelineTrackKind.video) ...[
                        const PopupMenuDivider(),
                        PopupMenuItem(
                          value: -2,
                          child: Text(
                            track.state.muted ? 'Unmute sound' : 'Mute sound',
                          ),
                        ),
                      ],
                      // A track's grade, for the same reason the mute is here: the
                      // header has five controls at 272 px and a sixth ellipsized a
                      // 101-clip count, which an existing lane caught. A menu item
                      // costs no width, and the entry says how many effects are on
                      // so the grade is discoverable without opening it.
                      ...(() {
                        if (track.kind != ProjectTimelineTrackKind.video &&
                            track.kind != ProjectTimelineTrackKind.text &&
                            track.kind != ProjectTimelineTrackKind.caption) {
                          return const <PopupMenuEntry<int>>[];
                        }
                        final count = track.state.effects.length;
                        return <PopupMenuEntry<int>>[
                          const PopupMenuDivider(),
                          PopupMenuItem(
                            value: -3,
                            child: Text(
                              count == 0
                                  ? 'Track effects…'
                                  : 'Track effects ($count)…',
                            ),
                          ),
                        ];
                      })(),
                    ],
                    onSelected: (target) {
                      if (target == -4) {
                        if (layerUpIndex != null) {
                          unawaited(onMove!(project!, track, layerUpIndex!));
                        }
                        return;
                      }
                      if (target == -5) {
                        if (layerDownIndex != null) {
                          unawaited(onMove!(project!, track, layerDownIndex!));
                        }
                        return;
                      }
                      if (target == -2) {
                        submit(track.state.copyWith(muted: !track.state.muted));
                        return;
                      }
                      if (target == -3) {
                        unawaited(
                          showTrackEffectsDialog(
                            context: context,
                            project: project,
                            track: track,
                            label: label,
                            onSetState: onSetState,
                          ),
                        );
                        return;
                      }
                      unawaited(onMove!(project!, track, target));
                    },
                    child: const Padding(
                      padding: EdgeInsets.symmetric(horizontal: 6, vertical: 8),
                      child: Icon(Icons.swap_vert, size: 17),
                    ),
                  ),
                ),
                IconButton(
                  key: ValueKey('timeline-track-lock-${track.trackId}'),
                  tooltip: track.state.locked ? 'Unlock track' : 'Lock track',
                  onPressed: busy || project == null || onSetState == null
                      ? null
                      : () => submit(
                          track.state.copyWith(locked: !track.state.locked),
                        ),
                  padding: EdgeInsets.zero,
                  constraints: const BoxConstraints.tightFor(
                    width: 40,
                    height: 40,
                  ),
                  visualDensity: VisualDensity.standard,
                  icon: Icon(
                    track.state.locked
                        ? Icons.lock_outline
                        : Icons.lock_open_outlined,
                    size: 15,
                  ),
                ),
                if (!visual)
                  IconButton(
                    key: ValueKey('timeline-track-mix-${track.trackId}'),
                    tooltip: 'Mix $label',
                    onPressed: busy || project == null || onSetState == null
                        ? null
                        : () => unawaited(
                            showTrackMixDialog(
                              context: context,
                              project: project,
                              track: track,
                              label: label,
                              buses: buses,
                              onCreateBus: onCreateBus,
                              onSetBusRoom: onSetBusRoom,
                              onSetBusLevel: onSetBusLevel,
                              onSetBusState: onSetBusState,
                              onSetState: onSetState,
                            ),
                          ),
                    padding: EdgeInsets.zero,
                    constraints: const BoxConstraints.tightFor(
                      width: 32,
                      height: 40,
                    ),
                    // An IconButton reserves a wider tap target than its box unless
                    // the density says otherwise, and five 48 px targets do not fit
                    // the 272 px compact header: the row reported "a RenderFlex
                    // overflowed by 25 pixels on the right", measured 2026-11-15
                    // after the mixer button was added. -4 horizontal on its own took
                    // that to 9 px, so this control also loses its vertical padding.
                    visualDensity: const VisualDensity(
                      horizontal: -4,
                      vertical: -4,
                    ),
                    icon: Icon(
                      Icons.tune,
                      size: 15,
                      color:
                          track.state.gainMillidecibels == 0 &&
                              track.state.panBasisPoints == 0
                          ? OrColors.textSecondary
                          : OrColors.selection,
                    ),
                  ),
                Semantics(
                  button: true,
                  label: 'Solo track ${trackIndex + 1}',
                  child: IconButton(
                    key: ValueKey('timeline-track-solo-${track.trackId}'),
                    tooltip: track.state.solo ? 'Unsolo track' : 'Solo track',
                    onPressed: busy || project == null || onSetState == null
                        ? null
                        : () => submit(
                            track.state.copyWith(solo: !track.state.solo),
                          ),
                    padding: EdgeInsets.zero,
                    constraints: const BoxConstraints.tightFor(
                      width: 40,
                      height: 40,
                    ),
                    visualDensity: VisualDensity.standard,
                    icon: Icon(
                      track.state.solo ? Icons.headphones : Icons.hearing,
                      size: 15,
                    ),
                  ),
                ),
                Tooltip(
                  message: track.clipCount == 0
                      ? 'Remove Track'
                      : 'Delete clips before removing this track.',
                  child: IconButton(
                    key: ValueKey('timeline-remove-track-${track.trackId}'),
                    tooltip: track.clipCount == 0
                        ? 'Remove Track'
                        : 'Delete clips before removing this track.',
                    onPressed: removable && onRemove != null
                        ? () => unawaited(onRemove!(project!, track))
                        : null,
                    visualDensity: VisualDensity.standard,
                    padding: EdgeInsets.zero,
                    constraints: const BoxConstraints.tightFor(
                      width: 40,
                      height: 40,
                    ),
                    icon: const Icon(Icons.remove_circle_outline, size: 16),
                  ),
                ),
              ],
            ],
          ),
        ),
      ),
    );
  }
}

class _TimelineLoadMoreHeader extends StatelessWidget {
  const _TimelineLoadMoreHeader({
    required this.trackId,
    required this.width,
    required this.loading,
    required this.busy,
    required this.onLoadMore,
  });

  final String trackId;
  final double width;
  final bool loading;
  final bool busy;
  final ValueChanged<String>? onLoadMore;

  @override
  Widget build(BuildContext context) => Container(
    width: width,
    height: 32,
    alignment: Alignment.centerLeft,
    decoration: const BoxDecoration(
      color: OrColors.backgroundRaised,
      border: Border(
        right: BorderSide(color: OrColors.border),
        bottom: BorderSide(color: OrColors.border),
      ),
    ),
    child: TextButton.icon(
      key: ValueKey('timeline-load-more-$trackId'),
      onPressed: loading || busy || onLoadMore == null
          ? null
          : () => onLoadMore!(trackId),
      icon: loading
          ? const SizedBox.square(
              dimension: 13,
              child: CircularProgressIndicator(strokeWidth: 1.5),
            )
          : const Icon(Icons.expand_more, size: 15),
      label: const Text('Load more'),
      style: TextButton.styleFrom(
        minimumSize: const Size(0, 28),
        padding: const EdgeInsets.symmetric(horizontal: OrSpacing.x2),
        textStyle: const TextStyle(fontSize: OrType.tinySize),
      ),
    ),
  );
}

class _TimelineLoadMoreLane extends StatelessWidget {
  const _TimelineLoadMoreLane({required this.width});

  final double width;

  @override
  Widget build(BuildContext context) => Container(
    height: _timelineLoadMoreHeight,
    width: width,
    decoration: const BoxDecoration(
      color: OrColors.background,
      border: Border(bottom: BorderSide(color: OrColors.border)),
    ),
  );
}

/// The bracket that ties a link group's clips together across lanes.
///
/// Drawn with a cap at each end so it reads as a span with two ends rather than
/// as a rule: the two ends are the members, and the run underneath them is what
/// says those two go together. Faint on purpose — a strip is where a person
/// looks at their clips, and a connector that competed with them for attention
/// would be a second thing to read on every frame.
class _LinkJoinPainter extends CustomPainter {
  const _LinkJoinPainter();

  @override
  void paint(Canvas canvas, Size size) {
    if (size.width <= 0 || size.height <= 0) return;
    final paint = Paint()
      ..color = OrColors.selection.withValues(alpha: 0.55)
      ..strokeWidth = 1.5
      ..strokeCap = StrokeCap.round
      ..style = PaintingStyle.stroke;
    final runY = size.height - 2;
    final path = Path()
      ..moveTo(0.5, 0)
      ..lineTo(0.5, runY)
      ..lineTo(math.max(1.0, size.width - 0.5), runY)
      ..lineTo(math.max(1.0, size.width - 0.5), 0);
    canvas.drawPath(path, paint);
  }

  @override
  bool shouldRepaint(covariant _LinkJoinPainter oldDelegate) => false;
}

enum _ClipMenuChoice {
  split,
  duplicate,
  copyClip,
  pasteClip,
  editText,
  reverse,
  freeze,
  delete,
  rippleDelete,
  advanced,
  contents,
}

/// One context-menu row: label on the left, shortcut on the right.
class _ClipMenuItem extends StatelessWidget {
  const _ClipMenuItem(this.label, this.shortcut, {this.destructive = false});

  final String label;
  final String shortcut;
  final bool destructive;

  @override
  Widget build(BuildContext context) {
    final color = destructive ? OrColors.danger : OrColors.text;
    return Row(
      children: [
        Expanded(
          child: Text(
            label,
            style: TextStyle(
              color: color,
              fontSize: OrType.metadataCompactSize,
            ),
          ),
        ),
        if (shortcut.isNotEmpty)
          Text(
            shortcut,
            style: const TextStyle(
              color: OrColors.textMuted,
              fontSize: OrType.tinySize,
            ),
          ),
      ],
    );
  }
}

class _TimelinePointerSurface extends StatefulWidget {
  const _TimelinePointerSurface({
    super.key,
    required this.child,
    required this.behavior,
    this.onTap,
    this.onTapPosition,
    this.onDoubleTap,
    this.onPanStart,
    this.onPanUpdate,
    this.onPanEnd,
    this.onPanCancel,
  });

  final Widget child;
  final HitTestBehavior behavior;
  final VoidCallback? onTap;

  /// Blade mode splits where the pointer landed, so the tap has to carry its
  /// position instead of only "something was tapped".
  final ValueChanged<Offset>? onTapPosition;

  /// A second primary click on the same surface within the double-click window.
  ///
  /// A compound clip stays reachable even where a secondary click is awkward to
  /// produce (touch, or automation); the lane's secondary click also opens the menu.
  final VoidCallback? onDoubleTap;
  final ValueChanged<DragStartDetails>? onPanStart;
  final ValueChanged<DragUpdateDetails>? onPanUpdate;
  final ValueChanged<DragEndDetails>? onPanEnd;
  final VoidCallback? onPanCancel;

  @override
  State<_TimelinePointerSurface> createState() =>
      _TimelinePointerSurfaceState();
}

class _TimelinePointerSurfaceState extends State<_TimelinePointerSurface> {
  int? _pointer;
  Offset? _start;
  bool _dragging = false;
  DateTime? _lastTapAt;
  Offset? _lastTapPosition;

  void _handleDown(PointerDownEvent event) {
    if (_pointer != null) return;
    // A clip surface must never steal a gesture that started on an input.
    if (pointerHitsEditable(event)) return;
    // The secondary button belongs to the context menu, which the lane opens
    // from its own listener. Tracking the press here as well made the release
    // fire a tap: a right-click cut the clip with the razor armed and seeked
    // when it landed on the ruler.
    if (event.buttons & kPrimaryButton == 0) return;
    _pointer = event.pointer;
    _start = event.position;
    _dragging = false;
  }

  void _handleMove(PointerMoveEvent event) {
    if (event.pointer != _pointer || _start == null) return;
    if (!_dragging) {
      if ((event.position - _start!).distance <= kTouchSlop) return;
      _dragging = true;
      widget.onPanStart?.call(DragStartDetails(globalPosition: _start!));
    }
    widget.onPanUpdate?.call(
      DragUpdateDetails(globalPosition: event.position, delta: event.delta),
    );
  }

  void _handleUp(PointerUpEvent event) {
    if (event.pointer != _pointer) return;
    if (_dragging) {
      widget.onPanEnd?.call(DragEndDetails(primaryVelocity: 0));
    } else {
      final now = DateTime.now();
      final lastAt = _lastTapAt;
      final lastPosition = _lastTapPosition;
      final doubleTap =
          widget.onDoubleTap != null &&
          lastAt != null &&
          lastPosition != null &&
          now.difference(lastAt) <= const Duration(milliseconds: 350) &&
          (lastPosition - event.position).distance <= kTouchSlop * 2;
      if (doubleTap) {
        _lastTapAt = null;
        _lastTapPosition = null;
        widget.onDoubleTap!();
      } else {
        _lastTapAt = now;
        _lastTapPosition = event.position;
        widget.onTapPosition?.call(event.localPosition);
        widget.onTap?.call();
      }
    }
    _reset();
  }

  void _handleCancel(PointerCancelEvent event) {
    if (event.pointer != _pointer) return;
    if (_dragging) widget.onPanCancel?.call();
    _reset();
  }

  void _reset() {
    _pointer = null;
    _start = null;
    _dragging = false;
  }

  @override
  Widget build(BuildContext context) => Listener(
    behavior: widget.behavior,
    onPointerDown: _handleDown,
    onPointerMove: _handleMove,
    onPointerUp: _handleUp,
    onPointerCancel: _handleCancel,
    child: widget.child,
  );
}

class _TrackDim extends StatelessWidget {
  const _TrackDim({required this.dimmed, required this.child});

  final bool dimmed;
  final Widget child;

  @override
  Widget build(BuildContext context) =>
      dimmed ? Opacity(opacity: 0.45, child: child) : child;
}

class _TimelineTrackLane extends StatelessWidget {
  const _TimelineTrackLane({
    required this.laneKey,
    required this.track,
    required this.clips,
    required this.mediaById,
    required this.mediaPreviews,
    required this.previewCache,
    required this.gestureTick,
    required this.readGesture,
    required this.width,
    required this.pixelsPerSecond,
    required this.tickSeconds,
    required this.playhead,
    required this.snapGuide,
    required this.selectedClipId,
    required this.selectedClipIds,
    required this.bladeMode,
    required this.onBladeSplit,
    required this.panning,
    required this.onPanStart,
    required this.onPanUpdate,
    required this.onPanEnd,
    required this.onPanCancel,
    this.onScrubTo,
    this.onScrubEnd,
    required this.onDropMedia,
    required this.onOpenClip,
    this.onOpenSequenceContents,
    this.onEditClipText,
    required this.onOpenClipMenu,
    required this.onMoveStart,
    required this.onMoveUpdate,
    required this.onMoveEnd,
    required this.onMoveCancel,
    required this.onTrimStart,
    required this.onTrimEnd,
    required this.onTrimUpdate,
    required this.onTrimFinish,
    required this.onTrimCancel,
  });

  final GlobalKey laneKey;
  final ProjectTimelineTrack track;
  final List<ProjectTimelineClip> clips;
  final Map<String, ProjectMediaItem> mediaById;
  final Map<String, ProjectMediaPreview> mediaPreviews;
  final double width;
  final double pixelsPerSecond;
  final double tickSeconds;
  final ValueListenable<ProjectRationalTime?> playhead;
  final _ClipPreviewImageCache previewCache;
  final ValueListenable<int> gestureTick;
  final _TimelinePointerGesture? Function() readGesture;
  final _TimelineSnapGuide? snapGuide;
  final String? selectedClipId;

  /// Every clip the owner has selected. Shift-click extends the set so a bulk
  /// delete is one gesture instead of a dialog per clip.
  final Set<String> selectedClipIds;
  final bool bladeMode;
  final void Function(ProjectTimelineClip clip, ProjectRationalTime time)?
  onBladeSplit;

  /// Whether the empty lane is currently panning the timeline viewport.
  final bool panning;
  final ValueChanged<DragStartDetails> onPanStart;
  final ValueChanged<DragUpdateDetails> onPanUpdate;
  final ValueChanged<DragEndDetails> onPanEnd;
  final VoidCallback onPanCancel;

  /// Moves the playhead from a lane press, or from dragging its line, which is
  /// the gesture CapCut binds to the whole timeline. Null when nothing can
  /// seek, so the lane keeps its select-only behaviour.
  final ValueChanged<ProjectRationalTime>? onScrubTo;
  final VoidCallback? onScrubEnd;
  final void Function(ProjectMediaItem, Offset)? onDropMedia;
  final ValueChanged<ProjectTimelineClip> onOpenClip;

  /// Opens what a compound clip draws without going through the menu.
  final ValueChanged<ProjectTimelineClip>? onOpenSequenceContents;

  /// Opens the text editor for a title or caption clip.
  final ValueChanged<ProjectTimelineClip>? onEditClipText;
  final void Function(ProjectTimelineClip, Offset) onOpenClipMenu;
  final void Function(ProjectTimelineClip, DragStartDetails)? onMoveStart;
  final void Function(ProjectTimelineClip, DragUpdateDetails)? onMoveUpdate;
  final void Function(ProjectTimelineClip, DragEndDetails)? onMoveEnd;
  final ValueChanged<ProjectTimelineClip>? onMoveCancel;
  final void Function(ProjectTimelineClip, DragStartDetails)? onTrimStart;
  final void Function(ProjectTimelineClip, DragStartDetails)? onTrimEnd;
  final void Function(ProjectTimelineClip, DragUpdateDetails)? onTrimUpdate;
  final void Function(ProjectTimelineClip, DragEndDetails)? onTrimFinish;
  final ValueChanged<ProjectTimelineClip>? onTrimCancel;

  @override
  Widget build(BuildContext context) {
    final canScrub = onScrubTo != null && !bladeMode && !track.state.locked;
    final lane = Container(
      key: laneKey,
      height: _timelineLaneHeight,
      width: width,
      decoration: const BoxDecoration(
        color: OrColors.background,
        border: Border(bottom: BorderSide(color: OrColors.border)),
      ),
      child: Listener(
        // Right-click is the desktop NLE way to reach clip operations without
        // hijacking a plain click (which now only selects). The lane resolves
        // the clip under the pointer from its time range.
        behavior: HitTestBehavior.translucent,
        onPointerDown: (event) {
          if (event.buttons & kSecondaryMouseButton == 0) return;
          if (pointerHitsEditable(event)) return;
          if (track.state.locked) {
            onOpenClip(clips.first);
            onOpenClipMenu(clips.first, event.position);
            return;
          }
          final box = laneKey.currentContext?.findRenderObject() as RenderBox?;
          if (box == null) return;
          final local = box.globalToLocal(event.position);
          final seconds = local.dx / pixelsPerSecond;
          for (final clip in clips) {
            if (seconds >= clip.timelineStart.secondsForDisplay &&
                seconds < clip.timelineEnd.secondsForDisplay) {
              // Right-click selects the clip it acts on, so the inspector and
              // the selection-dependent menu items describe the clip the owner
              // just pointed at.
              onOpenClip(clip);
              onOpenClipMenu(clip, event.position);
              return;
            }
          }
        },
        child: Stack(
          clipBehavior: Clip.hardEdge,
          children: [
            Positioned.fill(
              child: RepaintBoundary(
                child: Stack(
                  clipBehavior: Clip.hardEdge,
                  children: [
                    Positioned.fill(
                      child: CustomPaint(
                        painter: TimelineGridPainter(
                          pixelsPerSecond: pixelsPerSecond,
                          tickSeconds: tickSeconds,
                        ),
                      ),
                    ),
                    if (snapGuide?.trackId == track.trackId)
                      Positioned(
                        key: ValueKey('timeline-snap-guide-${track.trackId}'),
                        left:
                            snapGuide!.time.secondsForDisplay * pixelsPerSecond,
                        top: 0,
                        bottom: 0,
                        width: 2,
                        child: Container(color: OrColors.selection),
                      ),
                    Positioned.fill(
                      // A gesture detector, not a raw listener: the pan has to
                      // win the drag arena, otherwise the timeline scrollers
                      // take the pointer and leave their content
                      // un-hit-testable for the rest of the gesture.
                      child: MediaQuery(
                        // The lane sits inside both timeline scrollers. Give the
                        // pan recognizer a shorter slop than their scroll
                        // recognizers so a diagonal or touch drag starts as a
                        // pan instead of being stolen by one scroll axis.
                        data: MediaQuery.of(context).copyWith(
                          gestureSettings: const DeviceGestureSettings(
                            touchSlop: 4,
                          ),
                        ),
                        child: MouseRegion(
                          key: ValueKey('timeline-pan-${track.trackId}'),
                          cursor: panning
                              ? SystemMouseCursors.grabbing
                              : SystemMouseCursors.grab,
                          child: GestureDetector(
                            behavior: HitTestBehavior.translucent,
                            onPanStart: onPanStart,
                            onPanUpdate: onPanUpdate,
                            onPanEnd: onPanEnd,
                            onPanCancel: onPanCancel,
                            // A plain click on empty lane space moves the
                            // playhead. Clip presses still land on the clip
                            // above this layer, so selecting a clip never
                            // moves the playhead.
                            onTapUp:
                                onScrubTo == null ||
                                    bladeMode ||
                                    track.state.locked
                                ? null
                                : (details) {
                                    onScrubTo!(
                                      rationalTimeFromSeconds(
                                        details.localPosition.dx /
                                            pixelsPerSecond,
                                      ),
                                    );
                                    onScrubEnd?.call();
                                  },
                            onTapCancel: onScrubTo == null ? null : onScrubEnd,
                          ),
                        ),
                      ),
                    ),
                  ],
                ),
              ),
            ),
            // The playhead line is grabbable in the lane, the CapCut gesture.
            // The pan surface sits under the clips, so a press on a clip —
            // however narrow — still selects, moves or trims it, and the line
            // is grabbable everywhere else on the track.
            Positioned(
              left: 0,
              top: 0,
              bottom: 0,
              width: _playheadGrabWidth,
              child: ValueListenableBuilder<ProjectRationalTime?>(
                valueListenable: playhead,
                builder: (context, playhead, _) {
                  final seconds = playhead?.secondsForDisplay;
                  final visible =
                      seconds != null &&
                      seconds.isFinite &&
                      seconds >= 0 &&
                      seconds * pixelsPerSecond <= width;
                  if (!canScrub || !visible) return const SizedBox.shrink();
                  final playheadX = seconds * pixelsPerSecond;
                  final grabLeft = (playheadX - _playheadGrabWidth / 2)
                      .clamp(0.0, math.max(0.0, width - _playheadGrabWidth))
                      .toDouble();
                  return Transform.translate(
                    offset: Offset(grabLeft, 0),
                    child: MouseRegion(
                      key: ValueKey('timeline-playhead-grab-${track.trackId}'),
                      cursor: SystemMouseCursors.resizeLeftRight,
                      child: GestureDetector(
                        behavior: HitTestBehavior.translucent,
                        onTapDown: (details) =>
                            _scrubFromGrab(grabLeft, details.localPosition.dx),
                        onTapUp: (_) => onScrubEnd?.call(),
                        onTapCancel: onScrubEnd,
                        onHorizontalDragStart: (details) =>
                            _scrubFromGrab(grabLeft, details.localPosition.dx),
                        onHorizontalDragUpdate: (details) =>
                            _scrubFromGrab(grabLeft, details.localPosition.dx),
                        onHorizontalDragEnd: (_) => onScrubEnd?.call(),
                        onHorizontalDragCancel: () => onScrubEnd?.call(),
                      ),
                    ),
                  );
                },
              ),
            ),
            Positioned.fill(
              child: ValueListenableBuilder<int>(
                valueListenable: gestureTick,
                builder: (context, _, _) {
                  final gesture = readGesture();
                  return RepaintBoundary(
                    child: Stack(
                      clipBehavior: Clip.hardEdge,
                      children: [
                        for (final clip in clips)
                          if (gesture?.clip.clipId != clip.clipId)
                            _positionedClip(context, clip),
                        if (gesture != null &&
                            gesture.targetTrackId == track.trackId)
                          _positionedGhost(gesture),
                      ],
                    ),
                  );
                },
              ),
            ),
          ],
        ),
      ),
    );
    final dropHandler = onDropMedia;
    if (dropHandler == null || track.state.locked) return lane;
    return DragTarget<ProjectMediaItem>(
      key: ValueKey('timeline-drop-target-${track.trackId}'),
      onWillAcceptWithDetails: (details) =>
          _mediaSupportsTrack(details.data, track.kind),
      onAcceptWithDetails: (details) =>
          dropHandler(details.data, details.offset),
      builder: (context, candidates, rejected) => Stack(
        fit: StackFit.passthrough,
        children: [
          lane,
          if (candidates.isNotEmpty)
            Positioned.fill(
              child: IgnorePointer(
                child: DecoratedBox(
                  decoration: BoxDecoration(
                    color: OrColors.selection.withValues(alpha: 0.08),
                    border: Border.all(color: OrColors.selection),
                  ),
                ),
              ),
            ),
        ],
      ),
    );
  }

  /// Turns a press on the playhead's grab band into a playhead time.
  ///
  /// The band reports positions relative to itself, so the lane offset comes
  /// back from [grabLeft]; the panel clamps the result to the sequence end.
  void _scrubFromGrab(double grabLeft, double dx) {
    final onScrubTo = this.onScrubTo;
    if (onScrubTo == null) return;
    final x = (grabLeft + dx).clamp(0.0, math.max(0.0, width)).toDouble();
    onScrubTo(rationalTimeFromSeconds(x / pixelsPerSecond));
  }

  Widget _positionedClip(BuildContext context, ProjectTimelineClip clip) {
    final start = clip.timelineStart.secondsForDisplay;
    final duration = clip.timelineDuration.secondsForDisplay;
    final rawLeft = start * pixelsPerSecond;
    final rawWidth = duration * pixelsPerSecond;
    if (!rawLeft.isFinite || !rawWidth.isFinite || rawWidth <= 0) {
      return const SizedBox.shrink();
    }
    final left = rawLeft.clamp(0.0, width).toDouble();
    final clipWidth = math.min(math.max(2.0, rawWidth), width - left);
    if (clipWidth <= 0) return const SizedBox.shrink();
    final mediaId = clip.mediaId;
    // The preview artifact still comes from the loaded library page; only the
    // name comes with the clip.
    final media = mediaId == null ? null : mediaById[mediaId];
    final textLabel = (clip.text ?? '').replaceAll('\n', ' ');
    final title = switch (clip.contentKind) {
      // The bridge names the media with the clip, so a clip whose file sits on
      // a library page this screen has not loaded still reads `mo1.wav` rather
      // than an identifier. The library is only consulted when the view did not
      // carry a name, as in a gateway that predates the field.
      ProjectTimelineClipContentKind.media =>
        clip.mediaName ??
            (media == null ? 'Clip' : mediaDisplayName(media.sourceUri)),
      ProjectTimelineClipContentKind.text => 'Text: $textLabel',
      ProjectTimelineClipContentKind.caption => 'Caption: $textLabel',
      // The clip does not carry the sequence's NAME, only its id, and printing an
      // identifier on a clip the person is looking at would be worse than printing
      // the kind. The name is one query away when a sequencer UI needs it.
      ProjectTimelineClipContentKind.compound => 'Sequence',
    };
    final durationLabel = clip.timelineDuration.canonical;
    final visualTrack = track.kind != ProjectTimelineTrackKind.audio;
    final trackEnabled = visualTrack ? track.state.visible : !track.state.muted;
    final background = visualTrack
        ? OrColors.surface
        : OrColors.backgroundRaised;
    final bladeSplit = onBladeSplit;
    final drilleable =
        onOpenSequenceContents != null &&
        clip.contentKind == ProjectTimelineClipContentKind.compound;
    final editableText =
        (clip.contentKind == ProjectTimelineClipContentKind.text ||
            clip.contentKind == ProjectTimelineClipContentKind.caption) &&
        !track.state.locked &&
        onEditClipText != null;
    final body = _TimelinePointerSurface(
      behavior: HitTestBehavior.opaque,
      onTap: bladeMode ? null : () => onOpenClip(clip),
      onDoubleTap: bladeMode
          ? null
          : drilleable
          ? () => onOpenSequenceContents!(clip)
          : editableText
          ? () => onEditClipText!(clip)
          : null,
      onTapPosition: bladeMode && bladeSplit != null
          ? (local) {
              final seconds =
                  start +
                  (local.dx + math.min(6.0, clipWidth / 2)) / pixelsPerSecond;
              bladeSplit(clip, rationalTimeFromSeconds(seconds));
            }
          : null,
      onPanStart: onMoveStart == null
          ? null
          : (details) => onMoveStart!(clip, details),
      onPanUpdate: onMoveUpdate == null
          ? null
          : (details) => onMoveUpdate!(clip, details),
      onPanEnd: onMoveEnd == null
          ? null
          : (details) => onMoveEnd!(clip, details),
      onPanCancel: onMoveCancel == null ? null : () => onMoveCancel!(clip),
      child: const SizedBox.expand(),
    );
    // A clip shows what it contains, like every desktop NLE: frames for visual
    // media, a waveform for audio. The artifact is the one the media library
    // already requested, tiled along the clip instead of decoded again.
    final previewKind = media == null
        ? null
        : media.hasVideo
        ? ProjectMediaArtifactKind.thumbnail
        : media.hasAudio
        ? ProjectMediaArtifactKind.waveform
        : null;
    final previewBytes =
        previewKind != null &&
            mediaPreviews[media!.mediaId]?.kind == previewKind
        ? mediaPreviews[media.mediaId]?.bytes
        : null;
    // A clip that plays at another speed says so on the clip itself; the
    // inspector only answers for the selection.
    final rate = clip.playbackRate;
    final speedLabel = rate.numerator == rate.denominator
        ? null
        : '${rateLabel(rate)}×';
    final visual = Container(
      padding: const EdgeInsets.symmetric(horizontal: OrSpacing.x2),
      decoration: BoxDecoration(
        color: background,
        image: previewBytes == null
            ? null
            : DecorationImage(
                image: previewCache.imageFor(media!.mediaId, previewBytes),
                fit: BoxFit.fitHeight,
                repeat: ImageRepeat.repeatX,
                alignment: Alignment.centerLeft,
                opacity: 0.55,
                filterQuality: FilterQuality.low,
              ),
        border: Border.all(
          color: selectedClipIds.contains(clip.clipId)
              ? OrColors.selection
              : OrColors.borderStrong,
          width: clip.clipId == selectedClipId
              ? 1.5
              : (selectedClipIds.contains(clip.clipId) ? 1.2 : 1),
        ),
        borderRadius: BorderRadius.circular(OrRadii.small),
      ),
      alignment: Alignment.centerLeft,
      child: Container(
        padding: previewBytes == null
            ? EdgeInsets.zero
            : const EdgeInsets.symmetric(horizontal: 4, vertical: 2),
        decoration: previewBytes == null
            ? null
            : BoxDecoration(
                color: OrColors.background.withValues(alpha: 0.62),
                borderRadius: BorderRadius.circular(3),
              ),
        child: Text(
          title,
          maxLines: 1,
          overflow: TextOverflow.ellipsis,
          style: const TextStyle(
            color: OrColors.text,
            fontSize: OrType.tinySize,
            fontWeight: FontWeight.w500,
          ),
        ),
      ),
    );
    final bodyInset = math.min(6.0, clipWidth / 2);
    final contentDetails = switch (clip.contentKind) {
      ProjectTimelineClipContentKind.media =>
        '${clip.mediaName ?? 'Media'}\nSource range: ${clip.sourceStart?.canonical ?? ''} + ${clip.timelineDuration.canonical}',
      ProjectTimelineClipContentKind.text => 'Title: ${clip.text ?? ''}',
      ProjectTimelineClipContentKind.caption => 'Caption: ${clip.text ?? ''}',
      ProjectTimelineClipContentKind.compound =>
        'Sequence\nDuration: ${clip.timelineDuration.canonical}',
    };
    return Positioned(
      left: left,
      top: 5,
      width: clipWidth,
      height: _timelineLaneHeight - 10,
      child: _TrackDim(
        dimmed: !trackEnabled,
        child: Semantics(
          button: true,
          onTap: () => onOpenClip(clip),
          selected: clip.clipId == selectedClipId,
          // The exact span, not only a human duration: a screen-reader user needs
          // to know where an edit left the clip, and scripts/or_ui.py can then
          // assert a position instead of only that the app accepted a command.
          label:
              '$title, starts ${clip.timelineStart.canonical}, duration $durationLabel, '
              'spans ${clip.timelineStart.canonical} to ${clip.timelineEnd.canonical}'
              '${clip.sourceStart == null ? '' : ', source ${clip.sourceStart!.canonical}'}'
              '${clip.animated ? ', animated' : ''}'
              '${clip.isLinked ? ', moves with its group' : ''}',
          hint: clip.contentKind == ProjectTimelineClipContentKind.compound
              ? 'Drag to move. Double-tap to open what it draws, or use Clip actions.'
              : 'Drag to move. Right-click or use Clip actions for more.',
          child: Tooltip(
            key: ValueKey('timeline-clip-tooltip-${clip.clipId}'),
            // What the clip says and where it sits, without its id: the same
            // rule the Advanced clip actions dialog follows since 2026-10-29, and
            // `docs/design/ux-invariants.md` before it.
            message:
                '$contentDetails\nTimeline start: ${clip.timelineStart.canonical}\nTimeline duration: ${clip.timelineDuration.canonical}',
            child: Material(
              color: background,
              borderRadius: BorderRadius.circular(OrRadii.small),
              child: Stack(
                clipBehavior: Clip.none,
                children: [
                  Positioned.fill(child: visual),
                  Positioned(
                    left: bodyInset,
                    right: bodyInset,
                    top: 0,
                    bottom: 0,
                    child: KeyedSubtree(
                      key: ValueKey('timeline-clip-${clip.clipId}'),
                      child: body,
                    ),
                  ),
                  if (clip.animated)
                    Positioned(
                      left: 3,
                      top: 3,
                      child: IgnorePointer(
                        child: Container(
                          key: ValueKey(
                            'timeline-clip-animated-${clip.clipId}',
                          ),
                          padding: const EdgeInsets.symmetric(
                            horizontal: 3,
                            vertical: 1,
                          ),
                          decoration: BoxDecoration(
                            color: OrColors.background.withValues(alpha: 0.74),
                            borderRadius: BorderRadius.circular(3),
                          ),
                          child: const Text(
                            '◆',
                            style: TextStyle(
                              color: OrColors.textMuted,
                              fontSize: OrType.tinySize,
                              fontWeight: FontWeight.w600,
                            ),
                          ),
                        ),
                      ),
                    ),
                  // A clip in a link group says so on the strip. Without it the
                  // only way to know a clip will carry its sound along is to
                  // drag it and watch: the group id lived in the model and in a
                  // tooltip, and a tooltip is not a strip.
                  if (clip.isLinked)
                    Positioned(
                      left: 3,
                      bottom: 2,
                      child: IgnorePointer(
                        child: Container(
                          key: ValueKey('timeline-clip-linked-${clip.clipId}'),
                          padding: const EdgeInsets.symmetric(
                            horizontal: 3,
                            vertical: 1,
                          ),
                          decoration: BoxDecoration(
                            color: OrColors.background.withValues(alpha: 0.74),
                            borderRadius: BorderRadius.circular(3),
                          ),
                          child: const Icon(
                            Icons.link,
                            size: 11,
                            color: OrColors.selection,
                          ),
                        ),
                      ),
                    ),
                  if (speedLabel != null)
                    Positioned(
                      right: 3,
                      top: 3,
                      child: IgnorePointer(
                        child: Container(
                          key: ValueKey('timeline-clip-speed-${clip.clipId}'),
                          padding: const EdgeInsets.symmetric(
                            horizontal: 3,
                            vertical: 1,
                          ),
                          decoration: BoxDecoration(
                            color: OrColors.background.withValues(alpha: 0.74),
                            borderRadius: BorderRadius.circular(3),
                          ),
                          child: Text(
                            speedLabel,
                            style: const TextStyle(
                              color: OrColors.selection,
                              fontSize: OrType.tinySize,
                              fontWeight: FontWeight.w600,
                            ),
                          ),
                        ),
                      ),
                    ),
                  if (clip.contentKind ==
                      ProjectTimelineClipContentKind.media) ...[
                    _trimHandle(
                      context,
                      clip,
                      clipWidth: clipWidth,
                      start: true,
                      label: 'Trim start of $title',
                    ),
                    _trimHandle(
                      context,
                      clip,
                      clipWidth: clipWidth,
                      start: false,
                      label: 'Trim end of $title',
                    ),
                  ],
                ],
              ),
            ),
          ),
        ),
      ),
    );
  }

  Widget _trimHandle(
    BuildContext context,
    ProjectTimelineClip clip, {
    required double clipWidth,
    required bool start,
    required String label,
  }) {
    final onStart = start ? onTrimStart : onTrimEnd;
    final compact = OrBreakpoints.isCompact(MediaQuery.sizeOf(context).width);
    final comfortable = compact
        ? OrTouchTargets.comfortable
        : OrTouchTargets.minimum;
    // A handle that covers the whole clip makes the clip impossible to move:
    // two inflated targets meet in the middle. Capping each at a third of the
    // clip keeps a draggable centre at every zoom level (a quarter-second clip
    // at 100 % is 16 px wide, which the 24 px targets used to swallow whole).
    final hitWidth = math.min(comfortable, clipWidth / 3);
    const visibleBar = 3.0;
    // A hit surface centred exactly on an outer edge is unreachable, because
    // hit testing treats a box's trailing edge as exclusive. Keeping the
    // centre 1 px in from the edge keeps the target symmetric and reachable
    // while still covering the edge on both sides.
    const centreInset = 1.0;
    final outer = -(hitWidth / 2) + centreInset;
    return Positioned(
      left: start ? outer : null,
      right: start ? null : outer,
      top: -1,
      bottom: -1,
      width: hitWidth,
      child: Semantics(
        button: true,
        label: label,
        onTap: () => onOpenClip(clip),
        hint: 'Drag to adjust the timeline edge. Activate for exact trim actions.',
        child: _TimelinePointerSurface(
          key: ValueKey(
            'timeline-trim-handle-${start ? 'start' : 'end'}-${clip.clipId}',
          ),
          behavior: HitTestBehavior.translucent,
          onPanStart: onStart == null
              ? null
              : (details) => onStart(clip, details),
          onPanUpdate: onTrimUpdate == null
              ? null
              : (details) => onTrimUpdate!(clip, details),
          onPanEnd: onTrimFinish == null
              ? null
              : (details) => onTrimFinish!(clip, details),
          onPanCancel: onTrimCancel == null ? null : () => onTrimCancel!(clip),
          child: Align(
            alignment: Alignment.center,
            child: Container(
              width: visibleBar,
              decoration: BoxDecoration(
                color: OrColors.selection,
                borderRadius: BorderRadius.circular(2),
              ),
            ),
          ),
        ),
      ),
    );
  }

  Widget _positionedGhost(_TimelinePointerGesture gesture) {
    final left = gesture.visualStartSeconds * pixelsPerSecond;
    final rawWidth = gesture.visualDurationSeconds * pixelsPerSecond;
    if (!left.isFinite || !rawWidth.isFinite) return const SizedBox.shrink();
    final invalid = gesture.invalidLane || rawWidth <= 0;
    return Positioned(
      left: left,
      top: 5,
      width: math.max(2, rawWidth.abs()),
      height: _timelineLaneHeight - 10,
      child: IgnorePointer(
        child: DecoratedBox(
          decoration: BoxDecoration(
            color: (invalid ? OrColors.danger : OrColors.selection).withValues(
              alpha: 0.16,
            ),
            border: Border.all(
              color: invalid ? OrColors.danger : OrColors.selection,
              width: 1.5,
            ),
            borderRadius: BorderRadius.circular(OrRadii.small),
          ),
          child: const SizedBox.expand(),
        ),
      ),
    );
  }
}

ProjectMediaItem? _findMedia(List<ProjectMediaItem> items, String mediaId) {
  for (final item in items) {
    if (item.mediaId == mediaId) return item;
  }
  return null;
}

bool _mediaSupportsTrack(
  ProjectMediaItem media,
  ProjectTimelineTrackKind kind,
) => switch (kind) {
  ProjectTimelineTrackKind.video => media.hasVideo,
  ProjectTimelineTrackKind.audio => media.hasAudio,
  ProjectTimelineTrackKind.text || ProjectTimelineTrackKind.caption => false,
};

Future<void> showInsertTimelineDialog({
  required BuildContext context,
  required ProjectReadModel project,
  required ProjectMediaItem media,
  required ProjectTimelineTracks tracks,
  required ProjectRationalTime suggestedStart,
  required Future<void> Function(
    ProjectReadModel,
    ProjectMediaItem,
    String,
    ProjectRationalTime,
    ProjectRationalTime,
    ProjectRationalTime,
    String,
  )
  onInsert,
  Future<(ProjectReadModel, ProjectTimelineTracks)?> Function(
    ProjectTimelineTrackKind kind,
  )?
  onEnsureTrack,
}) async {
  if (project.projectId != tracks.projectId ||
      project.projectInstanceId != tracks.projectInstanceId ||
      project.revision != tracks.projectRevision) {
    return;
  }
  final compatibleKinds = <ProjectTimelineTrackKind>{
    if (media.hasVideo) ProjectTimelineTrackKind.video,
    if (media.hasAudio) ProjectTimelineTrackKind.audio,
  };
  final compatible = tracks.items
      .where(
        (track) => compatibleKinds.contains(track.kind) && !track.state.locked,
      )
      .toList(growable: false);
  if (compatible.isEmpty) {
    final hasLockedCompatibleTrack = tracks.items.any(
      (track) => compatibleKinds.contains(track.kind) && track.state.locked,
    );
    // CapCut-class behaviour: adding media creates the track it needs. One command
    // sequence in the shell answers the requirement, so the owner never reads a
    // dead end like "Add a compatible Video or Audio track first."
    if (!hasLockedCompatibleTrack && onEnsureTrack != null) {
      final created = await onEnsureTrack(
        media.hasVideo
            ? ProjectTimelineTrackKind.video
            : ProjectTimelineTrackKind.audio,
      );
      if (created != null && context.mounted) {
        final (refreshedProject, refreshedTracks) = created;
        return showInsertTimelineDialog(
          context: context,
          project: refreshedProject,
          media: media,
          tracks: refreshedTracks,
          suggestedStart: suggestedStart,
          onInsert: onInsert,
          onEnsureTrack: onEnsureTrack,
        );
      }
    }
    if (!context.mounted) return;
    await showDialog<void>(
      context: context,
      builder: (dialogContext) => AlertDialog(
        title: const Text('Add to Timeline'),
        content: Text(
          hasLockedCompatibleTrack
              ? 'Unlock a compatible Video or Audio track first.'
              : 'Add a compatible Video or Audio track first.',
        ),
        actions: [
          TextButton(
            onPressed: () => Navigator.of(dialogContext).pop(),
            child: const Text('Close'),
          ),
        ],
      ),
    );
    return;
  }
  final labels = timelineTrackLabels(tracks.items);
  var selectedTrack = compatible.first;
  final timelineStartController = TextEditingController(
    text: suggestedStart.canonical,
  );
  final sourceStartController = TextEditingController(text: '0/1');
  final durationController = TextEditingController(
    text: _defaultTimelineDuration(media, selectedTrack.kind)?.canonical ?? '',
  );
  bool fieldsAreValid() {
    final start = ProjectRationalTime.tryParse(timelineStartController.text);
    final source = ProjectRationalTime.tryParse(sourceStartController.text);
    final duration = ProjectRationalTime.tryParse(durationController.text);
    return start != null &&
        start.numerator >= BigInt.zero &&
        source != null &&
        source.numerator >= BigInt.zero &&
        duration != null &&
        duration.isPositive;
  }

  final canInsert = ValueNotifier(fieldsAreValid());
  void updateInsertValidity() => canInsert.value = fieldsAreValid();
  // The mode is presentation state: it travels with the command and is never
  // written into the project.
  var editMode = 'insert';

  timelineStartController.addListener(updateInsertValidity);
  sourceStartController.addListener(updateInsertValidity);
  durationController.addListener(updateInsertValidity);
  try {
    await showDialog<void>(
      context: context,
      builder: (dialogContext) => StatefulBuilder(
        builder: (dialogContext, setDialogState) {
          return AlertDialog(
            title: const Text('Insert Clip'),
            content: SingleChildScrollView(
              child: Column(
                mainAxisSize: MainAxisSize.min,
                crossAxisAlignment: CrossAxisAlignment.stretch,
                children: [
                  DropdownButtonFormField<String>(
                    isExpanded: true,
                    key: const ValueKey('timeline-insert-track'),
                    initialValue: selectedTrack.trackId,
                    decoration: const InputDecoration(
                      labelText: 'Target Track',
                    ),
                    items: [
                      for (final track in compatible)
                        DropdownMenuItem(
                          value: track.trackId,
                          child: Text(
                            '${labels[track.trackId]} · ${track.kind.name}',
                            maxLines: 1,
                            overflow: TextOverflow.ellipsis,
                          ),
                        ),
                    ],
                    onChanged: (id) {
                      final next = compatible.firstWhere(
                        (track) => track.trackId == id,
                      );
                      setDialogState(() {
                        selectedTrack = next;
                        durationController.text =
                            _defaultTimelineDuration(
                              media,
                              next.kind,
                            )?.canonical ??
                            '';
                      });
                    },
                  ),
                  DropdownButtonFormField<String>(
                    key: const ValueKey('timeline-insert-mode'),
                    isExpanded: true,
                    initialValue: editMode,
                    decoration: const InputDecoration(
                      labelText: 'Edit Mode',
                      helperText: 'Overwrite replaces the range it lands on; insert refuses to overlap.',
                    ),
                    items: const [
                      DropdownMenuItem(value: 'insert', child: Text('Insert')),
                      DropdownMenuItem(
                        value: 'overwrite',
                        child: Text('Overwrite'),
                      ),
                    ],
                    onChanged: (value) =>
                        setDialogState(() => editMode = value ?? 'insert'),
                  ),
                  ExactRationalField(
                    fieldKey: const ValueKey('timeline-insert-start'),
                    label: 'Timeline Start',
                    controller: timelineStartController,
                    onChanged: () => setDialogState(() {}),
                  ),
                  ExactRationalField(
                    fieldKey: const ValueKey('timeline-insert-source-start'),
                    label: 'Source Start',
                    controller: sourceStartController,
                    onChanged: () => setDialogState(() {}),
                  ),
                  ExactRationalField(
                    fieldKey: const ValueKey('timeline-insert-duration'),
                    label: 'Duration',
                    controller: durationController,
                    onChanged: () => setDialogState(() {}),
                  ),
                ],
              ),
            ),
            actions: [
              TextButton(
                onPressed: () => Navigator.of(dialogContext).pop(),
                child: const Text('Cancel'),
              ),
              ValueListenableBuilder<bool>(
                valueListenable: canInsert,
                builder: (context, valid, child) {
                  return FilledButton(
                    key: const ValueKey('timeline-confirm-insert'),
                    onPressed: valid
                        ? () {
                            final submittedStart = ProjectRationalTime.tryParse(
                              timelineStartController.text,
                            );
                            final submittedSource =
                                ProjectRationalTime.tryParse(
                                  sourceStartController.text,
                                );
                            final submittedDuration =
                                ProjectRationalTime.tryParse(
                                  durationController.text,
                                );
                            if (submittedStart == null ||
                                submittedStart.numerator < BigInt.zero ||
                                submittedSource == null ||
                                submittedSource.numerator < BigInt.zero ||
                                submittedDuration == null ||
                                !submittedDuration.isPositive) {
                              return;
                            }
                            Navigator.of(dialogContext).pop();
                            unawaited(
                              onInsert(
                                project,
                                media,
                                selectedTrack.trackId,
                                submittedStart,
                                submittedSource,
                                submittedDuration,
                                editMode,
                              ),
                            );
                          }
                        : null,
                    child: const Text('Insert'),
                  );
                },
              ),
            ],
          );
        },
      ),
    );
  } finally {
    await Future<void>.delayed(const Duration(milliseconds: 250));
    timelineStartController.removeListener(updateInsertValidity);
    sourceStartController.removeListener(updateInsertValidity);
    durationController.removeListener(updateInsertValidity);
    timelineStartController.dispose();
    sourceStartController.dispose();
    durationController.dispose();
    canInsert.dispose();
  }
}

ProjectRationalTime? _defaultTimelineDuration(
  ProjectMediaItem media,
  ProjectTimelineTrackKind kind,
) {
  final isStillImage = media.formatNames.any(
    (format) => const {
      'image2',
      'image2pipe',
      'jpeg_pipe',
      'png_pipe',
      'webp_pipe',
    }.contains(format),
  );
  if (kind == ProjectTimelineTrackKind.video && isStillImage) {
    return ProjectRationalTime(BigInt.from(5), 1);
  }
  return switch (kind) {
    ProjectTimelineTrackKind.video =>
      media.firstVideoDuration ?? media.containerDuration,
    ProjectTimelineTrackKind.audio =>
      media.firstAudioDuration ?? media.containerDuration,
    ProjectTimelineTrackKind.text || ProjectTimelineTrackKind.caption => null,
  };
}

Future<void> showAddTimelineMarkerDialog({
  required BuildContext context,
  required ProjectReadModel project,
  required Future<void> Function(ProjectReadModel, ProjectRationalTime, String)
  onAdd,
}) async {
  final timeController = TextEditingController(text: '0/1');
  final labelController = TextEditingController();
  bool fieldsAreValid() {
    final time = ProjectRationalTime.tryParse(timeController.text);
    final label = labelController.text.trim();
    return time != null &&
        time.numerator >= BigInt.zero &&
        label.isNotEmpty &&
        label.length <= 256;
  }

  final canAdd = ValueNotifier(fieldsAreValid());
  void updateValidity() => canAdd.value = fieldsAreValid();
  timeController.addListener(updateValidity);
  labelController.addListener(updateValidity);
  // One place decides what "Add" means, so Enter in the label field and a click
  // on the button cannot drift apart.
  void add(BuildContext dialogContext) {
    final time = ProjectRationalTime.tryParse(timeController.text);
    final label = labelController.text.trim();
    if (time == null ||
        time.numerator < BigInt.zero ||
        label.isEmpty ||
        label.length > 256) {
      return;
    }
    Navigator.of(dialogContext).pop();
    unawaited(onAdd(project, time, label));
  }

  try {
    await showDialog<void>(
      context: context,
      builder: (dialogContext) => AlertDialog(
        scrollable: true,
        title: const Text('Add Marker'),
        content: Column(
          mainAxisSize: MainAxisSize.min,
          crossAxisAlignment: CrossAxisAlignment.stretch,
          children: [
            ExactRationalField(
              fieldKey: const ValueKey('timeline-marker-time'),
              label: 'Timeline Time',
              controller: timeController,
              onChanged: updateValidity,
            ),
            Padding(
              padding: const EdgeInsets.only(top: OrSpacing.x2),
              child: TextField(
                key: const ValueKey('timeline-marker-label'),
                controller: labelController,
                autofocus: true,
                onSubmitted: (_) => add(dialogContext),
                decoration: const InputDecoration(
                  labelText: 'Label',
                  hintText: 'Marker label',
                  isDense: true,
                ),
              ),
            ),
          ],
        ),
        actions: [
          TextButton(
            onPressed: () => Navigator.of(dialogContext).pop(),
            child: const Text('Cancel'),
          ),
          ValueListenableBuilder<bool>(
            valueListenable: canAdd,
            builder: (context, valid, child) => FilledButton(
              key: const ValueKey('timeline-confirm-add-marker'),
              onPressed: valid ? () => add(dialogContext) : null,
              child: const Text('Add'),
            ),
          ),
        ],
      ),
    );
  } finally {
    await Future<void>.delayed(const Duration(milliseconds: 250));
    timeController.removeListener(updateValidity);
    labelController.removeListener(updateValidity);
    timeController.dispose();
    labelController.dispose();
    canAdd.dispose();
  }
}

Future<void> _showTimelineMarkerActions({
  required BuildContext context,
  required ProjectReadModel? project,
  required ProjectTimelineMarker marker,
  required Future<void> Function(
    ProjectReadModel,
    ProjectTimelineMarker,
    ProjectRationalTime,
  )?
  onMove,
  required Future<void> Function(
    ProjectReadModel,
    ProjectTimelineMarker,
    String,
  )?
  onRename,
  required Future<void> Function(ProjectReadModel, ProjectTimelineMarker)?
  onDelete,
  required bool busy,
}) async {
  final current = project;
  if (current == null) return;
  await showDialog<void>(
    context: context,
    builder: (dialogContext) => AlertDialog(
      title: Text(marker.label),
      content: Text('Marker time: ${marker.timelineTime.canonical}'),
      actions: [
        TextButton(
          onPressed: () => Navigator.of(dialogContext).pop(),
          child: const Text('Close'),
        ),
        TextButton(
          key: ValueKey('timeline-marker-move-${marker.markerId}'),
          onPressed: busy || onMove == null
              ? null
              : () {
                  Navigator.of(dialogContext).pop();
                  unawaited(
                    _showMoveTimelineMarkerDialog(
                      context: context,
                      project: current,
                      marker: marker,
                      onMove: onMove,
                    ),
                  );
                },
          child: const Text('Move'),
        ),
        TextButton(
          key: ValueKey('timeline-marker-rename-${marker.markerId}'),
          onPressed: busy || onRename == null
              ? null
              : () {
                  Navigator.of(dialogContext).pop();
                  unawaited(
                    showRenameTimelineMarkerDialog(
                      context: context,
                      project: current,
                      marker: marker,
                      onRename: onRename,
                    ),
                  );
                },
          child: const Text('Rename'),
        ),
        TextButton(
          key: ValueKey('timeline-marker-delete-${marker.markerId}'),
          onPressed: busy || onDelete == null
              ? null
              : () {
                  Navigator.of(dialogContext).pop();
                  unawaited(
                    confirmDeleteTimelineMarker(
                      context: context,
                      project: current,
                      marker: marker,
                      onDelete: onDelete,
                    ),
                  );
                },
          child: const Text('Delete'),
        ),
      ],
    ),
  );
}

Future<void> _showMoveTimelineMarkerDialog({
  required BuildContext context,
  required ProjectReadModel project,
  required ProjectTimelineMarker marker,
  required Future<void> Function(
    ProjectReadModel,
    ProjectTimelineMarker,
    ProjectRationalTime,
  )
  onMove,
}) async {
  final controller = TextEditingController(text: marker.timelineTime.canonical);
  bool isValid() {
    final time = ProjectRationalTime.tryParse(controller.text);
    return time != null && time.numerator >= BigInt.zero;
  }

  final valid = ValueNotifier(isValid());
  void updateValidity() => valid.value = isValid();
  controller.addListener(updateValidity);
  try {
    await showDialog<void>(
      context: context,
      builder: (dialogContext) => AlertDialog(
        title: Text('Move ${marker.label}'),
        content: ExactRationalField(
          fieldKey: const ValueKey('timeline-marker-move-time'),
          label: 'Timeline Time',
          controller: controller,
          onChanged: updateValidity,
        ),
        actions: [
          TextButton(
            onPressed: () => Navigator.of(dialogContext).pop(),
            child: const Text('Cancel'),
          ),
          ValueListenableBuilder<bool>(
            valueListenable: valid,
            builder: (context, enabled, child) => FilledButton(
              key: ValueKey('timeline-confirm-move-${marker.markerId}'),
              onPressed: enabled
                  ? () {
                      final time = ProjectRationalTime.tryParse(
                        controller.text,
                      );
                      if (time == null || time.numerator < BigInt.zero) {
                        return;
                      }
                      Navigator.of(dialogContext).pop();
                      unawaited(onMove(project, marker, time));
                    }
                  : null,
              child: const Text('Move'),
            ),
          ),
        ],
      ),
    );
  } finally {
    await Future<void>.delayed(const Duration(milliseconds: 250));
    controller.removeListener(updateValidity);
    controller.dispose();
    valid.dispose();
  }
}

/// What the add menu offers for one panel.
///
/// A free function rather than a getter because this panel is STATELESS: there is no `widget`
/// to read, and a getter placed in the class silently compiled against nothing until the
/// analyser named it. Taking the panel as a parameter says the truth — the answer is a function
/// of what the screen handed it.
TimelineMenuItems menuItemsFor(EditorTimelinePanel panel) => timelineMenuItems(
  target: panel.editTarget,
  hasTrackHandlers:
      panel.onAddVideoTrack != null ||
      panel.onAddAudioTrack != null ||
      panel.onAddTextTrack != null ||
      panel.onAddCaptionTrack != null,
  hasTitle: panel.onAddTitle != null,
  hasCaption: panel.onAddCaption != null,
  hasSequenceClip: panel.onInsertSequenceClip != null,
  hasMarker: panel.onRequestMarker != null,
  hasCaptionsFileHandlers:
      panel.onImportCaptions != null || panel.onExportCaptions != null,
);
