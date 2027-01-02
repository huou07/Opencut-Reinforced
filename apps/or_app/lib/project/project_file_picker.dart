import 'dart:io';

import 'package:file_selector/file_selector.dart';
import 'package:flutter/foundation.dart' show kIsWeb;
import 'package:flutter/services.dart';

import 'export_profile.dart';
import 'web_export_picker_stub.dart'
    if (dart.library.js_interop) 'web_export_picker.dart'
    as web_picker;

abstract interface class ProjectFilePicker {
  bool get isSupported;
  bool get supportsMediaImport;
  bool get supportsExport;
  Future<String?> openProjectPath();
  Future<String> restoreRecentProject(String path, {String? documentUri});
  String? projectDocumentUriFor(String path);
  Future<List<String>> openMediaSources();
  Future<List<String>> openMediaFolderSources();
  Future<String?> saveProjectPath({required String suggestedName});
  Future<String?> saveExportPath({
    required String suggestedName,
    required ExportProfile profile,
  });
  Future<String?> openCaptionFile();

  /// Asks for an OpenTimelineIO timeline.
  ///
  /// The path names a file on the machine running the window; importing it reads
  /// the cut and adds the media it can resolve from this host.
  Future<String?> openTimelineFile();

  /// Asks for the one file a companion job cannot run without.
  ///
  /// The file is used where it is: OR never copies a source the person owns.
  /// The files in a folder a person picks, as native paths.
  ///
  /// Separate from `openMediaFolderSources`, which walks the folder for IMPORT and
  /// returns sources to add. Relinking needs the folder's CONTENTS to match against
  /// sources already in the project, and it needs them as paths — a batch that had
  /// to re-derive them from URIs would be doing the picker's work again.
  Future<List<String>> openMediaFolderPaths();

  Future<String?> openCompanionInput({
    required String label,
    required List<String> extensions,
  });
  Future<void> cleanupCaptionFile(String path);
  Future<String?> saveCaptionPath({required String suggestedName});
  Future<void> publishCaptionPath(String path);
  Future<void> discardCaptionPath(String path);
  Future<void> publishExportPath(String path);
  Future<void> discardExportPath(String path);
  Future<void> cancelExportPublish(String path);
  Future<ProjectFileSyncResult?> synchronizeProjectPath(String path);
}

const _maxMediaFolderSources = 64;
const _folderMediaExtensions = {
  // Vector artwork is rasterised by the app on import, so it belongs in the
  // folder pass: a project folder full of logos should not need a second trip
  // through the picker.
  'svg',
  'png',
  'jpg',
  'jpeg',
  'webp',
  'tif',
  'tiff',
  'exr',
  'mp4',
  'm4v',
  'm4a',
  'mov',
  'mkv',
  'webm',
  'wav',
  'mp3',
  'ogg',
  'flac',
  'aiff',
  'aif',
  'avi',
  '3gp',
  'mka',
  'opus',
};

/// Returns a stable, bounded list of supported media files under a folder.
/// Every file under a folder, as native paths, for MATCHING against the project.
///
/// The walk is the same one `enumerateMediaFolderSources` does, and it is bounded
/// the same way, because a person may pick their home folder. A walk that reaches
/// the bound returns what it has: the caller relinks what matched and leaves the
/// rest alone with a reason, which is why this can be a plain list — the failure a
/// bound would hide is "nothing matched", and that is reported per source rather
/// than as a claim about the folder.
Future<List<String>> enumerateMediaFolderPaths(
  Directory directory, {
  int maxEntries = 4000,
}) async {
  final paths = <String>[];
  try {
    await for (final entity in directory.list(
      recursive: true,
      followLinks: false,
    )) {
      if (entity is! File) continue;
      // A host metadata file (`.DS_Store`, `Thumbs.db`, `desktop.ini`,
      // AppleDouble `._*`, …) is not a media candidate: a folder the person
      // picked for relinking must not offer it to the matcher.
      final name = entity.uri.pathSegments.isEmpty
          ? entity.path
          : entity.uri.pathSegments.last;
      if (isHostMetadataMediaName(name)) continue;
      paths.add(entity.path);
      if (paths.length >= maxEntries) break;
    }
  } on FileSystemException {
    return paths;
  }
  return paths;
}

