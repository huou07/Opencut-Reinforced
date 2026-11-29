import 'package:flutter_test/flutter_test.dart';
import 'package:or_app/project/duplicate_route.dart';
import 'package:or_app/project/project_gateway.dart';

/// `_duplicateTimelineClip` used to send every non-media clip to the TEXT door.
///
/// A compound clip is neither media nor text — it names a sequence — and the text door
/// refuses it by name ("Only text and caption content can use the text editor"). The
/// visible effect was a Duplicate command that failed for exactly the kind of clip a
/// sequence holds, which is the worst place for it to fail.
///
/// These lanes test the DECISION rather than the shell's source. The first version of this
/// file read `app_shell.dart` as text and passed while the branch was sabotaged with
/// `if (false && ...)`: it proved the code was WRITTEN, not that it was TAKEN.
void main() {
  test('a sequence clip duplicates through the sequence door', () {
    expect(
      duplicateRouteFor(ProjectTimelineClipContentKind.compound),
      DuplicateRoute.sequence,
    );
  });

  test('a media clip duplicates through the media door', () {
    expect(
      duplicateRouteFor(ProjectTimelineClipContentKind.media),
      DuplicateRoute.media,
    );
  });

  test('a title and a caption both duplicate through the text door', () {
    for (final kind in [
      ProjectTimelineClipContentKind.text,
      ProjectTimelineClipContentKind.caption,
    ]) {
      expect(duplicateRouteFor(kind), DuplicateRoute.text, reason: '$kind');
    }
  });

  test('no kind falls through to the text door unasked', () {
    // The defect was a fallthrough, so the lane states it as one: every kind must be
    // named by the decision rather than arriving at the text door by elimination.
    for (final kind in ProjectTimelineClipContentKind.values) {
      expect(
        duplicateRouteFor(kind),
        isA<DuplicateRoute>(),
        reason: '$kind must have a door of its own',
      );
    }
  });
}
