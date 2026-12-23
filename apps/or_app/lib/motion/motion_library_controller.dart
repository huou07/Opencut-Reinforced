import 'dart:async';
import 'dart:convert';
import 'dart:io';

import 'package:flutter/foundation.dart';
import 'package:flutter/services.dart' show rootBundle;
import 'package:or_app_bridge/or_app_bridge.dart';

import '../support/rust_i64.dart';

import 'package:path_provider/path_provider.dart';

import '../project/project_error_message.dart';
import '../project/project_gateway.dart';
import 'motion_curves.dart';
import 'motion_insert_log.dart';
import 'motion_library_models.dart';
import 'motion_starters.dart';

/// The bridge calls the library surface needs. A fake implements this in tests.
abstract class MotionLibraryGateway {
  Future<MotionAssetLibraryView> library(String root);
  Future<MotionAssetView> load(String root, String assetId);
  Future<MotionAssetView> save(
    String root,
    String documentJson,
    String? category,
  );
  Future<MotionAssetMutationView> remove(String root, String assetId);
  Future<MotionAssetView> importImage({
    required String root,
    required String sourcePath,
    required String name,
    String? category,
    required List<String> tags,
    required int width,
    required int height,
    required int seconds,
  });

  /// Imports a FOLDER of numbered frames as one asset that moves.
  ///
  /// A separate door from [importImage] rather than an optional argument, because the
  /// question a person answers differs: a still asks which FILE, a sequence asks which
  /// FOLDER and how its frames are named.
  Future<MotionAssetView> importSequence({
    required String root,
    required String sourcePath,
    required String name,
    required List<String> tags,
    required int width,
    required int height,
    required int seconds,
    required int count,
    required int firstIndex,
    required int frameRateNumerator,
    required int frameRateDenominator,
    required String pattern,
    String? category,
  });
  Future<MotionSceneView> assetScene({
    required String root,
    required String assetId,
    required String valuesJson,
    String? sceneId,
    String? name,
  });
  Future<MotionSceneView> newScene({
    required String name,
    required int width,
    required int height,
    required int seconds,
  });
  Future<MotionSceneView> append({
    required String root,
    required String sceneJson,
    required String assetId,
    required String valuesJson,
    required String prefix,
    required double offsetX,
    required double offsetY,
  });
  Future<MotionScenePreviewView> preview({
    required String root,
    required String sceneJson,
    required int atMilliseconds,
  });
  Future<MotionSceneView> editScene({
    required String root,
    required String sceneJson,
    required String editJson,
  });
  Future<MotionMaterializationView> materializeScene({
    required String root,
    required String sceneJson,
    required String outputPath,
    required int frameRateNumerator,
    required int frameRateDenominator,
    required int width,
    required int height,
  });
  Future<MotionMaterializationView> materializeAsset({
    required String root,
    required String assetId,
    required String valuesJson,
    required String outputPath,
    required int frameRateNumerator,
    required int frameRateDenominator,
    required int width,
    required int height,
  });
  Future<MotionAssetView> saveScene({
    required String root,
    required String sceneJson,
    required String name,
    String? category,
  });

  /// Opens an untrusted `.ormotion.json` file into an editable scene.
  Future<MotionSceneView> readScene({
    required String root,
    required String path,
  });

  /// Opens a bundled starter document, which a browser cannot write to disk.
  Future<MotionSceneView> readStarter({
    required String root,
    required String sceneJson,
    required String path,
  }) => readScene(root: root, path: path);

  /// Reopens a scene that was saved to this library as an editable draft.
  Future<MotionSceneView> sceneFromAsset({
    required String root,
    required String assetId,
  });
}

/// The real gateway: every call is a Rust bridge function.
class RustMotionLibraryGateway implements MotionLibraryGateway {
  const RustMotionLibraryGateway();

  @override
  Future<MotionSceneView> readStarter({
    required String root,
    required String sceneJson,
    required String path,
  }) => readScene(root: root, path: path);

  @override
  Future<MotionAssetLibraryView> library(String root) =>
      motionLibrary(root: root);

  @override
  Future<MotionAssetView> load(String root, String assetId) =>
      motionAssetLoad(root: root, assetId: assetId);

  @override
  Future<MotionAssetView> save(
    String root,
    String documentJson,
    String? category,
  ) => motionAssetSave(
    root: root,
    documentJson: documentJson,
    category: category,
  );

  @override
  Future<MotionAssetMutationView> remove(String root, String assetId) =>
      motionAssetRemove(root: root, assetId: assetId);

  @override
  Future<MotionAssetView> importImage({
    required String root,
    required String sourcePath,
    required String name,
    String? category,
    required List<String> tags,
    required int width,
    required int height,
    required int seconds,
  }) => motionAssetImportImage(
    root: root,
    sourcePath: sourcePath,
    name: name,
    category: category,
    tags: tags,
    width: width,
    height: height,
    seconds: seconds,
  );

  @override
  Future<MotionAssetView> importSequence({
    required String root,
    required String sourcePath,
    required String name,
    required List<String> tags,
    required int width,
    required int height,
    required int seconds,
    required int count,
    required int firstIndex,
    required int frameRateNumerator,
    required int frameRateDenominator,
    required String pattern,

    /// An explicit category, or null to classify from the name and tags — the same
    /// choice the still import offers.
    String? category,
  }) => motionAssetImportSequence(
    root: root,
    sourcePath: sourcePath,
    name: name,
    tags: tags,
    width: width,
    height: height,
    seconds: seconds,
    count: count,
    firstIndex: firstIndex,
    frameRateNumerator: frameRateNumerator,
    frameRateDenominator: frameRateDenominator,
    pattern: pattern,
    category: category,
  );

  @override
  Future<MotionSceneView> assetScene({
    required String root,
    required String assetId,
    required String valuesJson,
    String? sceneId,
    String? name,
  }) => motionAssetScene(
    root: root,
    assetId: assetId,
    valuesJson: valuesJson,
    sceneId: sceneId,
    name: name,
  );

  @override
  Future<MotionSceneView> newScene({
    required String name,
    required int width,
    required int height,
    required int seconds,
  }) => motionSceneNew(
    name: name,
    width: width,
    height: height,
    seconds: seconds,
  );

  @override
  Future<MotionSceneView> append({
    required String root,
    required String sceneJson,
    required String assetId,
    required String valuesJson,
    required String prefix,
    required double offsetX,
    required double offsetY,
  }) => motionSceneAppend(
    root: root,
    sceneJson: sceneJson,
    assetId: assetId,
    valuesJson: valuesJson,
    prefix: prefix,
    offsetX: offsetX,
    offsetY: offsetY,
  );

  @override
  Future<MotionScenePreviewView> preview({
    required String root,
    required String sceneJson,
    required int atMilliseconds,
  }) => motionScenePreview(
    root: root,
    sceneJson: sceneJson,
    atMilliseconds: rustI64(atMilliseconds),
  );