/// OS metadata a folder carries that a scan must skip: Finder/AppleDouble on
/// macOS, Explorer/Recycle Bin on Windows (`Thumbs.db`, `desktop.ini`,
/// `$RECYCLE.BIN`, `System Volume Information`), matching the Rust adapter's
/// `is_host_metadata_name`.
///
/// On case-insensitive volumes (APFS, NTFS) `.DS_Store`/`.ds_store` are one
/// file, so the comparison is case-insensitive.
bool isHostMetadataMediaName(String name) {
  final lower = name.toLowerCase();
  return lower == '.ds_store' ||
      lower == '.spotlight-v100' ||
      lower == '.trashes' ||
      lower == '.fseventsd' ||
      lower == '.temporaryitems' ||
      lower == 'thumbs.db' ||
      lower == 'ehthumbs.db' ||
      lower == 'desktop.ini' ||
      lower == '\$recycle.bin' ||
      lower == 'system volume information' ||
      lower.startsWith('._') ||
      lower.startsWith('.~') ||
      lower.startsWith('thumbs.db:');
}

/// Names that collide when folded case-insensitively (APFS default), sorted.
///
/// A `Clip.mp4` / `clip.mp4` pair cannot both exist in one macOS folder; the
/// import refuses the ambiguous pair instead of silently overwriting one.
List<String> apfsCaseCollisions(Iterable<String> names) {
  final folded = <String, Set<String>>{};
  for (final name in names) {
    if (isHostMetadataMediaName(name)) continue;
    folded.putIfAbsent(name.toLowerCase(), () => <String>{}).add(name);
  }
  final offensions = <String>[];
  folded.forEach((_, variants) {
    if (variants.length > 1) {
      final sorted = variants.toList()..sort();
      offensions.add('${sorted[0]} / ${sorted[1]}');
    }
  });
  offensions.sort();
  return offensions;
}

Future<List<String>> enumerateMediaFolderSources(Directory directory) async {
  final sources = <String>[];
  final mediaNames = <String>[];
  try {
    await for (final entity in directory.list(
      recursive: true,
      followLinks: false,
    )) {
      if (entity is! File) continue;
      final name = entity.uri.pathSegments.isEmpty
          ? entity.path
          : entity.uri.pathSegments.last;
      if (isHostMetadataMediaName(name)) continue;
      final extension = name.contains('.')
          ? name.split('.').last.toLowerCase()
          : '';
      if (!_folderMediaExtensions.contains(extension)) continue;
      mediaNames.add(name);
      sources.add(entity.absolute.path);
      if (sources.length > _maxMediaFolderSources) {
        throw const ProjectSafStorageException(
          'This folder contains more than 64 supported media files. Choose a smaller folder.',
        );
      }
    }
  } on ProjectSafStorageException {
    rethrow;
  } on FileSystemException {
    throw const ProjectSafStorageException(
      'The selected media folder could not be read.',
    );
  }
  final collisions = apfsCaseCollisions(mediaNames);
  if (collisions.isNotEmpty) {
    throw ProjectSafStorageException(
      'This folder has media names that differ only by upper/lower case '
      '(${collisions.take(3).join(', ')}), which macOS treats as one file. '
      'Rename them so each name is unique, then import again.',
    );
  }
  sources.sort((left, right) {
    final folded = left.toLowerCase().compareTo(right.toLowerCase());
    return folded == 0 ? left.compareTo(right) : folded;
  });
  if (sources.isEmpty) {
    throw const ProjectSafStorageException(
      'No supported media files were found in the selected folder.',
    );
  }
  return List.unmodifiable(sources);
}

class ProjectFileSyncResult {
  const ProjectFileSyncResult({required this.verified});

  final bool verified;
}

/// What a save that reached the device but not the document says.
///
/// One sentence, because three places report it: the platform channel's own code
/// map below, and two catch-alls in `lib/shell/app_shell.dart` for a throw the
/// picker did not classify. Three copies of a sentence is three chances to
/// disagree about what happened to somebody's save.
/// What a cancelled save of an exported file says, in both places that ask.
const exportLocationUnavailableSentence =
    'An output location could not be selected.';

const projectSyncFailedSentence =
    'The project is saved on this device, but could not be synchronized to the '
    'selected document.';

class ProjectSafStorageException implements Exception {
  const ProjectSafStorageException(this.message);

  final String message;
}

class FileSelectorProjectPicker implements ProjectFilePicker {
  const FileSelectorProjectPicker();

