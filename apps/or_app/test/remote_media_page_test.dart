// The media library a browser draws, from the host's own answer.
//
// `test/fixtures/media-page.json` is what `or media list --project … --json` printed
// for a project holding one 0.5-second clip's source on 2026-12-09.
import 'dart:convert';
import 'dart:io';

import 'package:flutter_test/flutter_test.dart';
import 'package:or_app/project/remote_project_gateway.dart';

class _Host implements RemoteProjectTransport {
  _Host(this.result);

  final Map<String, Object?> result;
  final List<(String, Map<String, Object?>)> sent = [];

  @override
  Future<Map<String, Object?>> post(
    String path,
    Map<String, Object?> body,
  ) async {
    sent.add((path, body));
    return {'kind': 'query', 'result': result};
  }

  @override
  Future<Map<String, Object?>> get(String path) async => {
    'project_id': result['project_id'],
    'project_instance_id': result['project_instance_id'],
    'project_revision': result['project_revision'],
    'name': result['name'],
  };
  @override
  Stream<Map<String, Object?>> events() =>
      const Stream<Map<String, Object?>>.empty();
}

Map<String, Object?> _fixture() =>
    jsonDecode(File('test/fixtures/media-page.json').readAsStringSync())
        as Map<String, Object?>;

void main() {
  test('the host\'s media page becomes the window\'s model', () async {
    final gateway = RemoteProjectGateway(transport: _Host(_fixture()));
    final page = await gateway.listMediaPage(
      await gateway.openProject(''),
      offset: 0,
      limit: 50,
    );

    expect(page.items, hasLength(1));
    final item = page.items.single;
    expect(item.mediaId, '258f10af-4926-4e69-a85d-80578d531aec');
    expect(
      item.sourceUri,
      endsWith('tiny_h264_aac.mp4'),
      reason: 'the library names a row from this uri',
    );
    expect(item.formatNames, contains('mp4'));
    expect(item.duration, '64/125');
    expect(item.containerDuration?.numerator, BigInt.from(64));
    expect(item.containerDuration?.denominator, 125);
    expect(item.firstVideoDuration?.numerator, BigInt.one);
    expect(item.firstVideoDuration?.denominator, 2);
    expect(item.firstAudioDuration?.numerator, BigInt.from(64));
    expect(item.firstAudioDuration?.denominator, 125);
    // The page has the streams, not the sentences; the flags are what a preview
    // tile reads to know whether it draws a picture or a waveform.
    expect(item.hasVideoStream, isTrue);
    expect(item.hasAudioStream, isTrue);
    expect(
      item.videoDetails,
      isNull,
      reason: 'no made-up sentence on the page',
    );
    expect(page.totalCount, 1);
  });

  test(
    'what the answer does not carry stays absent rather than invented',
    () async {
      final gateway = RemoteProjectGateway(transport: _Host(_fixture()));
      final page = await gateway.listMediaPage(
        await gateway.openProject(''),
        offset: 0,
        limit: 50,
      );

      final item = page.items.single;
      // The window formats these from the probe's streams and reads provenance and
      // catalogue credits from sources this query does not include. A browser that
      // made them up would be a second description of the same file.
      expect(item.videoDetails, isNull);
      expect(item.audioDetails, isNull);
      expect(item.assetId, isNull);
      expect(item.assetCredit, isNull);
    },
  );

  test(
    'a search is passed to the host, and left out when there is none',
    () async {
      final transport = _Host(_fixture());
      final gateway = RemoteProjectGateway(transport: transport);
      final session = await gateway.openProject('');

      await gateway.listMediaPage(session, offset: 0, limit: 10, query: 'tick');
      await gateway.listMediaPage(session, offset: 0, limit: 10);

      final queries = transport.sent
          .where((entry) => entry.$1 == '/api/query')
          .map((entry) => entry.$2['request']! as Map<String, Object?>)
          .toList();
      expect(queries.first['arguments'], {
        'offset': 0,
        'limit': 10,
        'query': 'tick',
      });
      expect(queries.last['arguments'], {
        'offset': 0,
        'limit': 10,
      }, reason: 'no search is absent, not an empty string');
    },
  );
}
