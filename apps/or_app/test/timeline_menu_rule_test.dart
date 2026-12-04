import 'package:flutter_test/flutter_test.dart';
import 'package:or_app/screens/timeline_edit_target.dart';
import 'package:or_app/screens/timeline_menu_rule.dart';

/// The lane's add menu, decided once.
///
/// The defect these lanes exist for has happened three times in this codebase in three
/// shapes: a control ABSENT at a level that could honour it (the marker inside a sequence),
/// a control that reached the ROOT while the panel drew a shot (the marker menu and every
/// clip edit before the scope existed), and a control present but inert with no session.
/// All three are one sentence — a control is drawn exactly when its handler exists — and
/// this is that sentence, in a function that can be proven without building a panel.
void main() {
  TimelineMenuItems items({
    TimelineEditTarget target = const TimelineEditTargetRoot(),
    bool hasTrackHandlers = true,
    bool hasTitle = true,
    bool hasCaption = true,
    bool hasSequenceClip = true,
    bool hasMarker = true,
    bool hasCaptionsFileHandlers = true,
  }) {
    return timelineMenuItems(
      target: target,
      hasTrackHandlers: hasTrackHandlers,
      hasTitle: hasTitle,
      hasCaption: hasCaption,
      hasSequenceClip: hasSequenceClip,
      hasMarker: hasMarker,
      hasCaptionsFileHandlers: hasCaptionsFileHandlers,
    );
  }

  test('a sequence offers a title, a caption and a marker it can honour', () {
    final found = items(target: const TimelineEditTargetSequence('shot-1'));
    expect(found.addTitle, isTrue);
    expect(found.addCaption, isTrue);
    expect(found.addMarker, isTrue);
    // Tracks are the timeline's own verbs, and a sequence IS a timeline.
    expect(found.addTextTrack, isTrue);
    expect(found.addCaptionTrack, isTrue);
  });

  test('the two things that genuinely cannot be scoped are root only', () {
    final shot = items(target: const TimelineEditTargetSequence('shot-1'));
    // A compound clip inside a shot would nest one level past the engine's ceiling.
    expect(shot.addSequenceClip, isFalse);
    // A subtitle FILE is the PROJECT's and neither verb takes a track.
    expect(shot.importCaptions, isFalse);
    expect(shot.exportCaptions, isFalse);

    final root = items();
    expect(root.addSequenceClip, isTrue);
    expect(root.importCaptions, isTrue);
    expect(root.exportCaptions, isTrue);
  });

  test('no handler means no item, at either level', () {
    final root = items(
      hasTrackHandlers: false,
      hasTitle: false,
      hasCaption: false,
      hasSequenceClip: false,
      hasMarker: false,
      hasCaptionsFileHandlers: false,
    );
    expect(root.isEmpty, isTrue);
    final shot = items(
      target: const TimelineEditTargetSequence('shot-1'),
      hasTrackHandlers: false,
      hasTitle: false,
      hasCaption: false,
      hasSequenceClip: false,
      hasMarker: false,
      hasCaptionsFileHandlers: false,
    );
    expect(shot.isEmpty, isTrue);
  });

  test('the dividers are drawn only around items that exist', () {
    // Tracks but nothing below them: no second divider.
    final tracksOnly = items(
      hasTitle: false,
      hasCaption: false,
      hasSequenceClip: false,
      hasMarker: false,
      hasCaptionsFileHandlers: false,
    );
    expect(tracksOnly.hasTrack, isTrue);
    expect(tracksOnly.hasBelowTracks, isFalse);

    // A marker but no track handlers: no first divider.
    final markerOnly = items(
      hasTrackHandlers: false,
      hasTitle: false,
      hasCaption: false,
      hasSequenceClip: false,
      hasCaptionsFileHandlers: false,
    );
    expect(markerOnly.hasTrack, isFalse);
    expect(markerOnly.hasBelowTracks, isTrue);
  });
}