  static const _macFileAccessChannel = MethodChannel('or_macos_file_access');

  static const _projectType = XTypeGroup(
    label: 'Opencut Reinforced project',
    extensions: ['orproj'],
  );
  static const _captionType = XTypeGroup(
    label: 'SubRip or WebVTT captions',
    extensions: ['srt', 'vtt'],
  );

  static const _timelineType = XTypeGroup(
    label: 'OpenTimelineIO timelines',
    extensions: ['otio'],
  );

  @override
  // `kIsWeb` first, and not because the browser is one of the three: `Platform`
  // itself throws `Unsupported operation: Platform._operatingSystem` there, and a
  // getter that threw while the shell was being built turned the page blank
  // (measured 2026-12-13, `flutter run -d web-server`).
  bool get isSupported =>
      !kIsWeb && (Platform.isMacOS || Platform.isWindows || Platform.isLinux);

  @override
  bool get supportsMediaImport => isSupported;

  @override
  bool get supportsExport => isSupported;

  @override
  Future<String?> openProjectPath() async {
    if (!isSupported) return null;
    if (Platform.isMacOS) {
      await _restoreMacFileAccess();
      return _invokeMacFileAccess<String>('openProject');
    }
    final file = await openFile(acceptedTypeGroups: [_projectType]);
    return file?.path;
  }

  @override
  Future<String> restoreRecentProject(
    String path, {
    String? documentUri,
  }) async {
    await _restoreMacFileAccess();
    return path;
  }

  @override
  String? projectDocumentUriFor(String path) => null;

  @override
  Future<List<String>> openMediaSources() async {
    if (!isSupported) return const [];
    if (Platform.isMacOS) return _invokeMacFileAccessList('openMedia');
    final files = await openFiles();
    return files.map((file) => file.path).toList(growable: false);
  }

  @override
  Future<List<String>> openMediaFolderSources() async {
    final path = await _pickMediaFolder();
    if (path == null) return const [];
    return enumerateMediaFolderSources(Directory(path));
  }

  @override
  Future<List<String>> openMediaFolderPaths() async {
    final path = await _pickMediaFolder();
    if (path == null) return const [];
    return enumerateMediaFolderPaths(Directory(path));
  }

  /// The one place a media folder is chosen, so the two callers cannot diverge in
  /// which dialog they open or whether one asks for a confirmation the other does
  /// not.
  Future<String?> _pickMediaFolder() async {
    if (!isSupported) return null;
    return Platform.isMacOS
        ? await _invokeMacFileAccess<String>('openMediaFolder')
        : await getDirectoryPath(confirmButtonText: 'Import Folder');
  }

  @override
  Future<String?> openCompanionInput({
    required String label,
    required List<String> extensions,
  }) async {
    if (!isSupported) return null;
    if (Platform.isMacOS) {
      await _restoreMacFileAccess();
      return _invokeMacFileAccess<String>('openCompanionInput', {
        'label': label,
        'extensions': extensions,
      });
    }
    final file = extensions.isEmpty
        ? await openFile()
        : await openFile(
            acceptedTypeGroups: [
              XTypeGroup(label: label, extensions: extensions),
            ],
          );
    return file?.path;
  }

  @override
  Future<String?> saveProjectPath({required String suggestedName}) async {
    if (!isSupported) return null;
    if (Platform.isMacOS) {
      return _invokeMacFileAccess<String>('saveProject', {
        'suggestedName': suggestedName,
      });
    }
    final location = await getSaveLocation(
      acceptedTypeGroups: [_projectType],
      suggestedName: suggestedName,
    );
    return location?.path;
  }

  Future<T?> _invokeMacFileAccess<T>(String method, [Object? arguments]) async {
    try {
      return await _macFileAccessChannel.invokeMethod<T>(method, arguments);
    } on MissingPluginException {
      throw const ProjectSafStorageException(
        'Persistent macOS file access is unavailable.',
      );
    } on PlatformException catch (error) {
      throw ProjectSafStorageException(
        error.message ?? 'macOS file access could not be remembered.',
      );
    }
  }

  Future<List<String>> _invokeMacFileAccessList(String method) async {
    try {
      return await _macFileAccessChannel.invokeListMethod<String>(method) ??
          const [];
    } on MissingPluginException {
      throw const ProjectSafStorageException(
        'Persistent macOS file access is unavailable.',
      );
    } on PlatformException catch (error) {
      throw ProjectSafStorageException(
        error.message ?? 'macOS file access could not be remembered.',
      );
    }
  }