  @override
  Future<MotionSceneView> editScene({
    required String root,
    required String sceneJson,
    required String editJson,
  }) => motionSceneEdit(root: root, sceneJson: sceneJson, editJson: editJson);

  @override
  Future<MotionMaterializationView> materializeScene({
    required String root,
    required String sceneJson,
    required String outputPath,
    required int frameRateNumerator,
    required int frameRateDenominator,
    required int width,
    required int height,
  }) => motionSceneMaterialize(
    root: root,
    sceneJson: sceneJson,
    outputPath: outputPath,
    frameRateNumerator: frameRateNumerator,
    frameRateDenominator: frameRateDenominator,
    width: width,
    height: height,
  );

  @override
  Future<MotionMaterializationView> materializeAsset({
    required String root,
    required String assetId,
    required String valuesJson,
    required String outputPath,
    required int frameRateNumerator,
    required int frameRateDenominator,
    required int width,
    required int height,
  }) => motionAssetMaterialize(
    root: root,
    assetId: assetId,
    valuesJson: valuesJson,
    outputPath: outputPath,
    frameRateNumerator: frameRateNumerator,
    frameRateDenominator: frameRateDenominator,
    width: width,
    height: height,
  );

  @override
  Future<MotionAssetView> saveScene({
    required String root,
    required String sceneJson,
    required String name,
    String? category,
  }) => motionSceneSave(
    root: root,
    sceneJson: sceneJson,
    name: name,
    category: category,
  );

  @override
  Future<MotionSceneView> readScene({
    required String root,
    required String path,
  }) => motionSceneRead(root: root, path: path);

  @override
  Future<MotionSceneView> sceneFromAsset({
    required String root,
    required String assetId,
  }) => motionSceneFromAsset(root: root, assetId: assetId);
}

/// Owns the motion library surface: the catalogue, the selected asset's parameter
/// values, the composition draft and the render requests.
class MotionLibraryController extends ChangeNotifier {
  MotionLibraryController({
    MotionLibraryGateway? gateway,
    Future<Directory> Function()? supportDirectory,
    this.rootLoader,
    this.insertLog,
  }) : _gateway = gateway ?? const RustMotionLibraryGateway(),
       _supportDirectory = supportDirectory ?? getApplicationSupportDirectory;

  final MotionLibraryGateway _gateway;
  final Future<Directory> Function() _supportDirectory;
  final Future<String> Function()? rootLoader;

  /// Records clips this controller puts on the timeline, for the panel's
  /// "on timeline" row. Optional so tests and other surfaces can omit it.
  final MotionInsertLog? insertLog;

  String _root = '';
  List<MotionAssetEntryView> _entries = const [];
  MotionAssetView? _selected;
  Map<String, Object?> _values = const {};
  Uint8List? _assetPreview;
  String? _draftSceneJson;
  Uint8List? _draftPreview;
  List<MotionSceneNodeView> _sceneNodes = const [];
  final Set<String> _selectedNodeIds = <String>{};
  final Set<String> _selectedAssetIds = <String>{};
  final List<_SceneSnapshot> _undoStack = <_SceneSnapshot>[];
  final List<_SceneSnapshot> _redoStack = <_SceneSnapshot>[];
  String _search = '';
  String? _category;
  bool _busy = false;
  bool _initialized = false;
  String? _error;
  String? _notice;
  Timer? _previewTimer;
  Timer? _textTimer;
  Timer? _scenePreviewTimer;
  int _scenePreviewMilliseconds = 0;
  int _scenePreviewGeneration = 0;
  int _appendSequence = 0;
  bool _disposed = false;

  /// The active project's AI video generation settings. The project's settings
  /// decide the target resolution and frame rate at generation time; a render
  /// never asks for a larger/faster source and downsamples it afterwards.
  ProjectAiGenerationSettings _generation = const ProjectAiGenerationSettings(
    width: 1920,
    height: 1080,
    frameRateNumerator: 30,
    frameRateDenominator: 1,
  );

  void setGenerationSettings(ProjectAiGenerationSettings settings) {
    _generation = settings;
  }

  /// How many scene states the draft keeps for undo. A snapshot is a scene string,
  /// a PNG reference and its node boxes, so this is bounded in memory as well as in
  /// steps.
  static const int _maxHistory = 32;

  String get root => _root;
  List<MotionAssetEntryView> get entries => _entries;
  MotionAssetView? get selected => _selected;
  Map<String, Object?> get values => Map.unmodifiable(_values);
  Uint8List? get assetPreview => _assetPreview;
  String? get draftSceneJson => _draftSceneJson;
  Uint8List? get draftPreview => _draftPreview;
  int get scenePreviewMilliseconds => _scenePreviewMilliseconds;
  double get sceneDurationSeconds =>
      MotionSceneCurves.parse(_draftSceneJson).durationSeconds;
  MotionSceneCurves get sceneCurves => MotionSceneCurves.parse(_draftSceneJson);
  String get search => _search;
  String? get categoryFilter => _category;
  bool get busy => _busy;
  bool get initialized => _initialized;
  String? get error => _error;
  String? get notice => _notice;
  bool get hasDraft => _draftSceneJson != null;
  List<MotionSceneNodeView> get sceneNodes => _sceneNodes;
  Set<String> get selectedNodeIds => Set.unmodifiable(_selectedNodeIds);
  bool get hasNodeSelection => _selectedNodeIds.isNotEmpty;
  int get selectionCount => _selectedNodeIds.length;

  /// The one selected node, or null for none and for a multiple selection.
  String? get selectedNodeId =>
      _selectedNodeIds.length == 1 ? _selectedNodeIds.first : null;

  bool isNodeSelected(String nodeId) => _selectedNodeIds.contains(nodeId);

  MotionSceneNodeView? nodeById(String nodeId) {
    for (final node in _sceneNodes) {
      if (node.nodeId == nodeId) return node;
    }
    return null;
  }

  MotionSceneNodeView? get selectedNode {
    final nodeId = selectedNodeId;
    return nodeId == null ? null : nodeById(nodeId);
  }

  List<MotionSceneNodeView> get selectedNodes => [
    for (final node in _sceneNodes)
      if (_selectedNodeIds.contains(node.nodeId)) node,
  ];

  bool get canUndo => _undoStack.isNotEmpty;
  bool get canRedo => _redoStack.isNotEmpty;

  Set<String> get selectedAssetIds => Set.unmodifiable(_selectedAssetIds);
  bool isAssetSelected(String assetId) => _selectedAssetIds.contains(assetId);

  /// The draft canvas, or a 1920x1080 default before a scene exists.
  ({double width, double height}) get canvasSize {
    final json = _draftSceneJson;
    if (json != null) {
      try {
        final decoded = jsonDecode(json);
        if (decoded is Map) {
          final canvas = decoded['canvas'];
          if (canvas is Map) {
            final width = (canvas['width'] as num?)?.toDouble();
            final height = (canvas['height'] as num?)?.toDouble();
            if (width != null && height != null && width > 0 && height > 0) {
              return (width: width, height: height);
            }
          }
        }
      } catch (_) {
        // A draft that cannot be read falls back to the default canvas.
      }
    }
    return (width: 1920, height: 1080);
  }

