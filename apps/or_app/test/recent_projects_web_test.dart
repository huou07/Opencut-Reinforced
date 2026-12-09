// The recent-projects index in a browser.
//
// `@TestOn('browser')` because the store's storage here is `localStorage`. The VM
// lanes (`test/recent_projects_test.dart`) cover the file the native target writes;
// this covers the same index kept under a key, which is where the browser surface
// reads it from.
@TestOn('browser')
library;

import 'package:flutter_test/flutter_test.dart';
import 'package:or_app/project/recent_projects.dart';
import 'package:or_app/project/recent_projects_factory_web.dart';
import 'package:web/web.dart' as web;

final String _separator = '/';

void main() {
  setUp(() => web.window.localStorage.removeItem(recentProjectsStorageKey));
  tearDown(() => web.window.localStorage.removeItem(recentProjectsStorageKey));

  test('a remembered project is still there for the next tab', () async {
    final store = defaultRecentProjectStore();
    expect(await store.load(), isEmpty);

    await store.record(
      path: '${_separator}projects${_separator}one.orproj',
      name: 'One',
    );
    await store.record(
      path: '${_separator}projects${_separator}two.orproj',
      name: 'Two',
    );

    final later = await defaultRecentProjectStore().load();
    expect(later.map((project) => project.name), ['Two', 'One']);
    expect(
      web.window.localStorage.getItem(recentProjectsStorageKey),
      contains('"version":1'),
    );
  });

  test('the index is bounded to the newest twelve', () async {
    final store = defaultRecentProjectStore();
    for (var index = 0; index < 14; index++) {
      await store.record(
        path: '${_separator}projects${_separator}p$index.orproj',
        name: 'P$index',
      );
    }
    final projects = await store.load();
    expect(projects, hasLength(maxRecentProjects));
    expect(projects.first.name, 'P13');
    expect(projects.map((project) => project.name), isNot(contains('P0')));
  });

  test('a value that cannot be read is an empty index, not an error', () async {
    web.window.localStorage.setItem(recentProjectsStorageKey, 'not json');
    expect(await defaultRecentProjectStore().load(), isEmpty);
  });

  test('a value from another version is an empty index', () async {
    web.window.localStorage.setItem(
      recentProjectsStorageKey,
      '{"version": 2, "projects": []}',
    );
    expect(await defaultRecentProjectStore().load(), isEmpty);
  });

  test('an entry whose path is not absolute never becomes openable', () async {
    web.window.localStorage.setItem(
      recentProjectsStorageKey,
      '{"version": 1, "projects": ['
      '{"path": "relative.orproj", "name": "Nope", "lastOpened": "2026-12-09T00:00:00Z"},'
      '{"path": "/projects/real.orproj", "name": "Real", "lastOpened": "2026-12-09T00:00:00Z"}'
      ']}',
    );
    final projects = await defaultRecentProjectStore().load();
    expect(projects.map((project) => project.name), ['Real']);
  });
}
