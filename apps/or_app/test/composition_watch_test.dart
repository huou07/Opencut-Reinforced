import 'package:flutter_test/flutter_test.dart';
import 'package:or_app/screens/composition_watch.dart';

/// A folder the test controls: the fingerprint it answers and how often it is asked.
class _Folder {
  int? fingerprint = 1;
  int reads = 0;
  int reloads = 0;

  CompositionWatch watch({Duration interval = const Duration(seconds: 2)}) =>
      CompositionWatch(
        readFingerprint: () async {
          reads += 1;
          return fingerprint;
        },
        reload: () async {
          reloads += 1;
        },
        interval: interval,
      );
}

void main() {
  test('a folder that did not move is not read again', () async {
    final folder = _Folder();
    final watch = folder.watch();
    await watch.poll();
    expect(folder.reloads, 1, reason: 'the first poll always reads');
    await watch.poll();
    await watch.poll();
    expect(
      folder.reloads,
      1,
      reason:
          'a list that already states the folder must not be replaced by the '
          'same list every two seconds',
    );
  });

  test('a folder that moved is read again', () async {
    final folder = _Folder();
    final watch = folder.watch();
    await watch.poll();
    folder.fingerprint = 2;
    await watch.poll();
    expect(folder.reloads, 2);
    expect(watch.reloads, 2);
  });

  test('a ledger that stays unreadable keeps being asked', () async {
    // The failure this guards: once the fingerprint is null it stays null, so a
    // poll that compares "null equals the null I saw last time" stops reading
    // forever and freezes the panel on its last answer — exactly while a person
    // most needs to be told something. Null means unknown, never unchanged.
    final folder = _Folder();
    final watch = folder.watch();
    folder.fingerprint = null;
    await watch.poll();
    await watch.poll();
    await watch.poll();
    expect(folder.reloads, 3);
    folder.fingerprint = 4; // the ledger becomes readable again
    await watch.poll();
    expect(
      folder.reloads,
      4,
      reason: 'a folder that becomes readable must be read, not assumed still',
    );
  });

  test(
    'reading twice for one update is avoided but a save is not mistaken for a '
    'save',
    () async {
      // The reload itself may change the fingerprint (the panel is the thing writing
      // the ledger when a render happens). The fingerprint taken AFTER the reload is
      // what the next poll compares against, so this settles in one extra read rather
      // than looping.
      final folder = _Folder();
      final watch = folder.watch();
      folder.fingerprint = 1;
      await watch.poll();
      folder.fingerprint = 2; // a render finished while the list was being read
      await watch.poll();
      await watch.poll();
      expect(folder.reloads, 2);
    },
  );

  test('a reload that changes the folder is seen once, not forever', () async {
    // The panel is itself a writer: pressing Render writes the ledger, so the reload a
    // poll triggers can move the fingerprint it just read. Taking the fingerprint again
    // AFTER the reload leaves one number both sides agree on; taking it before would
    // make the next poll read again for a change this poll caused, every two seconds.
    var fingerprint = 1;
    var reloads = 0;
    final watch = CompositionWatch(
      readFingerprint: () async => fingerprint,
      reload: () async {
        reloads += 1;
        fingerprint += 1; // the render this reload asked for
      },
    );
    await watch.poll();
    expect(reloads, 1);
    await watch.poll();
    await watch.poll();
    expect(
      reloads,
      1,
      reason: 'a folder the last read already reflected must not be read again',
    );
  });

  test('a poll that throws is counted, not thrown at the timer', () async {
    // The timer drives poll through `unawaited`, so a throw inside it is an unhandled
    // async error in a callback nothing awaits — the kind that surfaces as a red screen
    // in a widget test and as a logged stack in the product, far from its cause.
    var calls = 0;
    var reloads = 0;
    final watch = CompositionWatch(
      readFingerprint: () async {
        calls += 1;
        throw StateError('the project went away');
      },
      reload: () async {
        reloads += 1;
      },
    );
    await watch.poll();
    await watch.poll();
    expect(calls, 2, reason: 'a failing poll must still be retried next tick');
    expect(reloads, 0, reason: 'nothing may be replaced by a read that failed');
    expect(
      watch.failures,
      2,
      reason: 'a failure is recorded rather than swallowed',
    );
  });

  test('a reload that throws leaves the fingerprint where it was', () async {
    final folder = _Folder();
    final watch = CompositionWatch(
      readFingerprint: () async => folder.fingerprint,
      reload: () async => throw StateError('the engine went away'),
    );
    await watch.poll();
    expect(watch.failures, 1);
    // The next tick still compares against "unknown", so it reads again rather than
    // deciding the folder is already on screen.
    folder.fingerprint = 2;
    await watch.poll();
    expect(watch.failures, 2);
  });

  test('a watch started twice is one watch', () async {
    final folder = _Folder();
    final watch = folder.watch(interval: const Duration(milliseconds: 10));
    watch.start();
    watch.start();
    expect(watch.isRunning, isTrue);
    expect(folder.reads, 0, reason: 'starting is not polling');
    watch.stop();
    expect(watch.isRunning, isFalse);
  });

  test('a list someone else read can be recorded without a read', () async {
    final folder = _Folder();
    final watch = folder.watch();
    watch.observe(7);
    folder.fingerprint = 7;
    await watch.poll();
    expect(
      folder.reloads,
      0,
      reason:
          'the panel already shows this folder, so polling must not replace it',
    );
  });
}
