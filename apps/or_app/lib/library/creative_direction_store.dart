import 'dart:convert';
import 'dart:io';

import '../support/atomic_file.dart';
import 'creative_directions.dart';

/// The person's own creative directions, kept beside the app's settings.
///
/// A direction is small text, so one JSON file is enough. A copy of a bundled
/// direction is written only when the person asks for it; the bundled list is
/// never written to.
class CreativeDirectionStore {
  CreativeDirectionStore(this._file);

  /// The store used by the app, under the application support directory.
  CreativeDirectionStore.inDirectory(Directory directory)
    : _file = File('${directory.path}/creative-directions.v1.json');

  final File _file;

  Future<List<CreativeDirection>> load() async {
    try {
      // A read the operating system refuses while another writer replaces the
      // file must not answer "no directions": measured on the Windows gate of
      // 2026-12-08, four of a looping reader's answers came back empty that way.
      // `null` means there is no file yet, which IS an empty list.
      final content = await readStringRetrying(_file);
      if (content == null) return const [];
      final decoded = jsonDecode(content);
      if (decoded is! Map<String, Object?>) return const [];
      final items = decoded['directions'];
      if (items is! List) return const [];
      return [
        for (final item in items)
          if (item is Map<String, Object?>) CreativeDirection.fromJson(item),
      ];
    } on FormatException {
      // A hand-edited or truncated file must not take the library down.
      return const [];
    } on FileSystemException {
      return const [];
    }
  }

  /// Replaces the file in one step.
  ///
  /// This wrote in place, and [load] answers `const []` for a file it cannot
  /// parse — which is right for a hand-edited file and wrong for the app's own
  /// half-written one. Measured 2026-12-08 with a reader looping over [load]
  /// while twelve saves ran: seven of the reads saw a truncated document and came
  /// back as "no directions", so a person who saved a direction while the library
  /// was open could find the whole list gone. Every other preference store in the
  /// app already replaces its file atomically (`support/atomic_file.dart`); this
  /// one was missed.
  Future<void> save(List<CreativeDirection> directions) {
    return writeJsonAtomically(_file, {
      'version': 1,
      'directions': [for (final direction in directions) direction.toJson()],
    });
  }

  /// Adds or replaces a direction by id.
  Future<List<CreativeDirection>> upsert(CreativeDirection direction) async {
    final items = [...await load()];
    final index = items.indexWhere((item) => item.id == direction.id);
    if (index == -1) {
      items.add(direction);
    } else {
      items[index] = direction;
    }
    await save(items);
    return items;
  }

  Future<List<CreativeDirection>> remove(String id) async {
    final items = [
      for (final item in await load())
        if (item.id != id) item,
    ];
    await save(items);
    return items;
  }
}

/// A stable id for a copy, so duplicating twice never overwrites the first.
String copiedDirectionId(String baseId, Iterable<String> existing) {
  var index = 1;
  var candidate = '$baseId-mine';
  while (existing.contains(candidate)) {
    index++;
    candidate = '$baseId-mine-$index';
  }
  return candidate;
}
