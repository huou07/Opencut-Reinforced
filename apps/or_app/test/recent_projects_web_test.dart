// What a browser offers in place of an index of files.
//
// Paths now name projects the host itself can open, so the web store keeps the
// same list the native store does. localStorage gives that list back after a
// reload; the host still validates every path when a row is opened.
@TestOn('browser')
library;

import 'package:flutter_test/flutter_test.dart';
import 'package:or_app/project/recent_projects_factory_web.dart';
import 'package:web/web.dart' as web;

void main() {
  setUp(() {
    web.window.localStorage.removeItem('or.recent-projects.v1');
  });

  test('a browser remembers the projects it has opened', () async {
    final store = defaultRecentProjectStore();
    expect(await store.load(), isEmpty);

    await store.record(path: '/home/somebody/demo.orproj', name: 'Demo');
    final rows = await store.load();

    expect(rows, hasLength(1));
    expect(rows.single.path, '/home/somebody/demo.orproj');
    expect(rows.single.name, 'Demo');
  });

  test('recording a path updates the row rather than duplicating it', () async {
    final store = defaultRecentProjectStore();
    await store.record(path: '/home/somebody/demo.orproj', name: 'Demo');
    final after = await store.record(
      path: '/home/somebody/demo.orproj',
      name: 'Demo renamed',
    );

    expect(after, hasLength(1));
    expect(after.single.name, 'Demo renamed');
    expect((await store.load()).single.name, 'Demo renamed');
  });
}
