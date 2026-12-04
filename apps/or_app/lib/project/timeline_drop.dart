import 'project_gateway.dart';

/// A drop's landing position as the typed time the timeline commands take.
///
/// Milliseconds, because that is the resolution a gesture has: a drag reports
/// whole pixels, and at 64 px per second over a lane the sub-pixel position is
/// meaningless. Null for a gesture that did not land on a lane, or landed at a
/// time that is not a position — the caller appends rather than placing a clip
/// at a moment nobody named.
ProjectRationalTime? droppedTimelineStart(double? seconds) {
  if (seconds == null || !seconds.isFinite || seconds < 0) return null;
  return ProjectRationalTime.tryParse('${(seconds * 1000).round()}/1000');
}

/// The edit mode a drop must use, given where it landed.
///
/// A landing goes in `overwrite`, because the gesture named a moment that may be
/// the middle of an existing clip and the engine splits what it lands in. The
/// default `insert` refuses an overlap outright, so a card dropped on top of a
/// clip would be rejected for doing what it was asked. A drop with no landing
/// appends, and appending cannot overlap the content end by definition.
String? insertModeForDrop(ProjectRationalTime? landing) =>
    landing == null ? null : 'overwrite';
