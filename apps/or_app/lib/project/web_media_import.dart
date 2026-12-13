import 'dart:typed_data';

import 'project_gateway.dart';

/// A gateway that can import media whose bytes came from the browser.
///
/// The desktop picker answers host paths, and a page has none: file bytes reach
/// the page from the person's own disk, and the host adopts them by writing them
/// beside the project and running its own import. This interface is the seam for
/// that one shape, so the shell can offer the import without knowing whether it
/// is talking to the window's core or to a host over HTTP.
abstract interface class WebMediaImportGateway {
  /// Uploads one file and imports it, answering with the summary after it.
  Future<ProjectActionResult> importUploadedMedia(
    ProjectSessionHandle session,
    ProjectReadModel current,
    String name,
    Uint8List bytes,
  );
}
