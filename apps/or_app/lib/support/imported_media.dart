import '../project/project_gateway.dart';
import 'file_name.dart';

/// The library item a workflow just imported, and how long of it to place.
///
/// Both rules were written twice — once in `production/music_dialog.dart` and
/// once in `production/voiceover_service.dart` — because both workflows import a
/// file they synthesised and then have to find it again to put it on a track. Two
/// copies of a lookup that decides WHICH item gets placed is the shape that lets
/// one workflow pick the right take and the other pick the take before it, so the
/// rule lives here.

/// The most recent library item that came from [path].
///
/// The newest page is searched first, and within it the items in reverse, because
/// a workflow that synthesised the file itself is asking about the import it just
/// made. A project with more than [pageLimit] items only ever needs the last page
/// for that reason — the import is at the end — and reading the whole library to
/// find it would be a page loop for nothing.
Future<ProjectMediaItem?> findImportedMedia(
  ProjectGateway gateway,
  ProjectSessionHandle session,
  String path, {
  int pageLimit = 100,
}) async {
  var page = await gateway.listMediaPage(session, offset: 0, limit: pageLimit);
  if (page.totalCount > pageLimit) {
    page = await gateway.listMediaPage(
      session,
      offset: page.totalCount - pageLimit,
      limit: pageLimit,
    );
  }
  final expected = Uri.file(path).toString();
  final name = fileNameOf(path);
  for (final item in page.items.reversed) {
    if (item.sourceUri == expected ||
        item.sourceUri.endsWith(name) ||
        (Uri.tryParse(item.sourceUri)?.toFilePath() == path)) {
      return item;
    }
  }
  return null;
}

/// How many milliseconds of [media] to place, given what the generator measured.
///
/// The media's own duration wins when it is shorter: a narrator's take can read
/// longer than the file that was written, and placing the longer number asks the
/// timeline for frames the file does not have.
int mediaPlacementMs(ProjectMediaItem media, int measuredMs) {
  final duration = media.firstAudioDuration ?? media.containerDuration;
  if (duration == null || duration.denominator == 0) return measuredMs;
  final mediaMs =
      (duration.numerator * BigInt.from(1000)) ~/
      BigInt.from(duration.denominator);
  if (mediaMs <= BigInt.zero) return measuredMs;
  return mediaMs.toInt() < measuredMs ? mediaMs.toInt() : measuredMs;
}
