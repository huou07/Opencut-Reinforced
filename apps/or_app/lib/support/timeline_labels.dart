import '../project/project_gateway.dart';

/// The name a person reads for each track: `V1`, `A2`, `T1`, `C3`.
///
/// One rule for every surface that has to name a track — the timeline's clip
/// tooltip, the insert dialog's target picker, the music dialog's "lower music
/// under" list — because two spellings of the same track is how a control comes
/// to say `track 3f9a1c02` in one place and `A1` in another. It lives here, away
/// from `screens/`, so a `production/` dialog can use it without importing a
/// screen.
Map<String, String> timelineTrackLabels(List<ProjectTimelineTrack> tracks) {
  var video = 0;
  var audio = 0;
  var text = 0;
  var caption = 0;
  return {
    for (final track in tracks)
      track.trackId: switch (track.kind) {
        ProjectTimelineTrackKind.video => 'V${++video}',
        ProjectTimelineTrackKind.audio => 'A${++audio}',
        ProjectTimelineTrackKind.text => 'T${++text}',
        ProjectTimelineTrackKind.caption => 'C${++caption}',
      },
  };
}
