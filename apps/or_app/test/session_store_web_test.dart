// The tab list in a browser: there is none, and saying so is the behaviour.
//
// `@TestOn('browser')` because the native store reads a file through the Rust session
// model and cannot run here. The page did not open these projects, so it must not
// offer to restore windows that belong to another machine — what it shows is the
// project the host has open, learned from `/api/session`.
@TestOn('browser')
library;

import 'package:flutter_test/flutter_test.dart';
import 'package:or_app/shell/session_store_factory_web.dart';
import 'package:or_app/shell/session_restore.dart';

void main() {
  test('a browser starts with no remembered tabs', () async {
    final store = defaultSessionStore();
    final session = await store.load();
    expect(session.tabs, isEmpty);
    expect(session.activeProjectId, isNull);
  });

  test(
    'saving a tab list in a browser keeps nothing and throws nothing',
    () async {
      final store = defaultSessionStore();
      await store.save(
        RememberedSession(
          tabs: const [],
          activeProjectId: 'fa7f6d7a-0000-4000-8000-000000000001',
        ),
      );
      final again = await defaultSessionStore().load();
      expect(
        again.activeProjectId,
        isNull,
        reason: 'a tab list is about windows this page is not',
      );
    },
  );
}
