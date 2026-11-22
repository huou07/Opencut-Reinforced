import 'dart:convert';
import 'dart:io';

import 'package:path_provider/path_provider.dart';

/// The sequence a project last delivered, so a later export can copy the frames
/// the project has not changed.
///
/// This is not project state and must not become a promise about the frames: the
/// sidecar plan beside the delivery is what says which frames still match, and the
/// host checks it and degrades to a full render when it cannot. What is stored here
/// is only the ADDRESS — a folder path — so the next export can ask the question at
/// all. A stale or hand-edited answer costs a full render, never a wrong file.
class DeliveryMemory {
  const DeliveryMemory({this.deliveries = const {}});

  /// Project id to the folder that project last delivered a sequence into.
  final Map<String, String> deliveries;

  DeliveryMemory withDelivery(String projectId, String path) =>
      DeliveryMemory(deliveries: {...deliveries, projectId: path});

  /// The folder `projectId` last delivered, or null when it never has.
  String? forProject(String projectId) => deliveries[projectId];

  Map<String, Object?> toJson() => {'version': 1, 'deliveries': deliveries};

  static DeliveryMemory fromJson(Object? value) {
    if (value is! Map<String, Object?>) return const DeliveryMemory();
    final raw = value['deliveries'];
    if (raw is! Map) return const DeliveryMemory();
    final entries = <String, String>{};
    for (final entry in raw.entries) {
      final key = entry.key;
      final path = entry.value;
      // A non-string on either side is not a delivery this build can ask about, and
      // dropping ONE entry is better than refusing the file: every other project's
      // memory is still good.
      if (key is String && path is String && key.isNotEmpty && path.isNotEmpty) {
        entries[key] = path;
      }
    }
    return DeliveryMemory(deliveries: entries);
  }
}

/// Keeps [DeliveryMemory] in the app's support directory.
///
/// Beside the editor preferences rather than in a project file: a delivery folder is
/// a fact about this machine's file system, and a project moved to another machine
/// must not inherit a path that does not exist there. The host's own copy-frames
/// check is what makes a stale path harmless.
class DeliveryMemoryStore {
  DeliveryMemoryStore({Future<Directory> Function()? supportDirectory})
    : _supportDirectory = supportDirectory ?? getApplicationSupportDirectory;

  final Future<Directory> Function() _supportDirectory;
  Future<void> _pending = Future<void>.value();
  DeliveryMemory? _lastKnown;

  static const String fileName = 'deliveries.json';

  Future<File> stateFile() async {
    final support = await _supportDirectory();
    return File('${support.path}${Platform.pathSeparator}$fileName');
  }

  /// The value this store last read or wrote, or null before either.
  DeliveryMemory? get lastKnown => _lastKnown;

  /// A missing or unreadable file means "nothing remembered": a person who has to
  /// re-render a sequence gets a slow export, not a broken application.
  Future<DeliveryMemory> load() async {
    try {
      final file = await stateFile();
      if (!await file.exists()) {
        _lastKnown = const DeliveryMemory();
        return _lastKnown!;
      }
      final memory = DeliveryMemory.fromJson(
        jsonDecode(await file.readAsString()),
      );
      _lastKnown = memory;
      return memory;
    } catch (_) {
      _lastKnown = const DeliveryMemory();
      return _lastKnown!;
    }
  }

  Future<void> save(DeliveryMemory memory) {
    _lastKnown = memory;
    final write = _pending.then((_) async {
      final file = await stateFile();
      await file.parent.create(recursive: true);
      final temporary = File('${file.path}.tmp');
      await temporary.writeAsString(jsonEncode(memory.toJson()));
      await temporary.rename(file.path);
    });
    _pending = write.catchError((_) {});
    return write;
  }

  /// Applies one more delivery and writes the result.
  ///
  /// A change, not a whole value, for the reason every other preference store
  /// learned the hard way: the surfaces that write this do not share a cached copy,
  /// and a save of a copy read earlier would drop a delivery recorded since.
  Future<DeliveryMemory> record(String projectId, String path) async {
    final next = (await load()).withDelivery(projectId, path);
    await save(next);
    return next;
  }
}

/// A [DeliveryMemoryStore] that keeps its value in a field.
///
/// The same seam as `MemorySessionStore`: a widget lane must not read or write the
/// developer's own support directory, and the rules that decide whether a reuse is
/// offered are worth testing without a plugin.
class InMemoryDeliveryMemoryStore extends DeliveryMemoryStore {
  InMemoryDeliveryMemoryStore({this.memory = const DeliveryMemory()});

  /// The value the store holds. Public because a lane inspects it rather than
  /// re-reading through [load].
  DeliveryMemory memory;

  @override
  Future<DeliveryMemory> load() async => memory;

  @override
  Future<void> save(DeliveryMemory memory) async {
    this.memory = memory;
  }
}

/// Whether the folder a remembered delivery names still looks like one.
///
/// The memory survives a restart now, which means it can outlive the folder: a
/// person who deletes a delivery, or moves it, still has its address on disk. The
/// host would refuse that address and render every frame — correctly — but the
/// dialog has already promised "frames this project has not changed are copied"
/// by then, and a promise that turns into a slow export is worse than no promise.
///
/// Only the cheap question is asked here: does a folder exist at that path and
/// does it hold a plan sidecar beside it. Whether the FRAMES still match is the
/// plan's answer, which needs the project and belongs to the host. Answering "no"
/// or "cannot tell" both mean the dialog says nothing, so a permission error
/// costs a note rather than a wrong promise.
Future<bool> deliveryLooksReusable(String path) async {
  try {
    final folder = Directory(path);
    if (!await folder.exists()) return false;
    final plan = File('$path.plan.json');
    return await plan.exists();
  } catch (_) {
    return false;
  }
}
