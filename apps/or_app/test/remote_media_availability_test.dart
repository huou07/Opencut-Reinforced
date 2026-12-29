// What the page reads about a media row's source.
//
// A schema-22 project stores media above 2 MiB as `project_file` rows in the
// project's own `media/` folder; a copy of the `.orproj` without that folder has
// rows whose file is gone. The window's rows carry `source_available` from
// `MediaSourceRef::is_available`; the page reads the same query answer from the
// host, which now annotates each row with the same flag. Without reading it the
// page showed every missing row as present and offered no "Relink N Missing…".
import 'package:flutter_test/flutter_test.dart';
import 'package:or_app/project/remote_project_gateway.dart';

class _MediaHost implements RemoteProjectTransport {
  _MediaHost({this.annotate = true});

  /// Whether the host sends `source_available` (a host that predates it omits it).
  final bool annotate;

  @override
  Future<Map<String, Object?>> get(String path) async => const {
    'project_id': 'a7f1',
    'project_instance_id': 'b8e2',
    'project_revision': 7,
    'name': 'Fixture',
    'dirty': false,
  };

  @override
  Future<Map<String, Object?>> post(
    String path,
    Map<String, Object?> body,
  ) async {
    final request = body['request'];
    if (path == '/api/query' &&
        request is Map<String, Object?> &&
        request['query_id'] == 'media.list') {
      Map<String, Object?> row(
        String id,
        Map<String, Object?> source, {
        required bool available,
      }) => {
        'id': id,
        'source': source,
        'metadata': {
          'format_names': ['mp4'],
          'streams': <Object?>[],
        },
        if (annotate) 'source_available': available,
      };
      return {
        'result': {
          'media_page': {
            'items': [
              row('present', {
                'kind': 'local_file',
                'uri': 'file:///tmp/a.mp4',
              }, available: true),
              row('missing', {
                'kind': 'project_file',
                'uri': 'media/gone.wav',
              }, available: false),
            ],
            'offset': 0,
            'limit': 100,
            'total_count': 2,
            'next_offset': null,
          },
        },
      };
    }
    return const <String, Object?>{};
  }

  @override
  Stream<Map<String, Object?>> events() =>
      const Stream<Map<String, Object?>>.empty();
}

void main() {
  test(
    'a media row the host reports missing reads as missing on the page',
    () async {
      final gateway = RemoteProjectGateway(transport: _MediaHost());
      final session = await gateway.openProject('');

      final page = await gateway.listMediaPage(session, offset: 0, limit: 100);

      expect(page.items, hasLength(2));
      final present = page.items.firstWhere(
        (item) => item.mediaId == 'present',
      );
      final missing = page.items.firstWhere(
        (item) => item.mediaId == 'missing',
      );
      expect(present.sourceAvailable, isTrue);
      expect(missing.sourceAvailable, isFalse);
    },
  );

  test('a host that omits the flag keeps the old available default', () async {
    final gateway = RemoteProjectGateway(
      transport: _MediaHost(annotate: false),
    );
    final session = await gateway.openProject('');

    final page = await gateway.listMediaPage(session, offset: 0, limit: 100);

    expect(page.items.every((item) => item.sourceAvailable), isTrue);
  });
}
