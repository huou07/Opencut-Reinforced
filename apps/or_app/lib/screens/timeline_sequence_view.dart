import 'dart:math' as math;

import '../project/project_gateway.dart';

/// A sequence's own timeline, in the shapes [EditorTimelinePanel] already draws.
///
/// The panel was built against the ROOT read model: `ProjectTimelineTracks` for the rows,
/// `Map<String, ProjectTimelineClipPage>` for the clips, `ProjectTimelineMarkerPage` for the
/// markers. A sequence arrives as ONE answer (`ProjectSequenceTimeline`) with its clips
/// already inside each track, so drawing a sequence in the panel means reshaping what the
/// engine already said — not teaching the panel a second data model.
///
/// Two things are deliberately NOT carried across:
///
/// * **buses.** A sequence holds none: the engine refuses a held timeline that states one,
///   because the flattening ignores it. A view that invented an empty bus list would be
///   saying "this sequence has no buses" and "nobody can see the ones it has" with the same
///   word, so the field stays empty and the mixer shows no groups — which is true.
/// * **the project revision.** A sequence's `projectRevision` is the project's, not the
///   sequence's, so it is copied through rather than invented.
class SequenceTimelineView {
  SequenceTimelineView._({
    required this.tracks,
    required this.clipPages,
    required this.markerPage,
  });

  /// The rows, as the panel's `tracks` input wants them.
  final ProjectTimelineTracks tracks;

  /// Each track's clips, as the panel's `clipPages` input wants them.
  ///
  /// Every page is COMPLETE rather than paged: a held sequence is bounded by one document,
  /// so the engine answers it whole and there is nothing further to load. The page says
  /// that with `totalCount == items.length`, which is what tells the panel not to show a
  /// "load more" row it would have nothing to fetch for.
  final Map<String, ProjectTimelineClipPage> clipPages;

  /// The markers the sequence carries.
  ///
  /// A sequence MAY be marked: `timeline.marker.add` is one of the verbs a sequence may run.
  /// This used to be `null` on the strength of a comment about `CompositionFrame::record`
  /// refusing a timeline that is not the project's own — a type that does not exist anywhere
  /// in this tree — so the panel hid its marker control and drew no markers for a shot, while
  /// the same operation worked from the terminal.
  final ProjectTimelineMarkerPage? markerPage;

  /// Reshapes one sequence answer for the panel.
  factory SequenceTimelineView.of(ProjectSequenceTimeline sequence) {
    final items = <ProjectTimelineTrack>[];
    final pages = <String, ProjectTimelineClipPage>{};
    for (final track in sequence.tracks) {
      items.add(
        ProjectTimelineTrack(
          trackId: track.trackId,
          kind: track.kind,
          clipCount: track.clips.length,
          state: track.state,
        ),
      );
      pages[track.trackId] = ProjectTimelineClipPage(
        projectId: sequence.projectId,
        projectInstanceId: sequence.projectInstanceId,
        projectRevision: BigInt.from(sequence.projectRevision),
        trackId: track.trackId,
        items: track.clips,
        totalCount: track.clips.length,
        offset: 0,
        limit: math.max(track.clips.length, 0),
        nextOffset: null,
      );
    }
    return SequenceTimelineView._(
      tracks: ProjectTimelineTracks(
        projectId: sequence.projectId,
        projectInstanceId: sequence.projectInstanceId,
        projectRevision: BigInt.from(sequence.projectRevision),
        items: items,
      ),
      clipPages: pages,
      markerPage: ProjectTimelineMarkerPage(
        projectId: sequence.projectId,
        projectInstanceId: sequence.projectInstanceId,
        projectRevision: BigInt.from(sequence.projectRevision),
        items: sequence.markers,
        totalCount: sequence.markers.length,
        offset: 0,
        limit: math.max(sequence.markers.length, 0),
        nextOffset: null,
      ),
    );
  }
}