  Future<void> _restoreMacFileAccess() async {
    if (!Platform.isMacOS) return;
    await _invokeMacFileAccess<int>('restoreBookmarks');
  }

  @override
  Future<String?> saveExportPath({
    required String suggestedName,
    required ExportProfile profile,
  }) async {
    if (!isSupported) return null;
    // A sequence writes a FOLDER, so asking for a file name cannot express it:
    // a save panel would force an extension onto a path that must stay a
    // directory. The folder chooser is the honest question, and the name the
    // flow suggested becomes the new folder inside it.
    if (profile.writesDirectory) {
      final parent = Platform.isMacOS
          ? await _invokeMacFileAccess<String>('openMediaFolder')
          : await getDirectoryPath(confirmButtonText: 'Choose a folder');
      if (parent == null) return null;
      return '$parent${Platform.pathSeparator}$suggestedName';
    }
    if (Platform.isMacOS) {
      await _restoreMacFileAccess();
      return _invokeMacFileAccess<String>('saveExport', {
        'suggestedName': suggestedName,
      });
    }
    final location = await getSaveLocation(
      acceptedTypeGroups: [
        XTypeGroup(label: profile.label, extensions: [profile.extension]),
      ],
      suggestedName: suggestedName,
    );
    return location?.path;
  }

  @override
  Future<String?> openCaptionFile() async {
    if (!isSupported) return null;
    final file = await openFile(acceptedTypeGroups: [_captionType]);
    return file?.path;
  }

  @override
  Future<String?> openTimelineFile() async {
    if (!isSupported) return null;
    final file = await openFile(acceptedTypeGroups: [_timelineType]);
    return file?.path;
  }

  @override
  Future<void> cleanupCaptionFile(String path) async {}

  @override
  Future<String?> saveCaptionPath({required String suggestedName}) async {
    if (!isSupported) return null;
    final location = await getSaveLocation(
      acceptedTypeGroups: [_captionType],
      suggestedName: suggestedName,
    );
    return location?.path;
  }

  @override
  Future<void> publishCaptionPath(String path) async {}

  @override
  Future<void> discardCaptionPath(String path) async {}

  @override
  Future<void> publishExportPath(String path) async {}

  @override
  Future<void> discardExportPath(String path) async {}

  @override
  Future<void> cancelExportPublish(String path) async {}

  @override
  Future<ProjectFileSyncResult?> synchronizeProjectPath(String path) async =>
      null;
}

class AndroidSafProjectPicker implements ProjectFilePicker {
  AndroidSafProjectPicker({MethodChannel? channel})
    : _channel = channel ?? _channelInstance;

  static const _channelInstance = MethodChannel(
    'io.github.huou07.or_app/saf_storage',
  );

  final MethodChannel _channel;
  final Map<String, String> _documentUrisByWorkingPath = {};
  final Map<String, String> _exportUrisByWorkingPath = {};
  final Set<String> _captionPaths = {};
  final Map<String, String> _captionExportUrisByWorkingPath = {};

  @override
  bool get isSupported => Platform.isAndroid;

  @override
  bool get supportsMediaImport => true;

  @override
  bool get supportsExport => true;

  @override
  Future<String?> openProjectPath() => _selectProject('openProject');

  @override
  Future<String> restoreRecentProject(
    String path, {
    String? documentUri,
  }) async {
    if (documentUri == null) {
      throw const ProjectSafStorageException(
        'This recent project has no Android document permission. Use Open Project to choose it again.',
      );
    }
    final uri = Uri.tryParse(documentUri);
    if (uri == null || uri.scheme != 'content' || uri.authority.isEmpty) {
      throw const ProjectSafStorageException(
        'This recent project has no valid Android document permission. Use Open Project to choose it again.',
      );
    }
    try {
      final response = await _channel.invokeMapMethod<String, Object?>(
        'restoreProject',
        {'workingPath': path, 'documentUri': documentUri},
      );
      if (response?['workingPath'] != path ||
          response?['documentUri'] != documentUri) {
        throw const ProjectSafStorageException(
          'The saved Android project location no longer matches. Use Open Project to choose it again.',
        );
      }
      _documentUrisByWorkingPath[path] = documentUri;
      return path;
    } on PlatformException catch (error) {
      throw _storageError(error.code);
    } on MissingPluginException {
      throw const ProjectSafStorageException(
        'Android project storage is unavailable. Restart the application and try again.',
      );
    }
  }

