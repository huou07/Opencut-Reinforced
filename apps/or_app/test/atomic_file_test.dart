import 'dart:convert';
import 'dart:io';

import 'package:flutter_test/flutter_test.dart';

import 'package:or_app/production/delivery_memory.dart';
import 'package:or_app/production/editor_settings.dart';
import 'package:or_app/production/narration_settings.dart';
import 'package:or_app/production/welcome_store.dart';
import 'package:or_app/support/atomic_file.dart';

/// Two writers, one file.
///
/// Each preference store used a fixed `'${file.path}.tmp'` beside its target. One
/// writer is fine; the app has four `EditorSettingsStore` instances — `main.dart`
/// reads, the shell owns the live one, Settings and the editor preview each build
/// their own — so two saves in the same instant share one temporary name, the
/// first rename takes it, and the second answers
/// `PathNotFoundException: Cannot rename file to '…/editor-settings.json', path =
/// '…/editor-settings.json.tmp'`. Every store swallows that so the next write
/// still works, which is what makes it silent: the preference is simply gone.
void main() {
  late Directory directory;

  setUp(() async {
    directory = await Directory.systemTemp.createTemp('or-atomic');
  });

  tearDown(() async {
    if (await directory.exists()) await directory.delete(recursive: true);
  });

  Future<Directory> support() async => directory;

  test('two stores saving at the same instant both land', () async {
    final first = EditorSettingsStore(supportDirectory: support);
    final second = EditorSettingsStore(supportDirectory: support);
    await Future.wait([
      first.save(
        const EditorSettings(showInspector: true, tipsDismissed: true),
      ),
      second.save(const EditorSettings(showGuides: true)),
    ]);
    final file = await first.settingsFile();
    final saved = jsonDecode(await file.readAsString()) as Map<String, Object?>;
    expect(
      saved['show_inspector'] == true || saved['show_guides'] == true,
      isTrue,
      reason: 'one of the two writes has to survive; both failing is the bug',
    );
  });

  test(
    'twenty saves in flight leave one file and no temporary behind',
    () async {
      final stores = [
        for (var index = 0; index < 20; index++)
          EditorSettingsStore(supportDirectory: support),
      ];
      await Future.wait([
        for (var index = 0; index < stores.length; index++)
          stores[index].save(EditorSettings(tipsDismissed: index.isEven)),
      ]);
      final entries = directory.listSync().map((entry) => entry.path).toList();
      expect(
        entries.where((path) => path.endsWith('.tmp')),
        isEmpty,
        reason: 'a temporary left behind is a file the next run has to explain',
      );
      final file = await stores.first.settingsFile();
      expect(await file.exists(), isTrue);
      expect(
        jsonDecode(await file.readAsString()),
        isA<Map<String, Object?>>(),
        reason:
            'a half-written file would not parse, which is what the atomic '
            'replace exists to prevent',
      );
    },
  );

  test('a save that cannot be renamed leaves no debris', () async {
    final target = File('${directory.path}/blocked.json');
    // A directory where the target should be: the rename cannot land.
    await Directory(target.path).create();
    await expectLater(
      writeJsonAtomically(target, const {'a': 1}),
      throwsA(isA<FileSystemException>()),
    );
    expect(
      directory
          .listSync()
          .map((entry) => entry.path)
          .where((path) => path.endsWith('.tmp')),
      isEmpty,
    );
  });

  test('the other preference stores share the same rule', () async {
    final narration = NarrationSettingsStore(supportDirectory: support);
    final welcome = WelcomeStore(supportDirectory: support);
    final deliveries = DeliveryMemoryStore(supportDirectory: support);
    await Future.wait([
      narration.save(const NarrationSettings()),
      welcome.save(const WelcomeState(dismissed: true)),
      deliveries.save(const DeliveryMemory()),
    ]);
    expect(await (await narration.settingsFile()).exists(), isTrue);
    expect(await (await welcome.stateFile()).exists(), isTrue);
    expect(await (await deliveries.stateFile()).exists(), isTrue);
  });

  test('a temporary is never the file a reader is handed', () async {
    final target = File('${directory.path}/reader.json');
    await writeJsonAtomically(target, const {'version': 1});
    final read = await target.readAsString();
    expect(jsonDecode(read), {'version': 1});
    await writeStringAtomically(target, '{"version": 2}');
    expect(jsonDecode(await target.readAsString()), {'version': 2});
  });

  test('a replace a reader is holding is retried, not dropped', () async {
    // Windows refuses `MoveFileEx` onto a destination another handle has open
    // (`Access is denied, errno = 5`) and POSIX allows it, so a lane that only
    // ran on Debian could not see this. Measured on the Windows gate of
    // 2026-12-08: `a save is one step, so a reader never sees half a file` failed
    // with exactly that error, and every store swallows a failed write, so the
    // save vanished with no message at all.
    final temporary = File('${directory.path}/held.json.1-1-1.tmp');
    final target = File('${directory.path}/held.json');
    await temporary.writeAsString('{"version": 2}');
    var refusals = 0;
    await replaceWithRetry(
      temporary,
      target,
      rename: (from, to) async {
        if (refusals < 2) {
          refusals++;
          throw FileSystemException(
            "Cannot rename file to '${to.path}'",
            from.path,
            const OSError('Access is denied', 5),
          );
        }
        await from.rename(to.path);
      },
    );
    expect(refusals, 2, reason: 'both refusals must have been retried');
    expect(jsonDecode(await target.readAsString()), {'version': 2});

    // Past the budget the refusal is reported rather than swallowed: a store
    // that cannot save must not look as though it did.
    final stuck = File('${directory.path}/stuck.json.1-1-1.tmp');
    await stuck.writeAsString('{"version": 3}');
    var attempts = 0;
    await expectLater(
      replaceWithRetry(
        stuck,
        File('${directory.path}/stuck.json'),
        rename: (from, to) async {
          attempts++;
          throw FileSystemException(
            "Cannot rename file to '${to.path}'",
            from.path,
            const OSError('Access is denied', 5),
          );
        },
      ),
      throwsA(isA<FileSystemException>()),
    );
    expect(attempts, greaterThan(1), reason: 'a transient refusal is retried');
    expect(attempts, lessThan(200), reason: 'and the budget is finite');
  });

  test('a read the system refuses is retried, not answered empty', () async {
    // The other half of the same failure, and the one that cost the most: every
    // store answers defaults for a read it cannot complete, so a refused read is
    // indistinguishable from "this person saved nothing". Measured on the Windows
    // gate of 2026-12-08 — `Actual: [160, 163, 166, 174]`, four of the reader's
    // answers came back empty while twelve saves ran.
    final file = File('${directory.path}/read.json');
    await file.writeAsString('{"version": 4}');
    var refusals = 0;
    final read = await readStringRetrying(
      file,
      read: (target) async {
        if (refusals < 2) {
          refusals++;
          throw FileSystemException(
            'The process cannot access the file',
            target.path,
            const OSError('The process cannot access the file', 32),
          );
        }
        return target.readAsString();
      },
    );
    expect(refusals, 2, reason: 'both refusals must have been retried');
    expect(read, '{"version": 4}');

    // A file that is not there answers null — a first run is not a failure —
    // and a refusal past the budget is reported so a broken file is not silent.
    expect(
      await readStringRetrying(File('${directory.path}/absent.json')),
      isNull,
    );
    await expectLater(
      readStringRetrying(
        file,
        read: (target) async => throw FileSystemException(
          'The process cannot access the file',
          target.path,
          const OSError('The process cannot access the file', 32),
        ),
      ),
      throwsA(isA<FileSystemException>()),
    );
  });

  test('a name that is briefly gone is not answered empty', () async {
    // Windows answers a replace by removing the name and creating it again, so a
    // reader that asks `exists()` in that gap is told there is no file at all --
    // and every store answers defaults for a read it cannot complete. Measured on
    // the Windows gate of 2026-12-08: `Actual: [22, 91, 155, 170, 215, 218]`, six
    // answers came back empty with nothing refused.
    final file = File('${directory.path}/gap.json');
    await file.writeAsString('{"version": 5}');
    var absences = 0;
    final read = await readStringRetrying(
      file,
      read: (target) async {
        if (absences < 3) {
          absences++;
          return null; // the gap between remove and rename
        }
        return target.readAsString();
      },
    );
    expect(absences, 3, reason: 'the gap must be waited out, not reported');
    expect(read, '{"version": 5}');

    // A file that really is not there stops waiting after the grace rather than
    // holding the caller for the whole replace budget.
    final clock = Stopwatch()..start();
    expect(
      await readStringRetrying(File('${directory.path}/absent.json')),
      isNull,
    );
    expect(clock.elapsed, lessThan(replaceBudget));
  });

  test('an absent name is still asked a few times, however slow the host', () async {
    // The Windows gate of 2026-12-10 failed the lane above with `absences: 2`: 25 ms of
    // wall clock bought only two attempts on a host running the whole suite at once, so a
    // gap that is real in the first attempt or two was answered "no file". The floor on
    // attempts is what makes the wait independent of how loaded the machine is.
    var asked = 0;
    final answer = await readStringRetrying(
      File('${directory.path}/absent-by-design.json'),
      read: (target) async {
        asked++;
        return null;
      },
    );
    expect(answer, isNull, reason: 'a file that is not there is not a failure');
    expect(
      asked,
      absentAttempts,
      reason: 'the floor is attempts, not a wall-clock grace a loaded host undercuts',
    );
  });

  test('a reader that keeps coming back still gets a write through', () async {
    // The retry was a COUNT first — eight attempts from 4 ms, half a second of
    // patience — and the Windows gate failed the same two lanes again, because a
    // lane whose reader loops back to back never leaves a half-second gap. What
    // the app actually needs is to outlast a reader that reopens the file, so the
    // budget has to be longer than any parse a person waits through.
    expect(
      replaceBudget,
      greaterThanOrEqualTo(const Duration(seconds: 2)),
      reason: 'a budget shorter than a busy reader is what failed on Windows',
    );
    expect(
      replaceBudget,
      lessThan(const Duration(seconds: 15)),
      reason: 'a save that hangs is worse than a save that reports',
    );
    expect(replaceBackoffCap, lessThanOrEqualTo(const Duration(seconds: 1)));
  });
}
