import 'project_gateway.dart';

/// What a Duplicate command has to call for a given clip.
///
/// A clip's kind decides the DOOR, not the details: media needs its source range and its
/// media item, a sequence clip needs the sequence it names, and text/caption need the
/// words and the formatting. `_duplicateTimelineClip` used to treat "not media" as "text",
/// which is right for two of the four kinds and wrong for the compound clip that the
/// drill-in exists to work on — the text door refuses it by name, so Duplicate failed on
/// exactly the clips a sequence holds.
///
/// Extracted as a pure value so the decision is testable without a Rust host: a lane that
/// reads the shell's source can only prove the branch is WRITTEN, which is not the same as
/// proving it is TAKEN.
enum DuplicateRoute {
  /// A media clip: re-insert it with its own source range.
  media,

  /// A compound clip: re-insert it naming the sequence it draws.
  sequence,

  /// A text or caption clip: re-insert it with its words and formatting.
  text,
}

/// The door a duplicate of [kind] must go through.
DuplicateRoute duplicateRouteFor(ProjectTimelineClipContentKind kind) =>
    switch (kind) {
      ProjectTimelineClipContentKind.media => DuplicateRoute.media,
      ProjectTimelineClipContentKind.compound => DuplicateRoute.sequence,
      ProjectTimelineClipContentKind.text ||
      ProjectTimelineClipContentKind.caption => DuplicateRoute.text,
    };
