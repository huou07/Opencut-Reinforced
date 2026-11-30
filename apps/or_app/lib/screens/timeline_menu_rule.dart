import 'timeline_edit_target.dart';

/// Which items the lane's add menu draws, at the level the lane is drawing.
///
/// A pure rule rather than conditions inline in the widget, because the defect it guards
/// against has now happened three times in this codebase in three shapes: a control ABSENT at
/// a level that could honour it (the marker inside a sequence), a control that reached the
/// ROOT while the panel drew a shot (the marker menu, and every clip edit before the scope),
/// and a control present but inert with no session. All three are one sentence — a control is
/// drawn exactly when its handler exists — and a sentence that lives in a widget is a
/// sentence that gets one branch at a time.
///
/// The rule is deliberately about HANDLERS and not about kinds. "May a sequence hold a
/// caption?" is the engine's question (`(Caption, Caption)` is one of the four legal pairs),
/// and a menu that re-derived it would be a second copy of that answer. The screen passes a
/// handler for the level it drew and this decides whether to offer it.
class TimelineMenuItems {
  const TimelineMenuItems({
    required this.addVideoTrack,
    required this.addAudioTrack,
    required this.addTextTrack,
    required this.addCaptionTrack,
    required this.addTitle,
    required this.addCaption,
    required this.addSequenceClip,
    required this.addMarker,
    required this.importCaptions,
    required this.exportCaptions,
  });

  final bool addVideoTrack;
  final bool addAudioTrack;
  final bool addTextTrack;
  final bool addCaptionTrack;

  /// Writes a title into the timeline this lane DRAWING, at the playhead.
  final bool addTitle;

  /// Writes a caption into the timeline this lane is drawing, at the playhead.
  final bool addCaption;

  /// Places a compound clip. Root only, because a compound clip may not nest deeper than the
  /// engine's ceiling and the screen does not offer a door for it at that level.
  final bool addSequenceClip;

  /// Records a marker on whichever timeline this lane is drawing.
  final bool addMarker;

  /// Reads or writes the PROJECT's subtitle file, which takes no track — so it cannot be a
  /// scoped operation and is root only.
  final bool importCaptions;
  final bool exportCaptions;

  /// Whether any track item is offered, so the divider before the clip items is drawn only
  /// when there is something above it.
  bool get hasTrack {
    return addVideoTrack || addAudioTrack || addTextTrack || addCaptionTrack;
  }

  /// Whether any clip, marker or subtitle item is offered.
  bool get hasBelowTracks {
    return addTitle ||
        addCaption ||
        addSequenceClip ||
        addMarker ||
        importCaptions ||
        exportCaptions;
  }

  /// Whether the menu has anything at all. A plus button that opens an empty menu is worse
  /// than no button.
  bool get isEmpty => !hasTrack && !hasBelowTracks;
}

/// The items the menu draws for a lane drawing [target].
///
/// [hasTitle], [hasCaption], [hasSequenceClip] and [hasMarker] say whether the screen handed
/// the lane a handler for that act at THIS level; the target decides only the two items that
/// genuinely cannot be scoped.
TimelineMenuItems timelineMenuItems({
  required TimelineEditTarget target,
  required bool hasTrackHandlers,
  required bool hasTitle,
  required bool hasCaption,
  required bool hasSequenceClip,
  required bool hasMarker,
  required bool hasCaptionsFileHandlers,
}) {
  final root = target.isRoot;
  return TimelineMenuItems(
    addVideoTrack: hasTrackHandlers,
    addAudioTrack: hasTrackHandlers,
    addTextTrack: hasTrackHandlers,
    addCaptionTrack: hasTrackHandlers,
    addTitle: hasTitle,
    // A caption is offered at a level that can put one there. The panel hid it at both
    // levels and the CAPABILITY said a sequence could hold one, so the absence was a
    // comment about the BRIDGE that outlived the bridge defect.
    addCaption: hasCaption,
    // A compound clip inside a shot would nest one level deeper than the ceiling allows, and
    // the engine refuses it — so the control is not offered at that level rather than offered
    // and refused.
    addSequenceClip: root && hasSequenceClip,
    addMarker: hasMarker,
    // A subtitle FILE is the project's, and neither verb takes a track.
    importCaptions: root && hasCaptionsFileHandlers,
    exportCaptions: root && hasCaptionsFileHandlers,
  );
}
