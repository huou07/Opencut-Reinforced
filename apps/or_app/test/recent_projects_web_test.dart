// What a browser offers in place of an index of files: the host's own recent list.
@TestOn('browser')
library;

import 'package:flutter_test/flutter_test.dart';
import 'package:or_app/project/recent_projects_factory_web.dart';
import 'package:or_app/project/remote_project_gateway.dart';

class _Host implements RemoteProjectTransport {
  @override
  Future<Map<String, Object?>> get(String path) async => {
    'projects': [
      {
        'path': '/home/somebody/demo.orproj',
        'name': 'Demo',
        'lastOpened': '2026-12-20T12:00:00Z',
        'open': true,
      },
      {
        'path': '/home/somebody/other.orproj',
        'name': 'Other',
        'lastOpened': '2026-12-19T12:00:00Z',
        'open': false,
      },
    ],
  };

  @override
  Future<Map<String, Object?>> post(
    String path,
    Map<String, Object?> body,
  ) async => const {};

  @override
  Stream<Map<String, Object?>> events() =>
      const Stream<Map<String, Object?>>.empty();
}

void main() {
  test('the browser reads the host recent-project list', () async {
    final store = HostRecentProjectStore(_Host());
    final rows = await store.load();
    expect(rows, hasLength(2));
    expect(rows.first.path, '/home/somebody/demo.orproj');
    expect(rows.first.name, 'Demo');
    expect(rows[1].name, 'Other');
  });

  test('no second browser-side write duplicates the host list', () async {
    final store = HostRecentProjectStore(_Host());
    final after = await store.record(
      path: '/home/somebody/demo.orproj',
      name: 'Demo renamed',
    );
    expect(after, hasLength(2));
    expect(after.first.name, 'Demo');
  });
}
