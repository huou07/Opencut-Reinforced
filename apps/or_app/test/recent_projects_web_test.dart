// What a browser offers in place of an index of files.
//
// `@TestOn('browser')` because the store the browser picks is the web one. The VM
// lanes (`test/recent_projects_test.dart`) cover the file the native target writes;
// this covers the decision that a page cannot remember a path it cannot open.
@TestOn('browser')
library;

import 'package:flutter_test/flutter_test.dart';
import 'package:or_app/project/recent_projects_factory_web.dart';

void main() {
  test(
    'a browser offers the window\'s own project, and nothing else',
    () async {
      final store = defaultRecentProjectStore();
      final rows = await store.load();

      expect(
        rows,
        hasLength(1),
        reason: 'a page cannot offer a file it cannot open',
      );
      expect(rows.single.name, HostWindowProjectStore.rowName);
      expect(
        rows.single.path,
        isEmpty,
        reason: 'attaching is not a file open, so there is no path to show',
      );
    },
  );

  test('recording a path keeps the one row', () async {
    final store = defaultRecentProjectStore();
    final after = await store.record(
      path: '/home/somebody/demo.orproj',
      name: 'Demo',
    );

    expect(after, hasLength(1));
    expect(
      after.single.path,
      isEmpty,
      reason: 'a path the page cannot open is not a project the page can offer',
    );
    expect((await store.load()).single.name, HostWindowProjectStore.rowName);
  });
}
