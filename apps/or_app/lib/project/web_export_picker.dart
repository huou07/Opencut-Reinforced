import 'package:web/web.dart' as web;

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
/// which reads the file — or packs a PNG-sequence folder into one ZIP — through
/// the route that answers only this surface's exports.
class WebExportPicker implements ProjectFilePicker {
  WebExportPicker({RemoteProjectTransport? transport})
    : _transport = transport ?? WebSurfaceTransport();

  final RemoteProjectTransport _transport;

  /// The host owns the files, but the host process can still create and open a
  /// project at a path the person types here. The native file dialog is what a
  /// page lacks, not project lifecycle.
  @override
  bool get isSupported => true;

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
    final destination = '$directory$separator$suggestedName';
    // A browser has no folder chooser and keeps no delivery memory across a
    // reload. Give each sequence its own folder so a later export never lands in
    // a filled folder the writer refuses.
    if (profile.writesDirectory) {
      return '$destination-${DateTime.now().toUtc().millisecondsSinceEpoch}';
    }
    return destination;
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
  /// Asks for a project path on the host.
  ///
  /// The browser cannot browse the host's filesystem, so the real host path is
  /// the one input a browser dialog can collect. The host validates the path
  /// itself and answers with its own project error when it is not a project.
  @override
  Future<String?> openProjectPath() async {
    final value = web.window.prompt(
      'Open a project on the host — enter the full path to a .orproj file:',
      '',
    );
    final path = value?.trim() ?? '';
    return path.isEmpty ? null : path;
  }

  @override
  Future<String> restoreRecentProject(
    String path, {
    String? documentUri,
  }) async => path;

  @override
  String? projectDocumentUriFor(String path) => null;

  @override
  Future<List<String>> openMediaSources() async {
    final value = web.window.prompt(
      'Enter the replacement media file path on the host:',
      '',
    );
    final path = value?.trim() ?? '';
    return path.isEmpty ? const [] : [path];
  }

  @override
  Future<List<String>> openMediaFolderSources() async {
    final value = web.window.prompt(
      'Import media from a host folder — enter the full folder path:',
      '',
    );
    final folder = value?.trim() ?? '';
    if (folder.isEmpty) return const [];
    final answer = await _transport.post('/api/media/folder', {'path': folder});
    final paths = answer['paths'];
    if (paths is! List) return const [];
    return [
      for (final path in paths)
        if (path is String && path.isNotEmpty) path,
    ];
  }

  /// Asks where on the host the new project should be written.
  ///
  /// The host supplies the starting directory so a browser never has to guess the
  /// user's home, and the person can still edit the absolute path before creating.
  @override
  Future<String?> saveProjectPath({required String suggestedName}) async {
    var initial = 'OR Projects/$suggestedName';
    try {
      final answer = await _transport.get(
        '/api/projects/suggested-path?name=${Uri.encodeQueryComponent(suggestedName)}',
      );
      final path = answer['path'];
      if (path is String && path.isNotEmpty) initial = path;
    } catch (_) {}
    final value = web.window.prompt(
      'Save this project on the host — enter the full path:',
      initial,
    );
    final path = value?.trim() ?? '';
    return path.isEmpty ? null : path;
  }

  /// Asks for a caption file on the host: a browser cannot browse the host disk,
  /// but it can name the file the host should read.
  @override
  Future<String?> openCaptionFile() async {
    final value = web.window.prompt(
      'Open captions on the host — enter the full path to a .srt or .vtt file:',
      '',
    );
    final path = value?.trim() ?? '';
    return path.isEmpty ? null : path;
  }

  @override
  Future<String?> openTimelineFile() async {
    final value = web.window.prompt(
      'Import a timeline on the host — enter the full path to an .otio file:',
      '',
    );
    final path = value?.trim() ?? '';
    return path.isEmpty ? null : path;
  }

  /// Asks for a host folder and has the host list its files. The relink matcher
  /// compares these paths against every missing source, so the page does not need
  /// to walk the folder or turn it into file URIs.
  @override
  Future<List<String>> openMediaFolderPaths() async {
    final value = web.window.prompt(
      'Relink missing media from a host folder — enter the full folder path:',
      '',
    );
    final folder = value?.trim() ?? '';
    if (folder.isEmpty) return const [];
    final answer = await _transport.post('/api/media/folder', {'path': folder});
    final paths = answer['paths'];
    if (paths is! List) return const [];
    return [
      for (final path in paths)
        if (path is String && path.isNotEmpty) path,
    ];
  }

  @override
  Future<String?> openCompanionInput({
    required String label,
    required List<String> extensions,
  }) async {
    // A browser cannot open the host's file dialog, but the companion job runs
    // beside the project on the host. Asking for the full host path is the same
    // door the caption and OTIO pickers use, and a 3D or motion source file is
    // already a file on that machine.
    final hints = extensions.isEmpty
        ? ''
        : ' (${extensions.map((extension) => '.$extension').join(', ')})';
    final value = web.window.prompt(
      'Choose the $label file on the host — enter its full path$hints:',
      '',
    );
    final path = value?.trim() ?? '';
    return path.isEmpty ? null : path;
  }

  @override
  Future<void> cleanupCaptionFile(String path) async {}

  /// Suggests a path beside the open project, just as export does, and then lets
  /// the person name the host path for the caption file.
  @override
  Future<String?> saveCaptionPath({required String suggestedName}) async {
    var defaultPath = suggestedName;
    try {
      final session = await _transport.get('/api/session');
      final path = session['path'];
      if (path is String && path.isNotEmpty) {
        final separator = path.contains('\\') && !path.contains('/')
            ? '\\'
            : '/';
        final slash = path.lastIndexOf(separator);
        if (slash > 0) {
          defaultPath = '${path.substring(0, slash)}$separator$suggestedName';
        }
      }
    } on Object {
      // Without a project path the prompt still lets the person type an absolute
      // caption destination.
    }
    final value = web.window.prompt(
      'Save captions on the host — enter the full output path:',
      defaultPath,
    );
    final captionPath = value?.trim() ?? '';
    return captionPath.isEmpty ? null : captionPath;
  }

  @override
  Future<void> publishCaptionPath(String path) async {}

  @override
  Future<void> discardCaptionPath(String path) async {}
}

/// The factory the picker seam calls when the app runs in a browser.
ProjectFilePicker createWebExportPicker() => WebExportPicker();
