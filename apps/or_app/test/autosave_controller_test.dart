import 'dart:async';

import 'package:fake_async/fake_async.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:or_app/shell/autosave_controller.dart';

void main() {
  test('a tick reports progress then the outcome', () async {
    final statuses = <AutosaveStatus>[];
    final controller = AutosaveController(
      attempt: () async => AutosaveOutcome.saved,
      onChanged: statuses.add,
    );

    await controller.tick();

    expect(statuses.map((status) => status.label), [
      'Autosaving recovery',
      'Recovery saved',
    ]);
    expect(controller.status.failed, isFalse);
  });

  test('a failed checkpoint marks the status as failed', () async {
    final controller = AutosaveController(
      attempt: () async => AutosaveOutcome.failed,
      onChanged: (_) {},
    );

    await controller.tick();

    expect(controller.status.label, 'Recovery copy did not save');
    expect(controller.status.failed, isTrue);
  });

  test('a project with nothing to save clears the attention label', () async {
    final controller = AutosaveController(
      attempt: () async => AutosaveOutcome.skipped,
      onChanged: (_) {},
    );

    await controller.tick();

    expect(controller.status.label, isNull);
    expect(controller.status.failed, isFalse);
  });

  test('a status from a swapped session is ignored', () async {
    final statuses = <AutosaveStatus>[];
    final controller = AutosaveController(
      attempt: () async => null,
      onChanged: statuses.add,
    );

    await controller.tick();

    expect(statuses.map((status) => status.label), ['Autosaving recovery']);
    expect(controller.status.label, 'Autosaving recovery');
    expect(controller.status.failed, isFalse);
  });

  test('an exception reports attention instead of escaping', () async {
    final controller = AutosaveController(
      attempt: () async => throw StateError('gateway gone'),
      onChanged: (_) {},
    );

    await controller.tick();

    expect(controller.status.failed, isTrue);
    expect(controller.status.label, 'Recovery copy did not save');
  });

  test('ticks do not overlap while an attempt is in flight', () {
    fakeAsync((async) {
      var calls = 0;
      final pending = Completer<AutosaveOutcome>();
      final controller = AutosaveController(
        interval: const Duration(seconds: 1),
        attempt: () {
          calls++;
          return pending.future;
        },
        onChanged: (_) {},
      );

      controller.start();
      async.elapse(const Duration(seconds: 3));
      expect(calls, 1, reason: 'the first attempt never resolved');

      pending.complete(AutosaveOutcome.saved);
      async.flushMicrotasks();
      async.elapse(const Duration(seconds: 1));
      expect(calls, 2);
      controller.stop();
    });
  });

  test('a request made while a checkpoint runs reruns after it', () {
    fakeAsync((async) {
      var calls = 0;
      final completers = <Completer<AutosaveOutcome>>[];
      final controller = AutosaveController(
        interval: const Duration(seconds: 30),
        attempt: () {
          calls++;
          final completer = Completer<AutosaveOutcome>();
          completers.add(completer);
          return completer.future;
        },
        onChanged: (_) {},
      );
      controller.start();
      unawaited(controller.request());
      expect(calls, 1);

      // An edit lands while the first checkpoint is still writing.
      unawaited(controller.request());
      expect(calls, 1, reason: 'the in-flight attempt was not interrupted');

      completers[0].complete(AutosaveOutcome.saved);
      async.flushMicrotasks();
      expect(
        calls,
        2,
        reason: 'the pending request must write the newer state',
      );

      completers[1].complete(AutosaveOutcome.saved);
      async.flushMicrotasks();
      controller.stop();
    });
  });

  test('clear forgets the last status', () async {
    final controller = AutosaveController(
      attempt: () async => AutosaveOutcome.failed,
      onChanged: (_) {},
    );
    await controller.tick();
    expect(controller.status.failed, isTrue);

    controller.clear();

    expect(controller.status.label, isNull);
    expect(controller.status.failed, isFalse);
  });
}
