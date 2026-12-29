import 'dart:async';

import 'package:flutter/foundation.dart';
import 'package:flutter/material.dart';

import 'clip_time_dialog.dart';
import 'composition_watch.dart';
import '../assistant/assistant_controller.dart';
import '../assistant/assistant_models.dart';
import '../assistant/assistant_panel.dart';
import '../design/or_colors.dart';
import '../design/or_typography.dart';
import '../design/or_spacing.dart';
import '../motion/motion_insert_log.dart';
import '../motion/motion_insert.dart';
import '../motion/motion_render_failure.dart';
import 'editor_media_library.dart';
import 'editor_media_preview.dart';
import 'editor_viewer_panel.dart';
import '../support/timeline_labels.dart';
import '../support/web_keyboard_inset.dart';
import 'editor_inspector_panel.dart';
import 'editor_panel_header.dart';
import 'editor_timeline_dialogs.dart';
import 'editor_guided_bar.dart';
import 'timeline_edit_target.dart';
import 'timeline_sequence_view.dart';
import 'editor_timeline_panel.dart';
import 'composition_panel.dart';
import 'sequence_contents_panel.dart';
import 'sequence_name_dialog.dart';
import 'sequence_output_dialog.dart';
import 'meter_panel.dart';
import 'scopes_panel.dart';
import 'three_d_panel.dart';
import 'three_d_scene_service.dart';
import 'editor_tool_actions.dart';
import '../motion/motion_library_controller.dart';
import '../motion/motion_library_factory.dart';
import '../motion/motion_starters.dart';
import '../production/editor_settings.dart';
import '../production/editor_settings_factory.dart';
import '../motion/motion_library_models.dart';
import '../motion/motion_library_panel.dart';
import '../project/project_gateway.dart';
import '../project/project_error_message.dart';
import '../project/timeline_drop.dart';
import 'viewer_transform_overlay.dart';
import '../widgets/or_widgets.dart';

/// What to do with a materialised motion clip: put it on the timeline.
///
/// `at` is the timeline time the drop landed on, null when the gesture ended
/// somewhere the timeline could not measure — in which case the clip is appended
/// rather than placed at a guess.
typedef InsertMotionClip = Future<bool> Function(
  String path, {
  ProjectRationalTime? at,
});

class EditorShellPreviewScreen extends StatefulWidget {
  const EditorShellPreviewScreen({
    super.key,
    this.isProjectWorkspace = false,
    this.editorSettingsStore,
    this.project,
    this.projectGateway,
    this.projectSession,
    this.assistant,
    this.previewSeekPosition,
    this.onPreviewSeekConsumed,
    this.onSetSequenceFrameRate,
    this.onProjectChanged,
    this.notice,
    this.busy = false,
    this.mediaPage,
    this.mediaPreviews = const {},
    this.mediaPreviewUpdates,
    this.mediaLoading = false,
    this.mediaLoadingMore = false,
    this.mediaLoadError,
    this.timelineTracks,
    this.timelineClipPages = const {},
    this.timelineMarkerPage,
    this.timelineLoadingMoreTracks = const {},
    this.timelineLoadingMoreMarkers = false,
    this.timelineLoading = false,
    this.timelineLoadError,
    this.onImportMedia,
    this.onImportMediaFolder,
    this.onLoadMoreMedia,
    this.onSearchMedia,
    this.onRefreshMedia,
    this.onRemoveMedia,
    this.onRelinkMedia,
    this.onRelinkMissingMedia,
    this.onAddVideoTrack,
    this.onAddAudioTrack,
    this.onAddTextTrack,
    this.onAddCaptionTrack,
    this.onOpenMotion,
    this.onCopyClip,
    this.onPasteClip,
    this.onTimelineViewChanged,
    this.motionOutputDirectory,
    this.motionInsertLog,
    this.onInsertMotionClip,
    this.pickMotionImage,
    this.pickMotionScene,
    this.threeDService,
    this.onImportCompanionOutput,
    this.pickModelFile,
    this.onPreviewScene3d,
    this.onAddScene3dClip,
    this.onUpdateScene3d,
    this.projectPath = '',
    this.pickLutTable,
    this.onImportCaptions,
    this.onExportCaptions,
    this.onExport,
    this.hasExported = false,
    this.onGenerateCaptions,
    this.onManageSpeechModel,
    this.onRetryMediaPreview,
    this.onRecordVoice,
    this.onAdjustClipVolume,
    this.onGenerateVoiceover,
    this.onGenerateMusic,
    this.onCleanUpAudio,
    this.onRemoveTimelineTrack,
    this.onSetTimelineTrackState,
    this.onCreateTimelineBus,
    this.onSetTimelineBusRoom,
    this.onSetTimelineBusLevel,
    this.onSetTimelineBusState,
    this.onMoveTimelineTrack,
    this.onLoadMoreTimelineClips,
    this.onLoadMoreTimelineMarkers,
    this.onRefreshTimeline,
    this.onAddMediaToTimeline,
    this.onEnsureTrack,
    this.onInsertTimelineTextClip,
    this.onInsertTimelineCompoundClip,
    this.onListProjectSequences,
    this.onCreateProjectSequence,
    this.onRenameSequence,
    this.onRemoveSequence,
    this.onSetSequenceOutput,
    this.onRenameOpenSequence,
    this.onReadSequenceTimeline,
    this.onAddSequenceTrack,
    this.onRemoveSequenceClip,
    this.onAddSequenceMarker,
    this.onInsertSequenceTitle,
    this.onInsertSequenceMediaClip,
    this.onAskMoveSequenceClip,
    this.onTrimSequenceClip,
    this.onUpdateSequenceTextClip,
    this.onMoveSequenceClips,
    this.onSlipSequenceClip,
    this.onRollSequenceClip,
    this.onSlideSequenceClip,
    this.onMoveSequenceTrack,
    this.onRemoveSequenceTrack,
    this.onSetSequenceTrackState,
    this.onSplitSequenceClip,
    this.onRippleDeleteSequenceClip,
    this.onAskTitleText,
    this.onInsertSequenceCaption,
    this.onEditSequenceMarker,
    this.onUpdateTimelineTextClip,
    this.onMoveTimelineClip,
    this.onMoveTimelineClips,
    this.onDuplicateTimelineClip,
    this.onResolveTimelineSnap,
    this.onDeleteTimelineClip,
    this.onTrimTimelineClip,
    this.onResizeTimelineClip,
    this.onSplitTimelineClip,
    this.onSlipTimelineClip,
    this.onRollTimelineClip,
    this.onSlideTimelineClip,
    this.onRippleDeleteTimelineClip,
    this.onAddTimelineMarker,
    this.onMoveTimelineMarker,
    this.onRenameTimelineMarker,
    this.onDeleteTimelineMarker,
    this.onUpdateTimelineClipVisualSettings,
    this.onUpdateTimelineClipAudioSettings,
    this.onUpdateTimelineClipPlaybackRate,
    this.onSetTimelineClipReversed,
    this.onSetTimelineClipFrozen,
    this.onDetectMediaBeats,
    this.onSave,
    this.onRename,
    this.onUndo,
    this.onRedo,
    this.onClose,
    this.onDiscardRecovery,
    this.initialMotionStarterId,
    this.onInitialMotionStarterConsumed,
  });

  final bool isProjectWorkspace;

  /// Where the editor's own presentation preferences live.
  ///
  /// The shell owns one store for the whole window: Settings and the
  /// Performance panel write the same file, so a second store here would let
  /// this screen rewrite the file from four booleans and drop whatever the
  /// other surfaces pinned. Tests pass an in-memory store through the same
  /// seam.
  final EditorSettingsStore? editorSettingsStore;
  final ProjectReadModel? project;
  final ProjectGateway? projectGateway;
  final ProjectSessionHandle? projectSession;
  final AssistantController? assistant;
  final ProjectRationalTime? previewSeekPosition;
  final ValueChanged<ProjectRationalRate?>? onSetSequenceFrameRate;

  /// Adopts a project view after the viewer changes a sequence setting.
  final ValueChanged<ProjectReadModel>? onProjectChanged;
  final VoidCallback? onPreviewSeekConsumed;

  final String? notice;
  final bool busy;
  final ProjectMediaPage? mediaPage;
  final Map<String, ProjectMediaPreview> mediaPreviews;
  final ValueListenable<Map<String, ProjectMediaPreview>>? mediaPreviewUpdates;
  final bool mediaLoading;
  final bool mediaLoadingMore;
  final String? mediaLoadError;
  final ProjectTimelineTracks? timelineTracks;
  final Map<String, ProjectTimelineClipPage> timelineClipPages;
  final ProjectTimelineMarkerPage? timelineMarkerPage;
  final Set<String> timelineLoadingMoreTracks;
  final bool timelineLoadingMoreMarkers;
  final bool timelineLoading;
  final String? timelineLoadError;
  final VoidCallback? onImportMedia;
  final VoidCallback? onImportMediaFolder;
  final VoidCallback? onLoadMoreMedia;

  /// Asks the engine to search the whole library for this text.
  ///
  /// The panel receives it as `onSearch`; the editor passes it straight through so
  /// the field has one owner and the search one implementation.
  final ValueChanged<String>? onSearchMedia;
  final VoidCallback? onRefreshMedia;
  final ValueChanged<ProjectMediaItem>? onRemoveMedia;
  final ValueChanged<ProjectMediaItem>? onRelinkMedia;
  final VoidCallback? onRelinkMissingMedia;
  final VoidCallback? onAddVideoTrack;
  final VoidCallback? onAddAudioTrack;
  final VoidCallback? onAddTextTrack;
  final VoidCallback? onAddCaptionTrack;
  final VoidCallback? onOpenMotion;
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

  /// Called when the timeline's zoom or scroll moves, so the shell can remember it.
  final void Function(double zoom, double scrollPixels)? onTimelineViewChanged;

  /// A project-adjacent folder where materialised motion clips are written.
  final String? motionOutputDirectory;

  /// The last motion clip the Motion panel put on the timeline.
  final MotionInsertLog? motionInsertLog;

  /// The bundled composition to open in the Motion panel on first build.
  ///
  /// A template that carries one sets this once; the panel then shows the scene
  /// preview with its insert action, so the composition is reachable from the
  /// gallery instead of only from inside the Motion tool.
  final String? initialMotionStarterId;
  final VoidCallback? onInitialMotionStarterConsumed;
  final InsertMotionClip? onInsertMotionClip;
  final Future<String?> Function()? pickMotionImage;

  /// Returns one `.ormotion.json` path, or null when the picker is cancelled.
  final Future<String?> Function()? pickMotionScene;

  /// The host's Three.js renderer for the 3D panel; null uses the default.
  final ThreeDSceneService? threeDService;

  /// Imports a finished companion render and places it on the timeline.
  final Future<void> Function(String path)? onImportCompanionOutput;

  /// Returns one glTF/GLB model path, or null when cancelled.
  final Future<String?> Function()? pickModelFile;
  final Future<Uint8List> Function(
    String sceneJson,
    int timeMs,
    int width,
    int height,
  )?
  onPreviewScene3d;
  final Future<String?> Function(String sceneJson)? onAddScene3dClip;
  final Future<void> Function(String mediaId, String sceneJson)?
  onUpdateScene3d;

  /// The project file the generated glTF scene is written beside.
  final String projectPath;

  /// Returns one `.cube` file to add to the open project's table folder, or null
  /// when the picker is cancelled. The inspector reads the file through the
  /// bridge, so only the path crosses this seam.
  final Future<String?> Function()? pickLutTable;
  final VoidCallback? onImportCaptions;
  final VoidCallback? onExportCaptions;

  /// Starts the shell's ordinary export flow. The guided row's last step calls
  /// this rather than opening a second export path.
  final VoidCallback? onExport;

  /// Whether this session has already produced a file. The guided row stops at
  /// that point instead of repeating a step the user has finished.
  final bool hasExported;
  final Future<void> Function(ProjectMediaItem media)? onGenerateCaptions;
  final VoidCallback? onManageSpeechModel;
  final ValueChanged<ProjectMediaItem>? onRetryMediaPreview;
  final VoidCallback? onRecordVoice;
  final Future<void> Function(ProjectReadModel, String, String)?
  onAdjustClipVolume;
  final VoidCallback? onGenerateVoiceover;
  final VoidCallback? onGenerateMusic;
  final Future<void> Function(ProjectMediaItem media)? onCleanUpAudio;
  final Future<void> Function(ProjectReadModel, ProjectTimelineTrack)?
  onRemoveTimelineTrack;
  final Future<void> Function(
    ProjectReadModel,
    ProjectTimelineTrack,
    ProjectTimelineTrackState,
  )?
  onSetTimelineTrackState;
  final Future<ProjectAudioBus?> Function(ProjectReadModel, String)?
  onCreateTimelineBus;

  /// Changes the room on a group tracks already feed.
  final Future<void> Function(ProjectReadModel, String, int, int)?
  onSetTimelineBusRoom;

  /// Changes a group's own fader/pan while keeping its stages and mute/solo.
  final Future<void> Function(ProjectReadModel, String, int, int)?
  onSetTimelineBusLevel;

  /// Silences a group, or auditions it, keeping everything else it holds.
  final Future<void> Function(ProjectReadModel, String, bool, bool)?
  onSetTimelineBusState;
  final Future<void> Function(ProjectReadModel, ProjectTimelineTrack, int)?
  onMoveTimelineTrack;
  final ValueChanged<String>? onLoadMoreTimelineClips;
  final VoidCallback? onLoadMoreTimelineMarkers;
  final VoidCallback? onRefreshTimeline;
  final Future<void> Function(
    ProjectReadModel project,
    ProjectMediaItem media,
    String trackId,
    ProjectRationalTime timelineStart,
    ProjectRationalTime sourceStart,
    ProjectRationalTime duration,

    /// `insert` or `overwrite`; chosen in the insert dialog, sent with the
    /// command, and never stored in the project.
    String mode,
  )?
  onAddMediaToTimeline;
  final Future<(ProjectReadModel, ProjectTimelineTracks)?> Function(
    ProjectTimelineTrackKind kind,
  )?
  onEnsureTrack;
  final Future<void> Function(
    ProjectReadModel,
    ProjectTimelineTrack,
    ProjectRationalTime,
    ProjectRationalTime,
    ProjectTimelineTextContent,
  )?
  onInsertTimelineTextClip;
  final Future<void> Function(
    ProjectReadModel,
    ProjectTimelineTrack,
    ProjectRationalTime,
    ProjectRationalTime,
    String sequenceId,
  )?
  onInsertTimelineCompoundClip;
  final Future<List<ProjectSequenceSummary>?> Function()?
  onListProjectSequences;

  /// Makes a sequence, and answers the list it now belongs to.
  ///
  /// Carried as a callback rather than reached through the gateway here because the
  /// shell owns the session and the project's revision: a screen that dispatched a
  /// command itself would be a second place that knows how a project edit is run.
  ///
  /// The answer carries the reason a creation was refused — a null list with a
  /// sentence — because the engine answers this door with three distinct codes
  /// (`TIMELINE_SEQUENCE_NAME_INVALID`, `TIMELINE_SEQUENCE_ID_ALREADY_EXISTS`,
  /// `TIMELINE_SEQUENCE_LIMIT_EXCEEDED`) and all three used to reach the person as
  /// one guess: "The name may be in use, or the project may have reached its
  /// sequence limit." A null ANSWER means there was no handler to ask.
  final Future<(List<ProjectSequenceSummary>?, String?)?> Function(String name)?
  onCreateProjectSequence;

  /// Renames a held sequence, answering a sentence when it was refused.
  ///
  /// The name is asked for by the shell because the shell owns the sessions and the shell
  /// is what draws dialogs; the screen only knows which sequence is on screen.
  final Future<String?> Function(String sequenceId, String currentName)?
  onRenameSequence;

  /// Removes a held sequence, answering a sentence when it was refused.
  ///
  /// `null` means it landed. A REFUSAL is not collapsed into `false`, because the one
  /// answer worth reading here is the engine's own: a compound clip still drawing the
  /// sequence (`TIMELINE_SEQUENCE_IN_USE`) is a fact about the project, and a bare
  /// "could not be removed" would send a person looking for a fault that is not there.
  final Future<String?> Function(String sequenceId, String currentName)?
  onRemoveSequence;

  /// States a held sequence's own canvas, frame rate and shutter.
  ///
  /// The three values the renderer reads when it draws a compound clip, carried as a callback
  /// for the same reason a rename is: the shell owns the sessions and the dialogs.
  final Future<String?> Function(
    String sequenceId,
    ProjectSequenceTimeline read,
    SequenceOutputAnswer answer,
  )?
  onSetSequenceOutput;

  /// Renames the sequence this panel is showing.
  ///
  /// A `ValueChanged` of the sequence rather than a plain callback, because a rename needs
  /// the CURRENT name to open the field with, and the panel is the thing that holds it.
  final ValueChanged<ProjectSequenceTimeline>? onRenameOpenSequence;

  /// Reads one held sequence's whole timeline, for the contents panel.
  ///
  /// A callback rather than a gateway call: the shell owns the session, and a screen
  /// that opened its own session would be a second place that knows how a read is run.
  final Future<ProjectSequenceTimeline?> Function(String sequenceId)?
  onReadSequenceTimeline;

  /// Adds a track inside a held sequence, answering a sentence when it was refused.
  final Future<String?> Function(
    String sequenceId,
    ProjectTimelineTrackKind kind,
  )?
  onAddSequenceTrack;

  /// Takes a clip out of a held sequence, answering a sentence when it was refused.
  final Future<String?> Function(String sequenceId, String clipId)?
  onRemoveSequenceClip;

  /// Adds a marker inside a held sequence, answering a sentence when it was refused.
  ///
  /// A marker IS allowed inside a sequence — `timeline.marker.add` is one of the
  /// verbs a sequence may run — so the control is offered at that level.
  final Future<String?> Function(
    String sequenceId,
    ProjectRationalTime timelineTime,
    String label,
  )?
  onAddSequenceMarker;

  /// Puts a title inside a held sequence, answering a sentence when it was refused.
  ///
  /// Typed by the panel's own target rather than by three loose strings: the panel decides
  /// which track and where, and a callback taking those apart would make every caller
  /// repeat the decision.
  final Future<String?> Function(
    String sequenceId,
    ProjectSequenceTitleTarget target,
    String text,
  )?
  onInsertSequenceTitle;

  /// Places a media clip inside a held sequence, answering a refusal sentence.
  final Future<String?> Function(
    String sequenceId,
    String trackId,
    String mediaId,
    ProjectRationalTime timelineStart,
    ProjectRationalTime sourceStart,
    ProjectRationalTime duration,
  )?
  onInsertSequenceMediaClip;

  /// Moves a clip inside a held sequence, answering a sentence when it was refused.
  ///
  /// The panel decides WHICH clip and the screen decides WHERE, which is why the time is an
  /// argument here and a dialog there.
  final Future<String?> Function(
    String sequenceId,
    ProjectSequenceClipTarget target,
    ProjectRationalTime timelineStart,
  )?
  onAskMoveSequenceClip;

  /// Trims one edge of a clip inside a held sequence, answering a sentence when it was refused.
  final Future<String?> Function(
    String sequenceId,
    ProjectSequenceClipTarget target,
    ProjectRationalTime timelineTime,
    String edge,
  )?
  onTrimSequenceClip;

  /// Rewrites the words of a text clip inside a held sequence.
  final Future<String?> Function(
    String sequenceId,
    String clipId,
    ProjectRationalTime timelineDuration,
    ProjectTimelineTextContent content,
  )?
  onUpdateSequenceTextClip;

  /// Moves several clips inside a held sequence by one delta.
  final Future<String?> Function(
    String sequenceId,
    String trackId,
    List<String> clipIds,
    ProjectRationalTime delta,
  )?
  onMoveSequenceClips;

  /// Slips a clip's source inside a held sequence.
  final Future<String?> Function(
    String sequenceId,
    String clipId,
    ProjectRationalTime delta,
  )?
  onSlipSequenceClip;

  /// Rolls an edit point inside a held sequence.
  final Future<String?> Function(
    String sequenceId,
    String clipId,
    ProjectRationalTime delta,
  )?
  onRollSequenceClip;

  /// Slides a clip inside a held sequence.
  final Future<String?> Function(
    String sequenceId,
    String clipId,
    ProjectRationalTime delta,
  )?
  onSlideSequenceClip;

  /// Moves a track inside a held sequence, answering a sentence when it was refused.
  final Future<String?> Function(
    String sequenceId,
    String trackId,
    int toIndex,
  )?
  onMoveSequenceTrack;

  /// Removes a track inside a held sequence, answering a sentence when it was refused.
  final Future<String?> Function(String sequenceId, String trackId)?
  onRemoveSequenceTrack;

  /// Changes a track's state inside a held sequence, answering a sentence when it was refused.
  final Future<String?> Function(
    String sequenceId,
    String trackId,
    ProjectTimelineTrackState state,
  )?
  onSetSequenceTrackState;

  /// Splits a clip inside a held sequence at a time, answering a sentence when it was refused.
  final Future<String?> Function(
    String sequenceId,
    String clipId,
    ProjectRationalTime timelineTime,
  )?
  onSplitSequenceClip;

  /// Removes a clip inside a held sequence and closes the gap, answering a sentence when it was refused.
  final Future<String?> Function(String sequenceId, String clipId)?
  onRippleDeleteSequenceClip;

  /// Asks for the words a title will carry, answering null when backed out.
  final Future<String?> Function()? onAskTitleText;

  /// Puts a caption inside a held sequence, answering a sentence when it was refused.
  final Future<String?> Function(
    String sequenceId,
    ProjectSequenceTitleTarget target,
    String text,
  )?
  onInsertSequenceCaption;

  /// Moves, renames or deletes a marker inside a held sequence, answering a sentence when it
  /// was refused.
  ///
  /// The ruler draws a sequence's markers now, and each one's own menu reached the ROOT verbs:
  /// pressing Delete on a shot's marker asked the project's own timeline for a marker with that
  /// id, which either found nothing or found an unrelated root marker — and the marker on screen
  /// stayed either way.
  final Future<String?> Function(
    String sequenceId,
    String markerId, {
    ProjectRationalTime? timelineTime,
    String? label,
  })?
  onEditSequenceMarker;

  final Future<void> Function(
    ProjectReadModel,
    ProjectTimelineTrack,
    ProjectTimelineClip,
    ProjectRationalTime,
    ProjectTimelineTextContent,
  )?
  onUpdateTimelineTextClip;
  final Future<void> Function(
    ProjectReadModel project,
    ProjectTimelineClip clip,
    String trackId,
    ProjectRationalTime timelineStart,
  )?
  onMoveTimelineClip;

  /// Moves every selected clip on one track by one delta, as one undo step.
  final Future<void> Function(
    ProjectReadModel expected,
    String trackId,
    List<String> clipIds,
    ProjectRationalTime delta,
  )?
  onMoveTimelineClips;
  final Future<void> Function(
    ProjectReadModel,
    ProjectTimelineTrack,
    ProjectTimelineClip,
  )?
  onDuplicateTimelineClip;
  final Future<ProjectTimelineSnapResult> Function(
    ProjectReadModel project,
    ProjectTimelineSnapOperation operation,
    String clipId,
    String? targetTrackId,
    ProjectRationalTime targetTime,
  )?
  onResolveTimelineSnap;
  final Future<void> Function(
    ProjectReadModel project,
    ProjectTimelineClip clip,
  )?
  onDeleteTimelineClip;
  final Future<void> Function(
    ProjectReadModel project,
    ProjectTimelineClip clip,
    ProjectTimelineTrimEdge edge,
    ProjectRationalTime timelineTime,
    bool ripple,
  )?
  onTrimTimelineClip;
  final Future<void> Function(
    ProjectReadModel project,
    ProjectTimelineClip clip,
    ProjectTimelineTrimEdge edge,
    ProjectRationalTime timelineTime,
  )?
  onResizeTimelineClip;
  final Future<void> Function(
    ProjectReadModel project,
    ProjectTimelineClip clip,
    ProjectRationalTime timelineTime,
  )?
  onSplitTimelineClip;
  final Future<void> Function(
    ProjectReadModel,
    ProjectTimelineClip,
    ProjectRationalTime,
  )?
  onSlipTimelineClip;
  final Future<void> Function(
    ProjectReadModel,
    ProjectTimelineClip,
    ProjectRationalTime,
  )?
  onRollTimelineClip;
  final Future<void> Function(
    ProjectReadModel,
    ProjectTimelineClip,
    ProjectRationalTime,
  )?
  onSlideTimelineClip;
  final Future<void> Function(
    ProjectReadModel project,
    ProjectTimelineClip clip,
  )?
  onRippleDeleteTimelineClip;
  final Future<void> Function(
    ProjectReadModel project,
    ProjectRationalTime timelineTime,
    String label,
  )?
  onAddTimelineMarker;

  final Future<void> Function(
    ProjectReadModel project,
    ProjectTimelineMarker marker,
    ProjectRationalTime timelineTime,
  )?
  onMoveTimelineMarker;
  final Future<void> Function(
    ProjectReadModel project,
    ProjectTimelineMarker marker,
    String label,
  )?
  onRenameTimelineMarker;
  final Future<void> Function(
    ProjectReadModel project,
    ProjectTimelineMarker marker,
  )?
  onDeleteTimelineMarker;
  final Future<ProjectReadModel?> Function(
    ProjectReadModel project,
    String trackId,
    String clipId,
    ProjectTimelineVisualSettings settings,
  )?
  onUpdateTimelineClipVisualSettings;
  final Future<ProjectReadModel?> Function(
    ProjectReadModel project,
    String trackId,
    String clipId,
    ProjectTimelineAudioSettings settings,
  )?
  onUpdateTimelineClipAudioSettings;
  final Future<ProjectReadModel?> Function(
    ProjectReadModel project,
    String trackId,
    String clipId,
    ProjectRationalRate rate,
  )?
  onUpdateTimelineClipPlaybackRate;
  final Future<ProjectReadModel?> Function(
    ProjectReadModel expected,
    String trackId,
    String clipId,
    bool reversed,
  )?
  onSetTimelineClipReversed;
  final Future<ProjectReadModel?> Function(
    ProjectReadModel expected,
    String trackId,
    String clipId,
    bool frozen,
  )?
  onSetTimelineClipFrozen;
  final Future<ProjectReadModel?> Function(
    ProjectReadModel project,
    String mediaId,
    ProjectRationalTime timelineOffset,
    String detector,
    bool addMarkers,
  )?
  onDetectMediaBeats;
  final VoidCallback? onSave;
  final VoidCallback? onRename;
  final VoidCallback? onUndo;
  final VoidCallback? onRedo;
  final VoidCallback? onClose;
  final VoidCallback? onDiscardRecovery;