  @override
  String? projectDocumentUriFor(String path) =>
      _documentUrisByWorkingPath[path];

  @override
  Future<String?> saveProjectPath({required String suggestedName}) =>
      _selectProject('createProject', {'suggestedName': suggestedName});

  Future<String?> _selectProject(
    String method, [
    Map<String, Object?>? arguments,
  ]) async {
    try {
      final response = await _channel.invokeMapMethod<String, Object?>(
        method,
        arguments,
      );
      if (response == null) return null;
      final path = response['workingPath'];
      final documentUri = response['documentUri'];
      if (path is! String || documentUri is! String) {
        throw const ProjectSafStorageException(
          'The selected project location is invalid.',
        );
      }
      final uri = Uri.tryParse(documentUri);
      if (uri == null || uri.scheme != 'content' || uri.authority.isEmpty) {
        throw const ProjectSafStorageException(
          'The selected project location is invalid.',
        );
      }
      _documentUrisByWorkingPath[path] = documentUri;
      return path;
    } on PlatformException catch (error) {
      throw _storageError(error.code);
    } on MissingPluginException {
      throw const ProjectSafStorageException(
        'Android project storage is unavailable.',
      );
    }
  }

  @override
  Future<List<String>> openMediaSources() async {
    try {
      final response = await _channel.invokeMapMethod<String, Object?>(
        'openMedia',
      );
      if (response == null) return const [];
      final rawSources = response['sourceUris'];
      if (rawSources is! List<Object?> || rawSources.isEmpty) {
        throw const ProjectSafStorageException(
          'The selected media sources are invalid.',
        );
      }
      final sources = <String>[];
      for (final rawSource in rawSources) {
        if (rawSource is! String) {
          throw const ProjectSafStorageException(
            'The selected media sources are invalid.',
          );
        }
        final uri = Uri.tryParse(rawSource);
        if (uri == null || uri.scheme != 'content' || uri.authority.isEmpty) {
          throw const ProjectSafStorageException(
            'The selected media sources are invalid.',
          );
        }
        if (!sources.contains(rawSource)) sources.add(rawSource);
      }
      return sources;
    } on PlatformException catch (error) {
      throw _storageError(error.code);
    } on MissingPluginException {
      throw const ProjectSafStorageException(
        'Android media storage is unavailable.',
      );
    }
  }

  @override
  Future<List<String>> openMediaFolderSources() async {
    try {
      final response = await _channel.invokeMapMethod<String, Object?>(
        'openMediaFolder',
      );
      if (response == null) return const [];
      final rawSources = response['sourceUris'];
      if (rawSources is! List<Object?>) {
        throw const ProjectSafStorageException(
          'The selected media folder is invalid.',
        );
      }
      final sources = <String>[];
      for (final rawSource in rawSources) {
        if (rawSource is! String) {
          throw const ProjectSafStorageException(
            'The selected media folder contains an invalid source.',
          );
        }
        final uri = Uri.tryParse(rawSource);
        if (uri == null || uri.scheme != 'content' || uri.authority.isEmpty) {
          throw const ProjectSafStorageException(
            'The selected media folder contains an invalid source.',
          );
        }
        if (!sources.contains(rawSource)) sources.add(rawSource);
        if (sources.length > _maxMediaFolderSources) {
          throw const ProjectSafStorageException(
            'This folder contains more than 64 supported media files. Choose a smaller folder.',
          );
        }
      }
      if (sources.isEmpty) {
        throw const ProjectSafStorageException(
          'No supported media files were found in the selected folder.',
        );
      }
      return List.unmodifiable(sources);
    } on PlatformException catch (error) {
      throw _storageError(error.code);
    } on MissingPluginException {
      throw const ProjectSafStorageException(
        'Android media storage is unavailable.',
      );
    }
  }

  /// A SAF picker cannot hand back native paths: the documents it returns are
  /// content URIs this process cannot turn into filesystem paths.
  ///
  /// Answering an empty list is the honest result — the batch then reports every
  /// source as unmatched rather than relinking files it cannot see — and it is
  /// stated here rather than left for the caller to discover.
  @override
  Future<List<String>> openMediaFolderPaths() async => const [];

