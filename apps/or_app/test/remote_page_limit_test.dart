// What the page may ask a host for, and what the host refuses.
//
// The core caps every paged read at 100 rows (`MAX_TIMELINE_CLIP_PAGE_SIZE`,
// `MAX_MEDIA_PAGE_SIZE`, `MAX_TIMELINE_MARKER_PAGE_SIZE` in
// `crates/or_core/src/application/mod.rs:63-65`) and answers a request above the
// cap with `INVALID_ARGUMENTS`. The page used to ask for 200 while reading a clip
// it had to restate, so selecting a clip and then editing it produced "OR could
// not read that request. Nothing was changed" — a page that could select a track
// but not read it (measured 2026-12-14 on the live host). This lane holds the
// request under the cap, including when a caller passes a larger number itself.
import 'dart:convert';
import 'dart:io';

import 'package:flutter_test/flutter_test.dart';
import 'package:or_app/project/remote_project_gateway.dart';

/// A host that refuses every page above its own cap, as the core does.
class _CappedHost implements RemoteProjectTransport {
  _CappedHost(this.clips);

  final Map<String, Object?> clips;

  /// Every `timeline.clips` limit the page asked for, in order.
  final List<int> askedLimits = <int>[];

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
    if (path == '/api/query' && request is Map<String, Object?>) {
      if (request['query_id'] == 'timeline.clips') {
        final arguments = request['arguments'];
        final limit = arguments is Map<String, Object?>
            ? arguments['limit']
            : null;
        if (limit is int) askedLimits.add(limit);
        if (limit is! int || limit > 100) {
          return const {
            'code': 'INVALID_ARGUMENTS',
            'message': 'operation arguments are invalid',
          };
        }
        return {
          'result': {'timeline_clip_page_v2': clips},
        };
      }
      if (request['query_id'] == 'media.list') {
        return const {
          'result': {
            'media_page': {
              'items': <Object?>[],
              'offset': 0,
              'limit': 100,
              'total_count': 0,
              'next_offset': null,
            },
          },
        };
      }
    }
    if (path == '/api/command') {
      return const {
        'result': {
          'command_id': 'timeline.clip.update',
          'changed': true,
          'before_revision': 7,
          'after_revision': 8,
          'summary': {'project_revision': 8, 'name': 'Fixture', 'dirty': true},
        },
      };
    }
    return const <String, Object?>{};
  }

  @override
  Stream<Map<String, Object?>> events() =>
      const Stream<Map<String, Object?>>.empty();
}

Map<String, Object?> _clips() {
  final fixture = jsonDecode(
    File('test/fixtures/timeline-clips-v2.json').readAsStringSync(),
  ) as Map<String, Object?>;
  return fixture['timeline_clip_page_v2'] as Map<String, Object?>;
}

void main() {
  test('reading a clip to restate it stays under the host page cap', () async {
    final host = _CappedHost(_clips());
    final gateway = RemoteProjectGateway(transport: host);
    final session = await gateway.openProject('');
    final current = await gateway.summary(session);
    final page = _clips();
    final item = (page['items'] as List<Object?>).first as Map<String, Object?>;

    final result = await gateway.setTimelineClipReversed(
      session,
      current,
      trackId: page['track_id'] as String,
      clipId: item['clip_id'] as String,
      reversed: true,
    );

    expect(result.succeeded, isTrue);
    expect(host.askedLimits, isNotEmpty);
    expect(host.askedLimits.every((limit) => limit <= 100), isTrue);
  });

  test(
    'a caller asking for more than the cap is clamped, not refused',
    () async {
      final host = _CappedHost(_clips());
      final gateway = RemoteProjectGateway(transport: host);
      final session = await gateway.openProject('');

      var offset = 0;
      var pages = 0;
      while (pages < 2) {
        await gateway.listTimelineClips(
          session,
          trackId: '3a8f814e-d8c3-4a88-a6b2-4ce27681e1c6',
          offset: offset,
          limit: 1000,
        );
        pages += 1;
        offset += 1000;
        if (offset > 1000) break;
      }
      expect(host.askedLimits, isNotEmpty);
      expect(host.askedLimits.every((limit) => limit <= 100), isTrue);
    },
  );
}