  int get draftLayerCount {
    final json = _draftSceneJson;
    if (json == null) return 0;
    try {
      final decoded = jsonDecode(json);
      final nodes = decoded is Map ? decoded['nodes'] : null;
      return nodes is List ? nodes.length : 0;
    } catch (_) {
      return 0;
    }
  }

  List<MotionAssetEntryView> get visibleEntries {
    final query = _search.trim().toLowerCase();
    return _entries.where((entry) {
      if (_category != null && entry.category != _category) return false;
      if (query.isEmpty) return true;
      return entry.name.toLowerCase().contains(query) ||
          entry.tags.any((tag) => tag.toLowerCase().contains(query));
    }).toList();
  }

  Future<void> initialize() async {
    if (_initialized) return;
    try {
      final remoteRoot = rootLoader;
      if (remoteRoot != null) {
        _root = await remoteRoot();
      } else {
        final support = await _supportDirectory();
        _root = '${support.path}${Platform.pathSeparator}motion-library';
      }
      _initialized = true;
      await refresh();
    } catch (error) {
      _error = 'The motion library folder is unavailable: $error';
      _notify();
    }
  }

  Future<void> refresh() async {
    if (_root.isEmpty) return;
    _busy = true;
    _error = null;
    _notify();
    try {
      final view = await _gateway.library(_root);
      if (_disposed) return;
      if (!view.ok) {
        _error = _refusal(view.code, view.message);
      } else {
        _entries = view.entries;
        _selectedAssetIds.removeWhere(
          (id) => !_entries.any((entry) => entry.assetId == id),
        );
      }
    } catch (error) {
      _error = 'The motion library could not be read: $error';
    } finally {
      _busy = false;
      _notify();
    }
  }

  void setSearch(String value) {
    _search = value;
    _notify();
  }

  void setCategoryFilter(String? value) {
    _category = value;
    _notify();
  }

  void clearMessages() {
    _error = null;
    _notice = null;
    _notify();
  }

  Future<void> select(MotionAssetEntryView entry) async {
    if (_root.isEmpty) return;
    _busy = true;
    _error = null;
    _notify();
    try {
      final view = await _gateway.load(_root, entry.assetId);
      if (_disposed) return;
      if (!view.ok) {
        _error = _refusal(view.code, view.message);
        return;
      }
      _selected = view;
      _values = _defaultValues(view);
      _assetPreview = null;
      await _renderAssetPreview();
    } catch (error) {
      _error = 'The asset could not be opened: $error';
    } finally {
      _busy = false;
      _notify();
    }
  }

  void clearSelection() {
    _selected = null;
    _values = const {};
    _assetPreview = null;
    _notify();
  }

  void setValue(String id, Object? value) {
    final next = Map<String, Object?>.from(_values)..[id] = value;
    _values = next;
    _notify();
    _previewTimer?.cancel();
    _previewTimer = Timer(const Duration(milliseconds: 250), () {
      unawaited(_renderAssetPreview(refresh: true));
    });
  }

  /// Renders the selected asset's preview now, bypassing the edit debounce.
  Future<void> refreshPreview() => _renderAssetPreview(refresh: true);

  Future<MotionAssetView?> importImage(
    String sourcePath, {
    String name = '',
    String? category,
    List<String> tags = const [],
  }) async {
    if (_root.isEmpty) return null;
    _busy = true;
    _notify();
    try {
      final view = await _gateway.importImage(
        root: _root,
        sourcePath: sourcePath,
        name: name,
        category: category,
        tags: tags,
        width: 1920,
        height: 1080,
        seconds: 5,
      );
      if (_disposed) return null;
      if (!view.ok) {
        _error = _refusal(view.code, view.message);
        return null;
      }
      await refresh();
      await selectEntryById(view.assetId);
      return view;
    } catch (error) {
      _error = 'The image could not be imported: $error';
      return null;
    } finally {
      _busy = false;
      _notify();
    }
  }

  Future<MotionAssetView?> importSequence(
    String sourcePath, {
    String name = '',
    List<String> tags = const [],
    int count = 0,
    int firstIndex = 0,
    int frameRateNumerator = 30,
    int frameRateDenominator = 1,
    String pattern = 'frame-%04d.png',
    String? category,
  }) async {
    if (_root.isEmpty) return null;
    _busy = true;
    _notify();
    try {
      final view = await _gateway.importSequence(
        root: _root,
        sourcePath: sourcePath,
        name: name,
        tags: tags,
        width: 1920,
        height: 1080,
        seconds: 5,
        count: count,
        firstIndex: firstIndex,
        frameRateNumerator: frameRateNumerator,
        frameRateDenominator: frameRateDenominator,
        pattern: pattern,
        category: category,
      );
      if (_disposed) return null;
      if (!view.ok) {
        _error = _refusal(view.code, view.message);
        return null;
      }
      await refresh();
      await selectEntryById(view.assetId);
      return view;
    } catch (error) {
      _error = 'The image could not be imported: $error';
      return null;
    } finally {
      _busy = false;
      _notify();
    }
  }

  Future<void> selectEntryById(String assetId) async {
    for (final entry in _entries) {
      if (entry.assetId == assetId) {
        await select(entry);
        return;
      }
    }
  }

  Future<void> updateSelectedCategory(String category) async {
    final selected = _selected;
    if (selected == null || _root.isEmpty) return;
    _busy = true;
    _notify();
    try {
      final decoded = jsonDecode(selected.documentJson);
      if (decoded is! Map<String, dynamic>) return;
      decoded['category'] = category;
      decoded['category_source'] = 'explicit';
      final view = await _gateway.save(_root, jsonEncode(decoded), category);
      if (_disposed) return;
      if (!view.ok) {
        _error = _refusal(view.code, view.message);
      } else {
        _selected = view;
        _notice = 'Category set to $category';
        await refresh();
      }
    } catch (error) {
      _error = 'The category could not be changed: $error';
    } finally {
      _busy = false;
      _notify();
    }
  }

  Future<void> removeSelected() async {
    final selected = _selected;
    if (selected == null || _root.isEmpty) return;
    _busy = true;
    _notify();
    try {
      final view = await _gateway.remove(_root, selected.assetId);
      if (_disposed) return;
      if (!view.ok) {
        _error = _refusal(view.code, view.message);
      } else {
        _notice = 'Removed ${selected.name}';
        clearSelection();
        await refresh();
      }
    } catch (error) {
      _error = 'The asset could not be removed: $error';
    } finally {
      _busy = false;
      _notify();
    }
  }

  /// Adds the selected asset to the composition at a canvas offset.
  Future<void> addSelectedToScene({
    double offsetX = 0,
    double offsetY = 0,
  }) async {
    final selected = _selected;
    if (selected == null) return;
    await _appendToScene(
      assetId: selected.assetId,
      valuesJson: jsonEncode(_values),
      offsetX: offsetX,
      offsetY: offsetY,
    );
  }