  @override
  Future<String?> saveExportPath({
    required String suggestedName,
    required ExportProfile profile,
  }) async {
    // SAF creates a DOCUMENT, and a sequence is a folder. Rather than let the
    // panel create a file the writer would then refuse, the format says plainly
    // that it is not available here: a wrong answer that produces a corrupt
    // sequence is worse than a missing format.
    if (profile.writesDirectory) {
      throw const ProjectSafStorageException(
        'A PNG sequence writes a folder, which Android storage cannot publish here.',
      );
    }
    try {
      final response = await _channel.invokeMapMethod<String, Object?>(
        'createExport',
        {
          'suggestedName': suggestedName,
          'extension': profile.extension,
          'mimeType': profile.mimeType,
        },
      );
      if (response == null) return null;
      final path = response['workingPath'];
      final documentUri = response['documentUri'];
      if (path is! String || documentUri is! String) {
        throw const ProjectSafStorageException(
          'The selected export location is invalid.',
        );
      }
      final uri = Uri.tryParse(documentUri);
      if (uri == null || uri.scheme != 'content' || uri.authority.isEmpty) {
        throw const ProjectSafStorageException(
          'The selected export location is invalid.',
        );
      }
      _exportUrisByWorkingPath[path] = documentUri;
      return path;
    } on PlatformException catch (error) {
      throw _storageError(error.code);
    } on MissingPluginException {
      throw const ProjectSafStorageException(
        'Android export storage is unavailable.',
      );
    }
  }

  @override
  Future<String?> openCompanionInput({
    required String label,
    required List<String> extensions,
  }) async {
    // Companion tools run on a desktop, where their installer is available; the
    // Android picker has nothing to offer a job that needs one.
    return null;
  }

  @override
  Future<String?> openTimelineFile() async => null;

  @override
  Future<String?> openCaptionFile() async {
    try {
      final response = await _channel.invokeMapMethod<String, Object?>(
        'openCaptionFile',
      );
      if (response == null) return null;
      final path = response['workingPath'];
      if (path is! String || path.isEmpty) {
        throw const ProjectSafStorageException(
          'The selected caption file is invalid.',
        );
      }
      _captionPaths.add(path);
      return path;
    } on PlatformException catch (error) {
      throw _storageError(error.code);
    } on MissingPluginException {
      throw const ProjectSafStorageException(
        'Android caption storage is unavailable.',
      );
    }
  }

  @override
  Future<void> cleanupCaptionFile(String path) async {
    if (!_captionPaths.remove(path)) return;
    try {
      await _channel.invokeMethod<void>('deleteCaptionFile', {
        'workingPath': path,
      });
    } on PlatformException catch (error) {
      throw _storageError(error.code);
    }
  }

  @override
  Future<String?> saveCaptionPath({required String suggestedName}) async {
    final extension = suggestedName.toLowerCase().endsWith('.vtt')
        ? 'vtt'
        : 'srt';
    final mimeType = extension == 'vtt' ? 'text/vtt' : 'application/x-subrip';
    try {
      final response = await _channel.invokeMapMethod<String, Object?>(
        'createCaptionExport',
        {
          'suggestedName': suggestedName,
          'extension': extension,
          'mimeType': mimeType,
        },
      );
      if (response == null) return null;
      final path = response['workingPath'];
      final documentUri = response['documentUri'];
      final uri = documentUri is String ? Uri.tryParse(documentUri) : null;
      if (path is! String ||
          uri == null ||
          uri.scheme != 'content' ||
          uri.authority.isEmpty) {
        throw const ProjectSafStorageException(
          'The selected caption export location is invalid.',
        );
      }
      _captionExportUrisByWorkingPath[path] = documentUri as String;
      return path;
    } on PlatformException catch (error) {
      throw _storageError(error.code);
    } on MissingPluginException {
      throw const ProjectSafStorageException(
        'Android caption storage is unavailable.',
      );
    }
  }

  @override
  Future<void> publishCaptionPath(String path) async {
    final uri = _captionExportUrisByWorkingPath[path];
    if (uri == null) {
      throw const ProjectSafStorageException(
        'The selected caption export location is no longer available.',
      );
    }
    try {
      await _channel.invokeMethod<void>('publishCaptionExport', {
        'workingPath': path,
      });
      _captionExportUrisByWorkingPath.remove(path);
    } on PlatformException catch (error) {
      throw _storageError(error.code);
    }
  }

