import '../project/project_gateway.dart';

/// Whether a track paints a picture on the preview canvas and therefore has a
/// compositing layer.
///
/// Audio tracks carry sound only, so they have no layer number and no layer
/// control. Video, text and caption tracks all draw in the visual stack.
bool timelineTrackHasLayer(ProjectTimelineTrackKind kind) =>
    kind != ProjectTimelineTrackKind.audio;

/// The 1-based layer number shown to a person for [trackId].
///
/// The Rust core keeps tracks as an ordered list: the first visual track is
/// drawn at the bottom (layer 1) and each later visual track composites over
/// the one before it. The command that changes that order (`timeline.track.move`)
/// takes a 0-based index in the FULL track list, including audio tracks, so the
/// UI maps the visual rank to a 1-based label here and computes the global move
/// target below.
///
/// Returns null for an audio track, or a track that is not in [tracks].
int? timelineTrackLayerNumber(
  List<ProjectTimelineTrack> tracks,
  String trackId,
) {
  var layer = 0;
  for (final track in tracks) {
    if (!timelineTrackHasLayer(track.kind)) continue;
    layer += 1;
    if (track.trackId == trackId) return layer;
  }
  return null;
}

/// How many visual tracks the timeline holds, which is also the highest layer.
int timelineLayerCount(List<ProjectTimelineTrack> tracks) =>
    tracks.where((track) => timelineTrackHasLayer(track.kind)).length;

/// The `to_index` for `timeline.track.move` that moves [trackId] by [delta]
/// layers: `+1` raises it one layer (renders on top of the next visual track),
/// `-1` lowers it one layer. Returns null at the boundary, for audio tracks, or
/// when the track is unknown.
///
/// The move swaps with the adjacent VISUAL track, skipping any audio tracks
/// between them. Audio tracks have no layer and are never reordered by a layer
/// edit.
int? timelineTrackLayerTargetIndex(
  List<ProjectTimelineTrack> tracks,
  String trackId,
  int delta,
) {
  if (delta == 0) return null;
  final currentIndex = tracks.indexWhere((track) => track.trackId == trackId);
  if (currentIndex < 0) return null;
  if (!timelineTrackHasLayer(tracks[currentIndex].kind)) return null;
  final visualIndices = <int>[
    for (var index = 0; index < tracks.length; index += 1)
      if (timelineTrackHasLayer(tracks[index].kind)) index,
  ];
  final visualPosition = visualIndices.indexOf(currentIndex);
  if (visualPosition < 0) return null;
  final targetVisualPosition = visualPosition + delta;
  if (targetVisualPosition < 0 ||
      targetVisualPosition >= visualIndices.length) {
    return null;
  }
  return visualIndices[targetVisualPosition];
}

/// The track list after moving [trackId] to [toIndex], used to keep a track
/// sheet's stepper in step with an accepted move without waiting for a rebuild.
List<ProjectTimelineTrack> timelineTracksMoved(
  List<ProjectTimelineTrack> tracks,
  String trackId,
  int toIndex,
) {
  final fromIndex = tracks.indexWhere((track) => track.trackId == trackId);
  if (fromIndex < 0 || toIndex < 0 || toIndex >= tracks.length) {
    return List<ProjectTimelineTrack>.of(tracks);
  }
  final next = List<ProjectTimelineTrack>.of(tracks);
  final moved = next.removeAt(fromIndex);
  next.insert(toIndex, moved);
  return next;
}