  /// Adds a dragged card to the composition, using the values captured at drag
  /// start rather than whatever is selected now.
  Future<void> addDragToScene(
    MotionAssetDragData data, {
    double offsetX = 0,
    double offsetY = 0,
  }) => _appendToScene(
    assetId: data.assetId,
    valuesJson: data.valuesJson,
    offsetX: offsetX,
    offsetY: offsetY,
  );

  /// Applies the selected motion-kind asset to the one selected canvas node.
  ///
  /// A preset is a property track, not a scene body, so it cannot be appended;
  /// it replaces the node's existing track for that property through the same
  /// validated scene-edit path every other gesture uses.
  Future<void> applySelectedPresetToNode() async {
    final asset = _selected;
    final node = selectedNode;
    if (asset == null || asset.kind != 'motion') return;
    if (_draftSceneJson == null) {
      _error = 'Add an object to the composition before applying a preset.';
      _notify();
      return;
    }
    if (node == null) {
      _error = 'Select exactly one object on the canvas first.';
      _notify();
      return;
    }
    Object? preset;
    try {
      final document = jsonDecode(asset.documentJson);
      if (document is Map) preset = document['preset'];
    } on FormatException {
      preset = null;
    }
    if (preset is! Map) {
      _error = 'This motion asset carries no preset.';
      _notify();
      return;
    }
    final keyframes = preset['keyframes'];
    final property = preset['property'];
    if (keyframes is! List || property is! String) {
      _error = 'This motion preset is incomplete.';
      _notify();
      return;
    }
    await _applyEdit({
      'op': 'apply_preset',
      'node_id': node.nodeId,
      'property': property,
      'keyframes': keyframes,
      'easing': preset['easing'] ?? 'linear',
    });
  }

  Future<void> _appendToScene({
    required String assetId,
    required String valuesJson,
    required double offsetX,
    required double offsetY,
  }) async {
    if (_root.isEmpty) return;
    _busy = true;
    _error = null;
    _notify();
    try {
      final before = _snapshot();
      final sceneJson = await _ensureDraftScene();
      if (sceneJson == null) return;
      final view = await _gateway.append(
        root: _root,
        sceneJson: sceneJson,
        assetId: assetId,
        valuesJson: valuesJson,
        prefix: 'a${_appendSequence++}',
        offsetX: offsetX,
        offsetY: offsetY,
      );
      if (_disposed) return;
      if (!view.ok) {
        _error = _refusal(view.code, view.message);
        return;
      }
      _draftSceneJson = view.sceneJson;
      _draftPreview = view.previewPng;
      _sceneNodes = view.nodes;
      _remember(before);
      _notice = 'Added to the scene';
    } catch (error) {
      _error = 'The asset could not be added to the scene: $error';
    } finally {
      _busy = false;
      _notify();
    }
  }

  void clearScene() {
    final before = _snapshot();
    _scenePreviewTimer?.cancel();
    _scenePreviewMilliseconds = 0;
    _draftSceneJson = null;
    _draftPreview = null;
    _sceneNodes = const [];
    _selectedNodeIds.clear();
    _appendSequence = 0;
    _remember(before);
    _notify();
  }

  /// Moves the composition preview to an exact moment so a curve can be judged
  /// by the frame it produces instead of the first frame alone.
  void setScenePreviewTime(double seconds) {
    final upper = (sceneDurationSeconds * 1000).round() - 1;
    final maxMs = upper < 0 ? 0 : upper;
    final ms = (seconds * 1000).round().clamp(0, maxMs);
    if (ms == _scenePreviewMilliseconds) return;
    _scenePreviewMilliseconds = ms;
    _notify();
    _scenePreviewTimer?.cancel();
    _scenePreviewTimer = Timer(const Duration(milliseconds: 100), () {
      unawaited(refreshScenePreviewAtTime());
    });
  }

  /// Re-renders the draft still at the selected moment without touching the
  /// scene, history or project revision.
  Future<void> refreshScenePreviewAtTime() async {
    final sceneJson = _draftSceneJson;
    final root = _root;
    if (sceneJson == null || root.isEmpty || _disposed) return;
    final generation = ++_scenePreviewGeneration;
    final milliseconds = _scenePreviewMilliseconds;
    try {
      final view = await _gateway.preview(
        root: root,
        sceneJson: sceneJson,
        atMilliseconds: milliseconds,
      );
      if (_disposed ||
          generation != _scenePreviewGeneration ||
          _draftSceneJson != sceneJson ||
          milliseconds != _scenePreviewMilliseconds) {
        return;
      }
      if (view.ok && view.png.isNotEmpty) {
        _draftPreview = view.png;
        _notify();
      }
    } catch (_) {
      // A preview that could not be drawn leaves the previous still visible;
      // the scene itself is still valid and the edit is not rolled back.
    }
  }

  /// Replaces one animation track, including its keyframes, easing and curve.
  Future<void> setAnimationCurve(MotionAnimationCurve curve) =>
      _applyEdit({'op': 'set_animation', ...curve.toJson()});

  /// Replaces the scene camera curve; a null camera clears it.
  Future<void> setCameraCurve(MotionCameraCurve? camera) => _applyEdit({
    'op': 'set_camera',
    if (camera != null) ...camera.toJson() else 'keyframes': const [],
  });

  /// Opens a `.ormotion.json` file from disk into the editable draft.
  ///
  /// Rust parses, validates and adopts the scene's images into this library, so
  /// the returned draft edits and renders exactly like one composed in the app.
  Future<MotionSceneView?> importSceneFile(String path) async {
    if (_root.isEmpty || path.trim().isEmpty) return null;
    _busy = true;
    _error = null;
    _notice = null;
    _notify();
    final before = _snapshot();
    try {
      final view = await _gateway.readScene(root: _root, path: path);
      if (_disposed) return null;
      if (!view.ok) {
        _error = _refusal(view.code, view.message);
        return null;
      }
      _seedDraft(view, before);
      _notice = 'Imported ${view.name}';
      return view;
    } catch (error) {
      _error = 'The scene could not be imported: $error';
      return null;
    } finally {
      _busy = false;
      _notify();
    }
  }