  @override
  Future<void> discardCaptionPath(String path) async {
    if (_captionExportUrisByWorkingPath.remove(path) == null) return;
    try {
      await _channel.invokeMethod<void>('discardCaptionExport', {
        'workingPath': path,
      });
    } on PlatformException catch (error) {
      throw _storageError(error.code);
    }
  }

  @override
  Future<void> publishExportPath(String path) async {
    final documentUri = _exportUrisByWorkingPath[path];
    if (documentUri == null) {
      throw const ProjectSafStorageException(
        'The selected export location is no longer available.',
      );
    }
    try {
      await _channel.invokeMethod<void>('publishExport', {
        'workingPath': path,
        'documentUri': documentUri,
      });
      _exportUrisByWorkingPath.remove(path);
    } on PlatformException catch (error) {
      throw _storageError(error.code);
    }
  }

  @override
  Future<void> discardExportPath(String path) async {
    final documentUri = _exportUrisByWorkingPath.remove(path);
    if (documentUri == null) return;
    try {
      await _channel.invokeMethod<void>('discardExport', {
        'workingPath': path,
        'documentUri': documentUri,
      });
    } on PlatformException catch (error) {
      throw _storageError(error.code);
    }
  }

  @override
  Future<void> cancelExportPublish(String path) async {
    try {
      await _channel.invokeMethod<void>('cancelExportPublish', {
        'workingPath': path,
      });
    } on PlatformException catch (error) {
      throw _storageError(error.code);
    }
  }

  @override
  Future<ProjectFileSyncResult?> synchronizeProjectPath(String path) async {
    final documentUri = _documentUrisByWorkingPath[path];
    if (documentUri == null) return null;
    try {
      final response = await _channel.invokeMapMethod<String, Object?>(
        'synchronizeProject',
        {'workingPath': path, 'documentUri': documentUri},
      );
      if (response?['verified'] case final bool verified) {
        return ProjectFileSyncResult(verified: verified);
      }
      throw const ProjectSafStorageException(
        'The external project could not be synchronized.',
      );
    } on PlatformException catch (error) {
      throw _storageError(error.code);
    } on MissingPluginException {
      throw const ProjectSafStorageException(
        'Android project storage is unavailable.',
      );
    }
  }

  static ProjectSafStorageException _storageError(
    String code,
  ) => ProjectSafStorageException(switch (code) {
    'CAPTION_FILE_TOO_LARGE' => 'Caption files must be 8 MiB or smaller.',
    'CAPTION_PICK_FAILED' => 'The selected caption file could not be opened.',
    'CAPTION_EXPORT_PERMISSION_REQUIRED' =>
      'The selected caption location cannot be written.',
    'CAPTION_EXPORT_PATH_INVALID' =>
      'Choose a valid SRT or WebVTT caption location.',
    'CAPTION_EXPORT_FAILED' => 'The caption file could not be saved.',
    'EXPORT_CANCELLED' => 'Export cancelled',
    'EXPORT_PERMISSION_REQUIRED' =>
      'Access to the selected export location is unavailable.',
    'EXPORT_SAVE_FAILED' =>
      'The exported video could not be saved to the selected location.',
    'EXPORT_BUSY' => 'The export is already being saved.',
    'PROJECT_NOT_EMPTY' => 'The selected document is not empty. Choose an empty document to create a project.',
    'PROJECT_ALREADY_MANAGED' => 'This document already has a project copy on this device. Open the project instead.',
    'PROJECT_PERMISSION_LOST' => 'Project access is no longer available. Use Open Project to choose the document again.',
    'EXTERNAL_PROJECT_CHANGED' =>
      'The external project changed outside OR. Its changes were preserved.',
    'PROJECT_SYNC_FAILED' => projectSyncFailedSentence,
    'MEDIA_FOLDER_TOO_LARGE' => 'This folder contains more than 64 supported media files. Choose a smaller folder.',
    'MEDIA_FOLDER_EMPTY' =>
      'No supported media files were found in the selected folder.',
    _ => 'The selected project or export location is unavailable.',
  });
}

ProjectFilePicker createDefaultProjectFilePicker() => kIsWeb
    ? web_picker.createWebExportPicker()
    : Platform.isAndroid
    ? AndroidSafProjectPicker()
    : const FileSelectorProjectPicker();