  @override
  State<EditorShellPreviewScreen> createState() =>
      EditorShellPreviewScreenState();
}

class _EditorTool {
  const _EditorTool(this.label, this.icon);

  final String label;
  final IconData icon;
}

// Only tools with a working panel are listed. The previous rail offered
// Templates, Shapes, Effects, Transitions, Filters, AI and More, every one of
// which answered "Unavailable in this Developer Preview"; a dead control costs
// more trust than a short rail. Text/Audio/Motion open real actions, and the
// remaining editing surfaces live in the inspector and the timeline toolbar.
const _editorTools = [
  _EditorTool('Media', Icons.perm_media_outlined),
  _EditorTool('Text', Icons.text_fields_outlined),
  _EditorTool('Audio', Icons.graphic_eq_outlined),
  _EditorTool('Motion', Icons.animation_outlined),
  _EditorTool('3D', Icons.view_in_ar_outlined),
  _EditorTool('Scopes', Icons.insights_outlined),
  _EditorTool('Levels', Icons.graphic_eq),
];

class EditorShellPreviewScreenState extends State<EditorShellPreviewScreen>
    with WidgetsBindingObserver {
  // The keyboard layer sits above both panels, so a command stays reachable
  // from whichever panel holds focus, while each command still runs through
  // the panel that owns the state it changes.
  final GlobalKey<EditorViewerPanelState> _viewerKey = GlobalKey(
    debugLabel: 'editor viewer',
  );
  final GlobalKey<EditorTimelinePanelState> _timelineKey = GlobalKey(
    debugLabel: 'editor timeline',
  );

  String _selectedTool = 'Media';

  /// Polls the composition folder while the Levels panel is open.
  ///
  /// The ledger states whether a render is current, and that answer changes when a
  /// scene's source or one of its images is written — by this app, by an editor, or by
  /// a script. A panel that read the list once and never again told a person their
  /// renders were current long after an image had moved on, which is worse than saying
  /// nothing: they had to press Refresh to find out, and nothing said so.
  late final CompositionWatch _compositionWatch = CompositionWatch(
    readFingerprint: _readCompositionFingerprint,
    reload: _loadCompositions,
  );
  _RightPanelTab _rightPanelTab = _RightPanelTab.inspector;
  late final EditorSettingsStore _editorSettings =
      widget.editorSettingsStore ?? defaultEditorSettingsStore();

  /// The whole preference file as last read or written.
  ///
  /// The four booleans below are what the build reads; this value is what the
  /// file holds. Keeping only the booleans meant every save from this screen
  /// rewrote the file from four fields and silently dropped the encoder the
  /// Performance panel pinned, the graphics backend and the hardware
  /// fingerprint — a preference nobody touched, lost by a guide toggle.
  EditorSettings _loadedSettings = const EditorSettings();
  bool _showInspectorPreference = false;
  bool _simpleMode = true;
  bool _showGuides = false;

  /// Whether the viewer is placing the selected clip's mask rather than moving
  /// the clip. A tool, not a preference: it is cleared whenever the selection
  /// changes, because a viewer that reopened in mask mode would refuse to move
  /// the next clip and say nothing about why.
  bool _maskEditing = false;

  /// True while a canvas transform/mask/pin drag is in progress. Fed to the
  /// timeline so playhead-follow yields instead of scrolling mid-edit.
  final ValueNotifier<bool> _viewerTransformEditing = ValueNotifier(false);

  /// Whether the viewer is placing the four corners instead of the picture. A
  /// tool, not a preference: it is cleared whenever the selection changes, for
  /// the same reason mask mode is.
  bool _pinEditing = false;
  bool _tipsDismissed = false;
  bool _inspectorRevealed = false;
  bool _assistantReady = false;
  bool _userChoseInspector = false;
  String? _selectedTrackId;
  String? _selectedClipId;
  ProjectTimelineTrackKind? _selectedTrackKind;
  AssistantEditorContext? _assistantContext;
  DateTime? _assistantContextAt;
  String? _assistantClipId;
  String? _assistantClipLabel;
  bool _snapEnabled = true;

  /// Snapping is a mode, so it needs a verb the palette and menus can call,
  /// not only the chip in the timeline row.
  void toggleSnapping() => setState(() => _snapEnabled = !_snapEnabled);
  bool _mobileSheetRefreshScheduled = false;
  late final ValueNotifier<ProjectPreviewState?> _previewState;
  final ValueNotifier<ProjectRationalTime?> _playheadNotifier = ValueNotifier(
    null,
  );
  final ValueNotifier<int> _mobileSheetRevision = ValueNotifier(0);
  late final MotionLibraryController _motionLibrary;

  @override
  void initState() {
    super.initState();
    WidgetsBinding.instance.addObserver(this);
    _motionLibrary = createMotionLibraryController(
      insertLog: widget.motionInsertLog,
    );
    _previewState = ValueNotifier(null);
    _assistantReady = widget.assistant?.state == AssistantConnectionState.ready;
    widget.assistant?.addListener(_onAssistantChanged);
    _loadEditorSettings();
    unawaited(_loadSequenceShutter());
    unawaited(_loadAiGeneration());
    WidgetsBinding.instance.addPostFrameCallback((_) {
      if (mounted) _syncAssistantContext();
    });
    final starterId = widget.initialMotionStarterId;
    if (starterId != null) {
      WidgetsBinding.instance.addPostFrameCallback((_) {
        unawaited(_openInitialStarter(starterId));
      });
    }
  }

  /// Opens the composition a template carried, then releases the request so a
  /// later rebuild of the same editor does not reopen it over the user's work.
  Future<void> _openInitialStarter(String starterId) async {
    MotionStarter? starter;
    for (final candidate in motionStarters) {
      if (candidate.id == starterId) starter = candidate;
    }
    widget.onInitialMotionStarterConsumed?.call();
    if (starter == null || !mounted) return;
    final view = await _motionLibrary.loadStarter(starter);
    if (!mounted) return;
    setState(() => _selectedTool = 'Motion');
    _syncPreviewScopes();
    if (view == null) {
      OrSnackBar.show(
        context,
        _motionLibrary.error ??
            'The ${starter.name} composition could not be opened.',
      );
    }
  }

  Future<void> _loadEditorSettings() async {
    final settings = await _editorSettings.load();
    if (!mounted) return;
    setState(() {
      _loadedSettings = settings;
      _showInspectorPreference = settings.showInspector;
      _simpleMode = settings.simpleMode;
      _showGuides = settings.showGuides;
      _tipsDismissed = settings.tipsDismissed;
    });
  }

  /// Presentation preferences change from three places — Settings, the viewer
  /// header and the guided row itself — so they are written through one method.
  ///
  /// A failed write keeps the in-session value and says so; it never silently
  /// pretends the preference stuck.
  Future<void> _saveEditorSettings(
    EditorSettings Function(EditorSettings current) change,
  ) async {
    // The screen follows the click at once, so the guides appear where the
    // person pointed instead of after a disk write.
    setState(() => _adoptEditorSettings(change(_currentSettings)));
    try {
      final saved = await _editorSettings.update(change);
      if (mounted) setState(() => _adoptEditorSettings(saved));
    } catch (_) {
      if (mounted && context.mounted) {
        OrSnackBar.show(
          context,
          'The editor preference could not be saved; it applies to this session.',
        );
      }
    }
  }

  void _adoptEditorSettings(EditorSettings settings) {
    _loadedSettings = settings;
    _showInspectorPreference = settings.showInspector;
    _simpleMode = settings.simpleMode;
    _showGuides = settings.showGuides;
    _tipsDismissed = settings.tipsDismissed;
  }

  /// The value a preference change starts from.
  ///
  /// It is the file as loaded, not a rebuild from the four booleans: a caller
  /// that only flips a guide must not have an opinion about an encoder, a
  /// backend or a fingerprint it never read.
  EditorSettings get _currentSettings => _loadedSettings;

  /// The loaded pages can be shorter than the timeline, so a track whose count
  /// is positive but whose clips have not been paged in still counts as filled.
  bool get _timelineHasText =>
      widget.timelineClipPages.values.any(
        (page) => page.items.any(
          (clip) => clip.contentKind == ProjectTimelineClipContentKind.text,
        ),
      ) ||
      (widget.timelineTracks?.items ?? const <ProjectTimelineTrack>[]).any(
        (track) =>
            track.kind == ProjectTimelineTrackKind.text ||
            track.kind == ProjectTimelineTrackKind.caption,
      );

  bool get _timelineHasAudio {
    final pages = widget.timelineClipPages;
    final tracks =
        widget.timelineTracks?.items ?? const <ProjectTimelineTrack>[];
    for (final track in tracks) {
      if (track.kind != ProjectTimelineTrackKind.audio) continue;
      if ((pages[track.trackId]?.totalCount ?? 0) > 0) return true;
    }
    return false;
  }

  Widget? _guidedBar() {
    if (!widget.isProjectWorkspace || widget.busy) return null;
    if (!_simpleMode || _tipsDismissed) return null;
    final clipCount = widget.timelineClipPages.values.fold<int>(
      0,
      (total, page) => total + page.totalCount,
    );
    final step = guidedNextStep(
      hasMedia: (widget.mediaPage?.totalCount ?? 0) > 0,
      clipCount: clipCount,
      hasText: _timelineHasText,
      hasAudio: _timelineHasAudio,
      hasExported: widget.hasExported,
    );
    if (step == null) return null;
    return EditorGuidedBar(
      step: step,
      compact: OrBreakpoints.isCompact(MediaQuery.sizeOf(context).width),
      onAction: () => unawaited(_runGuidedStep(step)),
      onDismiss: () => unawaited(
        _saveEditorSettings((current) => current.copyWith(tipsDismissed: true)),
      ),
    );
  }

  Future<void> _runGuidedStep(GuidedStep step) async {
    switch (step.kind) {
      case GuidedStepKind.importMedia:
        widget.onImportMedia?.call();
      case GuidedStepKind.addFirstClip:
        await _addFirstMediaToTimeline();
      case GuidedStepKind.addTitle:
        await _addGuidedTitle();
      case GuidedStepKind.addAudio:
        setState(() => _selectedTool = 'Audio');
        _syncPreviewScopes();
        widget.onImportMedia?.call();
      case GuidedStepKind.exportVideo:
        widget.onExport?.call();
    }
  }

  /// The guided row's second step. It runs the same ensure-track and insert
  /// commands the timeline's drag uses, so the result is an ordinary clip and
  /// the row disappears because the state proves the step is done.
  Future<void> _addFirstMediaToTimeline() async {
    final items = widget.mediaPage?.items ?? const <ProjectMediaItem>[];
    final project = widget.project;
    final ensure = widget.onEnsureTrack;
    final insert = widget.onAddMediaToTimeline;
    if (items.isEmpty || project == null || ensure == null || insert == null) {
      return;
    }
    final media = items.first;
    final isStillImage = media.formatNames.any(
      (format) => const {
        'image2',
        'image2pipe',
        'jpeg_pipe',
        'png_pipe',
        'webp_pipe',
      }.contains(format),
    );
    final audioOnly =
        media.firstAudioDuration != null && media.firstVideoDuration == null;
    final kind = audioOnly
        ? ProjectTimelineTrackKind.audio
        : ProjectTimelineTrackKind.video;
    final ensured = await ensure(kind);
    if (!mounted || ensured == null) return;
    ProjectTimelineTrack? track;
    for (final candidate in ensured.$2.items) {
      if (candidate.kind == kind && !candidate.state.locked) {
        track = candidate;
        break;
      }
    }
    if (track == null) return;
    final duration = isStillImage && kind == ProjectTimelineTrackKind.video
        ? ProjectRationalTime(BigInt.from(5), 1)
        : (kind == ProjectTimelineTrackKind.audio
              ? (media.firstAudioDuration ?? media.containerDuration)
              : (media.firstVideoDuration ?? media.containerDuration));
    if (duration == null || !duration.isPositive) {
      if (mounted) {
        OrSnackBar.show(
          context,
          'This media has no usable duration, so it was not added. Re-import it '
          'and check that it plays in the media panel.',
        );
      }
      return;
    }
    await insert(
      ensured.$1,
      media,
      track.trackId,
      ProjectRationalTime(BigInt.zero, 1),
      ProjectRationalTime(BigInt.zero, 1),
      duration,
      'insert',
    );
  }

  /// The guided row's title step. It creates the text track the dialog needs
  /// instead of failing with "add a text track first", which is the one thing a
  /// beginner cannot be expected to work out on their own.
  Future<void> _addGuidedTitle() async {
    final ensure = widget.onEnsureTrack;
    ProjectTimelineTrack? track;
    for (final candidate
        in widget.timelineTracks?.items ?? const <ProjectTimelineTrack>[]) {
      if (candidate.kind == ProjectTimelineTrackKind.text &&
          !candidate.state.locked) {
        track = candidate;
        break;
      }
    }
    if (track == null && ensure != null) {
      final ensured = await ensure(ProjectTimelineTrackKind.text);
      if (!mounted || ensured == null) return;
      for (final candidate in ensured.$2.items) {
        if (candidate.kind == ProjectTimelineTrackKind.text &&
            !candidate.state.locked) {
          track = candidate;
          break;
        }
      }
    }
    if (!mounted) return;
    await _showAddTimelineTextClip(
      ProjectTimelineClipContentKind.text,
      track: track,
    );
  }

  /// The inspector is the pre-connection fallback: while the harness starts,
  /// there is nothing else useful in the rail. Once the assistant is ready the
  /// advanced tab hides unless the user asked for it.
  void _onAssistantChanged() {
    final ready = widget.assistant?.state == AssistantConnectionState.ready;
    if (ready == _assistantReady || !mounted) return;
    setState(() {
      _assistantReady = ready;
      if (ready &&
          !_showInspectorPreference &&
          !_userChoseInspector &&
          !_inspectorRevealed) {
        _rightPanelTab = _RightPanelTab.assistant;
      }
    });
  }

  @override
  void didUpdateWidget(covariant EditorShellPreviewScreen oldWidget) {
    super.didUpdateWidget(oldWidget);
    _scheduleMobileSheetRefresh();
    final projectIdentityChanged =
        oldWidget.project?.projectId != widget.project?.projectId ||
        oldWidget.project?.projectInstanceId !=
            widget.project?.projectInstanceId ||
        oldWidget.projectSession != widget.projectSession;
    if (projectIdentityChanged) {
      _snapEnabled = true;
      _selectedTrackId = null;
      _selectedClipId = null;
      _selectedTrackKind = null;
    }
    if (projectIdentityChanged) {
      _previewState.value = null;
      _playheadNotifier.value = null;
    }
    if (projectIdentityChanged ||
        oldWidget.project?.revision != widget.project?.revision) {
      // Keep the previous preview state across an ordinary revision change: a
      // transform commit bumps the revision, and blanking this notifier made the
      // timeline playhead flash null and dropped the preview contentEnd for a
      // frame, which could clamp the timeline's horizontal scroll offset to a
      // different segment. The viewer refresh replaces the state with the new
      // revision's snapshot when it arrives.
      // The shutter is a sequence setting a command can move, so the row that
      // states it is re-read whenever the project moves — otherwise an undo of a
      // shutter change would leave the inspector showing the value it undid.
      unawaited(_loadSequenceShutter());
      unawaited(_loadAiGeneration());
    }
    if (projectIdentityChanged) {
      WidgetsBinding.instance.addPostFrameCallback((_) {
        if (mounted) _syncPreviewScopes();
      });
    }
    if (projectIdentityChanged || oldWidget.assistant != widget.assistant) {
      WidgetsBinding.instance.addPostFrameCallback((_) {
        if (mounted) _syncAssistantContext();
      });
    }
    // The shell keeps one GlobalKey across the empty and project workspaces, so
    // a project created from a template reaches this screen as a widget update
    // rather than a new State; initState alone would drop the composition.
    final starterId = widget.initialMotionStarterId;
    if (starterId != null && starterId != oldWidget.initialMotionStarterId) {
      WidgetsBinding.instance.addPostFrameCallback((_) {
        unawaited(_openInitialStarter(starterId));
      });
    }
  }

  /// Publishes the editor focus (selected clip, playhead) to the assistant so
  /// "this clip" has a concrete meaning without the agent guessing.
  ///
  /// Playback reports a playhead every frame and the panel rebuilds on every
  /// notification, so a playhead-only move while playing goes out at most
  /// every [assistantPlayheadRefreshInterval]; a selection change or a paused
  /// seek goes out at once.
  void _syncAssistantContext() {
    final assistant = widget.assistant;
    if (assistant == null) return;
    final preview = _previewState.value;
    final clipId = _selectedClipId;
    final next = AssistantEditorContext(
      clipId: clipId,
      clipLabel: clipId == null ? null : _assistantClipLabelFor(clipId),
      trackKind: _selectedTrackKind?.name,
      playheadSeconds: preview?.position.secondsForDisplay,
    );
    final now = DateTime.now();
    final publishedAt = _assistantContextAt;
    final publish = assistantContextToPublish(
      current: _assistantContext,
      next: next,
      streaming: preview?.playing ?? false,
      sinceLastPublish: publishedAt == null
          ? assistantPlayheadRefreshInterval
          : now.difference(publishedAt),
    );
    if (publish == null) return;
    _assistantContext = publish;
    _assistantContextAt = now;
    assistant.setContext(publish);
  }

  /// Caches the selected clip's label so playback does not rescan every clip
  /// page for a selection that has not moved.
  String? _assistantClipLabelFor(String clipId) {
    if (clipId == _assistantClipId) return _assistantClipLabel;
    ProjectTimelineClip? selected;
    for (final page in widget.timelineClipPages.values) {
      for (final clip in page.items) {
        if (clip.clipId == clipId) {
          selected = clip;
          break;
        }
      }
      if (selected != null) break;
    }
    final label = selected == null ? null : '${selected.contentKind.name} clip';
    _assistantClipId = clipId;
    _assistantClipLabel = label;
    return label;
  }

  /// Switches the right rail between clip settings and the assistant.
  void showAssistantPanel() {
    if (widget.assistant == null) return;
    _userChoseInspector = false;
    if (_rightPanelTab == _RightPanelTab.assistant) return;
    setState(() => _rightPanelTab = _RightPanelTab.assistant);
    _syncAssistantContext();
  }

  void showInspectorPanel() {
    if (_rightPanelTab == _RightPanelTab.inspector) return;
    // The palette can always reach the advanced surface; opening it once reveals
    // its tab for this session without changing the stored preference.
    setState(() {
      _inspectorRevealed = true;
      _userChoseInspector = true;
      _rightPanelTab = _RightPanelTab.inspector;
    });
  }

  void _scheduleMobileSheetRefresh() {
    if (_mobileSheetRefreshScheduled) return;
    _mobileSheetRefreshScheduled = true;
    WidgetsBinding.instance.addPostFrameCallback((_) {
      _mobileSheetRefreshScheduled = false;
      if (mounted) _mobileSheetRevision.value++;
    });
  }

  @override
  void didChangeMetrics() {
    if (!mounted) return;
    // The keyboard opening/closing changes the layout viewport height. The
    // Assistant sheet reads the live MediaQuery height, so nudge its builder
    // after the new metrics have settled without rebuilding the editor.
    WidgetsBinding.instance.addPostFrameCallback((_) {
      if (mounted) _scheduleMobileSheetRefresh();
    });
  }

  @override
  void dispose() {
    WidgetsBinding.instance.removeObserver(this);
    _viewerTransformEditing.dispose();
    widget.assistant?.removeListener(_onAssistantChanged);
    _compositionWatch.stop();
    _mediaSearchController.dispose();
    _previewState.dispose();
    _playheadNotifier.dispose();
    _motionLibrary.dispose();
    _mobileSheetRevision.dispose();
    super.dispose();
  }

  /// Materialises a dragged library asset and inserts it on the timeline.
  /// A dropped time as the type the timeline takes.
  ///
  /// Milliseconds, because that is the resolution a gesture has: a drag reports
  /// whole pixels, and 64 px per second over a lane sub-pixel positions are
  /// meaningless. The value is never compared against a stored boundary, so a
  /// snapped time is not a rounding "fix" applied to one — the caller uses
  /// `overwrite` for a landing that falls inside an existing clip.
  ProjectRationalTime? _dropTime(double? seconds) =>
      droppedTimelineStart(seconds);

  Future<void> _insertMotionAsset(MotionAssetDragData data) async {
    final output = motionOutputPath(widget.motionOutputDirectory, data.name);
    if (output == null) {
      OrSnackBar.show(context, motionNeedsProject);
      return;
    }
    final view = await _motionLibrary.materializeDrag(data, output);
    if (!mounted) return;
    if (view == null || !view.succeeded) {
      // The bridge forwards the rasteriser's refusals as
      // `failure(error.code(), error.code().to_owned(), …)`, so the message here IS
      // a wire code for four of them; the table is what turns it into a sentence.
      OrSnackBar.show(
        context,
        motionRenderFailure(
          view?.code,
          view?.message,
          fallback: _motionLibrary.error ?? motionRenderFallback,
        ),
      );
      return;
    }
    final added =
        await widget.onInsertMotionClip?.call(
          view.outputPath,
          at: _dropTime(data.dropSeconds),
        ) ??
        false;
    if (!mounted) return;
    if (added) {
      _motionLibrary.recordInsert(view, MotionInsertSource.asset);
    }
    OrSnackBar.show(context, motionInsertSentence(added: added));
  }

  /// Forgets every track's held level.
  ///
  /// A hold is what a person acts on, so it has to be clearable: they see a track
  /// clipping, lower the fader, and need the number to stop describing the moment
  /// they already fixed.
  /// The master's current values, or a unity master before one is read.
  int _masterGain = 0;
  int? _masterCeiling;

  /// How wide the sequence shutter is, in ten-thousandths of one frame.
  ///
  /// Zero until a settings read answers, which is the closed shutter — the state
  /// a project that never asked for one is in.
  int _sequenceShutterBasisPoints = 0;

  /// The project-level AI video generation settings and generated asset status.
  ProjectAiGenerationStatus? _aiGeneration;

  /// Whether this screen can write to a project at all.
  ///
  /// One name for the three-way check the master controls already made, so the
  /// new controls cannot be offered where the old ones refuse.
  bool get _canWrite =>
      widget.projectGateway != null &&
      widget.projectSession != null &&
      widget.project != null;

  /// What the master would have to do to land on a delivery target.
  ///
  /// Held rather than recomputed on every build: the measurement moves as the mix
  /// plays, and a recommendation that changed under a person's finger is a
  /// recommendation they cannot act on.
  ProjectLoudnessCorrection? _loudnessCorrection;

  /// Rendered compositions whose source moved on.
  ///
  /// Read when the panel opens rather than on every frame: it answers a question
  /// about FILES, and a file does not change between two frames.
  List<ProjectComposition> _compositionRows = const [];

  Future<void> _loadCompositions() async {
    final gateway = widget.projectGateway;
    final session = widget.projectSession;
    if (gateway == null || session == null) return;
    try {
      final rows = await gateway.listCompositions(session);
      if (!mounted) return;
      setState(() => _compositionRows = rows);
    } catch (_) {
      // A ledger that cannot be read is not a render that is wrong: leaving the
      // list as it was keeps the last true answer on screen instead of claiming
      // every render is fine.
    }
  }

  /// The panel's own Refresh button: read, then record what was read.
  ///
  /// Without the second half, pressing Refresh would leave the watch comparing
  /// against the fingerprint of the list it just replaced, so the next poll would read
  /// the whole folder again to discover the one thing the button already knew.
  Future<void> _reloadCompositionsByHand() async {
    await _loadCompositions();
    if (!mounted) return;
    _compositionWatch.observe(await _readCompositionFingerprint());
  }

  /// The engine's stat-based fingerprint of the ledger and the files it names.
  ///
  /// Null when there is no session or the ledger cannot be read. Null is treated as
  /// "unknown" rather than as "unchanged" by the poll, so a folder that becomes
  /// readable again is picked up.
  Future<int?> _readCompositionFingerprint() async {
    final gateway = widget.projectGateway;
    final session = widget.projectSession;
    if (gateway == null || session == null) return null;
    try {
      return await gateway.compositionFingerprint(session);
    } catch (_) {
      return null;
    }
  }

  /// Reads the files one render read when it ran, and which moved since.
  ///
  /// Answered on demand rather than with the list: the row already carries how many
  /// files there are, and stating every one of them on open would stat the whole
  /// folder each time the panel is drawn.
  Future<List<ProjectCompositionDependency>> _loadCompositionDependencies(
    String id,
  ) async {
    final gateway = widget.projectGateway;
    final session = widget.projectSession;
    if (gateway == null || session == null) return const [];
    return gateway.compositionDependencies(session, id);
  }

  /// Asks one render to keep itself current, or stops asking, and reads the list again.
  ///
  /// The list is re-read because the row's bell is drawn from the LEDGER: a write this
  /// screen assumed landed would show a watch the file does not have, and a render can
  /// succeed while the source moves on again in the same second. The gateway's answer is
  /// therefore not drawn — the ledger is the authority, and the answer that matters is
  /// the one that comes back through `listCompositions`.
  Future<bool> _toggleCompositionWatch(
    String id, {
    required bool watching,
  }) async {
    final gateway = widget.projectGateway;
    final session = widget.projectSession;
    if (gateway == null || session == null) return false;
    final answer = await gateway.setCompositionAutoRefresh(
      session,
      id,
      watching: watching,
    );
    await _loadCompositions();
    return answer;
  }

  /// Queues one render, and reloads the list once it finishes.
  ///
  /// The reload is what makes the row agree with the FILE: the ledger is rewritten by the
  /// render itself, so the list on screen is stale the moment a render lands.
  Future<ProjectExportJob> _renderComposition(String id) async {
    final gateway = widget.projectGateway;
    final session = widget.projectSession;
    if (gateway == null || session == null) {
      return const ProjectExportJob(
        succeeded: false,
        errorCode: 'NO_SESSION',
        message: 'This window has no project open.',
        jobId: '',
        state: 'failed',
      );
    }
    // No reload here: the job has only been QUEUED, and the ledger has not been written
    // yet. Reloading now reads the file the render has not reached and leaves the row
    // stale for ever. The panel reloads when the job settles.
    return gateway.renderComposition(session, id);
  }

  Future<ProjectExportJob> _compositionRenderStatus(String jobId) async {
    final gateway = widget.projectGateway;
    final session = widget.projectSession;
    if (gateway == null || session == null) {
      return const ProjectExportJob(
        succeeded: false,
        errorCode: 'NO_SESSION',
        message: 'This window has no project open.',
        jobId: '',
        state: 'failed',
      );
    }
    return gateway.compositionRenderStatus(session, jobId);
  }

  Future<ProjectExportJob> _cancelCompositionRender(String jobId) async {
    final gateway = widget.projectGateway;
    final session = widget.projectSession;
    if (gateway == null || session == null) {
      return const ProjectExportJob(
        succeeded: false,
        errorCode: 'NO_SESSION',
        message: 'This window has no project open.',
        jobId: '',
        state: 'failed',
      );
    }
    return gateway.cancelCompositionRender(session, jobId);
  }

  /// Opens the clip a render went into.
  ///
  /// The link names a MEDIA ITEM, not a clip, because a clip can be deleted and
  /// re-added while the render is the same render. So the media id is resolved
  /// against the clip pages this screen already holds, and the timeline is asked
  /// to select it — selecting IS opening, since the inspector and the viewer both
  /// follow the selection.
  ///
  /// Every way this can fail says so. A clip on a track whose page has not been
  /// loaded is not "nowhere": it is a clip this screen cannot see yet, and a quiet
  /// no-op would read as a broken row.
  void _openCompositionClip(String mediaId) {
    final clipId = _clipIdForMedia(mediaId);
    if (clipId == null) {
      OrSnackBar.show(
        context,
        'That clip is on a track this view has not loaded yet. Scroll the timeline and try again.',
      );
      return;
    }
    final timeline = _timelineKey.currentState;
    if (timeline == null || !timeline.selectClipById(clipId)) {
      OrSnackBar.show(context, 'That clip could not be selected.');
    }
  }

  /// The clip currently holding a media item, out of the pages this screen holds.
  String? _clipIdForMedia(String mediaId) {
    if (mediaId.isEmpty) return null;
    for (final page in widget.timelineClipPages.values) {
      for (final clip in page.items) {
        if (clip.mediaId == mediaId) return clip.clipId;
      }
    }
    return null;
  }

  /// Reads the sequence shutter the inspector's row states.
  ///
  /// A settings read that fails leaves the row at the closed shutter rather than
  /// blocking the inspector: a wrong angle is recoverable, a panel that will not
  /// draw is not.
  Future<void> _loadSequenceShutter() async {
    final gateway = widget.projectGateway;
    final session = widget.projectSession;
    if (gateway == null || session == null) return;
    try {
      final settings = await gateway.timelineSequenceSettings(session);
      if (!mounted) return;
      if (_sequenceShutterBasisPoints != settings.shutterBasisPoints) {
        setState(
          () => _sequenceShutterBasisPoints = settings.shutterBasisPoints,
        );
      }
    } on ProjectGatewayException {
      // Left at the closed shutter: see above.
    }
  }

  Future<void> _loadAiGeneration() async {
    final rawGateway = widget.projectGateway;
    final session = widget.projectSession;
    if (rawGateway == null || session == null) return;
    final gateway = rawGateway is ProjectAiGenerationGateway
        ? rawGateway as ProjectAiGenerationGateway
        : null;
    if (gateway == null) return;
    try {
      final status = await gateway.aiGenerationSettings(session);
      if (!mounted) return;
      setState(() => _aiGeneration = status);
      _motionLibrary.setGenerationSettings(status.settings);
    } catch (_) {
      // A failed read leaves the previous settings; the inspector still draws.
    }
  }

  /// Writes the project-level AI generation settings through the validated
  /// command path, then re-reads the status so outdated assets are re-derived.
  Future<void> _setAiGeneration(
    int width,
    int height,
    int numerator,
    int denominator,
  ) async {
    final rawGateway = widget.projectGateway;
    final session = widget.projectSession;
    final project = widget.project;
    if (rawGateway == null || session == null || project == null) return;
    final gateway = rawGateway is ProjectAiGenerationGateway
        ? rawGateway as ProjectAiGenerationGateway
        : null;
    if (gateway == null) return;
    try {
      final result = await gateway.setAiGeneration(
        session,
        project,
        width: width,
        height: height,
        frameRateNumerator: numerator,
        frameRateDenominator: denominator,
      );
      if (!mounted) return;
      if (!result.succeeded) {
        OrSnackBar.show(
          context,
          projectErrorMessage(
            ProjectGatewayException(result.errorCode, result.message),
          ),
        );
        return;
      }
      final view = result.view;
      if (view != null) {
        final moved = ProjectAiGenerationSettings(
          width: width,
          height: height,
          frameRateNumerator: numerator,
          frameRateDenominator: denominator,
        );
        _motionLibrary.setGenerationSettings(moved);
        widget.onProjectChanged?.call(view);
      }
      await _loadAiGeneration();
    } catch (error) {
      if (!mounted) return;
      OrSnackBar.show(
        context,
        'The AI generation settings could not be changed. ${failureSentence(error)}',
      );
    }
  }

  /// Writes the sequence shutter through the ordinary command path, so it
  /// revisions, undoes and saves like every other sequence setting.
  Future<void> _setSequenceShutter(int basisPoints) async {
    final gateway = widget.projectGateway;
    final session = widget.projectSession;
    final project = widget.project;
    if (gateway == null || session == null || project == null) return;
    try {
      final result = await gateway.setTimelineSequenceShutter(
        session,
        project,
        basisPoints,
      );
      if (!mounted) return;
      if (!result.succeeded) {
        OrSnackBar.show(
          context,
          projectErrorMessage(
            ProjectGatewayException(result.errorCode, result.message),
          ),
        );
        return;
      }
      setState(() => _sequenceShutterBasisPoints = basisPoints);
      final view = result.view;
      if (view != null) widget.onProjectChanged?.call(view);
    } catch (error) {
      if (!mounted) return;
      OrSnackBar.show(
        context,
        'The shutter could not be changed. ${failureSentence(error)}',
      );
    }
  }

  Future<void> _loadMasterSettings() async {
    final gateway = widget.projectGateway;
    final session = widget.projectSession;
    if (gateway == null || session == null) return;
    try {
      final settings = await gateway.timelineSequenceSettings(session);
      if (!mounted) return;
      setState(() {
        _masterGain = settings.masterGainMillidecibels;
        _masterCeiling = settings.masterCeilingMillidecibels;
      });
    } catch (_) {
      // A settings read that fails leaves the panel at unity rather than
      // blocking the meter: the wrong ceiling is recoverable, a panel that will
      // not open is not.
    }
  }

  /// Asks the engine what the master would have to do, and says so.
  Future<void> _askLoudnessCorrection(ProjectLoudnessTarget target) async {
    final gateway = widget.projectGateway;
    final session = widget.projectSession;
    if (gateway == null || session == null) return;
    try {
      final correction = await gateway.previewLoudnessCorrection(
        session,
        target: target,
      );
      if (!mounted) return;
      if (correction == null) {
        OrSnackBar.show(
          context,
          'Nothing has passed the loudness gate yet, so there is no distance to a target.',
        );
        return;
      }
      setState(() => _loudnessCorrection = correction);
    } catch (error) {
      if (!mounted) return;
      OrSnackBar.show(
        context,
        'The correction could not be measured. ${failureSentence(error)}',
      );
    }
  }

  /// Applies a correction, then asks again.
  ///
  /// Asking again is the point: with a limiter ceiling set the loudness moves by
  /// less than the fader, so a correction applied once is not a claim that the
  /// mix is now on target.
  Future<void> _applyLoudnessCorrection(
    ProjectLoudnessCorrection correction,
  ) async {
    await _setMaster(
      gain: correction.gainMillidecibels,
      ceiling: _masterCeiling,
    );
    if (!mounted) return;
    await _askLoudnessCorrection(correction.target);
  }

  Future<void> _setMaster({required int gain, required int? ceiling}) async {
    final gateway = widget.projectGateway;
    final session = widget.projectSession;
    final project = widget.project;
    if (gateway == null || session == null || project == null) return;
    try {
      final result = await gateway.setTimelineMaster(
        session,
        project,
        gainMillidecibels: gain,
        ceilingMillidecibels: ceiling,
      );
      if (!mounted) return;
      if (!result.succeeded) {
        OrSnackBar.show(
          context,
          projectErrorMessage(
            ProjectGatewayException(result.errorCode, result.message),
          ),
        );
        return;
      }
      setState(() {
        _masterGain = gain;
        _masterCeiling = ceiling;
      });
    } catch (error) {
      if (!mounted) return;
      OrSnackBar.show(
        context,
        'The master could not be changed. ${failureSentence(error)}',
      );
    }
  }

  Future<void> _resetMeterHolds() async {
    final gateway = widget.projectGateway;
    final session = widget.projectSession;
    if (gateway == null || session == null) return;
    try {
      final state = await gateway.previewResetMeters(session);
      if (!mounted) return;
      _onPreviewStateChanged(state);
    } catch (error) {
      if (!mounted) return;
      OrSnackBar.show(
        context,
        'The meter holds could not be cleared. ${failureSentence(error)}',
      );
    }
  }

  void _onPreviewStateChanged(ProjectPreviewState state) {
    final previous = _previewState.value;
    // While playback is already running, the viewer's 60 Hz local clock owns
    // the playhead ValueNotifier. Re-seeding it from a 4 Hz remote snapshot
    // behind the interpolated clock made the timeline playhead step backwards.
    if (!state.playing || previous?.playing != true) {
      _playheadNotifier.value = state.position;
    }
    _previewState.value = state;
    _syncAssistantContext();
    if (mounted &&
        (previous == null || previous.contentEnd != state.contentEnd)) {
      // With identity equality this branch was ALWAYS taken: a fresh state
      // object is never the same instance. The guard now means what it says.
      setState(() {});
    }
  }

  int _scopesDetailGeneration = 0;

  /// Asks the runtime to measure scopes only while that tool is the open panel.
  ///
  /// The viewer ticks at 16 ms whether or not Scopes is open, and a scope walk
  /// costs every pixel plus worker threads per frame. Keeping the request tied
  /// to the selected tool means the rest of the editor never pays for it.
  void _syncPreviewScopes() {
    final gateway = widget.projectGateway;
    final session = widget.projectSession;
    final generation = ++_scopesDetailGeneration;
    if (session == null || gateway is! ProjectPreviewScopesGateway) return;
    final scopesGateway = gateway as ProjectPreviewScopesGateway;
    final enabled = _selectedTool == 'Scopes';
    unawaited(
      scopesGateway.previewSetScopes(session, enabled: enabled).then((state) {
        if (!mounted || generation != _scopesDetailGeneration) return;
        final current = _previewState.value;
        if (current != null) {
          final order = state.generation.compareTo(current.generation);
          if (order < 0 ||
              (order == 0 && state.frameSequence < current.frameSequence)) {
            return;
          }
        }
        // While playing, the viewer tick carries fresher snapshots; this reply
        // exists for the paused frame a tool switch re-renders.
        if (current?.playing ?? false) return;
        _onPreviewStateChanged(state);
      }, onError: (Object _) {}),
    );
  }

  void _onTimelineClipSelectionChanged(
    String? trackId,
    String? clipId,
    ProjectTimelineTrackKind? kind,
  ) {
    if (_selectedTrackId == trackId &&
        _selectedClipId == clipId &&
        _selectedTrackKind == kind) {
      return;
    }
    setState(() {
      _selectedTrackId = trackId;
      _selectedClipId = clipId;
      _selectedTrackKind = kind;
      // Drop the previous clip's transform at once: a gesture that starts
      // before the next read returns must not build on another clip's values.
      _selectedVisualSettings = null;
      // A different clip is not the one whose mask or corners were being
      // placed. Leaving either mode armed would hide the transform box on a clip
      // with no mask or no pin and look like the viewer had stopped working.
      _maskEditing = false;
      _pinEditing = false;
    });
    _syncAssistantContext();
    unawaited(_refreshSelectedVisualSettings());
  }

  /// Blade mode keeps the pointer a cutting tool until the owner leaves it,
  /// which is how every desktop editor lets you make ten cuts without
  /// re-arming a command for each one.
  bool _bladeMode = false;

  /// Owns the media search field's text so a keystroke re-filters the library
  /// without rebuilding the editor.
  final TextEditingController _mediaSearchController = TextEditingController();

  /// Transform of the selected visual clip, kept in step with the selection so
  /// the viewer can draw handles without asking the inspector.
  ProjectTimelineVisualSettings? _selectedVisualSettings;
  int _visualSettingsGeneration = 0;

  /// Serializes viewer gestures and nudges; see [_queueSelectedTransform].
  Future<void> _transformQueue = Future<void>.value();
  int _transformCommitSeq = 0;

  Future<void> _refreshSelectedVisualSettings() async {
    final generation = ++_visualSettingsGeneration;
    final project = widget.project;
    final gateway = widget.projectGateway;
    final session = widget.projectSession;
    final trackId = _selectedTrackId;
    final clipId = _selectedClipId;
    final kind = _selectedTrackKind;
    final isVisual =
        kind == ProjectTimelineTrackKind.video ||
        kind == ProjectTimelineTrackKind.text ||
        kind == ProjectTimelineTrackKind.caption;
    if (!widget.isProjectWorkspace ||
        !isVisual ||
        project == null ||
        gateway == null ||
        session == null ||
        trackId == null ||
        clipId == null) {
      if (_selectedVisualSettings != null) {
        setState(() => _selectedVisualSettings = null);
      }
      return;
    }
    try {
      final settings = await gateway.getTimelineClipVisualSettings(
        session,
        project,
        trackId: trackId,
        clipId: clipId,
      );
      if (!mounted || generation != _visualSettingsGeneration) return;
      setState(() => _selectedVisualSettings = settings);
    } on ProjectGatewayException {
      // A read that raced a revision bump is not a deselection: dropping the
      // settings here put the handles away mid-nudge and made the next nudge a
      // no-op. The next successful read corrects the value.
      if (!mounted || generation != _visualSettingsGeneration) return;
    } catch (_) {
      if (!mounted || generation != _visualSettingsGeneration) return;
    }
  }

  /// Moves the selected clip by one step without a pointer. The step is in
  /// milli-canvas units, so it is the same field the viewer handles write.
  Future<void> nudgeSelectedTransform(double dx, double dy) async {
    final current = _selectedVisualSettings;
    if (current == null) return;
    final next = withTransform(
      current,
      xMilliCanvas: current.xMilliCanvas + dx,
      yMilliCanvas: current.yMilliCanvas + dy,
    );
    setState(() => _selectedVisualSettings = next);
    await _commitSelectedTransform(next);
  }

  /// One committed command per viewer gesture.
  Future<void> _commitSelectedTransform(ProjectTimelineVisualSettings next) =>
      _queueSelectedTransform(next);

  /// Repeating a nudge faster than a command round-trips used to send a second
  /// command built on the revision the first one had already replaced, so the
  /// host rejected it and three presses moved the clip once. Commands are
  /// serialized here: each waits for the previous one before it is built, and
  /// only the last one refreshes the panel, so the visible position is always
  /// the position the host holds.
  Future<void> _queueSelectedTransform(ProjectTimelineVisualSettings next) {
    final chained = _transformQueue.then((_) => _sendSelectedTransform(next));
    _transformQueue = chained.then((_) {}, onError: (_) {});
    return chained;
  }

  Future<void> _sendSelectedTransform(
    ProjectTimelineVisualSettings next,
  ) async {
    final project = widget.project;
    final trackId = _selectedTrackId;
    final clipId = _selectedClipId;
    final update = widget.onUpdateTimelineClipVisualSettings;
    if (project == null ||
        trackId == null ||
        clipId == null ||
        update == null) {
      return;
    }
    final seq = ++_transformCommitSeq;
    final result = await update(project, trackId, clipId, next);
    if (!mounted || seq != _transformCommitSeq) return;
    // The commit is the newest truth we hold: paint it immediately so the
    // handles stay where the hand left them, then let a re-read correct any
    // value the host normalized.
    setState(() => _selectedVisualSettings = next);
    if (result != null) await _refreshSelectedVisualSettings();
  }

  ProjectTimelineTrack? get _selectedInspectorTrack {
    final selectedId = _selectedTrackId;
    if (selectedId == null) return null;
    for (final track
        in widget.timelineTracks?.items ?? const <ProjectTimelineTrack>[]) {
      if (track.trackId == selectedId) return track;
    }
    return null;
  }

  ProjectTimelineClip? get _selectedTextClip {
    final clip = _selectedInspectorClip;
    if (clip == null) return null;
    return switch (clip.contentKind) {
      ProjectTimelineClipContentKind.text ||
      ProjectTimelineClipContentKind.caption => clip,
      // A compound clip draws a sequence, so it has no text to edit here and no
      // media to relink: the same answer media gets, for a different reason.
      ProjectTimelineClipContentKind.media ||
      ProjectTimelineClipContentKind.compound => null,
    };
  }

  /// Opens the existing text editor for the selected title or caption.
  ///
  /// The dialog edits content and formatting only; the clip keeps its
  /// timeline span, transform and every other property.
  Future<void> _editSelectedTextClip() async {
    final project = widget.project;
    final clip = _selectedTextClip;
    final track = _selectedInspectorTrack;
    final onUpdate = widget.onUpdateTimelineTextClip;
    if (project == null || clip == null || track == null || onUpdate == null) {
      return;
    }
    if (track.state.locked) {
      OrSnackBar.show(
        context,
        'This track is locked. Unlock it to edit its text.',
        bottomInset: 0,
      );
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

  /// The sequence whose contents the panel is showing, or null at the root level.
  ///
  /// A drill-in is a READ here rather than a swap of the whole editor: the timeline below
  /// is still the project's, and replacing it would mean every panel had to know which
  /// level it was pointing at. What changes is what the side panel says, which is what a
  /// person wants when they ask "is this clip what I think it is".
  /// The timeline the panel is showing, derived from the ONE fact that decides it.
  ///
  /// A getter rather than a field on purpose: a stored target can fall out of step with
  /// `_openSequence` (close the drill-in, forget to reset it) and an edit aimed at a sequence
  /// the panel is no longer drawing is exactly the mistake this design exists to make
  /// impossible. Reading it from `_openSequence` means there is one source for it.
  TimelineEditTarget get _timelineEditTarget => editTargetFor(_openSequence);

  /// The rows, clips and markers the panel draws: the sequence's own while it is open,
  /// otherwise the project's.
  ///
  /// Both come from the engine unchanged; an open sequence is only RESHAPED into the model
  /// the panel already draws, so there is one drawing path rather than two.
  ({
    ProjectTimelineTracks? tracks,
    Map<String, ProjectTimelineClipPage> pages,
    ProjectTimelineMarkerPage? markers,
  })
  get _timelineData {
    final open = _openSequence;
    if (open == null) {
      return (
        tracks: widget.timelineTracks,
        pages: widget.timelineClipPages,
        markers: widget.timelineMarkerPage,
      );
    }
    final view = SequenceTimelineView.of(open);
    return (
      tracks: view.tracks,
      pages: view.clipPages,
      markers: view.markerPage,
    );
  }

  ProjectSequenceTimeline? _openSequence;
  bool _openSequenceLoading = false;
  String? _openSequenceError;

  /// Reads the sequence a clip draws, so the panel can show what it holds.
  Future<void> _showSequenceContents(ProjectTimelineClip clip) async {
    final sequenceId = clip.sequenceId;
    final read = widget.onReadSequenceTimeline;
    if (sequenceId == null || read == null) {
      _showTimelineEditError(
        'That clip does not name a sequence this window can read.',
      );
      return;
    }
    setState(() {
      _openSequenceLoading = true;
      _openSequenceError = null;
    });
    final opened = await read(sequenceId);
    if (!mounted) return;
    setState(() {
      _openSequenceLoading = false;
      if (opened == null) {
        _openSequenceError = 'That sequence could not be read. It may have been removed in another window.';
      } else {
        _openSequence = opened;
        _openSequenceError = null;
      }
    });
  }

  Future<void> _reloadOpenSequence() async {
    final open = _openSequence;
    if (open == null) return;
    await _showSequenceContents(
      ProjectTimelineClip(
        clipId: 'reload',
        contentKind: ProjectTimelineClipContentKind.compound,
        sequenceId: open.sequenceId,
        timelineStart: ProjectRationalTime(BigInt.zero, 1),
        timelineDuration: ProjectRationalTime(BigInt.one, 1),
      ),
    );
  }

  /// Adds a track INSIDE the open sequence, through the scoped verb.
  ///
  /// The same door the CLI walks: `timeline.sequences.command` carrying one ordinary
  /// timeline verb, so the sequence's timeline is edited by the timeline's own rules
  /// rather than by a second set written for the panel.
  Future<void> _addTrackInsideOpenSequence(
    ProjectTimelineTrackKind kind,
  ) async {
    final open = _openSequence;
    if (open == null || widget.onAddSequenceTrack == null) return;
    final added = await widget.onAddSequenceTrack!(open.sequenceId, kind);
    if (!mounted) return;
    if (added != null) {
      _showTimelineEditError(added);
      return;
    }
    await _reloadOpenSequence();
  }

  /// Puts a title inside the open sequence, through the scoped verb.
  ///
  /// The same door the CLI walks, and the gap this closes: adding a track and taking a
  /// clip out both existed, but nothing could add one — so a sequence made in this window
  /// stayed empty for ever, and the compound clip drawing it stayed transparent.
  /// Asks for the words, then puts the title inside the open sequence.
  ///
  /// Two steps deliberately: the panel knows WHICH track and WHERE, and only the person
  /// knows WHAT. A button that inserted a clip called "Title" would be a title nobody
  /// asked for, and the text field that would fix it lives in the timeline this panel has
  /// not swapped to.
  Future<void> _askForSequenceMedia() async {
    final open = _openSequence;
    final insert = widget.onInsertSequenceMediaClip;
    final mediaItems = widget.mediaPage?.items ?? const <ProjectMediaItem>[];
    if (open == null || insert == null) return;
    if (mediaItems.isEmpty) {
      _showTimelineEditError(
        'Import media into the project before adding it to a sequence.',
      );
      return;
    }
    final tracks = [
      for (final track in open.tracks)
        if ((track.kind == ProjectTimelineTrackKind.video ||
                track.kind == ProjectTimelineTrackKind.audio) &&
            !track.state.locked)
          track,
    ];
    if (tracks.isEmpty) {
      _showTimelineEditError(
        'Add an unlocked video or audio track inside the sequence first.',
      );
      return;
    }
    ProjectRationalTime endOfSequence(ProjectSequenceTimeline sequence) {
      var end = ProjectRationalTime(BigInt.zero, 1);
      for (final track in sequence.tracks) {
        for (final clip in track.clips) {
          if (clip.timelineEnd.compareTo(end) > 0) end = clip.timelineEnd;
        }
      }
      return end;
    }

    ProjectRationalTime? parseTime(String text) {
      final direct = ProjectRationalTime.tryParse(text.trim());
      if (direct != null) return direct;
      final seconds = double.tryParse(text.trim());
      if (seconds == null || !seconds.isFinite || seconds <= 0) return null;
      return ProjectRationalTime(
        BigInt.from((seconds * 1_000_000).round()),
        1_000_000,
      );
    }

    ProjectRationalTime mediaDuration(
      ProjectMediaItem media,
      ProjectTimelineTrackKind kind,
    ) {
      final isStill = media.formatNames.any(
        (format) => const {
          'image2',
          'image2pipe',
          'jpeg_pipe',
          'png_pipe',
          'webp_pipe',
        }.contains(format),
      );
      if (kind == ProjectTimelineTrackKind.video && isStill) {
        return ProjectRationalTime(BigInt.from(5), 1);
      }
      return (kind == ProjectTimelineTrackKind.audio
              ? media.firstAudioDuration
              : media.firstVideoDuration) ??
          media.containerDuration ??
          ProjectRationalTime(BigInt.from(5), 1);
    }

    ProjectSequenceTrack compatibleTrack(
      ProjectMediaItem media,
      List<ProjectSequenceTrack> candidates,
    ) {
      for (final track in candidates) {
        if (track.kind == ProjectTimelineTrackKind.video && media.hasVideo) {
          return track;
        }
        if (track.kind == ProjectTimelineTrackKind.audio && media.hasAudio) {
          return track;
        }
      }
      return candidates.first;
    }

    var media = mediaItems.firstWhere(
      (item) => tracks.any(
        (track) =>
            (track.kind == ProjectTimelineTrackKind.video && item.hasVideo) ||
            (track.kind == ProjectTimelineTrackKind.audio && item.hasAudio),
      ),
      orElse: () => mediaItems.first,
    );
    var track = compatibleTrack(media, tracks);
    var startText = endOfSequence(open).canonical;
    var durationText = mediaDuration(media, track.kind).canonical;
    final labels = timelineTrackLabels(
      SequenceTimelineView.of(open).tracks.items,
    );
    final values =
        await showDialog<
          ({
            ProjectMediaItem media,
            ProjectSequenceTrack track,
            ProjectRationalTime start,
            ProjectRationalTime duration,
          })
        >(
          context: context,
          builder: (dialogContext) => StatefulBuilder(
            builder: (dialogContext, setDialogState) {
              final start = parseTime(startText);
              final duration = parseTime(durationText);
              final valid = start != null && duration != null;
              return AlertDialog(
                key: const ValueKey('sequence-media-dialog'),
                title: const Text('Add media to sequence'),
                scrollable: true,
                content: SizedBox(
                  width: 420,
                  child: Column(
                    mainAxisSize: MainAxisSize.min,
                    crossAxisAlignment: CrossAxisAlignment.stretch,
                    children: [
                      DropdownButtonFormField<String>(
                        key: const ValueKey('sequence-media-source'),
                        initialValue: media.mediaId,
                        isExpanded: true,
                        decoration: const InputDecoration(
                          labelText: 'Media',
                          isDense: true,
                        ),
                        items: [
                          for (final item in mediaItems)
                            DropdownMenuItem(
                              value: item.mediaId,
                              child: Text(
                                mediaDisplayName(item.sourceUri),
                                overflow: TextOverflow.ellipsis,
                              ),
                            ),
                        ],
                        onChanged: (value) {
                          if (value == null) return;
                          final next = mediaItems.firstWhere(
                            (item) => item.mediaId == value,
                          );
                          setDialogState(() {
                            media = next;
                            track = compatibleTrack(next, tracks);
                            durationText = mediaDuration(
                              next,
                              track.kind,
                            ).canonical;
                          });
                        },
                      ),
                      const SizedBox(height: OrSpacing.x1),
                      DropdownButtonFormField<String>(
                        key: const ValueKey('sequence-media-track'),
                        initialValue: track.trackId,
                        isExpanded: true,
                        decoration: const InputDecoration(
                          labelText: 'Track inside sequence',
                          isDense: true,
                        ),
                        items: [
                          for (final candidate in tracks)
                            DropdownMenuItem(
                              value: candidate.trackId,
                              child: Text(
                                '${labels[candidate.trackId] ?? candidate.trackId} · '
                                '${trackKindLabel(candidate.kind)}',
                              ),
                            ),
                        ],
                        onChanged: (value) {
                          if (value == null) return;
                          final next = tracks.firstWhere(
                            (candidate) => candidate.trackId == value,
                          );
                          setDialogState(() {
                            track = next;
                            durationText = mediaDuration(
                              media,
                              next.kind,
                            ).canonical;
                          });
                        },
                      ),
                      const SizedBox(height: OrSpacing.x1),
                      TextFormField(
                        key: const ValueKey('sequence-media-start'),
                        initialValue: startText,
                        decoration: const InputDecoration(
                          labelText: 'Start in sequence (seconds or N/D)',
                          isDense: true,
                        ),
                        onChanged: (value) {
                          startText = value;
                          setDialogState(() {});
                        },
                      ),
                      const SizedBox(height: OrSpacing.x1),
                      KeyedSubtree(
                        key: ValueKey(
                          'sequence-media-duration-${media.mediaId}-${track.trackId}',
                        ),
                        child: TextFormField(
                          key: const ValueKey('sequence-media-duration'),
                          initialValue: durationText,
                          decoration: const InputDecoration(
                            labelText: 'Duration (seconds or N/D)',
                            isDense: true,
                          ),
                          onChanged: (value) {
                            durationText = value;
                            setDialogState(() {});
                          },
                        ),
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
                    key: const ValueKey('sequence-media-apply'),
                    onPressed: valid
                        ? () => Navigator.of(dialogContext).pop((
                            media: media,
                            track: track,
                            start: start,
                            duration: duration,
                          ))
                        : null,
                    child: const Text('Add to sequence'),
                  ),
                ],
              );
            },
          ),
        );
    if (values == null || !mounted) return;
    final refusal = await insert(
      open.sequenceId,
      values.track.trackId,
      values.media.mediaId,
      values.start,
      ProjectRationalTime(BigInt.zero, 1),
      values.duration,
    );
    if (!mounted) return;
    if (refusal != null) {
      _showTimelineEditError(refusal);
      return;
    }
    await _reloadOpenSequence();
  }

  Future<void> _askForSequenceTitle(ProjectSequenceTitleTarget target) async {
    final ask = widget.onAskTitleText;
    final insert = widget.onInsertSequenceTitle;
    final open = _openSequence;
    if (ask == null || insert == null || open == null) return;
    final text = await ask();
    if (!mounted || text == null) return;
    final inserted = await insert(open.sequenceId, target, text);
    if (!mounted) return;
    if (inserted != null) {
      _showTimelineEditError(inserted);
      return;
    }
    await _reloadOpenSequence();
  }

  /// Moves, renames or deletes a marker of the open sequence.
  ///
  /// One handler rather than three: the panel's three callbacks differ only in which argument
  /// they carry, and the door below picks the verb from that. The engine keeps them separate
  /// commands because each is one undo step; the window does not have to repeat the split three
  /// times to honour it.
  Future<void> _editSequenceMarker(
    ProjectReadModel expected,
    ProjectTimelineMarker marker, {
    ProjectRationalTime? timelineTime,
    String? label,
  }) async {
    final edit = widget.onEditSequenceMarker;
    final open = _openSequence;
    if (edit == null || open == null) return;
    final landed = await edit(
      open.sequenceId,
      marker.markerId,
      timelineTime: timelineTime,
      label: label,
    );
    if (!mounted) return;
    if (landed != null) {
      _showTimelineEditError(landed);
      return;
    }
    await _reloadOpenSequence();
  }

  /// Asks for a caption's words and puts them on the open sequence's caption track.
  ///
  /// The same door as a title's, and the same dialog: the person is answering WHAT, and the
  /// panel already decided which track and where.
  /// Asks for the open sequence's rate, shape and shutter, then applies what was stated.
  Future<void> _editOpenSequenceOutput(ProjectSequenceTimeline read) async {
    final apply = widget.onSetSequenceOutput;
    if (apply == null) return;
    final answer = await showDialog<SequenceOutputAnswer>(
      context: context,
      builder: (_) => SequenceOutputDialog(
        width: read.sequenceCanvas?.width,
        height: read.sequenceCanvas?.height,
        rateNumerator: read.sequenceFrameRate?.numerator,
        rateDenominator: read.sequenceFrameRate?.denominator,
        shutterBasisPoints: read.shutterBasisPoints,
      ),
    );
    if (!mounted || answer == null) return;
    final landed = await apply(read.sequenceId, read, answer);
    if (!mounted) return;
    if (landed != null) {
      _showTimelineEditError(landed);
      return;
    }
    await _reloadOpenSequence();
  }

  /// Removes the open sequence, after asking.
  ///
  /// The question is asked here rather than in the shell because the panel's header is
  /// where a person is standing when they decide the shot was a mistake, and because a
  /// removal is not undoable through the timeline's own undo once the project is saved.
  ///
  /// What the sentence says afterwards comes from the caller: the engine's refusal
  /// (`TIMELINE_SEQUENCE_IN_USE`) names the real reason, and installing a generic
  /// "could not be removed" over it would hide the one thing the person can act on.
  Future<void> _removeOpenSequence() async {
    final remove = widget.onRemoveSequence;
    final open = _openSequence;
    if (remove == null || open == null) return;
    final confirmed = await showDialog<bool>(
      context: context,
      builder: (dialogContext) => AlertDialog(
        key: const ValueKey('sequence-remove-confirm'),
        title: Text('Remove ${open.name}?'),
        content: const Text(
          'The sequence and everything inside it leaves the project. A clip that '
          'still draws it keeps the project from being saved, so remove that '
          'clip first.',
        ),
        actions: [
          TextButton(
            key: const ValueKey('sequence-remove-cancel'),
            onPressed: () => Navigator.of(dialogContext).pop(false),
            child: const Text('Keep'),
          ),
          TextButton(
            key: const ValueKey('sequence-remove-accept'),
            onPressed: () => Navigator.of(dialogContext).pop(true),
            child: const Text('Remove'),
          ),
        ],
      ),
    );
    if (confirmed != true || !mounted) return;
    final refusal = await remove(open.sequenceId, open.name);
    if (!mounted) return;
    if (refusal != null) {
      _showTimelineEditError(refusal);
      return;
    }
    // The sequence is gone, so the panel that was reading it has nothing left to
    // read: leaving it open would draw one sequence's tracks under a header whose
    // id no longer resolves.
    _closeSequenceContents();
    widget.onRefreshTimeline?.call();
  }

  /// Renames the open sequence, then re-reads it so the header shows the new name.
  Future<void> _renameOpenSequence(ProjectSequenceTimeline read) async {
    final rename = widget.onRenameSequence;
    if (rename == null) return;
    final refusal = await rename(read.sequenceId, read.name);
    if (!mounted) return;
    if (refusal != null) {
      _showTimelineEditError(refusal);
      return;
    }
    await _reloadOpenSequence();
  }

  Future<void> _addCaptionInsideOpenSequence(
    ProjectSequenceTitleTarget target,
  ) async {
    final ask = widget.onAskTitleText;
    final insert = widget.onInsertSequenceCaption;
    final open = _openSequence;
    if (ask == null || insert == null || open == null) return;
    final text = await ask();
    if (!mounted || text == null) return;
    final inserted = await insert(open.sequenceId, target, text);
    if (!mounted) return;
    if (inserted != null) {
      _showTimelineEditError(inserted);
      return;
    }
    await _reloadOpenSequence();
  }

  /// Takes a clip out of the open sequence, through the scoped verb.
  /// Which track holds a clip, in the timeline the panel is drawing.
  ///
  /// The panel's trim callback names a clip but not its track, because the root trim verb
  /// does not need one. A sequence's trim goes through `ProjectSequenceClipTarget`, which
  /// does — so the track is looked up in the same data the panel was given, rather than
  /// remembered from a selection that could be stale.
  String? _trackOfClip(String clipId) {
    for (final page in _timelineData.pages.values) {
      for (final clip in page.items) {
        if (clip.clipId == clipId) return page.trackId;
      }
    }
    return null;
  }

  /// Adds a title to the OPEN sequence, at the playhead, on its first text track.
  ///
  /// This is the panel's "Add title" inside a drill-in: the same act the contents panel
  /// offers, reached from the timeline a person is already looking at. A text track is
  /// created when the sequence has none, because a sequence that can only hold a title after
  /// someone visits another panel is a sequence with a hidden prerequisite.
  Future<bool> _addTitleInsideOpenSequence() async {
    final open = _openSequence;
    final insert = widget.onInsertSequenceTitle;
    final ask = widget.onAskTitleText;
    final addTrack = widget.onAddSequenceTrack;
    if (open == null || insert == null || ask == null) return false;

    var track = _firstSequenceTrackOfKind(ProjectTimelineTrackKind.text);
    if (track == null) {
      if (addTrack == null) return false;
      final added = await addTrack(
        open.sequenceId,
        ProjectTimelineTrackKind.text,
      );
      if (!mounted) return false;
      if (added != null) {
        _showTimelineEditError(added);
        return false;
      }
      await _reloadOpenSequence();
      if (!mounted) return false;
      track = _firstSequenceTrackOfKind(ProjectTimelineTrackKind.text);
      if (track == null) return false;
    }

    final start =
        _previewState.value?.position ?? ProjectRationalTime(BigInt.zero, 1);
    final target = ProjectSequenceTitleTarget(
      trackId: track,
      timelineStart: start,
      timelineDuration: ProjectRationalTime(BigInt.from(4), 1),
    );
    final text = await ask();
    if (!mounted || text == null) return false;
    final inserted = await insert(open.sequenceId, target, text);
    if (!mounted) return false;
    if (inserted != null) {
      _showTimelineEditError(inserted);
      return false;
    }
    await _reloadOpenSequence();
    return true;
  }

  /// Adds a caption to the OPEN sequence, at the playhead, on its first caption track.
  ///
  /// The same act the contents panel offers, reached from the timeline a person is already
  /// looking at. A caption track is created when the sequence has none, for the reason a
  /// title's track is: a sequence that can only hold a caption after someone visits another
  /// panel is a sequence with a hidden prerequisite.
  ///
  /// `_addTitleInsideOpenSequence` with a different track kind and a different insert, and
  /// deliberately NOT folded into it — the two read differently in a stack trace, and the
  /// kind is the whole difference in what lands.
  Future<bool> _addCaptionInsideOpenSequenceTrack() async {
    final open = _openSequence;
    final insert = widget.onInsertSequenceCaption;
    final ask = widget.onAskTitleText;
    final addTrack = widget.onAddSequenceTrack;
    if (open == null || insert == null || ask == null) return false;

    var track = _firstSequenceTrackOfKind(ProjectTimelineTrackKind.caption);
    if (track == null) {
      if (addTrack == null) return false;
      final added = await addTrack(
        open.sequenceId,
        ProjectTimelineTrackKind.caption,
      );
      if (!mounted) return false;
      if (added != null) {
        _showTimelineEditError(added);
        return false;
      }
      await _reloadOpenSequence();
      if (!mounted) return false;
      track = _firstSequenceTrackOfKind(ProjectTimelineTrackKind.caption);
      if (track == null) return false;
    }

    final start =
        _previewState.value?.position ?? ProjectRationalTime(BigInt.zero, 1);
    final target = ProjectSequenceTitleTarget(
      trackId: track,
      timelineStart: start,
      timelineDuration: ProjectRationalTime(BigInt.from(4), 1),
    );
    final text = await ask();
    if (!mounted || text == null) return false;
    final inserted = await insert(open.sequenceId, target, text);
    if (!mounted) return false;
    if (inserted != null) {
      _showTimelineEditError(inserted);
      return false;
    }
    await _reloadOpenSequence();
    return true;
  }

  /// The id of the first track of a kind in the OPEN sequence, if it has one.
  String? _firstSequenceTrackOfKind(ProjectTimelineTrackKind kind) {
    for (final track
        in _openSequence?.tracks ?? const <ProjectSequenceTrack>[]) {
      if (track.kind == kind) return track.trackId;
    }
    return null;
  }

  /// Applies one spatial clip edit INSIDE the open sequence.
  ///
  /// The four share a body because they differ only in which verb they reach: the panel
  /// decides WHAT to do and the target decides WHERE, and a handler per control would repeat
  /// the same four lines and the same reload.
  Future<void> _editClipsInsideOpenSequence(
    Future<String?> Function(String sequenceId) edit,
  ) async {
    final open = _openSequence;
    if (open == null) return;
    final refusal = await edit(open.sequenceId);
    if (!mounted) return;
    if (refusal != null) {
      _showTimelineEditError(refusal);
      return;
    }
    await _reloadOpenSequence();
  }

  /// Moves a track INSIDE the OPEN sequence.
  Future<void> _moveTrackInsideOpenSequence(
    ProjectTimelineTrack track,
    int toIndex,
  ) async {
    final open = _openSequence;
    final move = widget.onMoveSequenceTrack;
    if (open == null || move == null) return;
    final moved = await move(open.sequenceId, track.trackId, toIndex);
    if (!mounted) return;
    if (moved != null) {
      _showTimelineEditError(moved);
      return;
    }
    await _reloadOpenSequence();
  }

  /// Removes a track from the OPEN sequence.
  Future<void> _removeTrackInsideOpenSequence(
    ProjectTimelineTrack track,
  ) async {
    final open = _openSequence;
    final remove = widget.onRemoveSequenceTrack;
    if (open == null || remove == null) return;
    final removed = await remove(open.sequenceId, track.trackId);
    if (!mounted) return;
    if (removed != null) {
      _showTimelineEditError(removed);
      return;
    }
    await _reloadOpenSequence();
  }

  /// Changes a track's state INSIDE the OPEN sequence.
  Future<void> _setTrackStateInsideOpenSequence(
    ProjectTimelineTrack track,
    ProjectTimelineTrackState state,
  ) async {
    final open = _openSequence;
    final set = widget.onSetSequenceTrackState;
    if (open == null || set == null) return;
    final changed = await set(open.sequenceId, track.trackId, state);
    if (!mounted) return;
    if (changed != null) {
      _showTimelineEditError(changed);
      return;
    }
    await _reloadOpenSequence();
  }

  /// Splits a clip inside the open sequence at the playhead.
  ///
  /// The time is the preview's own playhead, which is why this is a handler rather than a
  /// dialog: a split has no second question to ask, and asking for a number a person can
  /// already see would be worse than using it.
  Future<void> _splitClipInsideOpenSequence(ProjectTimelineClip clip) async {
    final open = _openSequence;
    final split = widget.onSplitSequenceClip;
    final at = _previewState.value?.position;
    if (open == null || split == null) return;
    if (at == null) {
      _showTimelineEditError(
        'Scrub to the point where the clip should be cut, then split again.',
      );
      return;
    }
    final split_ = await split(open.sequenceId, clip.clipId, at);
    if (!mounted) return;
    if (split_ != null) {
      _showTimelineEditError(split_);
      return;
    }
    await _reloadOpenSequence();
  }

  /// Removes a clip inside the open sequence and closes the gap.
  Future<void> _rippleDeleteClipInsideOpenSequence(
    ProjectTimelineClip clip,
  ) async {
    final open = _openSequence;
    final remove = widget.onRippleDeleteSequenceClip;
    if (open == null || remove == null) return;
    final removed = await remove(open.sequenceId, clip.clipId);
    if (!mounted) return;
    if (removed != null) {
      _showTimelineEditError(removed);
      return;
    }
    await _reloadOpenSequence();
  }

  Future<void> _removeClipInsideOpenSequence(ProjectTimelineClip clip) async {
    final open = _openSequence;
    if (open == null || widget.onRemoveSequenceClip == null) return;
    final removed = await widget.onRemoveSequenceClip!(
      open.sequenceId,
      clip.clipId,
    );
    if (!mounted) return;
    if (removed != null) {
      _showTimelineEditError(removed);
      return;
    }
    await _reloadOpenSequence();
  }

  /// Moves a clip inside the open sequence to a time the person chooses.
  ///
  /// The dialog asks in SECONDS and answers an exact rational, so a person types `1.5`
  /// rather than doing division at the door — and the engine still receives `3/2`.
  Future<void> _moveClipInsideOpenSequence(
    ProjectSequenceClipTarget target,
  ) async {
    final open = _openSequence;
    if (open == null || widget.onAskMoveSequenceClip == null) return;
    final time = await showDialog<ProjectRationalTime>(
      context: context,
      builder: (_) => ClipTimeDialog(initial: target.timelineStart),
    );
    if (time == null || !mounted) return;
    final moved = await widget.onAskMoveSequenceClip!(
      open.sequenceId,
      target,
      time,
    );
    if (!mounted) return;
    if (moved != null) {
      _showTimelineEditError(moved);
      return;
    }
    await _reloadOpenSequence();
  }

  /// Trims one edge of a clip inside the open sequence by one second.
  ///
  /// A fixed step, not a drag: the panel is a list, and the timeline's drag language would
  /// be a second one here. One second is enough to shorten a shot, which is what a person
  /// opening a sequence's contents wants.
  static final ProjectRationalTime _sequenceTrimStep = ProjectRationalTime(
    BigInt.one,
    1,
  );

  Future<void> _trimClipInsideOpenSequence(
    ProjectSequenceClipTarget target,
    String edge,
  ) async {
    final open = _openSequence;
    if (open == null || widget.onTrimSequenceClip == null) return;
    final end = target.timelineStart.add(target.timelineDuration);
    final time = edge == 'start'
        ? target.timelineStart.add(_sequenceTrimStep)
        : end.add(ProjectRationalTime(BigInt.from(-1), 1));
    final trimmed = await widget.onTrimSequenceClip!(
      open.sequenceId,
      target,
      time,
      edge,
    );
    if (!mounted) return;
    if (trimmed != null) {
      _showTimelineEditError(trimmed);
      return;
    }
    await _reloadOpenSequence();
  }

  void _closeSequenceContents() {
    setState(() {
      _openSequence = null;
      _openSequenceError = null;
      _openSequenceLoading = false;
    });
  }

  ProjectTimelineClip? get _selectedInspectorClip {
    final selectedId = _selectedClipId;
    final project = widget.project;
    if (selectedId == null || project == null) return null;
    for (final page in widget.timelineClipPages.values) {
      if (page.projectId != project.projectId ||
          page.projectInstanceId != project.projectInstanceId ||
          page.projectRevision != project.revision) {
        continue;
      }
      for (final clip in page.items) {
        if (clip.clipId == selectedId) return clip;
      }
    }
    return null;
  }

  // The shell's Shortcuts map drives these, because that map is the layer
  // that receives keys; each command still runs through the panel that owns
  // the state it changes.
  void togglePlayPause() => _viewerKey.currentState?.togglePlayPause();

  void stepFrame(bool backwards) =>
      _viewerKey.currentState?.stepFrame(backwards);

  void seekBy(double seconds) => _viewerKey.currentState?.seekBy(seconds);

  /// The timeline hands every scrub frame to the viewer transport.
  void scrubPreviewTo(ProjectRationalTime position) =>
      _viewerKey.currentState?.scrubTo(position);

  void zoomTimelineBy(double factor) => _timelineKey.currentState?.changeZoom(
    (_timelineKey.currentState?.timelineZoom ?? 1) * factor,
  );

  /// How the timeline is zoomed and scrolled, for the shell to remember.
  ///
  /// Null when there is no timeline to ask. These two numbers have been part of the
  /// session model since it was written — serialised, bridged and validated — and
  /// no Dart code ever produced them, so the file recorded zero and a restored tab
  /// always opened at the default zoom on the left edge.
  ({double zoom, double scrollPixels})? get timelineView {
    final panel = _timelineKey.currentState;
    if (panel == null) return null;
    return (zoom: panel.timelineZoom, scrollPixels: panel.timelineScrollPixels);
  }

  /// The clip selected in this tab, for the shell to carry across a switch.
  String? get selectedClipId => _selectedClipId;

  /// Selects a clip by id when its timeline page has loaded; false when the
  /// clip is not reachable yet, so the caller can retry after a tab switch.
  bool selectClipById(String clipId) =>
      _timelineKey.currentState?.selectClipById(clipId) ?? false;

  /// Puts the timeline where a remembered tab left it.
  void restoreTimelineView({
    required double zoom,
    required double scrollPixels,
  }) {
    _timelineKey.currentState?.restoreView(
      zoom: zoom,
      scrollPixels: scrollPixels,
    );
  }

  void fitTimeline() => _timelineKey.currentState?.fitToView();

  void duplicateSelectedClip() =>
      _timelineKey.currentState?.duplicateSelectedClip();

  void copySelectedClip() => _timelineKey.currentState?.copySelectedClip();

  void pasteClipboardClip() => _timelineKey.currentState?.pasteClipboardClip();

  void confirmDeleteSelectedClip() =>
      _timelineKey.currentState?.confirmDeleteSelectedClip();

  void clearSelection() => _timelineKey.currentState?.clearSelection();

  void splitSelectedClip() =>
      _timelineKey.currentState?.splitSelectedClipAtPlayhead();

  void rippleDeleteSelectedClip() =>
      _timelineKey.currentState?.rippleDeleteSelectedClip();

  /// Opens what the selected compound clip draws, from wherever the owner can
  /// reach a method: the clip body's double tap, the selection strip, a menu, or
  /// the command palette. Returns true when a sequence was asked for, so a
  /// keyboard route can say why nothing happened.
  bool openSelectedCompoundClip() {
    final clipId = _selectedClipId;
    if (clipId == null) return false;
    for (final entry in widget.timelineClipPages.entries) {
      for (final clip in entry.value.items) {
        if (clip.clipId != clipId) continue;
        if (clip.contentKind != ProjectTimelineClipContentKind.compound) {
          return false;
        }
        _showSequenceContents(clip);
        return true;
      }
    }
    return false;
  }

  /// The left panel's category, so number keys reach the same state the tab
  /// strip owns.
  void setBladeMode(bool enabled) {
    if (_bladeMode == enabled) return;
    setState(() => _bladeMode = enabled);
  }

  /// Reverse the selected media clip, wherever the owner invoked it from.
  ///
  /// The clip object lives in the timeline page, not in this state, so the lookup
  /// is the same one the panels use; a missing clip is a no-op rather than an
  /// error, because the palette can outlive a selection change by one frame.
  Future<void> toggleSelectedClipReverse() async {
    final clipId = _selectedClipId;
    final onSet = widget.onSetTimelineClipReversed;
    final project = widget.project;
    if (clipId == null || onSet == null || project == null) return;
    for (final entry in widget.timelineClipPages.entries) {
      for (final clip in entry.value.items) {
        if (clip.clipId != clipId) continue;
        if (clip.contentKind != ProjectTimelineClipContentKind.media) return;
        final reversing = !clip.reversed;
        if (reversing && clip.hasAudio) {
          // Same disclosure as the context menu and the inspector: the command
          // palette and the keyboard shortcut must not be a way to silence a
          // clip without being told.
          if (!mounted) return;
          await confirmReverseTimelineClip(
            context: context,
            clip: clip,
            onReverse: () =>
                onSet(project, entry.key, clip.clipId, true).then((_) {}),
          );
          return;
        }
        await onSet(project, entry.key, clip.clipId, reversing);
        return;
      }
    }
  }

  /// Holds the selected clip's first frame, or releases it.
  ///
  /// A freeze is a clip property like reverse, so it keeps the clip's place on the
  /// timeline and its trim; unfreezing restores the footage untouched.
  void toggleSelectedClipFrozen() {
    final clipId = _selectedClipId;
    final onSet = widget.onSetTimelineClipFrozen;
    final project = widget.project;
    if (clipId == null || onSet == null || project == null) return;
    for (final entry in widget.timelineClipPages.entries) {
      for (final clip in entry.value.items) {
        if (clip.clipId != clipId) continue;
        if (clip.contentKind != ProjectTimelineClipContentKind.media) return;
        unawaited(onSet(project, entry.key, clip.clipId, !clip.frozen));
        return;
      }
    }
  }

  /// Moves the timeline selection to the next or previous clip.
  ///
  /// The palette's door onto the timeline's keyboard order; without it a browser
  /// had no way to change the selected clip except by clicking at its pixels.
  void selectAdjacentClip(int direction) {
    _timelineKey.currentState?.selectAdjacentClip(direction);
  }

  void selectTool(String tool) {
    if (_selectedTool == tool) return;
    setState(() => _selectedTool = tool);
    _syncPreviewScopes();
    // `selectTool` is the second door onto the same state as the tool panel, so the
    // watch is started and stopped HERE too: a shortcut that opened the Levels panel
    // without it would show a list that never refreshed, and one that left it would
    // poll forever.
    if (tool == 'Levels') {
      _compositionWatch.start();
      // Read once through the door that also records what was read: the panel's
      // first poll would otherwise compare against nothing and read the same folder
      // again two seconds later.
      unawaited(_reloadCompositionsByHand());
    } else {
      _compositionWatch.stop();
    }
  }

  void addMarkerAtPlayhead() => _showAddTimelineMarker();

  /// The viewer header and the `G` shortcut both flip the same preference, so
  /// the guide overlay and Settings cannot disagree about whether it is on.
  void toggleGuides() => unawaited(
    _saveEditorSettings(
      (current) => current.copyWith(showGuides: !_showGuides),
    ),
  );

  /// The viewer header and `Shift+M` both flip mask placement.
  ///
  /// It is refused, rather than armed and inert, when the selected clip has no
  /// mask: the buttons that place a shape would have nothing to move, and an
  /// armed tool that does nothing reads as a broken viewer.
  /// Turns the corner-pin tool on or off.
  ///
  /// Refused, rather than armed and inert, when the selected clip has no pin:
  /// an armed mode that cannot place anything looks like a broken pointer.
  void togglePinEditing() {
    if (_selectedVisualSettings?.cornerPin == null) return;
    setState(() => _pinEditing = !_pinEditing);
  }

  void toggleMaskEditing() {
    if (_selectedVisualSettings?.mask == null) return;
    setState(() => _maskEditing = !_maskEditing);
  }

  @override
  Widget build(BuildContext context) {
    return LayoutBuilder(
      key: const ValueKey('editor-shell-preview'),
      builder: (context, constraints) {
        final compact = OrBreakpoints.isEditorCompact(constraints.maxWidth);
        return ColoredBox(
          color: OrColors.background,
          child: Column(
            children: [
              // The project's name, save state, history controls and project
              // menu live in the application bar; a second workspace title row
              // repeated the same facts and cost 52 px of editing space
              // (docs/archive/legacy/EDITOR_WORKSPACE_DESIGN.md §3).
              if (!widget.isProjectWorkspace) const _EditorPreviewHeader(),
              if (widget.notice != null)
                // The row sits above the panes, so its height is taken from them.
                // An import's summary is a long sentence, and at a 300 % text
                // setting it was taller than the editor itself: measured
                // 2026-12-09 on `compact-300` (320x440, `text_scale: 3.0`),
                // `A RenderFlex overflowed by 586 pixels on the bottom` from this
                // Column (`:2636`, `constraints: 320.0x262.0`), and
                // `compact-editor-200` said 88 px at the same size. Two bounds,
                // both honest: the row honours a text scale two lines can carry,
                // and never takes more than a third of the workspace, scrolling
                // inside that instead of clipping. A message is not worth the
                // workspace it is about.
                MediaQuery.withClampedTextScaling(
                  maxScaleFactor: 2.0,
                  child: ConstrainedBox(
                    constraints: BoxConstraints(
                      maxHeight: (constraints.maxHeight * 0.33).clamp(
                        0.0,
                        220.0,
                      ),
                    ),
                    child: SingleChildScrollView(
                      child: _ProjectNotice(
                        message: widget.notice!,
                        onDiscardRecovery: widget.onDiscardRecovery,
                      ),
                    ),
                  ),
                ),
              Expanded(
                child: compact
                    ? _compactLayout()
                    : _desktopLayout(
                        OrBreakpoints.isWide(constraints.maxWidth),
                      ),
              ),
            ],
          ),
        );
      },
    );
  }

  Widget _desktopLayout(bool wide) {
    final guided = _guidedBar();
    return Column(
      children: [
        Expanded(
          flex: 3,
          child: Row(
            crossAxisAlignment: CrossAxisAlignment.stretch,
            children: [
              SizedBox(
                width: wide ? 320 : 264,
                child: _EditorToolPanel(
                  selectedTool: _selectedTool,
                  onSelectedTool: (picked) {
                    setState(() => _selectedTool = picked);
                    _syncPreviewScopes();
                    // The Levels panel states the master's real setting and whether
                    // each render is current, so both reads happen when the panel that
                    // shows them opens rather than on every frame.
                    //
                    // The compositions list also has to keep up with a folder other
                    // programs write to, so it is watched while this panel is open and
                    // not a moment before: a poll costs a stat per file, and a
                    // freshness claim nobody is looking at does not need to be true.
                    if (picked == 'Levels') {
                      _compositionWatch.start();
                      unawaited(_loadMasterSettings());
                      unawaited(_reloadCompositionsByHand());
                    } else {
                      _compositionWatch.stop();
                    }
                  },
                  // Null when there is no session, so the reset is absent
                  // rather than a button that cannot reset.
                  onResetMeterHolds:
                      widget.projectGateway != null &&
                          widget.projectSession != null
                      ? _resetMeterHolds
                      : null,
                  compositions: _compositionRows,
                  onReloadCompositions:
                      widget.projectGateway != null &&
                          widget.projectSession != null
                      ? _reloadCompositionsByHand
                      : null,
                  // Absent when the timeline cannot be reached: the callback is
                  // what finds the clip, and a row that opened nothing would be a
                  // worse answer than a row that says it cannot.
                  onOpenCompositionClip: _openCompositionClip,
                  onLoadCompositionDependencies: _loadCompositionDependencies,
                  onRenderComposition: _renderComposition,
                  onCompositionRenderStatus: _compositionRenderStatus,
                  onCancelCompositionRender: _cancelCompositionRender,
                  onCompositionRenderFinished: () =>
                      unawaited(_loadCompositions()),
                  onToggleCompositionWatch: _toggleCompositionWatch,
                  sequence: _openSequence,
                  sequenceLoading: _openSequenceLoading,
                  sequenceError: _openSequenceError,
                  onReloadSequence: _openSequence == null
                      ? null
                      : _reloadOpenSequence,
                  // Offered whenever the panel is showing a drill-in, not only
                  // when the read succeeded: a sequence removed in another
                  // window left the error state with no way back — the panel
                  // named the problem and the only exit it has was gone
                  // (measured on the served editor 2026-12-15, where the
                  // media library was reachable only after a project reload).
                  onCloseSequence:
                      _openSequence == null && _openSequenceError == null
                      ? null
                      : _closeSequenceContents,
                  onRemoveOpenSequence:
                      widget.onRemoveSequence == null || _openSequence == null
                      ? null
                      : _removeOpenSequence,
                  onAddSequenceTrack: _openSequence == null
                      ? null
                      : _addTrackInsideOpenSequence,
                  onRemoveSequenceClip: _openSequence == null
                      ? null
                      : _removeClipInsideOpenSequence,
                  onAskMoveSequenceClip: _openSequence == null
                      ? null
                      : _moveClipInsideOpenSequence,
                  onTrimSequenceClip: _openSequence == null
                      ? null
                      : _trimClipInsideOpenSequence,
                  onRenameOpenSequence: widget.onRenameSequence == null
                      ? null
                      : _renameOpenSequence,
                  onAskSequenceTitle:
                      widget.onAskTitleText == null || _openSequence == null
                      ? null
                      : _askForSequenceTitle,
                  onAskSequenceCaption:
                      widget.onAskTitleText == null || _openSequence == null
                      ? null
                      : _addCaptionInsideOpenSequence,
                  onAskSequenceMedia:
                      widget.onInsertSequenceMediaClip == null ||
                          _openSequence == null
                      ? null
                      : _askForSequenceMedia,
                  onEditSequenceOutput:
                      widget.onSetSequenceOutput == null ||
                          _openSequence == null
                      ? null
                      : (read) => _editOpenSequenceOutput(read),
                  masterGainMillidecibels: _masterGain,
                  masterCeilingMillidecibels: _masterCeiling,
                  loudnessCorrection: _loudnessCorrection,
                  onAskLoudnessCorrection: _canWrite
                      ? _askLoudnessCorrection
                      : null,
                  onApplyLoudnessCorrection: _canWrite
                      ? _applyLoudnessCorrection
                      : null,
                  onSetMaster: _canWrite ? _setMaster : null,
                  mediaSearchController: _mediaSearchController,
                  isProjectWorkspace: widget.isProjectWorkspace,
                  project: widget.project,
                  previewState: _previewState.value,
                  mediaPage: widget.mediaPage,
                  timelineTracks: widget.timelineTracks,
                  mediaPreviews: widget.mediaPreviews,
                  mediaPreviewUpdates: widget.mediaPreviewUpdates,
                  mediaLoading: widget.mediaLoading,
                  mediaLoadingMore: widget.mediaLoadingMore,
                  mediaLoadError: widget.mediaLoadError,
                  onAddMediaToTimeline:
                      widget.isProjectWorkspace && !widget.busy
                      ? widget.onAddMediaToTimeline
                      : null,
                  onEnsureTrack: widget.isProjectWorkspace && !widget.busy
                      ? widget.onEnsureTrack
                      : null,
                  onImportMedia: widget.busy ? null : widget.onImportMedia,
                  onImportMediaFolder: widget.busy
                      ? null
                      : widget.onImportMediaFolder,
                  onLoadMoreMedia: widget.onLoadMoreMedia,
                  onSearchMedia: widget.onSearchMedia,
                  onRefreshMedia: widget.onRefreshMedia,
                  onRetryMediaPreview: widget.onRetryMediaPreview,
                  onRemoveMedia: widget.busy ? null : widget.onRemoveMedia,
                  onRelinkMedia: widget.busy ? null : widget.onRelinkMedia,
                  onRelinkMissingMedia: widget.busy
                      ? null
                      : widget.onRelinkMissingMedia,
                  onGenerateCaptions: widget.busy
                      ? null
                      : widget.onGenerateCaptions,
                  onManageSpeechModel: widget.busy
                      ? null
                      : widget.onManageSpeechModel,
                  onRecordVoice: widget.busy ? null : widget.onRecordVoice,
                  onGenerateVoiceover: widget.busy
                      ? null
                      : widget.onGenerateVoiceover,
                  onGenerateMusic: widget.busy ? null : widget.onGenerateMusic,
                  onCleanUpAudio: widget.busy ? null : widget.onCleanUpAudio,
                  onAddTextTrack: widget.busy ? null : widget.onAddTextTrack,
                  onAddCaptionTrack: widget.busy
                      ? null
                      : widget.onAddCaptionTrack,
                  onAddAudioTrack: widget.busy ? null : widget.onAddAudioTrack,
                  onImportCaptions: widget.busy
                      ? null
                      : widget.onImportCaptions,
                  onExportCaptions: widget.busy
                      ? null
                      : widget.onExportCaptions,
                  onOpenMotion: widget.busy ? null : widget.onOpenMotion,
                  motionLibrary: _motionLibrary,
                  motionOutputDirectory: widget.motionOutputDirectory,
                  motionInsertLog: widget.motionInsertLog,
                  onInsertMotionClip: widget.onInsertMotionClip,
                  pickMotionImage: widget.pickMotionImage,
                  pickMotionScene: widget.pickMotionScene,
                  threeDService: widget.threeDService,
                  projectPath: widget.projectPath,
                  onImportCompanionOutput: widget.onImportCompanionOutput,
                  pickModelFile: widget.pickModelFile,
                  onPreviewScene3d: widget.onPreviewScene3d,
                  onAddScene3dClip: widget.onAddScene3dClip,
                  onUpdateScene3d: widget.onUpdateScene3d,
                  onNotice: (message) => OrSnackBar.show(context, message),
                ),
              ),
              const VerticalDivider(width: 1),
              Expanded(
                child: EditorViewerPanel(
                  key: _viewerKey,
                  compact: false,
                  gateway: widget.projectGateway,
                  session: widget.projectSession,
                  project: widget.project,
                  previewSeekPosition: widget.previewSeekPosition,
                  onPreviewSeekConsumed: widget.onPreviewSeekConsumed,
                  onStateChanged: _onPreviewStateChanged,
                  onPlayheadChanged: (position) {
                    _playheadNotifier.value = position;
                  },
                  onProjectChanged: widget.onProjectChanged,
                  selectedVisualSettings: _selectedVisualSettings,
                  onCommitTransform: _commitSelectedTransform,
                  onTransformInteractionChanged: (editing) =>
                      _viewerTransformEditing.value = editing,
                  selectedTextClip: _selectedTextClip,
                  onEditText: _editSelectedTextClip,
                  showGuides: _showGuides,
                  onShowGuidesChanged: (value) => unawaited(
                    _saveEditorSettings(
                      (current) => current.copyWith(showGuides: value),
                    ),
                  ),
                  maskEditing: _maskEditing,
                  pinEditing: _pinEditing,
                  onPinEditingChanged: (value) =>
                      setState(() => _pinEditing = value),
                  onMaskEditingChanged: (value) =>
                      setState(() => _maskEditing = value),
                  hasTimelineContent: widget.timelineClipPages.values.any(
                    (page) => page.totalCount > 0,
                  ),
                ),
              ),
              const VerticalDivider(width: 1),
              SizedBox(
                width: wide ? 320 : 280,
                child: Column(
                  crossAxisAlignment: CrossAxisAlignment.stretch,
                  children: [
                    if (widget.assistant != null) ...[
                      _RightPanelTabs(
                        selected: _rightPanelTab,
                        showInspector:
                            _showInspectorPreference ||
                            _inspectorRevealed ||
                            !_assistantReady,
                        assistantBusy: widget.assistant!.busy,
                        onSelected: (tab) {
                          setState(() => _rightPanelTab = tab);
                          _syncAssistantContext();
                        },
                      ),
                      const Divider(height: 1),
                    ],
                    Expanded(
                      child:
                          _rightPanelTab == _RightPanelTab.assistant &&
                              widget.assistant != null
                          ? AssistantPanel(
                              controller: widget.assistant!,
                              compact: !wide,
                            )
                          : EditorInspectorPanel(
                              showHeader: widget.assistant == null,
                              pickLutTable: widget.pickLutTable,
                              isProjectWorkspace: widget.isProjectWorkspace,
                              project: widget.project,
                              gateway: widget.projectGateway,
                              session: widget.projectSession,
                              trackId: _selectedTrackId,
                              clipId: _selectedClipId,
                              clip: _selectedInspectorClip,
                              isVisualTrack:
                                  _selectedTrackKind ==
                                      ProjectTimelineTrackKind.video ||
                                  _selectedTrackKind ==
                                      ProjectTimelineTrackKind.text ||
                                  _selectedTrackKind ==
                                      ProjectTimelineTrackKind.caption,
                              isAudioTrack:
                                  _selectedTrackKind ==
                                  ProjectTimelineTrackKind.audio,
                              trackLocked:
                                  _selectedInspectorTrack?.state.locked ?? true,
                              busy: widget.busy,
                              sequenceFrameRate:
                                  _previewState.value?.sequenceFrameRate,
                              contentEnd: _previewState.value?.contentEnd,
                              onSetSequenceFrameRate:
                                  widget.onSetSequenceFrameRate,
                              sequenceShutterBasisPoints:
                                  _sequenceShutterBasisPoints,
                              onSetSequenceShutter: _canWrite
                                  ? _setSequenceShutter
                                  : null,
                              aiGeneration: _aiGeneration,
                              onSetAiGeneration: _canWrite
                                  ? _setAiGeneration
                                  : null,
                              trackCount:
                                  widget.timelineTracks?.items.length ?? 0,
                              clipCount: widget.timelineClipPages.values
                                  .fold<int>(
                                    0,
                                    (total, page) => total + page.totalCount,
                                  ),
                              onUpdate:
                                  widget.onUpdateTimelineClipVisualSettings,
                              onDetectBeats: widget.onDetectMediaBeats,
                              onUpdateAudio:
                                  widget.onUpdateTimelineClipAudioSettings,
                              onUpdatePlaybackRate:
                                  widget.onUpdateTimelineClipPlaybackRate,
                              onSetReversed: widget.onSetTimelineClipReversed,
                              onSetFrozen: widget.onSetTimelineClipFrozen,
                              playhead: _previewState.value?.position,
                            ),
                    ),
                  ],
                ),
              ),
            ],
          ),
        ),
        const _ResizeDivider(horizontal: true),
        Expanded(
          flex: 2,
          child: EditorTimelinePanel(
            guidance: guided,
            onMotionAssetDropped: _insertMotionAsset,
            key: _timelineKey,
            compact: false,
            gateway: widget.projectGateway,
            session: widget.projectSession,
            previewState: _previewState,
            playheadListenable: _playheadNotifier,
            followPlayheadSuppressed: _viewerTransformEditing,
            onScrubTo: widget.projectSession == null ? null : scrubPreviewTo,
            isProjectWorkspace: widget.isProjectWorkspace,
            onCopyClip: widget.onCopyClip,
            onPasteClip: widget.onPasteClip,
            project: widget.project,
            editTarget: _timelineEditTarget,
            tracks: _timelineData.tracks,
            clipPages: _timelineData.pages,
            markerPage: _timelineData.markers,
            loadingMoreTracks: widget.timelineLoadingMoreTracks,
            loadingMoreMarkers: widget.timelineLoadingMoreMarkers,
            loading: widget.timelineLoading,
            error: widget.timelineLoadError,
            busy: widget.busy,
            onImportMedia: widget.busy ? null : widget.onImportMedia,
            // A track is added to the timeline the panel is DRAWING. Inside a sequence that
            // is the sequence, so the four controls reach the scoped verb instead of the
            // root one — and `add_sequence_track` mints the id in the engine, so nothing here
            // has to know how a track is named.
            onAddVideoTrack: _openSequence == null
                ? widget.onAddVideoTrack
                : () => _addTrackInsideOpenSequence(
                    ProjectTimelineTrackKind.video,
                  ),
            onAddAudioTrack: _openSequence == null
                ? widget.onAddAudioTrack
                : () => _addTrackInsideOpenSequence(
                    ProjectTimelineTrackKind.audio,
                  ),
            onAddTextTrack: _openSequence == null
                ? widget.onAddTextTrack
                : () => _addTrackInsideOpenSequence(
                    ProjectTimelineTrackKind.text,
                  ),
            onAddCaptionTrack: _openSequence == null
                ? widget.onAddCaptionTrack
                : () => _addTrackInsideOpenSequence(
                    ProjectTimelineTrackKind.caption,
                  ),
            onRemoveTrack: _openSequence == null
                ? widget.onRemoveTimelineTrack
                : (expected, track) => _removeTrackInsideOpenSequence(track),
            onSetTrackState: _openSequence == null
                ? widget.onSetTimelineTrackState
                : (expected, track, state) =>
                      _setTrackStateInsideOpenSequence(track, state),
            onCreateBus: widget.onCreateTimelineBus,
            onSetBusRoom: widget.onSetTimelineBusRoom,
            onSetBusLevel: widget.onSetTimelineBusLevel,
            onSetBusState: widget.onSetTimelineBusState,
            onMoveTrack: _openSequence == null
                ? widget.onMoveTimelineTrack
                : (expected, track, toIndex) =>
                      _moveTrackInsideOpenSequence(track, toIndex),
            onLoadMore: widget.onLoadMoreTimelineClips,
            onLoadMoreMarkers: widget.onLoadMoreTimelineMarkers,
            onRefresh: widget.onRefreshTimeline,
            onMoveClip: _openSequence == null
                ? widget.onMoveTimelineClip
                : (expected, clip, trackId, start) =>
                      _moveClipInsideOpenSequence(
                        ProjectSequenceClipTarget(
                          clipId: clip.clipId,
                          trackId: trackId,
                          timelineStart: clip.timelineStart,
                          timelineDuration: clip.timelineDuration,
                        ),
                      ),
            onMoveClips:
                _openSequence == null || widget.onMoveSequenceClips == null
                ? widget.onMoveTimelineClips
                : (expected, trackId, clipIds, delta) =>
                      _editClipsInsideOpenSequence(
                        (id) => widget.onMoveSequenceClips!(
                          id,
                          trackId,
                          clipIds,
                          delta,
                        ),
                      ),
            onDuplicateClip: widget.onDuplicateTimelineClip,
            onResolveSnap: widget.onResolveTimelineSnap,
            // While a drill-in is open the panel is drawing the SEQUENCE's clips, so a
            // deletion must be the sequence's. The target above already made the panel show
            // sequence data; leaving the callback pointing at the root verbs would delete a
            // root clip that happens to share the id — the accident the scope exists for.
            onDeleteClip: _openSequence == null
                ? widget.onDeleteTimelineClip
                : (expected, clip) => _removeClipInsideOpenSequence(clip),
            onTrimClip: _openSequence == null
                ? widget.onTrimTimelineClip
                : (expected, clip, edge, time, ripple) =>
                      _trimClipInsideOpenSequence(
                        ProjectSequenceClipTarget(
                          clipId: clip.clipId,
                          trackId: _trackOfClip(clip.clipId) ?? '',
                          timelineStart: clip.timelineStart,
                          timelineDuration: clip.timelineDuration,
                        ),
                        edge.name,
                      ),
            onResizeClip: _openSequence == null
                ? widget.onResizeTimelineClip
                : null,
            onSplitClip: _openSequence == null
                ? widget.onSplitTimelineClip
                : (expected, clip, at) => _splitClipInsideOpenSequence(clip),
            bladeMode: _bladeMode,
            onToggleBladeMode: () => setBladeMode(!_bladeMode),
            onSlipClip:
                _openSequence == null || widget.onSlipSequenceClip == null
                ? widget.onSlipTimelineClip
                : (expected, clip, delta) => _editClipsInsideOpenSequence(
                    (id) => widget.onSlipSequenceClip!(id, clip.clipId, delta),
                  ),
            onRollClip:
                _openSequence == null || widget.onRollSequenceClip == null
                ? widget.onRollTimelineClip
                : (expected, clip, delta) => _editClipsInsideOpenSequence(
                    (id) => widget.onRollSequenceClip!(id, clip.clipId, delta),
                  ),
            onSlideClip:
                _openSequence == null || widget.onSlideSequenceClip == null
                ? widget.onSlideTimelineClip
                : (expected, clip, delta) => _editClipsInsideOpenSequence(
                    (id) => widget.onSlideSequenceClip!(id, clip.clipId, delta),
                  ),
            onRippleDeleteClip: _openSequence == null
                ? widget.onRippleDeleteTimelineClip
                : (expected, clip) => _rippleDeleteClipInsideOpenSequence(clip),
            onSetClipReversed: widget.onSetTimelineClipReversed,
            onSetClipFrozen: widget.onSetTimelineClipFrozen,
            onUpdatePlaybackRate: widget.onUpdateTimelineClipPlaybackRate,
            onAdjustClipVolume: widget.onAdjustClipVolume,
            onUpdateTextClip:
                _openSequence == null || widget.onUpdateSequenceTextClip == null
                ? widget.onUpdateTimelineTextClip
                : (expected, track, clip, duration, content) =>
                      _editClipsInsideOpenSequence(
                        (id) => widget.onUpdateSequenceTextClip!(
                          id,
                          clip.clipId,
                          duration,
                          content,
                        ),
                      ),
            // Inside a drill-in these three act on the SEQUENCE's marker. They used to reach
            // the root verbs, and the ruler draws the shot's markers: the delete either found
            // nothing or found an unrelated root marker, and the row on screen stayed.
            onMoveMarker: _openSequence == null
                ? widget.onMoveTimelineMarker
                : (project, marker, time) =>
                      _editSequenceMarker(project, marker, timelineTime: time),
            onRenameMarker: _openSequence == null
                ? widget.onRenameTimelineMarker
                : (project, marker, label) =>
                      _editSequenceMarker(project, marker, label: label),
            onDeleteMarker: _openSequence == null
                ? widget.onDeleteTimelineMarker
                : (project, marker) => _editSequenceMarker(project, marker),
            snapEnabled: _snapEnabled,
            onSnapChanged: widget.isProjectWorkspace
                ? (value) => setState(() => _snapEnabled = value)
                : null,
            onImportCaptions: widget.onImportCaptions,
            onExportCaptions: widget.onExportCaptions,
            onAddTitle: _openSequence == null
                ? () => _showAddTimelineTextClip(
                    ProjectTimelineClipContentKind.text,
                  )
                : () => unawaited(_addTitleInsideOpenSequence()),
            onAddCaption: _openSequence == null
                ? () => _showAddTimelineTextClip(
                    ProjectTimelineClipContentKind.caption,
                  )
                : () => unawaited(_addCaptionInsideOpenSequenceTrack()),
            onShowSequenceContents: widget.onReadSequenceTimeline == null
                ? null
                : _showSequenceContents,
            onInsertSequenceClip:
                widget.onInsertTimelineCompoundClip != null &&
                    widget.onListProjectSequences != null
                ? _showAddTimelineSequenceClip
                : null,
            onRequestMarker: widget.isProjectWorkspace
                ? _showAddTimelineMarker
                : null,
            onTimelineEditError: _showTimelineEditError,
            mediaItems: widget.mediaPage?.items ?? const [],
            mediaPreviews: widget.mediaPreviews,
            onAddMediaToTimeline: widget.onAddMediaToTimeline,
            onClipSelectionChanged: _onTimelineClipSelectionChanged,
            onViewChanged: widget.onTimelineViewChanged,
          ),
        ),
      ],
    );
  }

  /// Forwards the `A` shortcut to the timeline's stagger action.
  void staggerSelectedClips() {
    _timelineKey.currentState?.openStaggerSelection();
  }

  Widget _compactLayout() {
    final guided = _guidedBar();
    // The split is 4:2 because a viewer needs twice the room of a timeline —
    // on a window that has both. When the window has NEITHER, the ratio is what
    // takes the timeline away: measured 2026-12-07 at 320x440 with a 200 % text
    // setting, the two bars above the workspace and the tool dock below it left
    // 197 px, so the timeline was given 18 px, its empty state rendered three
    // buttons below its own clip, and tapping one was answered `not_hittable …
    // covered by RenderDecoratedBox` — a phone with large text could not import
    // a file or add a track at all. Below 360 px AND above a 130 % text setting
    // the timeline takes two thirds instead, because the work is in the
    // timeline: the viewer at 65 px still shows the frame (it drops its own
    // transport below 90), while a timeline under ~130 px cannot show even its
    // first step. Both conditions, because a short window at a normal text
    // setting still fits the old split and a tall one at 200 % text has room
    // for both panels.
    return LayoutBuilder(
      builder: (context, constraints) {
        final short =
            constraints.maxHeight < 420 &&
            MediaQuery.textScalerOf(context).scale(1) > 1.3;
        // Phone-width screens get the tall-portrait split. Orientation is a
        // width breakpoint, never `width > height`: the virtual keyboard only
        // changes height and must not flip the layout tree while typing.
        final phoneWidth = constraints.maxWidth < 480;
        final tallPortrait = phoneWidth && constraints.maxHeight >= 600;
        final viewerFlex = short ? 1 : (tallPortrait ? 5 : 4);
        final timelineFlex = short ? 2 : (tallPortrait ? 6 : 2);
        // A vertical left tool rail mirrors the desktop window and keeps every
        // tool visible at a touch-size width, instead of a bottom strip that
        // hid tools off to the right. Viewer + timeline stack in the rest of
        // the width.
        return Row(
          crossAxisAlignment: CrossAxisAlignment.stretch,
          children: [
            _MobileToolDock(
              selected: _selectedTool,
              hasClipSelection: _selectedClipId != null,
              isProjectWorkspace: widget.isProjectWorkspace,
              assistantAvailable: widget.assistant != null,
              onSelected: _showMobileToolSheet,
            ),
            const VerticalDivider(width: 1),
            Expanded(
              child: Column(
                children: [
                  Expanded(
                    flex: viewerFlex,
                    child: EditorViewerPanel(
                      key: _viewerKey,
                      compact: true,
                      gateway: widget.projectGateway,
                      session: widget.projectSession,
                      project: widget.project,
                      previewSeekPosition: widget.previewSeekPosition,
                      onPreviewSeekConsumed: widget.onPreviewSeekConsumed,
                      onStateChanged: _onPreviewStateChanged,
                      onPlayheadChanged: (position) {
                        _playheadNotifier.value = position;
                      },
                      onProjectChanged: widget.onProjectChanged,
                      selectedTextClip: _selectedTextClip,
                      onEditText: _editSelectedTextClip,
                      // The same three answers the desktop viewer gets. Without them a
                      // phone-sized window drew NO transform box for a selected clip (the
                      // overlay is built only when `selectedVisualSettings` and
                      // `onCommitTransform` are both present), so a clip could be selected
                      // and moved on the timeline but never moved in the picture; and with
                      // `hasTimelineContent` false the placeholder said "Drag a clip to the
                      // timeline to preview it" beside a timeline that already held clips.
                      selectedVisualSettings: _selectedVisualSettings,
                      onCommitTransform: _commitSelectedTransform,
                      onTransformInteractionChanged: (editing) =>
                          _viewerTransformEditing.value = editing,
                      hasTimelineContent: widget.timelineClipPages.values.any(
                        (page) => page.totalCount > 0,
                      ),
                      showGuides: _showGuides,
                      onShowGuidesChanged: (value) => unawaited(
                        _saveEditorSettings(
                          (current) => current.copyWith(showGuides: value),
                        ),
                      ),
                      maskEditing: _maskEditing,
                      pinEditing: _pinEditing,
                      onPinEditingChanged: (value) =>
                          setState(() => _pinEditing = value),
                      onMaskEditingChanged: (value) =>
                          setState(() => _maskEditing = value),
                    ),
                  ),
                  Expanded(
                    flex: timelineFlex,
                    child: EditorTimelinePanel(
                      // On a tall portrait screen the top bar already carries Export;
                      // dropping the guided promo from the horizontally scrolling
                      // toolbar keeps cut/zoom/fit/snap/+ from being cut off at the
                      // right edge.
                      guidance: tallPortrait ? null : guided,
                      onMotionAssetDropped: _insertMotionAsset,
                      key: _timelineKey,
                      compact: true,
                      // The blade tool, the sequence-clip picker and "add marker" are the
                      // same controls on both layouts, and the mount below has to hand the
                      // panel the same four answers the desktop mount does: without them the
                      // blade button is DRAWN disabled (its `onPressed` is null) and the +
                      // menu silently lost two rows — a phone-sized window could not arm the
                      // blade, place a shot or drop a marker at all.
                      bladeMode: _bladeMode,
                      onToggleBladeMode: () => setBladeMode(!_bladeMode),
                      onInsertSequenceClip:
                          widget.onInsertTimelineCompoundClip != null &&
                              widget.onListProjectSequences != null
                          ? _showAddTimelineSequenceClip
                          : null,
                      onRequestMarker: widget.isProjectWorkspace
                          ? _showAddTimelineMarker
                          : null,
                      gateway: widget.projectGateway,
                      session: widget.projectSession,
                      previewState: _previewState,
                      playheadListenable: _playheadNotifier,
                      followPlayheadSuppressed: _viewerTransformEditing,
                      onScrubTo: widget.projectSession == null
                          ? null
                          : scrubPreviewTo,
                      isProjectWorkspace: widget.isProjectWorkspace,
                      onCopyClip: widget.onCopyClip,
                      onPasteClip: widget.onPasteClip,
                      project: widget.project,
                      editTarget: _timelineEditTarget,
                      tracks: _timelineData.tracks,
                      clipPages: _timelineData.pages,
                      markerPage: _timelineData.markers,
                      loadingMoreTracks: widget.timelineLoadingMoreTracks,
                      loadingMoreMarkers: widget.timelineLoadingMoreMarkers,
                      loading: widget.timelineLoading,
                      error: widget.timelineLoadError,
                      busy: widget.busy,
                      onImportMedia: widget.busy ? null : widget.onImportMedia,
                      // A track is added to the timeline the panel is DRAWING. Inside a sequence that
                      // is the sequence, so the four controls reach the scoped verb instead of the
                      // root one — and `add_sequence_track` mints the id in the engine, so nothing here
                      // has to know how a track is named.
                      onAddVideoTrack: _openSequence == null
                          ? widget.onAddVideoTrack
                          : () => _addTrackInsideOpenSequence(
                              ProjectTimelineTrackKind.video,
                            ),
                      onAddAudioTrack: _openSequence == null
                          ? widget.onAddAudioTrack
                          : () => _addTrackInsideOpenSequence(
                              ProjectTimelineTrackKind.audio,
                            ),
                      onAddTextTrack: _openSequence == null
                          ? widget.onAddTextTrack
                          : () => _addTrackInsideOpenSequence(
                              ProjectTimelineTrackKind.text,
                            ),
                      onAddCaptionTrack: _openSequence == null
                          ? widget.onAddCaptionTrack
                          : () => _addTrackInsideOpenSequence(
                              ProjectTimelineTrackKind.caption,
                            ),
                      onRemoveTrack: _openSequence == null
                          ? widget.onRemoveTimelineTrack
                          : (expected, track) =>
                                _removeTrackInsideOpenSequence(track),
                      onSetTrackState: _openSequence == null
                          ? widget.onSetTimelineTrackState
                          : (expected, track, state) =>
                                _setTrackStateInsideOpenSequence(track, state),
                      onCreateBus: widget.onCreateTimelineBus,
                      onSetBusRoom: widget.onSetTimelineBusRoom,
                      onSetBusLevel: widget.onSetTimelineBusLevel,
                      onSetBusState: widget.onSetTimelineBusState,
                      onMoveTrack: _openSequence == null
                          ? widget.onMoveTimelineTrack
                          : (expected, track, toIndex) =>
                                _moveTrackInsideOpenSequence(track, toIndex),
                      onLoadMore: widget.onLoadMoreTimelineClips,
                      onLoadMoreMarkers: widget.onLoadMoreTimelineMarkers,
                      onRefresh: widget.onRefreshTimeline,
                      onMoveClip: _openSequence == null
                          ? widget.onMoveTimelineClip
                          : (expected, clip, trackId, start) =>
                                _moveClipInsideOpenSequence(
                                  ProjectSequenceClipTarget(
                                    clipId: clip.clipId,
                                    trackId: trackId,
                                    timelineStart: clip.timelineStart,
                                    timelineDuration: clip.timelineDuration,
                                  ),
                                ),
                      onMoveClips:
                          _openSequence == null ||
                              widget.onMoveSequenceClips == null
                          ? widget.onMoveTimelineClips
                          : (expected, trackId, clipIds, delta) =>
                                _editClipsInsideOpenSequence(
                                  (id) => widget.onMoveSequenceClips!(
                                    id,
                                    trackId,
                                    clipIds,
                                    delta,
                                  ),
                                ),
                      onDuplicateClip: widget.onDuplicateTimelineClip,
                      onResolveSnap: widget.onResolveTimelineSnap,
                      // While a drill-in is open the panel is drawing the SEQUENCE's clips, so a
                      // deletion must be the sequence's. The target above already made the panel show
                      // sequence data; leaving the callback pointing at the root verbs would delete a
                      // root clip that happens to share the id — the accident the scope exists for.
                      onDeleteClip: _openSequence == null
                          ? widget.onDeleteTimelineClip
                          : (expected, clip) =>
                                _removeClipInsideOpenSequence(clip),
                      onTrimClip: _openSequence == null
                          ? widget.onTrimTimelineClip
                          : (expected, clip, edge, time, ripple) =>
                                _trimClipInsideOpenSequence(
                                  ProjectSequenceClipTarget(
                                    clipId: clip.clipId,
                                    trackId: _trackOfClip(clip.clipId) ?? '',
                                    timelineStart: clip.timelineStart,
                                    timelineDuration: clip.timelineDuration,
                                  ),
                                  edge.name,
                                ),
                      onResizeClip: _openSequence == null
                          ? widget.onResizeTimelineClip
                          : null,
                      onSplitClip: _openSequence == null
                          ? widget.onSplitTimelineClip
                          : (expected, clip, at) =>
                                _splitClipInsideOpenSequence(clip),
                      onSlipClip:
                          _openSequence == null ||
                              widget.onSlipSequenceClip == null
                          ? widget.onSlipTimelineClip
                          : (expected, clip, delta) =>
                                _editClipsInsideOpenSequence(
                                  (id) => widget.onSlipSequenceClip!(
                                    id,
                                    clip.clipId,
                                    delta,
                                  ),
                                ),
                      onRollClip:
                          _openSequence == null ||
                              widget.onRollSequenceClip == null
                          ? widget.onRollTimelineClip
                          : (expected, clip, delta) =>
                                _editClipsInsideOpenSequence(
                                  (id) => widget.onRollSequenceClip!(
                                    id,
                                    clip.clipId,
                                    delta,
                                  ),
                                ),
                      onSlideClip:
                          _openSequence == null ||
                              widget.onSlideSequenceClip == null
                          ? widget.onSlideTimelineClip
                          : (expected, clip, delta) =>
                                _editClipsInsideOpenSequence(
                                  (id) => widget.onSlideSequenceClip!(
                                    id,
                                    clip.clipId,
                                    delta,
                                  ),
                                ),
                      onRippleDeleteClip: _openSequence == null
                          ? widget.onRippleDeleteTimelineClip
                          : (expected, clip) =>
                                _rippleDeleteClipInsideOpenSequence(clip),
                      onSetClipReversed: widget.onSetTimelineClipReversed,
                      onSetClipFrozen: widget.onSetTimelineClipFrozen,
                      onUpdatePlaybackRate:
                          widget.onUpdateTimelineClipPlaybackRate,
                      onAdjustClipVolume: widget.onAdjustClipVolume,
                      onUpdateTextClip:
                          _openSequence == null ||
                              widget.onUpdateSequenceTextClip == null
                          ? widget.onUpdateTimelineTextClip
                          : (expected, track, clip, duration, content) =>
                                _editClipsInsideOpenSequence(
                                  (id) => widget.onUpdateSequenceTextClip!(
                                    id,
                                    clip.clipId,
                                    duration,
                                    content,
                                  ),
                                ),
                      // Inside a drill-in these three act on the SEQUENCE's marker. They used to reach
                      // the root verbs, and the ruler draws the shot's markers: the delete either found
                      // nothing or found an unrelated root marker, and the row on screen stayed.
                      onMoveMarker: _openSequence == null
                          ? widget.onMoveTimelineMarker
                          : (project, marker, time) => _editSequenceMarker(
                              project,
                              marker,
                              timelineTime: time,
                            ),
                      onRenameMarker: _openSequence == null
                          ? widget.onRenameTimelineMarker
                          : (project, marker, label) => _editSequenceMarker(
                              project,
                              marker,
                              label: label,
                            ),
                      onDeleteMarker: _openSequence == null
                          ? widget.onDeleteTimelineMarker
                          : (project, marker) =>
                                _editSequenceMarker(project, marker),
                      snapEnabled: _snapEnabled,
                      onSnapChanged: widget.isProjectWorkspace
                          ? (value) => setState(() => _snapEnabled = value)
                          : null,
                      onImportCaptions: widget.onImportCaptions,
                      onExportCaptions: widget.onExportCaptions,
                      onAddTitle: _openSequence == null
                          ? () => _showAddTimelineTextClip(
                              ProjectTimelineClipContentKind.text,
                            )
                          : () => unawaited(_addTitleInsideOpenSequence()),
                      onAddCaption: _openSequence == null
                          ? () => _showAddTimelineTextClip(
                              ProjectTimelineClipContentKind.caption,
                            )
                          : () =>
                                unawaited(_addCaptionInsideOpenSequenceTrack()),
                      onShowSequenceContents:
                          widget.onReadSequenceTimeline == null
                          ? null
                          : _showSequenceContents,
                      onTimelineEditError: _showTimelineEditError,
                      mediaItems: widget.mediaPage?.items ?? const [],
                      mediaPreviews: widget.mediaPreviews,
                      onAddMediaToTimeline: widget.onAddMediaToTimeline,
                      onClipSelectionChanged: _onTimelineClipSelectionChanged,
                      onViewChanged: widget.onTimelineViewChanged,
                    ),
                  ),
                ],
              ),
            ),
          ],
        );
      },
    );
  }

  Future<void> _showMobileToolSheet(String tool) async {
    setState(() => _selectedTool = tool);
    _syncPreviewScopes();
    // The desktop rail states the master's real setting and keeps the render
    // list current while its Levels panel is open; the sheet has to do the same
    // reads to say anything true, and to stop watching when it closes — a poll
    // nobody is looking at is a stat per file for nothing.
    if (tool == 'Levels') {
      _compositionWatch.start();
      unawaited(_loadMasterSettings());
      unawaited(_reloadCompositionsByHand());
    }
    await showModalBottomSheet<void>(
      context: context,
      useSafeArea: true,
      isScrollControlled: true,
      enableDrag: false,
      backgroundColor: Colors.transparent,
      // One inset source for every tool sheet (Inspector, Assistant, Media…):
      // `effectiveKeyboardBottomInset` takes the larger of Flutter's
      // viewInsets and the page's visualViewport delta, never their sum. The
      // sheet subtracts it once from its height and pads once above the
      // keyboard, so a browser that honours `resizes-content` reports zero and
      // one that ignores it still lifts the sheet above the keyboard.
      builder: (sheetContext) => ValueListenableBuilder<double>(
        valueListenable: webKeyboardOverlayInset,
        builder: (context, webOverlayInset, _) {
          final media = MediaQuery.of(context);
          final bottomInset = effectiveKeyboardBottomInset(
            viewInsetsBottom: media.viewInsets.bottom,
            webOverlayInset: webOverlayInset,
          );
          final height =
              (media.size.height - bottomInset).clamp(0.0, double.infinity) *
              0.82;
          return Padding(
            padding: EdgeInsets.only(bottom: bottomInset),
            child: AnimatedBuilder(
              animation: _mobileSheetRevision,
              builder: (context, child) {
                void onClose() => Navigator.of(sheetContext).pop();

                final selectedTrack = _selectedInspectorTrack;
                // The drill-in REPLACES the inspector sheet while it is open: a person who
                // asked what a sequence holds is reading one thing, and showing it beside an
                // inspector for a clip on the root timeline would be two answers to two
                // different questions.
                if (tool == 'Inspector' && _openSequence != null) {
                  return SizedBox(
                    height: height,
                    child: SequenceContentsPanel(
                      sequence: _openSequence,
                      loading: _openSequenceLoading,
                      error: _openSequenceError,
                      onRefresh: _reloadOpenSequence,
                      onClose: _closeSequenceContents,
                      onAddTrack: _addTrackInsideOpenSequence,
                      onRemoveClip: _removeClipInsideOpenSequence,
                      onRename:
                          widget.onRenameSequence == null ||
                              _openSequence == null
                          ? null
                          : () => _renameOpenSequence(_openSequence!),
                      onEditOutput:
                          widget.onSetSequenceOutput == null ||
                              _openSequence == null
                          ? null
                          : () => _editOpenSequenceOutput(_openSequence!),
                      // The same three answers the desktop rail's drill-in gets. The
                      // panel draws each control only when its callback arrived
                      // (`sequence-contents-remove` under `if (onRemove != null)`, and
                      // `_titleOffer`/`_captionOffer` return null without theirs), so
                      // omitting them here meant a phone-sized window could not remove
                      // a sequence, add a title to it or add a caption to it — while
                      // the rail beside it drew all three. Measured at 800x900 on the
                      // Inspector sheet's drill-in: the header held four buttons and
                      // neither offer appeared over an empty sequence.
                      onRemove:
                          widget.onRemoveSequence == null ||
                              _openSequence == null
                          ? null
                          : _removeOpenSequence,
                      onAskTitle:
                          widget.onAskTitleText == null || _openSequence == null
                          ? null
                          : _askForSequenceTitle,
                      onAskCaption:
                          widget.onAskTitleText == null || _openSequence == null
                          ? null
                          : _addCaptionInsideOpenSequence,
                      onAskMedia:
                          widget.onInsertSequenceMediaClip == null ||
                              _openSequence == null
                          ? null
                          : _askForSequenceMedia,
                      onAskMove: _moveClipInsideOpenSequence,
                      onTrimClip: _trimClipInsideOpenSequence,
                    ),
                  );
                }
                if (tool == 'Inspector') {
                  return SizedBox(
                    height: height,
                    child: EditorInspectorPanel(
                      pickLutTable: widget.pickLutTable,
                      isProjectWorkspace: widget.isProjectWorkspace,
                      project: widget.project,
                      gateway: widget.projectGateway,
                      session: widget.projectSession,
                      trackId: _selectedTrackId,
                      clipId: _selectedClipId,
                      clip: _selectedInspectorClip,
                      isVisualTrack:
                          _selectedTrackKind ==
                              ProjectTimelineTrackKind.video ||
                          _selectedTrackKind == ProjectTimelineTrackKind.text ||
                          _selectedTrackKind ==
                              ProjectTimelineTrackKind.caption,
                      isAudioTrack:
                          _selectedTrackKind == ProjectTimelineTrackKind.audio,
                      trackLocked: selectedTrack?.state.locked ?? true,
                      busy: widget.busy,
                      sequenceFrameRate: _previewState.value?.sequenceFrameRate,
                      contentEnd: _previewState.value?.contentEnd,
                      // The same four answers the desktop rail's inspector gets. A row
                      // whose callback is null is not drawn at all
                      // (`_reverseRow`/`_freezeRow` return `SizedBox.shrink()`, and the
                      // shutter becomes a fact row), so omitting them here meant a
                      // phone-sized window could not reverse or freeze a clip, and could
                      // not change the sequence's frame rate or shutter, from the one
                      // inspector it had.
                      onSetSequenceFrameRate: widget.onSetSequenceFrameRate,
                      sequenceShutterBasisPoints: _sequenceShutterBasisPoints,
                      onSetSequenceShutter: _canWrite
                          ? _setSequenceShutter
                          : null,
                      aiGeneration: _aiGeneration,
                      onSetAiGeneration: _canWrite ? _setAiGeneration : null,
                      onSetReversed: widget.onSetTimelineClipReversed,
                      onSetFrozen: widget.onSetTimelineClipFrozen,
                      playhead: _previewState.value?.position,
                      trackCount: widget.timelineTracks?.items.length ?? 0,
                      clipCount: widget.timelineClipPages.values.fold<int>(
                        0,
                        (total, page) => total + page.totalCount,
                      ),
                      onUpdate: widget.onUpdateTimelineClipVisualSettings,
                      onDetectBeats: widget.onDetectMediaBeats,
                      onUpdateAudio: widget.onUpdateTimelineClipAudioSettings,
                      onUpdatePlaybackRate:
                          widget.onUpdateTimelineClipPlaybackRate,
                      onClose: onClose,
                    ),
                  );
                }
                if (tool == 'Assistant' && widget.assistant != null) {
                  return SizedBox(
                    height: height,
                    child: AssistantPanel(
                      controller: widget.assistant!,
                      compact: true,
                    ),
                  );
                }
                // Levels and Scopes belong to this list for the same reason Media
                // does: the three of them read state the screen already holds, and
                // without a branch here a phone-sized window answered the dock's
                // Levels and Scopes buttons with "Unavailable in this Developer
                // Preview" while the desktop rail drew both panels.
                if ((tool == 'Media' ||
                        tool == 'Text' ||
                        tool == 'Audio' ||
                        tool == 'Motion' ||
                        tool == '3D' ||
                        tool == 'Levels' ||
                        tool == 'Scopes') &&
                    widget.isProjectWorkspace) {
                  return SizedBox(
                    height: height,
                    child: _EditorToolPanel(
                      compact: true,
                      motionLibrary: _motionLibrary,
                      compositions: _compositionRows,
                      onReloadCompositions:
                          widget.projectGateway != null &&
                              widget.projectSession != null
                          ? _reloadCompositionsByHand
                          : null,
                      onOpenCompositionClip: _openCompositionClip,
                      onLoadCompositionDependencies:
                          _loadCompositionDependencies,
                      onRenderComposition: _renderComposition,
                      onCompositionRenderStatus: _compositionRenderStatus,
                      onCancelCompositionRender: _cancelCompositionRender,
                      onCompositionRenderFinished: () =>
                          unawaited(_loadCompositions()),
                      onToggleCompositionWatch: _toggleCompositionWatch,
                      motionOutputDirectory: widget.motionOutputDirectory,
                      motionInsertLog: widget.motionInsertLog,
                      onInsertMotionClip: widget.onInsertMotionClip,
                      pickMotionImage: widget.pickMotionImage,
                      pickMotionScene: widget.pickMotionScene,
                      threeDService: widget.threeDService,
                      projectPath: widget.projectPath,
                      onImportCompanionOutput: widget.onImportCompanionOutput,
                      pickModelFile: widget.pickModelFile,
                      onPreviewScene3d: widget.onPreviewScene3d,
                      onAddScene3dClip: widget.onAddScene3dClip,
                      onUpdateScene3d: widget.onUpdateScene3d,
                      onNotice: (message) => OrSnackBar.show(context, message),
                      // Null when there is no session, so the reset is absent rather
                      // than a button that cannot reset.
                      onResetMeterHolds:
                          widget.projectGateway != null &&
                              widget.projectSession != null
                          ? _resetMeterHolds
                          : null,
                      masterGainMillidecibels: _masterGain,
                      masterCeilingMillidecibels: _masterCeiling,
                      loudnessCorrection: _loudnessCorrection,
                      onAskLoudnessCorrection: _canWrite
                          ? _askLoudnessCorrection
                          : null,
                      onApplyLoudnessCorrection: _canWrite
                          ? _applyLoudnessCorrection
                          : null,
                      onSetMaster: _canWrite ? _setMaster : null,
                      selectedTool: tool,
                      onSelectedTool: (picked) {
                        setState(() => _selectedTool = picked);
                        _syncPreviewScopes();
                        if (picked == 'Levels') {
                          _compositionWatch.start();
                          unawaited(_loadMasterSettings());
                          unawaited(_reloadCompositionsByHand());
                        }
                      },
                      mediaSearchController: _mediaSearchController,
                      isProjectWorkspace: true,
                      project: widget.project,
                      previewState: _previewState.value,
                      mediaPage: widget.mediaPage,
                      timelineTracks: widget.timelineTracks,
                      mediaPreviews: widget.mediaPreviews,
                      mediaPreviewUpdates: widget.mediaPreviewUpdates,
                      mediaLoading: widget.mediaLoading,
                      mediaLoadingMore: widget.mediaLoadingMore,
                      mediaLoadError: widget.mediaLoadError,
                      onImportMedia: widget.busy ? null : widget.onImportMedia,
                      onImportMediaFolder: widget.busy
                          ? null
                          : widget.onImportMediaFolder,
                      onLoadMoreMedia: widget.onLoadMoreMedia,
                      onSearchMedia: widget.onSearchMedia,
                      onRefreshMedia: widget.onRefreshMedia,
                      onRetryMediaPreview: widget.onRetryMediaPreview,
                      onRemoveMedia: widget.busy ? null : widget.onRemoveMedia,
                      onRelinkMedia: widget.busy ? null : widget.onRelinkMedia,
                      onRelinkMissingMedia: widget.busy
                          ? null
                          : widget.onRelinkMissingMedia,
                      onGenerateCaptions: widget.busy
                          ? null
                          : widget.onGenerateCaptions,
                      onManageSpeechModel: widget.busy
                          ? null
                          : widget.onManageSpeechModel,
                      onRecordVoice: widget.busy ? null : widget.onRecordVoice,
                      onGenerateVoiceover: widget.busy
                          ? null
                          : widget.onGenerateVoiceover,
                      onGenerateMusic: widget.busy
                          ? null
                          : widget.onGenerateMusic,
                      onCleanUpAudio: widget.busy
                          ? null
                          : widget.onCleanUpAudio,
                      onAddMediaToTimeline: widget.busy
                          ? null
                          : widget.onAddMediaToTimeline,
                      // The rail passes this and the sheet did not, so on a phone-sized
                      // window adding a clip to an empty timeline answered "Add a
                      // compatible Video or Audio track first." — the dead end the
                      // media dialog had already closed by creating the track its
                      // insert needs (`showInsertTimelineDialog`). Same rule on both
                      // mounts, because the sentence is the same sentence.
                      onEnsureTrack: widget.isProjectWorkspace && !widget.busy
                          ? widget.onEnsureTrack
                          : null,
                      onAddTextTrack: widget.busy
                          ? null
                          : widget.onAddTextTrack,
                      onAddCaptionTrack: widget.busy
                          ? null
                          : widget.onAddCaptionTrack,
                      onAddAudioTrack: widget.busy
                          ? null
                          : widget.onAddAudioTrack,
                      onImportCaptions: widget.busy
                          ? null
                          : widget.onImportCaptions,
                      onExportCaptions: widget.busy
                          ? null
                          : widget.onExportCaptions,
                      onOpenMotion: widget.busy
                          ? null
                          : () {
                              onClose();
                              widget.onOpenMotion?.call();
                            },
                      onClose: onClose,
                    ),
                  );
                }
                return _UnavailableToolSheet(tool: tool);
              },
            ),
          );
        },
      ),
    );
    if (tool == 'Levels' && mounted) _compositionWatch.stop();
  }

  void _showTimelineEditError(String message) {
    if (!mounted) return;
    final compact = OrBreakpoints.isCompact(MediaQuery.sizeOf(context).width);
    OrSnackBar.show(
      context,
      message,
      bottomInset: compact ? OrSpacing.topBarHeight : 0,
    );
  }

  Future<void> _showAddTimelineMarker() async {
    final project = widget.project;
    final onAdd = widget.onAddTimelineMarker;
    final sequenceId = _openSequence?.sequenceId;
    if (!widget.isProjectWorkspace || project == null) return;
    // A marker goes where the timeline on screen IS. Inside a drill-in that is the sequence,
    // and the same dialog drives both: the person is answering "where and what", not "which
    // timeline", so asking them to confirm the timeline too would be a second question with
    // one possible answer.
    if (sequenceId != null) {
      final onAddInside = widget.onAddSequenceMarker;
      if (onAddInside == null) return;
      await showAddTimelineMarkerDialog(
        context: context,
        project: project,
        onAdd: (expected, time, label) async {
          final refusal = await onAddInside(sequenceId, time, label);
          if (!mounted) return;
          if (refusal != null) {
            _showTimelineEditError(refusal);
            return;
          }
          await _reloadOpenSequence();
        },
      );
      return;
    }
    if (onAdd == null) return;
    await showAddTimelineMarkerDialog(
      context: context,
      project: project,
      onAdd: onAdd,
    );
  }

  /// Places a compound clip, after asking which sequence it should draw.
  ///
  /// The picker is a list, not a text field: a person placing a sequence clip knows
  /// which sequence they mean by its NAME, and an id typed from memory is how a clip
  /// comes to name a sequence the project does not hold.
  Future<void> _showAddTimelineSequenceClip() async {
    final project = widget.project;
    final onInsert = widget.onInsertTimelineCompoundClip;
    final listSequences = widget.onListProjectSequences;
    final onCreateSequence = widget.onCreateProjectSequence;
    if (!widget.isProjectWorkspace ||
        project == null ||
        onInsert == null ||
        listSequences == null ||
        widget.busy) {
      return;
    }
    final read = await listSequences();
    if (!mounted) return;
    if (read == null) {
      _showTimelineEditError(
        'The project could not be read, so its sequences are unknown.',
      );
      return;
    }
    var sequences = read;
    const newSequenceChoice = '__new_sequence__';
    if (sequences.isEmpty) {
      final name = await _askForSequenceName();
      if (name == null || !mounted) return;
      final made = await onCreateSequence?.call(name);
      if (made == null) return;
      final (listed, refusal) = made;
      if (listed == null) {
        if (mounted) {
          _showTimelineEditError(refusal ?? 'That sequence could not be made.');
        }
        return;
      }
      sequences = listed;
      if (sequences.isEmpty) return;
    }
    if (!mounted) return;
    final picked = await showDialog<Object>(
      context: context,
      builder: (dialogContext) => SimpleDialog(
        title: const Text('Place a sequence clip'),
        children: [
          for (final sequence in sequences)
            SimpleDialogOption(
              key: ValueKey('sequence-picker-${sequence.id}'),
              onPressed: () => Navigator.of(dialogContext).pop(sequence),
              child: Text('${sequence.name} · ${sequence.clips} clip(s)'),
            ),
          const Divider(height: 1),
          SimpleDialogOption(
            key: const ValueKey('sequence-picker-new'),
            onPressed: () => Navigator.of(dialogContext).pop(newSequenceChoice),
            child: const Row(
              children: [
                Icon(Icons.add, size: 18),
                SizedBox(width: 8),
                Text('New sequence…'),
              ],
            ),
          ),
        ],
      ),
    );
    if (picked == null || !mounted) return;
    ProjectSequenceSummary? chosen;
    if (picked is ProjectSequenceSummary) {
      chosen = picked;
    } else if (picked == newSequenceChoice) {
      final name = await _askForSequenceName();
      if (name == null || !mounted) return;
      final made = await onCreateSequence?.call(name);
      if (made == null || !mounted) return;
      final (listed, refusal) = made;
      if (listed == null) {
        if (mounted) {
          _showTimelineEditError(refusal ?? 'That sequence could not be made.');
        }
        return;
      }
      sequences = listed;
      if (sequences.isEmpty) return;
      chosen = sequences.firstWhere(
        (sequence) => sequence.name.trim() == name.trim(),
        orElse: () => sequences.last,
      );
    }
    if (chosen == null) return;
    ProjectTimelineTrack? track = _firstVideoTrack(
      widget.timelineTracks?.items,
    );
    if (track == null) {
      // The media dialog creates the track its insert needs (`showInsertTimelineDialog`
      // calls `onEnsureTrack`), and this one used to answer "Add an unlocked video track
      // first" for the same situation — two dialogs, two rules, one of them a dead end
      // that names a chore instead of doing it. A locked video track is NOT created
      // around: the lock is a statement about this timeline and unlocking is not this
      // handler's decision.
      final locked =
          (widget.timelineTracks?.items ?? const <ProjectTimelineTrack>[]).any(
            (candidate) =>
                candidate.kind == ProjectTimelineTrackKind.video &&
                candidate.state.locked,
          );
      if (locked) {
        _showTimelineEditError('Unlock the video track first.');
        return;
      }
      final ensure = widget.onEnsureTrack;
      if (ensure == null) {
        _showTimelineEditError('Add an unlocked video track first.');
        return;
      }
      final ensured = await ensure(ProjectTimelineTrackKind.video);
      if (!mounted || ensured == null) return;
      track = _firstVideoTrack(ensured.$2.items);
      if (track == null) {
        _showTimelineEditError('Add an unlocked video track first.');
        return;
      }
    }
    if (!mounted) return;
    final start =
        _previewState.value?.position ?? ProjectRationalTime(BigInt.zero, 1);
    // How long the clip is decides how much of the shot a person gets. The content
    // length is the default, and the person can shorten or extend this placement
    // without changing the nested sequence itself.
    final contentLength = await _sequenceContentLength(chosen);
    if (contentLength == null || !mounted) return;
    final duration = await _askSequenceClipDuration(contentLength);
    if (duration == null || !mounted) return;
    // Re-read rather than reuse the snapshot taken on entry: MAKING a sequence from
    // this picker bumps the project's revision, so the snapshot from before that call
    // was refused as a revision conflict and the shot was never placed.
    final latest = widget.project;
    if (latest == null) return;
    await onInsert(latest, track, start, duration, chosen.id);
  }

  Future<ProjectRationalTime?> _askSequenceClipDuration(
    ProjectRationalTime contentLength,
  ) => showDialog<ProjectRationalTime>(
    context: context,
    builder: (_) => _SequenceClipDurationDialog(contentLength: contentLength),
  );

  /// The first video track a compound clip may land on, if any.
  ///
  /// A function rather than an inline closure because the picker asks twice: once for the
  /// tracks it already holds, and once for the list an ensure-track call just answered.
  ProjectTimelineTrack? _firstVideoTrack(List<ProjectTimelineTrack>? tracks) {
    for (final candidate in tracks ?? const <ProjectTimelineTrack>[]) {
      if (candidate.kind == ProjectTimelineTrackKind.video &&
          !candidate.state.locked) {
        return candidate;
      }
    }
    return null;
  }

  /// How long a sequence's own content is, or five seconds when it holds nothing.
  ///
  /// Read rather than guessed: the summary a picker draws carries a track count and a
  /// clip count, and neither answers "how long is this". The read happens after the
  /// choice so the list itself stays one query, and a sequence that cannot be read
  /// places the old five-second default rather than refusing the edit a person already
  /// asked for — with the sentence, so a truncated clip is not a surprise later.
  Future<ProjectRationalTime?> _sequenceContentLength(
    ProjectSequenceSummary chosen,
  ) async {
    final fallback = ProjectRationalTime(BigInt.from(5), 1);
    final read = widget.onReadSequenceTimeline;
    if (read == null) return fallback;
    final contents = await read(chosen.id);
    if (contents == null) {
      if (mounted) {
        _showTimelineEditError(
          'The sequence "${chosen.name}" could not be read, so the clip was placed five seconds long. Drag its edge to match the shot.',
        );
      }
      return fallback;
    }
    ProjectRationalTime? end;
    for (final track in contents.tracks) {
      for (final clip in track.clips) {
        final clipEnd = clip.timelineEnd;
        if (end == null || clipEnd.compareTo(end) > 0) {
          end = clipEnd;
        }
      }
    }
    if (end == null || !end.isPositive) {
      // An empty shot has no length of its own. Five seconds is a placeholder a person
      // can see and drag; the alternative — a zero-length clip — is one the engine
      // refuses, and refusing here would leave the shot unplaceable until it is filled.
      return fallback;
    }
    return end;
  }

  /// Asks for the name a new sequence will carry.
  ///
  /// Null when the person backed out: a sequence with no name cannot be told from
  /// another in a list, so the dialog refuses an empty one rather than the engine.
  Future<String?> _askForSequenceName() => showDialog<String>(
    context: context,
    builder: (_) => const SequenceNameDialog(),
  );

  Future<void> _showAddTimelineTextClip(
    ProjectTimelineClipContentKind contentKind, {
    ProjectTimelineTrack? track,
  }) async {
    // The menu hides these inside a sequence, but a keyboard shortcut does not go through
    // the menu. Refusing here means the guarantee is the screen's, not the widget's.
    if (_openSequence != null) {
      _showTimelineEditError(
        'A title is added to a sequence from its own panel. Close the sequence to add one to the timeline.',
      );
      return;
    }
    final project = widget.project;
    final onInsert = widget.onInsertTimelineTextClip;
    if (!widget.isProjectWorkspace ||
        project == null ||
        onInsert == null ||
        widget.busy) {
      return;
    }
    if (contentKind == ProjectTimelineClipContentKind.media) return;
    final trackKind = contentKind == ProjectTimelineClipContentKind.text
        ? ProjectTimelineTrackKind.text
        : ProjectTimelineTrackKind.caption;
    track ??= () {
      for (final candidate
          in widget.timelineTracks?.items ?? const <ProjectTimelineTrack>[]) {
        if (candidate.kind == trackKind && !candidate.state.locked) {
          return candidate;
        }
      }
      return null;
    }();
    if (track == null) {
      _showTimelineEditError(
        'Add an unlocked ${contentKind == ProjectTimelineClipContentKind.text ? 'text' : 'caption'} track first.',
      );
      return;
    }
    final start =
        _previewState.value?.position ?? ProjectRationalTime(BigInt.zero, 1);
    final edit = await showTimelineTextClipDialog(
      context: context,
      contentKind: contentKind,
      duration: ProjectRationalTime(BigInt.from(5), 1),
      formatting: contentKind == ProjectTimelineClipContentKind.caption
          ? ProjectTextFormatting.captionDefaults
          : ProjectTextFormatting.defaults,
    );
    if (edit != null && mounted) {
      await onInsert(project, track, start, edit.duration, edit.content);
    }
  }
}

class _ProjectNotice extends StatelessWidget {
  const _ProjectNotice({required this.message, this.onDiscardRecovery});

  final String message;
  final VoidCallback? onDiscardRecovery;

  @override
  Widget build(BuildContext context) {
    return Container(
      key: const ValueKey('project-notice'),
      width: double.infinity,
      padding: const EdgeInsets.symmetric(
        horizontal: OrSpacing.x3,
        vertical: OrSpacing.x2,
      ),
      color: OrColors.surface,
      child: Row(
        children: [
          const Icon(
            Icons.info_outline,
            size: 16,
            color: OrColors.textSecondary,
          ),
          const SizedBox(width: OrSpacing.x2),
          Expanded(
            child: Text(
              message,
              style: const TextStyle(fontSize: OrType.metadataCompactSize),
            ),
          ),
          // The shell decides whether this notice has a discard action; the
          // widget only renders it. Matching English copy here hid the action
          // whenever the producer reworded its sentence.
          if (onDiscardRecovery != null)
            TextButton(
              key: const ValueKey('discard-stale-recovery'),
              onPressed: onDiscardRecovery,
              child: const Text('Discard stale checkpoint'),
            ),
        ],
      ),
    );
  }
}

class _EditorPreviewHeader extends StatelessWidget {
  const _EditorPreviewHeader();

  @override
  Widget build(BuildContext context) {
    return Container(
      width: double.infinity,
      height: 40,
      padding: const EdgeInsets.symmetric(horizontal: OrSpacing.x3),
      decoration: const BoxDecoration(
        color: OrColors.backgroundRaised,
        border: Border(bottom: BorderSide(color: OrColors.border)),
      ),
      child: const Row(
        children: [
          Icon(
            Icons.view_quilt_outlined,
            size: 17,
            color: OrColors.textSecondary,
          ),
          SizedBox(width: OrSpacing.x2),
          Expanded(
            child: Text(
              'Editor layout preview',
              style: TextStyle(
                fontSize: OrType.metadataCompactSize,
                fontWeight: FontWeight.w500,
              ),
            ),
          ),
          OrBadge('Non-functional'),
        ],
      ),
    );
  }
}

/// Rail copy. Every listed tool opens a working panel, so the label never
/// claims it is unavailable.
String _toolSemanticsLabel(String label) =>
    label == 'Media' ? 'Media library' : label;

String _toolDescription(String label) => switch (label) {
  'Media' => 'Media library',
  'Text' => 'Titles and captions',
  'Audio' => 'Audio tools',
  'Motion' => 'Illustration video (MotionScene)',
  '3D' => '3D scene',
  _ => label,
};

/// The editing tool categories, as one segmented strip at the top of the tool
/// panel. A separate icon rail repeated the same four choices in a second
/// column and cost 68 px of viewer width (docs/archive/legacy/EDITOR_WORKSPACE_DESIGN.md §3).
class _ToolTabs extends StatelessWidget {
  const _ToolTabs({
    required this.selected,
    required this.onSelected,
    required this.compact,
  });

  final String selected;
  final ValueChanged<String> onSelected;
  final bool compact;

  @override
  Widget build(BuildContext context) {
    return Container(
      key: const ValueKey('editor-tool-tabs'),
      height: compact ? 38 : 42,
      padding: const EdgeInsets.all(OrSpacing.x2),
      decoration: const BoxDecoration(
        color: OrColors.backgroundRaised,
        border: Border(bottom: BorderSide(color: OrColors.border)),
      ),
      child: LayoutBuilder(
        builder: (context, constraints) {
          final showLabels = constraints.maxWidth >= 560;
          return Row(
            children: [
              for (final tool in _editorTools)
                Expanded(
                  child: Semantics(
                    button: true,
                    selected: selected == tool.label,
                    label: _toolSemanticsLabel(tool.label),
                    child: Tooltip(
                      message: _toolDescription(tool.label),
                      waitDuration: const Duration(milliseconds: 600),
                      child: OrFocusRing(
                        radius: OrRadii.small,
                        child: InkWell(
                          key: ValueKey('editor-tool-${_toolKey(tool.label)}'),
                          onTap: () => onSelected(tool.label),
                          borderRadius: BorderRadius.circular(OrRadii.small),
                          child: Container(
                            height: double.infinity,
                            margin: const EdgeInsets.symmetric(horizontal: 1),
                            alignment: Alignment.center,
                            decoration: BoxDecoration(
                              color: selected == tool.label
                                  ? OrColors.surface
                                  : Colors.transparent,
                              border: Border.all(
                                color: selected == tool.label
                                    ? OrColors.selection
                                    : Colors.transparent,
                              ),
                              borderRadius: BorderRadius.circular(
                                OrRadii.small,
                              ),
                            ),
                            child: showLabels
                                ? Row(
                                    mainAxisSize: MainAxisSize.min,
                                    children: [
                                      Icon(
                                        tool.icon,
                                        size: 14,
                                        color: selected == tool.label
                                            ? OrColors.text
                                            : OrColors.textMuted,
                                      ),
                                      const SizedBox(width: 4),
                                      Flexible(
                                        child: Text(
                                          _shortToolLabel(tool.label),
                                          maxLines: 1,
                                          textAlign: TextAlign.center,
                                          overflow: TextOverflow.ellipsis,
                                          style: TextStyle(
                                            color: selected == tool.label
                                                ? OrColors.text
                                                : OrColors.textMuted,
                                            fontSize:
                                                OrType.metadataCompactSize,
                                            fontWeight: selected == tool.label
                                                ? FontWeight.w600
                                                : FontWeight.w500,
                                          ),
                                        ),
                                      ),
                                    ],
                                  )
                                : Icon(
                                    tool.icon,
                                    size: 16,
                                    color: selected == tool.label
                                        ? OrColors.text
                                        : OrColors.textMuted,
                                  ),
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
    );
  }
}

class _SequenceClipDurationDialog extends StatefulWidget {
  const _SequenceClipDurationDialog({required this.contentLength});

  final ProjectRationalTime contentLength;

  @override
  State<_SequenceClipDurationDialog> createState() =>
      _SequenceClipDurationDialogState();
}

class _SequenceClipDurationDialogState
    extends State<_SequenceClipDurationDialog> {
  late final TextEditingController _controller = TextEditingController(
    text: widget.contentLength.canonical,
  );

  @override
  void dispose() {
    _controller.dispose();
    super.dispose();
  }

  ProjectRationalTime? _parse() {
    final text = _controller.text.trim();
    final direct = ProjectRationalTime.tryParse(text);
    if (direct != null) return direct.isPositive ? direct : null;
    final seconds = double.tryParse(text);
    if (seconds == null || !seconds.isFinite || seconds <= 0) return null;
    return ProjectRationalTime(
      BigInt.from((seconds * 1_000_000).round()),
      1_000_000,
    );
  }

  @override
  Widget build(BuildContext context) {
    final parsed = _parse();
    return AlertDialog(
      key: const ValueKey('sequence-clip-duration-dialog'),
      scrollable: true,
      title: const Text('Sequence clip duration'),
      content: SizedBox(
        width: 380,
        child: Column(
          mainAxisSize: MainAxisSize.min,
          crossAxisAlignment: CrossAxisAlignment.stretch,
          children: [
            Text(
              'The sequence itself is ${widget.contentLength.secondsForDisplay.toStringAsFixed(2)} s. '
              'This controls how much of it the placed clip shows; the shot is not changed.',
              style: const TextStyle(
                color: OrColors.textSecondary,
                fontSize: 12,
              ),
            ),
            const SizedBox(height: OrSpacing.x2),
            TextField(
              key: const ValueKey('sequence-clip-duration-field'),
              controller: _controller,
              autofocus: true,
              decoration: const InputDecoration(
                labelText: 'Clip duration (seconds or N/D)',
                isDense: true,
              ),
              onChanged: (_) => setState(() {}),
              onSubmitted: (_) {
                final value = _parse();
                if (value != null) Navigator.of(context).pop(value);
              },
            ),
          ],
        ),
      ),
      actions: [
        TextButton(
          onPressed: () => Navigator.of(context).pop(),
          child: const Text('Cancel'),
        ),
        FilledButton(
          key: const ValueKey('sequence-clip-duration-apply'),
          onPressed: parsed == null
              ? null
              : () => Navigator.of(context).pop(parsed),
          child: const Text('Place clip'),
        ),
      ],
    );
  }
}

class _EditorToolPanel extends StatelessWidget {
  const _EditorToolPanel({
    required this.selectedTool,
    required this.onSelectedTool,
    this.mediaSearchController,
    required this.isProjectWorkspace,
    required this.project,
    required this.previewState,
    required this.mediaPage,
    required this.timelineTracks,
    required this.mediaPreviews,
    this.mediaPreviewUpdates,
    required this.mediaLoading,
    required this.mediaLoadingMore,
    required this.mediaLoadError,
    required this.onImportMedia,
    required this.onImportMediaFolder,
    required this.onLoadMoreMedia,
    this.onSearchMedia,
    required this.onRefreshMedia,
    required this.onRemoveMedia,
    required this.onRelinkMedia,
    this.onRelinkMissingMedia,
    required this.onGenerateCaptions,
    this.onManageSpeechModel,
    this.onRecordVoice,
    this.onGenerateVoiceover,
    this.onGenerateMusic,
    required this.onCleanUpAudio,
    this.onRetryMediaPreview,
    required this.onAddMediaToTimeline,
    this.onEnsureTrack,
    this.onAddTextTrack,
    this.onAddCaptionTrack,
    this.onAddAudioTrack,
    this.onImportCaptions,
    this.onExportCaptions,
    this.onOpenMotion,
    required this.motionLibrary,
    this.motionOutputDirectory,
    this.motionInsertLog,
    this.onInsertMotionClip,
    this.pickMotionImage,
    this.pickMotionScene,
    this.threeDService,
    this.projectPath = '',
    this.onImportCompanionOutput,
    this.pickModelFile,
    this.onPreviewScene3d,
    this.onAddScene3dClip,
    this.onUpdateScene3d,
    required this.onNotice,
    this.onClose,
    this.sequence,
    this.sequenceLoading = false,
    this.sequenceError,
    this.onReloadSequence,
    this.onCloseSequence,
    this.onRemoveOpenSequence,
    this.onAddSequenceTrack,
    this.onRemoveSequenceClip,
    this.onRenameOpenSequence,
    this.onAskSequenceTitle,
    this.onAskSequenceCaption,
    this.onAskSequenceMedia,
    this.onAskMoveSequenceClip,
    this.onTrimSequenceClip,
    this.onEditSequenceOutput,
    this.onResetMeterHolds,
    this.compositions = const [],
    this.onReloadCompositions,
    this.onOpenCompositionClip,
    this.onLoadCompositionDependencies,
    this.onRenderComposition,
    this.onCompositionRenderStatus,
    this.onCancelCompositionRender,
    this.onCompositionRenderFinished,
    this.onToggleCompositionWatch,
    this.masterGainMillidecibels,
    this.masterCeilingMillidecibels,
    this.loudnessCorrection,
    this.onAskLoudnessCorrection,
    this.onApplyLoudnessCorrection,
    this.onSetMaster,
    this.compact = false,
  });

  final String selectedTool;

  /// Whether the panel is drawn inside a narrow sheet rather than beside the
  /// viewer.
  ///
  /// The scopes stack instead of sitting side by side at that width, which is
  /// the difference between three readable shapes and three slivers.
  final bool compact;
  final ValueChanged<String> onSelectedTool;

  /// Opens the clip a render went into, by the media item the link names.
  ///
  /// Absent when the panel cannot reach the timeline, rather than inert: a row
  /// that looks openable and does nothing teaches people not to trust the list.
  final ValueChanged<String>? onOpenCompositionClip;

  /// The sequence whose contents are being shown, or null at the root level.
  final ProjectSequenceTimeline? sequence;
  final bool sequenceLoading;
  final String? sequenceError;
  final VoidCallback? onReloadSequence;
  final VoidCallback? onCloseSequence;

  /// Asks to remove the sequence whose contents are on screen.
  ///
  /// Carried as its own callback rather than folded into [onRenameOpenSequence],
  /// because the two ask different questions: a rename is answerable by the panel, a
  /// removal has to be confirmed and can be refused by the engine.
  final VoidCallback? onRemoveOpenSequence;
  final ValueChanged<ProjectTimelineTrackKind>? onAddSequenceTrack;
  final ValueChanged<ProjectTimelineClip>? onRemoveSequenceClip;

  /// Asks the screen to rename the open sequence.
  ///
  /// The words are what only the person knows, so the screen asks for them; the panel only
  /// knows WHICH sequence is on screen.
  final ValueChanged<ProjectSequenceTimeline>? onRenameOpenSequence;

  /// Asks the screen to put a title on a track of the open sequence.
  ///
  /// The screen owns the dialog and the insert, because the words are what only the
  /// person knows and the panel is drawn inside a sheet it cannot reach past.
  final Future<void> Function(ProjectSequenceTitleTarget)? onAskSequenceTitle;

  /// Asks for a caption's words inside the open sequence.
  final Future<void> Function(ProjectSequenceTitleTarget)? onAskSequenceCaption;

  /// Opens the media picker for the open sequence.
  final Future<void> Function()? onAskSequenceMedia;

  /// Asks the screen where a clip inside the sequence should start.
  ///
  /// The screen owns the dialog for the same reason it owns the title one: a time is a
  /// rational, and the panel is a list of rows rather than a form.
  final Future<void> Function(ProjectSequenceClipTarget)? onAskMoveSequenceClip;

  /// Asks the screen to trim one edge of a clip inside the sequence.
  final void Function(ProjectSequenceClipTarget target, String edge)?
  onTrimSequenceClip;

  /// Asks the screen to restate the open sequence's canvas, rate and shutter.
  ///
  /// The dialog is the screen's, for the same reason the title's is: the panel is a
  /// list of rows and the three values are a form. Carried separately from the other
  /// sequence answers because it is the only one whose question is about the SHOT
  /// rather than about something inside it.
  final ValueChanged<ProjectSequenceTimeline>? onEditSequenceOutput;

  /// Reads the files one render read, when a row is expanded.
  ///
  /// Absent rather than inert without a session: a control that cannot answer is a
  /// control that teaches people not to trust the ones beside it.
  final Future<List<ProjectCompositionDependency>> Function(String id)?
  onLoadCompositionDependencies;

  /// Queues one link's render, on request.
  ///
  /// The job form, absent rather than inert without a session, the same rule the files
  /// button follows.
  final Future<ProjectExportJob> Function(String id)? onRenderComposition;

  /// What a queued render is doing.
  final Future<ProjectExportJob> Function(String jobId)?
  onCompositionRenderStatus;

  /// Stops a queued render between frames.
  final Future<ProjectExportJob> Function(String jobId)?
  onCancelCompositionRender;

  /// Told once a queued render settles, so the list can be re-read.
  final VoidCallback? onCompositionRenderFinished;

  /// Asks one render to keep itself current, or stops asking.
  ///
  /// Absent rather than inert without a session, the same rule the render button
  /// follows.
  final Future<bool> Function(String id, {required bool watching})?
  onToggleCompositionWatch;

  /// Forgets every track's held level; null when there is no session.
  final Future<void> Function()? onResetMeterHolds;

  /// Rendered compositions whose source has moved on. Shown beside the levels
  /// because that is the panel a person has open while watching a picture, and a
  /// stale render is a thing about the picture.
  final List<ProjectComposition> compositions;

  /// Re-reads the links after a source was edited or a render was recorded.
  final Future<void> Function()? onReloadCompositions;

  /// The master gain, in millidecibels. Zero is unity.
  final int? masterGainMillidecibels;

  /// The limiter ceiling below full scale, or null when there is no limiter.
  final int? masterCeilingMillidecibels;

  /// What the master would have to do to land on a delivery target.
  final ProjectLoudnessCorrection? loudnessCorrection;

  /// Asks the engine for a correction; null when there is no session.
  final Future<void> Function(ProjectLoudnessTarget target)?
  onAskLoudnessCorrection;

  /// Applies a correction; null when there is nothing to apply.
  final Future<void> Function(ProjectLoudnessCorrection correction)?
  onApplyLoudnessCorrection;

  /// Writes both master controls; null when there is no session.
  final Future<void> Function({required int gain, required int? ceiling})?
  onSetMaster;
  final TextEditingController? mediaSearchController;
  final bool isProjectWorkspace;
  final ProjectReadModel? project;
  final ProjectPreviewState? previewState;
  final ProjectMediaPage? mediaPage;
  final ProjectTimelineTracks? timelineTracks;
  final Map<String, ProjectMediaPreview> mediaPreviews;
  final ValueListenable<Map<String, ProjectMediaPreview>>? mediaPreviewUpdates;
  final bool mediaLoading;
  final bool mediaLoadingMore;
  final String? mediaLoadError;
  final VoidCallback? onImportMedia;
  final VoidCallback? onImportMediaFolder;
  final VoidCallback? onLoadMoreMedia;
  final ValueChanged<String>? onSearchMedia;
  final VoidCallback? onRefreshMedia;
  final ValueChanged<ProjectMediaItem>? onRemoveMedia;
  final ValueChanged<ProjectMediaItem>? onRelinkMedia;
  final VoidCallback? onRelinkMissingMedia;
  final Future<void> Function(ProjectMediaItem media)? onGenerateCaptions;
  final VoidCallback? onManageSpeechModel;
  final VoidCallback? onRecordVoice;
  final VoidCallback? onGenerateVoiceover;
  final VoidCallback? onGenerateMusic;
  final Future<void> Function(ProjectMediaItem media)? onCleanUpAudio;
  final ValueChanged<ProjectMediaItem>? onRetryMediaPreview;
  final Future<void> Function(
    ProjectReadModel project,
    ProjectMediaItem media,
    String trackId,
    ProjectRationalTime timelineStart,
    ProjectRationalTime sourceStart,
    ProjectRationalTime duration,
    String mode,
  )?
  onAddMediaToTimeline;
  final Future<(ProjectReadModel, ProjectTimelineTracks)?> Function(
    ProjectTimelineTrackKind kind,
  )?
  onEnsureTrack;
  final VoidCallback? onAddTextTrack;
  final VoidCallback? onAddCaptionTrack;
  final VoidCallback? onAddAudioTrack;
  final VoidCallback? onImportCaptions;
  final VoidCallback? onExportCaptions;
  final VoidCallback? onOpenMotion;
  final MotionLibraryController motionLibrary;
  final String? motionOutputDirectory;

  /// The last motion clip the Motion panel put on the timeline.
  final MotionInsertLog? motionInsertLog;
  final InsertMotionClip? onInsertMotionClip;
  final Future<String?> Function()? pickMotionImage;
  final Future<String?> Function()? pickMotionScene;
  final ThreeDSceneService? threeDService;
  final String projectPath;
  final Future<void> Function(String path)? onImportCompanionOutput;
  final Future<String?> Function()? pickModelFile;
  final Future<Uint8List> Function(
    String sceneJson,
    int timeMs,
    int width,
    int height,
  )?
  onPreviewScene3d;
  final Future<String?> Function(String sceneJson)? onAddScene3dClip;
  final Future<void> Function(String mediaId, String sceneJson)?
  onUpdateScene3d;
  final ValueChanged<String> onNotice;
  final VoidCallback? onClose;

  @override
  Widget build(BuildContext context) {
    final body = _toolBody(context);
    if (!isProjectWorkspace) return body;
    return Column(
      crossAxisAlignment: CrossAxisAlignment.stretch,
      children: [
        _ToolTabs(
          selected: selectedTool,
          onSelected: onSelectedTool,
          compact: false,
        ),
        Expanded(child: body),
      ],
    );
  }

  Widget _toolBody(BuildContext context) {
    // The drill-in sits ABOVE every tool, Media included: a person who asked what a
    // sequence holds is reading one answer, and a tool tab that replaced it would lose
    // the question they were in the middle of answering.
    //
    // It has to be the FIRST branch, not merely the first non-Media one. Media is the
    // tab a project opens on (`_selectedTool = 'Media'`), so a drill-in placed after it
    // returned the library instead: "Show sequence contents" ran, read the sequence, set
    // the state — and drew nothing, which is a dead button by another route.
    if (sequence != null || sequenceError != null) {
      return SequenceContentsPanel(
        sequence: sequence,
        loading: sequenceLoading,
        error: sequenceError,
        onRefresh: onReloadSequence,
        onClose: onCloseSequence,
        onAddTrack: onAddSequenceTrack,
        onRemoveClip: onRemoveSequenceClip,
        onRename: onRenameOpenSequence == null || sequence == null
            ? null
            : () => onRenameOpenSequence!(sequence!),
        onRemove: onRemoveOpenSequence,
        onAskTitle: onAskSequenceTitle,
        onAskCaption: onAskSequenceCaption,
        onAskMedia: onAskSequenceMedia,
        onAskMove: onAskMoveSequenceClip,
        onTrimClip: onTrimSequenceClip,
        onEditOutput: onEditSequenceOutput == null || sequence == null
            ? null
            : () => onEditSequenceOutput!(sequence!),
      );
    }
    if (selectedTool == 'Media' && isProjectWorkspace) {
      final page = mediaPage;
      final currentProject = project;
      final currentPreviewState = previewState;
      final currentTracks = timelineTracks;
      final insert = onAddMediaToTimeline;
      // The library only offers an insert while its own page, the project and
      // the timeline snapshot it was built from still describe the same state.
      final snapshotMatches =
          page != null &&
          currentProject != null &&
          currentTracks != null &&
          page.projectId == currentProject.projectId &&
          page.projectInstanceId == currentProject.projectInstanceId &&
          page.projectRevision == currentProject.revision &&
          currentTracks.projectId == currentProject.projectId &&
          currentTracks.projectInstanceId == currentProject.projectInstanceId &&
          currentTracks.projectRevision == currentProject.revision;
      return EditorMediaLibraryPanel(
        showTitle: false,
        searchController: mediaSearchController,
        onSearch: onSearchMedia,
        page: page,
        previews: mediaPreviews,
        previewUpdates: mediaPreviewUpdates,
        loading: mediaLoading,
        loadingMore: mediaLoadingMore,
        error: mediaLoadError,
        onImport: onImportMedia,
        onImportFolder: onImportMediaFolder,
        onLoadMore: onLoadMoreMedia,
        onRefresh: onRefreshMedia,
        onRetryPreview: onRetryMediaPreview,
        onRemove: onRemoveMedia,
        onRelink: onRelinkMedia,
        onRelinkMissing: onRelinkMissingMedia,
        onGenerateCaptions: onGenerateCaptions,
        onManageSpeechModel: onManageSpeechModel,
        onCleanUpAudio: onCleanUpAudio,
        onInsertMedia:
            insert != null && snapshotMatches && currentPreviewState != null
            ? (media) => showInsertTimelineDialog(
                context: context,
                project: currentProject,
                media: media,
                tracks: currentTracks,
                suggestedStart:
                    currentPreviewState.contentEnd ??
                    ProjectRationalTime(BigInt.zero, 1),
                onInsert: insert,
                onEnsureTrack: onEnsureTrack,
              )
            : null,
        onClose: onClose,
      );
    }

    if (selectedTool == 'Text') {
      return _ToolActionsPanel(
        title: 'Text',
        showTitle: false,
        subtitle: textToolSubtitle,
        actions: textToolActions(
          onAddTextTrack: onAddTextTrack,
          onAddCaptionTrack: onAddCaptionTrack,
          onImportCaptions: onImportCaptions,
          onExportCaptions: onExportCaptions,
        ),
      );
    }
    if (selectedTool == 'Audio') {
      return _ToolActionsPanel(
        title: 'Audio',
        showTitle: false,
        subtitle: audioToolSubtitle,
        actions: audioToolActions(
          onAddAudioTrack: onAddAudioTrack,
          onImportMedia: onImportMedia,
          onRecordVoice: onRecordVoice,
          onGenerateVoiceover: onGenerateVoiceover,
          onGenerateMusic: onGenerateMusic,
          onManageSpeechModel: onManageSpeechModel,
        ),
      );
    }
    if (selectedTool == 'Levels') {
      // Levels sit beside the viewer for the same reason the scopes do: a person
      // sets a fader by watching the meter answer, and a meter behind a modal
      // cannot be watched while the fader moves.
      // The label a person knows each track by, so a row says "A1" and not a
      // UUID. Every track is named, not just the audio ones: a video track's
      // own soundtrack is mixed too, and a row reading a UUID is a row nobody
      // can match to the timeline.
      // One rule, shared with the timeline header and the insert dialog: a third
      // copy of this numbering lived here, so a meter row could name a track
      // `A2` that the timeline had just called `A1`.
      final tracks = timelineTrackLabels(
        timelineTracks?.items ?? const <ProjectTimelineTrack>[],
      );
      return ColoredBox(
        color: OrColors.backgroundRaised,
        child: Column(
          crossAxisAlignment: CrossAxisAlignment.stretch,
          children: [
            EditorPanelHeader(title: 'Levels'),
            const Divider(height: 1),
            Expanded(
              child: SingleChildScrollView(
                key: const ValueKey('levels-scroll'),
                padding: const EdgeInsets.all(OrSpacing.x2),
                child: Column(
                  crossAxisAlignment: CrossAxisAlignment.stretch,
                  children: [
                    CompositionPanel(
                      compositions: compositions,
                      onRefresh: onReloadCompositions == null
                          ? null
                          : () => onReloadCompositions!(),
                      onSelect: onOpenCompositionClip,
                      onLoadDependencies: onLoadCompositionDependencies,
                      onRender: onRenderComposition,
                      onRenderStatus: onCompositionRenderStatus,
                      onCancelRender: onCancelCompositionRender,
                      onRenderFinished: onCompositionRenderFinished,
                      onToggleWatch: onToggleCompositionWatch,
                    ),
                    MeterPanel(
                      levels: previewState?.trackLevels ?? const [],
                      buses: previewState?.busLevels ?? const [],
                      master: previewState?.masterLevels,
                      loudness: previewState?.loudness,
                      spectrumDb: previewState?.spectrumDb ?? const [],
                      spectrumEdgesHz:
                          previewState?.spectrumEdgesHz ?? const [],
                      masterGainMillidecibels: masterGainMillidecibels ?? 0,
                      masterCeilingMillidecibels: masterCeilingMillidecibels,
                      loudnessCorrection: loudnessCorrection,
                      onAskLoudnessCorrection: onAskLoudnessCorrection,
                      onApplyLoudnessCorrection: onApplyLoudnessCorrection,
                      onSetMaster: onSetMaster,
                      labels: tracks,
                      // Absent rather than inert when there is no session: a Reset
                      // button that cannot reset is the control this round exists to
                      // remove.
                      onReset: onResetMeterHolds,
                    ),
                  ],
                ),
              ),
            ),
          ],
        ),
      );
    }
    if (selectedTool == 'Scopes') {
      // The scopes read the frame the viewer is showing, so they live beside it
      // rather than in a dialog: a person grades by moving a control and watching
      // the shape change, and a scope behind a modal cannot be watched.
      return ColoredBox(
        color: OrColors.backgroundRaised,
        child: Column(
          crossAxisAlignment: CrossAxisAlignment.stretch,
          children: [
            EditorPanelHeader(title: 'Scopes'),
            const Divider(height: 1),
            Expanded(
              child: SingleChildScrollView(
                key: const ValueKey('scopes-scroll'),
                padding: const EdgeInsets.all(OrSpacing.x2),
                child: ScopesPanel(
                  scopes: previewState?.scopes,
                  compact: compact,
                ),
              ),
            ),
          ],
        ),
      );
    }
    if (selectedTool == '3D') {
      return ThreeDPanel(
        service: threeDService ?? createThreeDSceneService(),
        projectPath: projectPath,
        onImportOutput: onImportCompanionOutput ?? (_) async {},
        pickModel: pickModelFile,
        onPreviewScene: onPreviewScene3d,
        onAddScene: onAddScene3dClip,
        onUpdateScene: onUpdateScene3d,
      );
    }
    if (selectedTool == 'Motion') {
      return MotionLibraryPanel(
        controller: motionLibrary,
        outputDirectory: motionOutputDirectory,
        onInsertClip: onInsertMotionClip ?? (_, {at}) async => false,
        onNotice: onNotice,
        onOpenCodeMotion: onOpenMotion ?? () {},
        pickImage: pickMotionImage,
        pickScene: pickMotionScene,
      );
    }

    final message = selectedTool == 'Media'
        ? 'Media tools unavailable in this Developer Preview'
        : 'Unavailable in this Developer Preview';

    return ColoredBox(
      color: OrColors.backgroundRaised,
      child: Column(
        crossAxisAlignment: CrossAxisAlignment.stretch,
        children: [
          EditorPanelHeader(title: selectedTool),
          const Divider(height: 1),
          Expanded(
            child: Padding(
              padding: const EdgeInsets.all(OrSpacing.x4),
              child: Column(
                crossAxisAlignment: CrossAxisAlignment.start,
                children: [
                  const OrBadge('Unavailable'),
                  const SizedBox(height: OrSpacing.x3),
                  Text(
                    message,
                    style: const TextStyle(
                      color: OrColors.textSecondary,
                      fontSize: OrType.metadataSize,
                      height: 1.4,
                    ),
                  ),
                ],
              ),
            ),
          ),
        ],
      ),
    );
  }
}

/// A short, honest tool panel: a sentence about what the tool does and the
/// actions it really performs. No "Unavailable" placeholder.
class _ToolActionsPanel extends StatelessWidget {
  const _ToolActionsPanel({
    required this.title,
    required this.subtitle,
    required this.actions,
    this.showTitle = true,
  });

  final String title;
  final String subtitle;
  final List<EditorToolAction> actions;

  /// The tab strip above already names the category, so the panel must not
  /// repeat it as a second title row.
  final bool showTitle;

  @override
  Widget build(BuildContext context) {
    return ColoredBox(
      color: OrColors.backgroundRaised,
      child: Column(
        crossAxisAlignment: CrossAxisAlignment.stretch,
        children: [
          if (showTitle) ...[
            EditorPanelHeader(title: title),
            const Divider(height: 1),
          ],
          Expanded(
            child: ListView(
              // Keyed so the list can be travelled to, not guessed at: at the
              // largest text setting the subtitle is several lines tall and the
              // last actions of a long group are below the viewport, so they are
              // never built and `ensureVisible` cannot bring them into view.
              // Measured 2026-12-08 through `scripts/ui_scenarios/
              // record-voice-permission.json` at `text_scale: 3.0`: the tap for
              // `tool-record-voice` answered `no widget matched`, at 1.0 the same
              // lane passes. The library panel and the Inspector already carry a
              // key for the same reason.
              key: const ValueKey('editor-tool-actions-scroll'),
              padding: const EdgeInsets.all(OrSpacing.x3),
              children: [
                Text(
                  subtitle,
                  style: const TextStyle(
                    color: OrColors.textSecondary,
                    fontSize: OrType.metadataSize,
                    height: 1.45,
                  ),
                ),
                const SizedBox(height: OrSpacing.x4),
                for (final action in actions) ...[
                  SizedBox(
                    width: double.infinity,
                    child: OutlinedButton.icon(
                      key: ValueKey(action.keyName),
                      onPressed: action.onPressed,
                      icon: Icon(action.icon, size: 16),
                      label: Align(
                        alignment: Alignment.centerLeft,
                        child: Text(action.label),
                      ),
                    ),
                  ),
                  const SizedBox(height: OrSpacing.x2),
                ],
              ],
            ),
          ),
        ],
      ),
    );
  }
}

class _ToolbarScroll extends StatefulWidget {
  const _ToolbarScroll({required this.child});

  final Widget child;

  @override
  State<_ToolbarScroll> createState() => _ToolbarScrollState();
}

class _ToolbarScrollState extends State<_ToolbarScroll> {
  final ScrollController _controller = ScrollController();

  @override
  void dispose() {
    _controller.dispose();
    super.dispose();
  }

  @override
  Widget build(BuildContext context) => Scrollbar(
    controller: _controller,
    thumbVisibility: true,
    thickness: 4,
    radius: const Radius.circular(2),
    scrollbarOrientation: ScrollbarOrientation.bottom,
    child: SingleChildScrollView(
      controller: _controller,
      scrollDirection: Axis.horizontal,
      child: widget.child,
    ),
  );
}

/// The tools whose panels the compact sheet can actually draw.
///
/// One list, read by both the sheet's branch and the dock's own tooltip: the
/// dock used to describe every tool it did not name as "unavailable in this
/// Developer Preview", which was false for Levels and Scopes (the sheet drew
/// both once its branch named them) and false for Text, Audio and Motion on a
/// project with no track of that kind (the sheet draws them, they are simply
/// empty). A description that disagrees with the control is a small lie that
/// costs a person a tap and their trust.
const _toolSheetTools = {
  'Media',
  'Text',
  'Audio',
  'Motion',
  '3D',
  'Scopes',
  'Levels',
};

/// The sentence a dock button carries, in the same voice the rest of the app
/// uses: what the tap does, not what this build lacks.
String _toolDockDescription(
  String tool, {
  required bool isProjectWorkspace,
  required bool hasClipSelection,
  required bool assistantAvailable,
}) {
  if (tool == 'Media' && isProjectWorkspace) {
    return 'Open the project media library';
  }
  if (tool == 'Inspector') {
    return hasClipSelection
        ? 'Edit selected clip settings'
        : 'Read this project and sequence';
  }
  if (tool == 'Assistant' && assistantAvailable) {
    return 'Open the assistant';
  }
  if (isProjectWorkspace && _toolSheetTools.contains(tool)) {
    return 'Open $tool';
  }
  return '$tool — unavailable in this Developer Preview';
}

/// The accessible name of a dock button, shorter than its tooltip.
String _toolDockName(
  String tool, {
  required bool isProjectWorkspace,
  required bool hasClipSelection,
}) {
  if (tool == 'Media' && isProjectWorkspace) return 'Media library';
  if (tool == 'Inspector') {
    return hasClipSelection ? 'Clip settings' : 'Project facts';
  }
  return tool;
}

class _MobileToolDock extends StatelessWidget {
  const _MobileToolDock({
    required this.selected,
    required this.hasClipSelection,
    required this.isProjectWorkspace,
    required this.assistantAvailable,
    required this.onSelected,
  });

  final String selected;
  final bool hasClipSelection;
  final bool isProjectWorkspace;

  /// Whether the screen holds an assistant, which is what the sheet's own
  /// Assistant branch tests. The dock asks instead of assuming.
  final bool assistantAvailable;
  final ValueChanged<String> onSelected;

  @override
  Widget build(BuildContext context) {
    // The compact editor's version of the desktop left tool rail: every tool
    // stays visible in one vertical column, at a 48 px touch target, with the
    // viewer and timeline keeping the rest of the screen. A small window can
    // scroll the rail instead of hiding tools off-screen.
    return Container(
      key: const ValueKey('mobile-editor-tool-dock'),
      width: 52,
      decoration: const BoxDecoration(
        color: OrColors.backgroundRaised,
        border: Border(right: BorderSide(color: OrColors.border)),
      ),
      child: SingleChildScrollView(
        child: Column(
          children: [
            for (final tool in [
              _editorTools.first,
              if (isProjectWorkspace)
                const _EditorTool('Inspector', Icons.tune_outlined),
              if (isProjectWorkspace)
                const _EditorTool('Assistant', Icons.chat_bubble_outline),
              ..._editorTools.skip(1),
            ])
              Tooltip(
                message: _toolDockDescription(
                  tool.label,
                  isProjectWorkspace: isProjectWorkspace,
                  hasClipSelection: hasClipSelection,
                  assistantAvailable: assistantAvailable,
                ),
                child: Semantics(
                  button: true,
                  selected: selected == tool.label,
                  label: _toolDockName(
                    tool.label,
                    isProjectWorkspace: isProjectWorkspace,
                    hasClipSelection: hasClipSelection,
                  ),
                  child: OrFocusRing(
                    child: InkWell(
                      key: ValueKey(
                        'mobile-editor-tool-${_toolKey(tool.label)}',
                      ),
                      onTap: () => onSelected(tool.label),
                      child: Container(
                        width: 48,
                        height: 48,
                        margin: const EdgeInsets.symmetric(vertical: 1),
                        decoration: BoxDecoration(
                          color: selected == tool.label
                              ? OrColors.surface
                              : Colors.transparent,
                          border: Border.all(
                            color: selected == tool.label
                                ? OrColors.selection
                                : Colors.transparent,
                            width: 1.5,
                          ),
                          borderRadius: BorderRadius.circular(OrRadii.small),
                        ),
                        alignment: Alignment.center,
                        child: Icon(
                          tool.icon,
                          size: 20,
                          color: selected == tool.label
                              ? OrColors.textSecondary
                              : OrColors.textMuted,
                        ),
                      ),
                    ),
                  ),
                ),
              ),
          ],
        ),
      ),
    );
  }
}

class _UnavailableToolSheet extends StatelessWidget {
  const _UnavailableToolSheet({required this.tool});

  final String tool;

  @override
  Widget build(BuildContext context) {
    return Container(
      padding: const EdgeInsets.all(OrSpacing.x4),
      decoration: BoxDecoration(
        color: OrColors.backgroundRaised,
        border: Border.all(color: OrColors.borderStrong),
        borderRadius: const BorderRadius.vertical(
          top: Radius.circular(OrRadii.sheet),
        ),
      ),
      child: SafeArea(
        top: false,
        child: Column(
          mainAxisSize: MainAxisSize.min,
          crossAxisAlignment: CrossAxisAlignment.stretch,
          children: [
            Row(
              children: [
                Expanded(
                  child: Text(
                    tool,
                    style: const TextStyle(
                      fontSize: OrType.sectionTitleSize,
                      fontWeight: FontWeight.w600,
                    ),
                  ),
                ),
                IconButton(
                  tooltip: 'Close tool panel',
                  onPressed: () => Navigator.of(context).pop(),
                  icon: const Icon(Icons.close_outlined),
                ),
              ],
            ),
            const SizedBox(height: OrSpacing.x2),
            const Text(
              'Unavailable in this Developer Preview',
              style: TextStyle(
                color: OrColors.textSecondary,
                fontSize: OrType.metadataSize,
              ),
            ),
            const SizedBox(height: OrSpacing.x4),
          ],
        ),
      ),
    );
  }
}

enum _RightPanelTab { inspector, assistant }

/// The right rail's two surfaces. The Assistant tab is a tab, not a new
/// permanent region: it reuses the inspector slot and keeps the shell stable.
class _RightPanelTabs extends StatelessWidget {
  const _RightPanelTabs({
    required this.selected,
    required this.showInspector,
    required this.assistantBusy,
    required this.onSelected,
  });

  final _RightPanelTab selected;

  /// Whether the Inspector tab is offered at all.
  ///
  /// `docs/design/ux-invariants.md` says the Inspector is "hidden unless the user
  /// enables Show inspector panel in Settings or opens it from the palette", and
  /// this value carries that decision. Measured 2026-12-08: it was computed from
  /// three conditions and then never read, so the tab was drawn on every editor
  /// window and the Settings switch changed nothing at all.
  ///
  /// A tab that is currently SELECTED is always drawn: hiding the surface the
  /// person is looking at would leave the rail with no way back to it.
  final bool showInspector;
  final bool assistantBusy;
  final ValueChanged<_RightPanelTab> onSelected;

  @override
  Widget build(BuildContext context) {
    final inspectorTab = showInspector || selected == _RightPanelTab.inspector;
    // A floor, for the same reason §141 gave the tab buttons one: the rail is a
    // Column, and a fixed header that outgrows its box draws past the panel.
    return ConstrainedBox(
      constraints: const BoxConstraints(minHeight: 38),
      child: Padding(
        padding: const EdgeInsets.symmetric(
          horizontal: OrSpacing.x2,
          vertical: OrSpacing.x1,
        ),
        child: Row(
          children: [
            if (inspectorTab) ...[
              Expanded(
                child: _RightPanelTabButton(
                  keyName: 'editor-tab-inspector',
                  label: 'Inspector',
                  selected: selected == _RightPanelTab.inspector,
                  onTap: () => onSelected(_RightPanelTab.inspector),
                ),
              ),
              const SizedBox(width: OrSpacing.x1),
            ],
            Expanded(
              child: _RightPanelTabButton(
                keyName: 'editor-tab-assistant',
                label: 'Assistant',
                selected: selected == _RightPanelTab.assistant,
                busy: assistantBusy,
                onTap: () => onSelected(_RightPanelTab.assistant),
              ),
            ),
          ],
        ),
      ),
    );
  }
}

class _RightPanelTabButton extends StatelessWidget {
  const _RightPanelTabButton({
    required this.keyName,
    required this.label,
    required this.selected,
    required this.onTap,
    this.busy = false,
  });

  final String keyName;
  final String label;
  final bool selected;
  final VoidCallback onTap;
  final bool busy;

  @override
  Widget build(BuildContext context) {
    return Semantics(
      button: true,
      selected: selected,
      label: '$label panel',
      child: OrFocusRing(
        radius: OrRadii.small,
        child: InkWell(
          key: ValueKey(keyName),
          onTap: onTap,
          borderRadius: BorderRadius.circular(OrRadii.small),
          // A 28 px FLOOR and an ellipsised label, not a fixed 28 px box around
          // a label of any width. Measured 2026-12-08 on a 1440x900 window at the
          // largest text setting: `A RenderFlex overflowed by 34 pixels on the
          // right` inside `BoxConstraints(w=144.0, h=24.0)` — the tab's own label
          // was wider than the tab, so the name of the panel was the half that got
          // clipped. The ellipsis is the honest answer for a tab (its tooltip and
          // its semantics label carry the whole word); growing the tab instead
          // would let two labels take the rail's width from the content beside it.
          child: Container(
            constraints: const BoxConstraints(minHeight: 28),
            padding: const EdgeInsets.symmetric(vertical: OrSpacing.x1),
            decoration: BoxDecoration(
              color: selected ? OrColors.surfaceSelected : Colors.transparent,
              border: Border.all(
                color: selected ? OrColors.borderStrong : Colors.transparent,
              ),
              borderRadius: BorderRadius.circular(OrRadii.small),
            ),
            child: Row(
              mainAxisAlignment: MainAxisAlignment.center,
              children: [
                if (busy) ...[
                  const SizedBox(
                    width: 8,
                    height: 8,
                    child: CircularProgressIndicator(
                      strokeWidth: 1.4,
                      color: OrColors.ai,
                    ),
                  ),
                  const SizedBox(width: OrSpacing.x1),
                ],
                Flexible(
                  child: Text(
                    label,
                    maxLines: 1,
                    overflow: TextOverflow.ellipsis,
                    style: TextStyle(
                      color: selected ? OrColors.text : OrColors.textSecondary,
                      fontSize: OrType.tinySize,
                      fontWeight: selected ? FontWeight.w600 : FontWeight.w400,
                    ),
                  ),
                ),
              ],
            ),
          ),
        ),
      ),
    );
  }
}

/// The structural separator between the timeline and the rest of the shell.
///
/// Panel resizing is a prototype-reference behaviour, so this renders only a
/// 1 px rule. It deliberately paints no grip: a drag-looking control with no
/// resize handler is a dead affordance.
class _ResizeDivider extends StatelessWidget {
  const _ResizeDivider({required this.horizontal});

  final bool horizontal;

  @override
  Widget build(BuildContext context) {
    return Container(
      height: horizontal ? 1 : null,
      width: horizontal ? null : 1,
      color: OrColors.border,
    );
  }
}

String _shortToolLabel(String label) => switch (label) {
  'Stickers / Shapes' => 'Shapes',
  'Filters / Color' => 'Color',
  _ => label,
};

String _toolKey(String label) =>
    label.toLowerCase().replaceAll(' ', '-').replaceAll('/', '-');