  /// Opens one of the bundled starters as the editable draft.
  ///
  /// The starter is copied into the library root first, so the draft this
  /// produces is indistinguishable from an imported scene: the user can edit it,
  /// save it back under a new name, and render it again later.
  Future<MotionSceneView?> loadStarter(MotionStarter starter) async {
    // The support folder resolves asynchronously, and a template can ask for its
    // composition on the first frame of the editor; waiting here is what makes
    // that request land instead of returning before the library exists.
    await initialize();
    if (_root.isEmpty) return null;
    if (kIsWeb) {
      _busy = true;
      _error = null;
      _notice = null;
      _notify();
      final before = _snapshot();
      try {
        final bundle = await rootBundle.load(starter.assetPath);
        final sceneJson = utf8.decode(
          bundle.buffer.asUint8List(bundle.offsetInBytes, bundle.lengthInBytes),
        );
        final view = await _gateway.readStarter(
          root: _root,
          sceneJson: sceneJson,
          path: '',
        );
        if (_disposed) return null;
        if (!view.ok) {
          _error = _refusal(view.code, view.message);
          return null;
        }
        _seedDraft(view, before);
        _notice = 'Loaded ${starter.name}';
        return view;
      } catch (error) {
        _error = 'The starter scene could not be opened: $error';
        return null;
      } finally {
        _busy = false;
        _notify();
      }
    }
    final String path;
    try {
      path = await installMotionStarter(starter, _root);
    } catch (error) {
      _error = 'The starter scene could not be opened: $error';
      _notify();
      return null;
    }
    final view = await importSceneFile(path);
    if (view != null && !_disposed) {
      _notice = 'Loaded ${starter.name}';
      _notify();
    }
    return view;
  }

  /// Reopens a scene saved to this library so it can be edited again.
  Future<MotionSceneView?> openSceneAsset(String assetId) async {
    if (_root.isEmpty) return null;
    _busy = true;
    _error = null;
    _notice = null;
    _notify();
    final before = _snapshot();
    try {
      final view = await _gateway.sceneFromAsset(root: _root, assetId: assetId);
      if (_disposed) return null;
      if (!view.ok) {
        _error = _refusal(view.code, view.message);
        return null;
      }
      _seedDraft(view, before);
      _notice = 'Opened ${view.name}';
      return view;
    } catch (error) {
      _error = 'The saved scene could not be opened: $error';
      return null;
    } finally {
      _busy = false;
      _notify();
    }
  }

  /// What the panel says about a refusal the library or the scene editor answered.
  ///
  /// Every one of these sites used to prefer the engine's own message and fall back to
  /// the wire code, so a person saving a scene read prose written for a log — "the
  /// motion library catalog is invalid: …", "no asset in the library has id
  /// 0b9d2f6e-…". The window's table is the one place a code becomes a sentence, and
  /// its fallback IS the engine's message, so routing through it cannot hide a refusal
  /// the table does not know.
  String _refusal(String code, String message) =>
      projectErrorMessage(ProjectGatewayException(code, message));

  void _seedDraft(MotionSceneView view, _SceneSnapshot before) {
    _scenePreviewTimer?.cancel();
    _scenePreviewMilliseconds = 0;
    _draftSceneJson = view.sceneJson;
    _draftPreview = view.previewPng.isEmpty ? null : view.previewPng;
    _sceneNodes = view.nodes;
    _selectedNodeIds.clear();
    _appendSequence = 0;
    _remember(before);
  }

  // -- node selection ---------------------------------------------------

  /// Selects exactly one node, or clears the selection when `nodeId` is null.
  void selectNode(String? nodeId) {
    if (nodeId == null) {
      if (_selectedNodeIds.isEmpty) return;
      _selectedNodeIds.clear();
      _notify();
      return;
    }
    if (_selectedNodeIds.length == 1 && _selectedNodeIds.contains(nodeId)) {
      return;
    }
    _selectedNodeIds
      ..clear()
      ..add(nodeId);
    _notify();
  }

  /// Adds or removes one node from the selection, for shift-click.
  void toggleNodeSelection(String nodeId) {
    if (!_selectedNodeIds.remove(nodeId)) _selectedNodeIds.add(nodeId);
    _notify();
  }

  /// Replaces (or extends) the selection with a set of ids.
  void selectNodes(Iterable<String> nodeIds, {bool additive = false}) {
    if (!additive) _selectedNodeIds.clear();
    _selectedNodeIds.addAll(nodeIds);
    _notify();
  }

  /// Selects every node that draws something; a group draws nothing, so it is not
  /// part of a canvas selection.
  void selectAllNodes() {
    _selectedNodeIds
      ..clear()
      ..addAll(
        _sceneNodes
            .where((node) => node.kind != 'group')
            .map((node) => node.nodeId),
      );
    _notify();
  }

  void clearNodeSelection() => selectNode(null);

  // -- node edits -------------------------------------------------------

  /// Moves one node to an evaluated canvas position.
  Future<void> moveNode(String nodeId, double x, double y) =>
      _applyEdit({'op': 'move', 'node_id': nodeId, 'x': x, 'y': y});

  /// Moves a whole selection in one step; each target is an evaluated position.
  Future<void> moveNodes(Map<String, ({double x, double y})> targets) {
    if (targets.isEmpty) return Future<void>.value();
    return _applyEdit({
      'op': 'move_many',
      'nodes': [
        for (final entry in targets.entries)
          {'node_id': entry.key, 'x': entry.value.x, 'y': entry.value.y},
      ],
    });
  }

  /// Sets a shape's evaluated box: its top-left corner and its size.
  Future<void> resizeNode(
    String nodeId, {
    required double x,
    required double y,
    required double width,
    required double height,
  }) => _applyEdit({
    'op': 'resize',
    'node_id': nodeId,
    'x': x,
    'y': y,
    'width': width,
    'height': height,
  });

  /// Sets a node's rotation in degrees, counter-clockwise as the scene stores it.
  Future<void> rotateNode(String nodeId, double degrees) =>
      _applyEdit({'op': 'rotate', 'node_id': nodeId, 'degrees': degrees});

  /// Replaces one text node's content, debounced so typing does not render a
  /// frame per keystroke.
  void queueNodeText(String nodeId, String text) {
    _textTimer?.cancel();
    _textTimer = Timer(const Duration(milliseconds: 450), () {
      unawaited(setNodeText(nodeId, text));
    });
  }

  Future<void> setNodeText(String nodeId, String text) {
    _textTimer?.cancel();
    final node = nodeById(nodeId);
    if (node != null && node.text == text) {
      return Future<void>.value();
    }
    return _applyEdit({'op': 'set_text', 'node_id': nodeId, 'text': text});
  }

  /// Sets one node's fill colour.
  Future<void> setNodeColor(
    String nodeId, {
    required int red,
    required int green,
    required int blue,
    int alpha = 255,
  }) => _applyEdit({
    'op': 'set_fill',
    'node_id': nodeId,
    'color': {'red': red, 'green': green, 'blue': blue, 'alpha': alpha},
  });

  /// Sets the fill colour of the whole selection in one step.
  Future<void> setSelectionColor({
    required int red,
    required int green,
    required int blue,
    int alpha = 255,
  }) {
    final ids = [
      for (final node in selectedNodes)
        if (node.kind != 'group') node.nodeId,
    ];
    if (ids.isEmpty) return Future<void>.value();
    if (ids.length == 1) {
      return setNodeColor(
        ids.single,
        red: red,
        green: green,
        blue: blue,
        alpha: alpha,
      );
    }
    return _applyEdit({
      'op': 'set_fill_many',
      'node_ids': ids,
      'color': {'red': red, 'green': green, 'blue': blue, 'alpha': alpha},
    });
  }

