import 'dart:io';

import 'package:flutter_test/flutter_test.dart';
import 'package:or_app/production/delivery_memory.dart';

void main() {
  group('the last delivery of any profile', () {
    late Directory directory;

    setUp(() async {
      directory = await Directory.systemTemp.createTemp('or-delivery-last-');
    });

    tearDown(() async {
      if (await directory.exists()) await directory.delete(recursive: true);
    });

    test('an encoded delivery is the last one without becoming a reusable '
        'folder', () async {
      final store = DeliveryMemoryStore(
        supportDirectory: () async => directory,
      );
      await store.record('p1', '/tmp/p1-frames');
      await store.recordFile('p1', '/tmp/p1.mp4');
      final memory = await DeliveryMemoryStore(
        supportDirectory: () async => directory,
      ).load();
      expect(
        memory.forProject('p1'),
        '/tmp/p1-frames',
        reason:
            'a video has no frames to copy, so it must not replace the folder '
            'a later sequence export would reuse',
      );
      expect(
        memory.lastFileFor('p1'),
        '/tmp/p1.mp4',
        reason:
            'the receipt the dialog promises sits beside the FILE that was '
            'delivered last, whatever the profile',
      );
    });

    test(
      'a sequence is both the reusable folder and the last delivery',
      () async {
        final store = DeliveryMemoryStore(
          supportDirectory: () async => directory,
        );
        await store.record('p1', '/tmp/frames');
        final memory = await store.load();
        expect(memory.forProject('p1'), '/tmp/frames');
        expect(memory.lastFileFor('p1'), '/tmp/frames');
      },
    );

    test('a version 1 file keeps its folders and treats them as the last '
        'deliveries', () async {
      final file = File('${directory.path}/deliveries.json');
      await file.writeAsString(
        '{"version": 1, "deliveries": {"p1": "/tmp/a"}}',
      );
      final memory = await DeliveryMemoryStore(
        supportDirectory: () async => directory,
      ).load();
      expect(memory.forProject('p1'), '/tmp/a');
      expect(
        memory.lastFileFor('p1'),
        '/tmp/a',
        reason:
            'a version 1 record can only be a sequence, and that sequence WAS '
            'the project\'s last delivery, so upgrading loses nothing',
      );
    });

    test('a record written by this build says which version it is', () async {
      final store = DeliveryMemoryStore(
        supportDirectory: () async => directory,
      );
      await store.recordFile('p1', '/tmp/x.mp4');
      final text = await File('${directory.path}/deliveries.json')
          .readAsString();
      expect(text, contains('"version":2'));
    });
  });

  group('deliveryLooksReusable', () {
    late Directory directory;

    setUp(() async {
      directory = await Directory.systemTemp.createTemp('or-delivery-live-');
    });

    tearDown(() async {
      if (await directory.exists()) await directory.delete(recursive: true);
    });

    test('a folder with its plan beside it is reusable', () async {
      final folder = Directory('${directory.path}/frames');
      await folder.create();
      await File('${folder.path}.plan.json').writeAsString('{}');
      expect(await deliveryLooksReusable(folder.path), isTrue);
    });

    test('a folder nobody kept is not', () async {
      expect(
        await deliveryLooksReusable('${directory.path}/gone'),
        isFalse,
        reason: 'a deleted delivery must not be promised in the dialog',
      );
    });

    test('a folder with no plan beside it is not, because nothing says which '
        'frames still match', () async {
      final folder = Directory('${directory.path}/frames-no-plan');
      await folder.create();
      expect(await deliveryLooksReusable(folder.path), isFalse);
    });
  });

  group('DeliveryMemory', () {
    test('a delivery is remembered per project, not per window', () {
      final memory = const DeliveryMemory()
          .withDelivery('one', '/tmp/frames-one')
          .withDelivery('two', '/tmp/frames-two');
      expect(memory.forProject('one'), '/tmp/frames-one');
      expect(memory.forProject('two'), '/tmp/frames-two');
      expect(memory.forProject('three'), isNull);
    });

    test('the last delivery of a project replaces the earlier one', () {
      final memory = const DeliveryMemory()
          .withDelivery('one', '/tmp/first')
          .withDelivery('one', '/tmp/second');
      expect(memory.forProject('one'), '/tmp/second');
    });
  });

  group('DeliveryMemory file', () {
    late Directory directory;

    setUp(() async {
      directory = await Directory.systemTemp.createTemp('or-delivery-');
    });

    tearDown(() async {
      if (await directory.exists()) await directory.delete(recursive: true);
    });

    test('a delivery survives a restart, because the export is the same ten '
        'minutes either way', () async {
      final first = DeliveryMemoryStore(
        supportDirectory: () async => directory,
      );
      await first.record('project-a', '/tmp/frames-a');

      // A NEW store, as a second launch has: nothing cached, only the file.
      final second = DeliveryMemoryStore(
        supportDirectory: () async => directory,
      );
      final loaded = await second.load();
      expect(
        loaded.forProject('project-a'),
        '/tmp/frames-a',
        reason:
            'a project re-exported after a restart must still be able to ask '
            'which folder its frames are in',
      );
    });

    test('a missing file means nothing remembered, not a failure', () async {
      final store = DeliveryMemoryStore(
        supportDirectory: () async => directory,
      );
      final loaded = await store.load();
      expect(loaded.deliveries, isEmpty);
    });

    test('a broken file costs the fast path and nothing else', () async {
      final file = File(
        '${directory.path}${Platform.pathSeparator}deliveries.json',
      );
      await file.writeAsString('{ not json');
      final store = DeliveryMemoryStore(
        supportDirectory: () async => directory,
      );
      final loaded = await store.load();
      expect(
        loaded.deliveries,
        isEmpty,
        reason:
            'a preferences file that cannot be read must not stop an export',
      );
    });

    test('one unreadable entry does not discard the others', () async {
      final file = File(
        '${directory.path}${Platform.pathSeparator}deliveries.json',
      );
      // Written as text, not through `jsonEncode`: a hand-edited file can carry
      // an entry that is not a pair of strings, and that is the case under test.
      await file.writeAsString(
        '{"version": 1, "deliveries": {"good": "/tmp/good", "bad": 7}}',
      );
      final store = DeliveryMemoryStore(
        supportDirectory: () async => directory,
      );
      final loaded = await store.load();
      expect(loaded.forProject('good'), '/tmp/good');
      expect(loaded.deliveries.length, 1);
    });

    test(
      'two records in a row both land, because a record is a change',
      () async {
        final store = DeliveryMemoryStore(
          supportDirectory: () async => directory,
        );
        await store.record('one', '/tmp/one');
        await store.record('two', '/tmp/two');
        final reopened = DeliveryMemoryStore(
          supportDirectory: () async => directory,
        );
        final loaded = await reopened.load();
        expect(loaded.forProject('one'), '/tmp/one');
        expect(loaded.forProject('two'), '/tmp/two');
      },
    );
  });
}
