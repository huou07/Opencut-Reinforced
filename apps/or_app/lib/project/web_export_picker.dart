import 'project_file_picker.dart';
import 'export_profile.dart';
import 'remote_project_gateway.dart';
import 'web_surface_transport.dart';

/// The picker a browser has: an export destination, and nothing else.
///
/// A browser cannot hand the host a native path: its file picker yields bytes in
/// the sandbox, not a file the encoder can open. So projects are opened from the
/// host's own window, and the one path this picker can answer is where an export
/// should be written — a directory the host already owns.
///
/// The destination is the project's own folder. That is predictable (the file lands
/// beside the project), needs no second dialog in a page that has no folder picker,
/// and the finished export is handed back through the receipt's Download action,
/// which reads the file through the route that answers only this surface's exports.
class WebExportPicker implements ProjectFilePicker {
  WebExportPicker({RemoteProjectTransport? transport})
    : _transport = transport ?? WebSurfaceTransport();

  final RemoteProjectTransport _transport;

  /// Export is the only thing a page can pick: everything else needs a native path.
  @override
  bool get isSupported => false;

  @override
  bool get supportsMediaImport => true;

  @override
  bool get supportsExport => true;

  /// A destination beside the project file on the host.
  ///
  /// A host that opened a project from bytes has no path, and a page has no other
  /// host directory it can name: answering null leaves the export unstarted rather
  /// than writing to a folder the person did not choose.
  @override
  Future<String?> saveExportPath({
    required String suggestedName,
    required ExportProfile profile,
  }) async {
    final Map<String, Object?> session;
    try {
      session = await _transport.get('/api/session');
    } catch (_) {
      return null;
    }
    final path = session['path'];
    if (path is! String || path.isEmpty) return null;
    final separator = path.contains('\\') && !path.contains('/') ? '\\' : '/';
    final slash = path.lastIndexOf(separator);
    if (slash <= 0) return null;
    final directory = path.substring(0, slash);
    return '$directory$separator$suggestedName';
  }

  /// The host wrote the file where it was asked to. There is nothing to publish,
  /// and nothing to discard: the page cannot move or remove host files, and the
  /// engine already removes a failed write's own staging.
  @override
  Future<void> publishExportPath(String path) async {}

  @override
  Future<void> discardExportPath(String path) async {}

  @override
  Future<void> cancelExportPublish(String path) async {}

  @override
  Future<ProjectFileSyncResult?> synchronizeProjectPath(String path) async =>
      null;

  // Everything below needs a native file picker the page does not have. Each
  // throws rather than answering an empty list, because a caller that received
  // "no files" would report a cancel instead of naming the missing capability.
  @override
  Future<String?> openProjectPath() async =>
      _unsupported('open a project path');

  @override
  Future<String> restoreRecentProject(
    String path, {
    String? documentUri,
  }) async => _unsupported('restore a project from a host path');

  @override
  String? projectDocumentUriFor(String path) => null;

  @override
  Future<List<String>> openMediaSources() async =>
      _unsupported('pick media on the host');

  @override
  Future<List<String>> openMediaFolderSources() async =>
      _unsupported('pick a media folder on the host');

  @override
  Future<String?> saveProjectPath({required String suggestedName}) async =>
      _unsupported('choose where the host saves a project');

  @override
  Future<String?> openCaptionFile() async =>
      _unsupported('pick a caption file on the host');

  @override
  Future<String?> openTimelineFile() async =>
      _unsupported('pick a timeline on the host');

  @override
  Future<List<String>> openMediaFolderPaths() async =>
      _unsupported('list a host folder for relinking');

  @override
  Future<String?> openCompanionInput({
    required String label,
    required List<String> extensions,
  }) async => _unsupported('pick $label on the host');

  @override
  Future<void> cleanupCaptionFile(String path) async {}

  @override
  Future<String?> saveCaptionPath({required String suggestedName}) async =>
      _unsupported('choose where the host saves captions');

  @override
  Future<void> publishCaptionPath(String path) async {}

  @override
  Future<void> discardCaptionPath(String path) async {}
}

/// A refusal, not an empty answer: the caller must learn that the capability is
/// absent rather than believe the person cancelled a picker.
Future<T> _unsupported<T>(String action) =>
    Future<T>.error(UnsupportedError('a browser cannot $action'));

/// The factory the picker seam calls when the app runs in a browser.
ProjectFilePicker createWebExportPicker() => WebExportPicker();