  /// Sets an outline on every strokeable node in the selection.
  Future<void> setSelectionStroke({
    required int red,
    required int green,
    required int blue,
    int alpha = 255,
    double width = 4,
  }) {
    final ids = [
      for (final node in selectedNodes)
        if (node.strokeable) node.nodeId,
    ];
    if (ids.isEmpty) return Future<void>.value();
    return _applyEdits([
      for (final id in ids)
        {
          'op': 'set_stroke',
          'node_id': id,
          'color': {'red': red, 'green': green, 'blue': blue, 'alpha': alpha},
          'width': width,
        },
    ]);
  }

  /// Removes the outline from every outlined node in the selection.
  Future<void> clearSelectionStroke() {
    final ids = [
      for (final node in selectedNodes)
        if (node.hasStroke) node.nodeId,
    ];
    if (ids.isEmpty) return Future<void>.value();
    return _applyEdits([
      for (final id in ids) {'op': 'set_stroke', 'node_id': id, 'color': null},
    ]);
  }

  /// Sets a text node's type size in canvas pixels.
  Future<void> setNodeFontSize(String nodeId, double size) => _applyEdit({
    'op': 'set_font_size',
    'node_id': nodeId,
    'font_size': size.clamp(1, 2000),
  });

  /// Sets a text node's type family, or clears the override with `null`.
  Future<void> setNodeFontFamily(String nodeId, String? font) =>
      _applyEdit({'op': 'set_font_family', 'node_id': nodeId, 'font': font});

  /// Sets a text node's weight (`regular`, `medium`, `semibold`, `bold`).
  Future<void> setNodeFontWeight(String nodeId, String weight) => _applyEdit({
    'op': 'set_font_weight',
    'node_id': nodeId,
    'weight': weight,
  });

  /// Sets a text node's alignment inside its box (`start`, `center`, `end`).
  Future<void> setNodeTextAlign(String nodeId, String align) =>
      _applyEdit({'op': 'set_text_align', 'node_id': nodeId, 'align': align});

  /// Sets a text node's line height as a multiple of its type size.
  Future<void> setNodeLineHeight(String nodeId, double lineHeight) =>
      _applyEdit({
        'op': 'set_line_height',
        'node_id': nodeId,
        'line_height': lineHeight.clamp(0.8, 3.0),
      });

  /// Sets a text node's tracking in points; negative tightens.
  Future<void> setNodeLetterSpacing(String nodeId, double spacing) =>
      _applyEdit({
        'op': 'set_letter_spacing',
        'node_id': nodeId,
        'letter_spacing': spacing.clamp(-50.0, 200.0),
      });

  /// Rounds a shape node's corners in canvas pixels; `null` restores the square
  /// corner.
  Future<void> setNodeCornerRadius(String nodeId, double? radius) =>
      _applyEdit({
        'op': 'set_corner_radius',
        'node_id': nodeId,
        if (radius != null) 'corner_radius': radius.clamp(0.0, 4096.0),
      });

  /// A shape node's corner radius from the draft document, so the inspector shows
  /// what the scene actually carries rather than a remembered value.
  double nodeCornerRadius(String nodeId) {
    final json = _draftSceneJson;
    if (json == null) return 0;
    try {
      final decoded = jsonDecode(json);
      final nodes = decoded is Map ? decoded['nodes'] : null;
      if (nodes is! List) return 0;
      for (final entry in nodes) {
        if (entry is! Map || entry['node_id'] != nodeId) continue;
        return (entry['corner_radius'] as num?)?.toDouble() ?? 0;
      }
    } catch (_) {
      // An unreadable draft shows the square corner; the edit path validates it.
    }
    return 0;
  }

  /// A text node's typography, read from the draft document.
  ///
  /// The generated bridge views predate these fields, and regenerating them for
  /// six optional values would force a toolchain upgrade in the same change. The
  /// draft JSON is the same contract the edits go back through, so reading it here
  /// keeps one source of truth and no second model.
  MotionNodeTypography? nodeTypography(String nodeId) {
    final json = _draftSceneJson;
    if (json == null) return null;
    try {
      final decoded = jsonDecode(json);
      final nodes = decoded is Map ? decoded['nodes'] : null;
      if (nodes is! List) return null;
      for (final entry in nodes) {
        if (entry is! Map) continue;
        if (entry['node_id'] != nodeId) continue;
        return MotionNodeTypography(
          font: entry['font'] as String?,
          weight: entry['font_weight'] as String?,
          align: entry['text_align'] as String?,
          lineHeight: (entry['line_height'] as num?)?.toDouble(),
          letterSpacing: (entry['letter_spacing'] as num?)?.toDouble(),
          hasBox: entry['size'] is Map,
        );
      }
    } catch (_) {
      // An unreadable draft simply shows the defaults; the edit path validates it.
    }
    return null;
  }

  /// Removes one node, its children and the animations that targeted it.
  Future<void> deleteNode(String nodeId) {
    _selectedNodeIds.remove(nodeId);
    return _applyEdit({'op': 'delete', 'node_id': nodeId});
  }

  /// Removes the whole selection in one step.
  Future<void> deleteSelectedNodes() {
    final ids = _selectedNodeIds.toList();
    if (ids.isEmpty) return Future<void>.value();
    _selectedNodeIds.clear();
    return _applyEdit({'op': 'delete_many', 'node_ids': ids});
  }

  /// Appends a new text node at a canvas position and selects it.
  Future<void> addTextNode({
    String text = 'New text',
    double? x,
    double? y,
    double fontSize = 72,
  }) async {
    final canvas = canvasSize;
    final nodeId = _nextTextNodeId();
    if (_draftSceneJson == null) {
      final sceneJson = await _ensureDraftScene();
      if (sceneJson == null) return;
      _notify();
    }
    await _applyEdit(
      {
        'op': 'add_text',
        'node_id': nodeId,
        'text': text,
        'x': x ?? canvas.width * 0.12,
        'y': y ?? canvas.height * 0.42,
        'font_size': fontSize,
      },
      selectNodeIds: {nodeId},
    );
  }

  /// Appends one library asset to the composition at a canvas position.
  Future<void> addAssetFromLibrary(String assetId, {double? x, double? y}) {
    final canvas = canvasSize;
    return _appendToScene(
      assetId: assetId,
      valuesJson: '{}',
      offsetX: x ?? canvas.width * 0.25,
      offsetY: y ?? canvas.height * 0.25,
    );
  }

  // -- draft history ----------------------------------------------------

  /// Restores the previous draft state, or the next one after an undo.
  void _applySnapshot(_SceneSnapshot snapshot) {
    _draftSceneJson = snapshot.sceneJson;
    _draftPreview = snapshot.preview;
    _sceneNodes = snapshot.nodes;
    _selectedNodeIds
      ..clear()
      ..addAll(
        snapshot.selected.where(
          (id) => snapshot.nodes.any((node) => node.nodeId == id),
        ),
      );
    _notify();
    if (_scenePreviewMilliseconds > 0) {
      unawaited(refreshScenePreviewAtTime());
    }
  }

