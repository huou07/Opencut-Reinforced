import 'project_gateway.dart';

/// One clip as the clipboard holds it.
///
/// A copied clip is its full content and settings plus its placement, not its
/// identity: pasting asks the command path to create a clip, so the snapshot
/// carries every clip-level property and the paste changes only timeline
/// position and target track.
class TimelineClipClipboard {
  const TimelineClipClipboard({
    required this.contentKind,
    required this.trackKind,
    required this.duration,
    required this.snapshot,
  });

  final ProjectTimelineClipContentKind contentKind;

  /// The kind of track the clip came from, so a paste cannot land a video clip
  /// on an audio track or an audio clip on a video track by accident.
  final ProjectTimelineTrackKind trackKind;
  final ProjectRationalTime duration;
  final ProjectTimelineClipSnapshot snapshot;

  bool get isMedia => contentKind == ProjectTimelineClipContentKind.media;

  static TimelineClipClipboard fromClip(
    ProjectTimelineClip clip, {
    required ProjectTimelineTrackKind trackKind,
    required ProjectTimelineClipSnapshot snapshot,
  }) => TimelineClipClipboard(
    contentKind: clip.contentKind,
    trackKind: trackKind,
    duration: clip.timelineDuration,
    snapshot: snapshot,
  );
}