  /// Undoes the last change to the composition draft.
  ///
  /// Project history is separate: this never touches the project revision, so a
  /// draft undo cannot take back an edit that was already applied to the project.
  void undoScene() {
    if (_undoStack.isEmpty) return;
    _redoStack.add(_snapshot());
    if (_redoStack.length > _maxHistory) _redoStack.removeAt(0);
    _applySnapshot(_undoStack.removeLast());
  }

  void redoScene() {
    if (_redoStack.isEmpty) return;
    _undoStack.add(_snapshot());
    if (_undoStack.length > _maxHistory) _undoStack.removeAt(0);
    _applySnapshot(_redoStack.removeLast());
  }

  _SceneSnapshot _snapshot() => _SceneSnapshot(
    sceneJson: _draftSceneJson,
    preview: _draftPreview,
    nodes: _sceneNodes,
    selected: Set<String>.of(_selectedNodeIds),
  );

  /// Records a state that undo can return to, and drops the redo branch.
  void _remember(_SceneSnapshot before) {
    _undoStack.add(before);
    if (_undoStack.length > _maxHistory) _undoStack.removeAt(0);
    _redoStack.clear();
  }

  // -- library selection ------------------------------------------------

  void toggleAssetSelection(String assetId) {
    if (!_selectedAssetIds.remove(assetId)) _selectedAssetIds.add(assetId);
    _notify();
  }

  void clearAssetSelection() {
    if (_selectedAssetIds.isEmpty) return;
    _selectedAssetIds.clear();
    _notify();
  }

  /// Selects every asset the current filter shows, for a bulk action.
  void selectAllVisibleAssets() {
    _selectedAssetIds
      ..clear()
      ..addAll(visibleEntries.map((entry) => entry.assetId));
    _notify();
  }

  /// Removes every selected library asset. Each removal is its own atomic write;
  /// a failure names the first refusal and leaves the rest removed.
  Future<void> deleteSelectedAssets() async {
    if (_root.isEmpty || _selectedAssetIds.isEmpty) return;
    final ids = _selectedAssetIds.toList();
    _busy = true;
    _error = null;
    _notify();
    var removed = 0;
    String? failure;
    try {
      for (final assetId in ids) {
        final view = await _gateway.remove(_root, assetId);
        if (_disposed) return;
        if (!view.ok) {
          failure ??= _refusal(view.code, view.message);
          continue;
        }
        if (view.removed) removed += 1;
        _selectedAssetIds.remove(assetId);
        if (_selected?.assetId == assetId) {
          _selected = null;
          _values = const {};
          _assetPreview = null;
        }
      }
      _selectedAssetIds.clear();
      if (failure != null) {
        _error = failure;
      } else {
        _notice = removed == 1 ? 'Removed 1 asset' : 'Removed $removed assets';
      }
    } catch (error) {
      _error = 'The assets could not be removed: $error';
    } finally {
      _busy = false;
      await refresh();
      _notify();
    }
  }

  /// Appends every selected library asset to the composition, stepping each one so
  /// they do not land on top of each other.
  Future<void> addSelectedAssetsToScene() async {
    if (_selectedAssetIds.isEmpty) return;
    final ids = _selectedAssetIds
        .where(
          (id) => entries.any(
            (entry) => entry.assetId == id && entry.kind != 'motion',
          ),
        )
        .toList();
    if (ids.isEmpty) {
      _error = 'A motion preset applies to a selected object, not to the composition.';
      _notify();
      return;
    }
    final canvas = canvasSize;
    for (var index = 0; index < ids.length; index++) {
      await addAssetFromLibrary(
        ids[index],
        x: canvas.width * 0.2 + index * 32,
        y: canvas.height * 0.2 + index * 32,
      );
    }
    _notice = ids.length == 1
        ? 'Added to the scene'
        : 'Added ${ids.length} assets to the scene';
    _notify();
  }

  /// The draft scene, created on demand so a gesture on an empty panel starts a
  /// composition instead of doing nothing.
  Future<String?> _ensureDraftScene() async {
    final existing = _draftSceneJson;
    if (existing != null) return existing;
    final created = await _gateway.newScene(
      name: 'Composition',
      width: 1920,
      height: 1080,
      seconds: 5,
    );
    if (_disposed) return null;
    if (!created.ok) {
      _error = _refusal(created.code, created.message);
      return null;
    }
    _adoptScene(created);
    return created.sceneJson;
  }

  /// Nudges the one selected node by a canvas-space delta.
  Future<void> nudgeSelectedNode(double dx, double dy) {
    final node = selectedNode;
    if (node == null) return Future<void>.value();
    return moveNode(node.nodeId, node.x + dx, node.y + dy);
  }

  String _nextTextNodeId() {
    final used = _sceneNodes.map((node) => node.nodeId).toSet();
    var index = 1;
    while (used.contains('text-$index')) {
      index += 1;
    }
    return 'text-$index';
  }

  Future<void> _applyEdit(
    Map<String, Object?> edit, {
    Set<String>? selectNodeIds,
  }) => _applyEdits([edit], selectNodeIds: selectNodeIds);

  /// Applies edits in order, as one undo step.
  Future<void> _applyEdits(
    List<Map<String, Object?>> edits, {
    Set<String>? selectNodeIds,
  }) async {
    final sceneJson = _draftSceneJson;
    if (sceneJson == null || _root.isEmpty || edits.isEmpty) return;
    final before = _snapshot();
    _busy = true;
    _error = null;
    _notify();
    MotionSceneView? last;
    var changed = false;
    try {
      var current = sceneJson;
      for (final edit in edits) {
        final view = await _gateway.editScene(
          root: _root,
          sceneJson: current,
          editJson: jsonEncode(edit),
        );
        if (_disposed) return;
        if (!view.ok) {
          _error = _refusal(view.code, view.message);
          break;
        }
        current = view.sceneJson;
        last = view;
      }
      if (last != null && !identical(last.sceneJson, sceneJson)) {
        _adoptScene(last);
        if (selectNodeIds != null) {
          _selectedNodeIds
            ..clear()
            ..addAll(selectNodeIds);
        }
        _remember(before);
        changed = true;
      }
    } catch (error) {
      _error = 'The edit could not be applied: $error';
    } finally {
      _busy = false;
      _notify();
      if (changed && _scenePreviewMilliseconds > 0) {
        unawaited(refreshScenePreviewAtTime());
      }
    }
  }

  /// Takes a scene the bridge returned as the new draft, keeping a selection that
  /// still names a node.
  void _adoptScene(MotionSceneView view) {
    _draftSceneJson = view.sceneJson;
    _draftPreview = view.previewPng;
    _sceneNodes = view.nodes;
    _selectedNodeIds.removeWhere(
      (id) => !_sceneNodes.any((node) => node.nodeId == id),
    );
  }

  Future<MotionAssetView?> saveSceneToLibrary({
    String name = '',
    String? category,
  }) async {
    final sceneJson = _draftSceneJson;
    if (sceneJson == null || _root.isEmpty) return null;
    _busy = true;
    _notify();
    try {
      final view = await _gateway.saveScene(
        root: _root,
        sceneJson: sceneJson,
        name: name,
        category: category,
      );
      if (_disposed) return null;
      if (!view.ok) {
        _error = _refusal(view.code, view.message);
        return null;
      }
      _notice = 'Saved ${view.name} to the library';
      await refresh();
      await selectEntryById(view.assetId);
      return view;
    } catch (error) {
      _error = 'The scene could not be saved: $error';
      return null;
    } finally {
      _busy = false;
      _notify();
    }
  }

  Future<MotionMaterializationView?> materializeSelected(
    String outputPath, {
    int? width,
    int? height,
  }) async {
    final selected = _selected;
    if (selected == null || _root.isEmpty) return null;
    final settings = _generation;
    return _materializeAsset(
      selected.assetId,
      jsonEncode(_values),
      outputPath,
      width ?? settings.width,
      height ?? settings.height,
      settings.frameRateNumerator,
      settings.frameRateDenominator,
    );
  }

  Future<MotionMaterializationView?> materializeDrag(
    MotionAssetDragData data,
    String outputPath, {
    int? width,
    int? height,
  }) {
    final settings = _generation;
    return _materializeAsset(
      data.assetId,
      data.valuesJson,
      outputPath,
      width ?? settings.width,
      height ?? settings.height,
      settings.frameRateNumerator,
      settings.frameRateDenominator,
    );
  }

  Future<MotionMaterializationView?> _materializeAsset(
    String assetId,
    String valuesJson,
    String outputPath,
    int width,
    int height,
    int frameRateNumerator,
    int frameRateDenominator,
  ) async {
    _busy = true;
    _error = null;
    _notify();
    try {
      final view = await _gateway.materializeAsset(
        root: _root,
        assetId: assetId,
        valuesJson: valuesJson,
        outputPath: outputPath,
        frameRateNumerator: frameRateNumerator,
        frameRateDenominator: frameRateDenominator,
        width: width,
        height: height,
      );
      if (!_disposed && !view.succeeded) {
        _error = _refusal(view.code, view.message);
      }
      return view;
    } catch (error) {
      _error = 'The asset could not be rendered: $error';
      return null;
    } finally {
      _busy = false;
      _notify();
    }
  }

  Future<MotionMaterializationView?> materializeDraft(
    String outputPath, {
    int? width,
    int? height,
  }) async {
    final sceneJson = _draftSceneJson;
    if (sceneJson == null || _root.isEmpty) return null;
    final settings = _generation;
    _busy = true;
    _error = null;
    _notify();
    try {
      final view = await _gateway.materializeScene(
        root: _root,
        sceneJson: sceneJson,
        outputPath: outputPath,
        frameRateNumerator: settings.frameRateNumerator,
        frameRateDenominator: settings.frameRateDenominator,
        width: width ?? settings.width,
        height: height ?? settings.height,
      );
      if (!_disposed && !view.succeeded) {
        _error = _refusal(view.code, view.message);
      }
      return view;
    } catch (error) {
      _error = 'The scene could not be rendered: $error';
      return null;
    } finally {
      _busy = false;
      _notify();
    }
  }

  /// Records a materialisation this controller put on the timeline. The
  /// panel's "on timeline" row reads it; a failed render records nothing.
  void recordInsert(MotionMaterializationView view, MotionInsertSource source) {
    if (!view.succeeded) return;
    insertLog?.record(
      MotionInsertRecord(
        outputPath: view.outputPath,
        sceneName: view.sceneName,
        width: view.width,
        height: view.height,
        frameCount: view.frameCount.toInt(),
        source: source,
      ),
    );
  }

  Future<void> _renderAssetPreview({bool refresh = false}) async {
    final selected = _selected;
    if (selected == null || _root.isEmpty || _disposed) return;
    try {
      final view = await _gateway.assetScene(
        root: _root,
        assetId: selected.assetId,
        valuesJson: jsonEncode(_values),
      );
      if (_disposed) return;
      if (!view.ok) {
        _error = _refusal(view.code, view.message);
      } else {
        _assetPreview = view.previewPng;
      }
      if (refresh) _notify();
    } catch (error) {
      if (!_disposed) {
        _error = 'The preview could not be rendered: $error';
        _notify();
      }
    }
  }

  Map<String, Object?> _defaultValues(MotionAssetView view) {
    final values = <String, Object?>{};
    for (final parameter in view.parameters) {
      try {
        values[parameter.id] = jsonDecode(parameter.defaultJson);
      } catch (_) {
        values[parameter.id] = switch (parameter.kind) {
          'number' => 0.0,
          'color' => {'red': 255, 'green': 255, 'blue': 255, 'alpha': 255},
          _ => '',
        };
      }
    }
    return values;
  }

  void _notify() {
    if (!_disposed) notifyListeners();
  }

  @override
  void dispose() {
    _disposed = true;
    _previewTimer?.cancel();
    _textTimer?.cancel();
    _scenePreviewTimer?.cancel();
    super.dispose();
  }
}

/// One reversible state of the composition draft.
///
/// The preview bytes are shared, not copied: a `Uint8List` the bridge returned is
/// immutable here, so a snapshot costs one scene string plus references.
class _SceneSnapshot {
  const _SceneSnapshot({
    required this.sceneJson,
    required this.preview,
    required this.nodes,
    required this.selected,
  });

  final String? sceneJson;
  final Uint8List? preview;
  final List<MotionSceneNodeView> nodes;
  final Set<String> selected;
}

/// One text node's optional typography overrides, as the scene stores them.
///
/// `null` means "no override": the renderer then picks the family from the text and
/// the historical metrics, which is what every scene authored before schema version 2
/// expects.
class MotionNodeTypography {
  const MotionNodeTypography({
    this.font,
    this.weight,
    this.align,
    this.lineHeight,
    this.letterSpacing,
    this.hasBox = false,
  });

  /// `inter`, `be_vietnam_pro`, or null for the automatic choice.
  final String? font;

  /// `regular`, `medium`, `semibold`, `bold`, or null for regular.
  final String? weight;

  /// `start`, `center`, `end`, or null for start.
  final String? align;

  /// A multiple of the type size, or null for the historical 1.32.
  final double? lineHeight;

  /// Tracking in points, or null for none.
  final double? letterSpacing;

  /// Whether the node names a box. Without one the node keeps the historical
  /// single-line measurement.
  final bool hasBox;

  double get effectiveLineHeight => lineHeight ?? 1.32;

  double get effectiveLetterSpacing => letterSpacing ?? 0;

  String get effectiveWeight => weight ?? 'regular';

  String get effectiveAlign => align ?? 'start';
}
