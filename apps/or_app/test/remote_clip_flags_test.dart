// The two switches that live inside a clip's content: reversed and frozen.
//
// `timeline.clip.update` replaces the whole clip, so each of these reads the clip the
// project holds, patches one key inside its `content`, and sends the document back. The
// lanes pin three things: the patch touches one key and nothing else, the length and the
// settings travel as the host wrote them, and a clip that is not a media clip is refused
// by name instead of being restated into something the engine never stored.
import 'package:flutter_test/flutter_test.dart';
import 'package:or_app/project/project_gateway.dart';
import 'package:or_app/project/remote_project_gateway.dart';

const _clipId = '87524118-74d5-4b94-b8a9-ef2d94d01f29';
const _trackId = '3a8f814e-d8c3-4a88-a6b2-4ce27681e1c6';

/// The answer `timeline.clips` gives for one media clip, as `or timeline clips --json`
/// printed it on 2026-12-10 for a clip with no rate, no reverse and no freeze set.
Map<String, Object?> _clipEntry() => {
  'items': [
    {
      'clip_id': _clipId,
      'content': {
        'media_id': '258f10af-4926-4e69-a85d-80578d531aec',
        'source_range': {
          'start': {'numerator': 0, 'denominator': 1},
          'duration': {'numerator': 1, 'denominator': 2},
        },
        'type': 'media',
      },
      'settings': {
        'kind': 'visual',
        'value': {
          'audio': {
            'fade_in': {'numerator': 0, 'denominator': 1},
            'fade_out': {'numerator': 0, 'denominator': 1},
            'gain_millidecibels': -300,
            'noise_reduction_decibels': 0,
            'pan_basis_points': 0,
          },
          'crop': {
            'bottom_basis_points': 0,
            'left_basis_points': 0,
            'right_basis_points': 0,
            'top_basis_points': 0,
          },
          'effects': <Object?>[],
          'opacity': {'basis_points': 10000},
          'transform': {
            'anchor_x_basis_points': 5000,
            'anchor_y_basis_points': 5000,
            'rotation_milli_degrees': 0,
            'scale_x_milli': 1000,
            'scale_y_milli': 1000,
            'x_milli_canvas': 0,
            'y_milli_canvas': 0,
          },
          'transition_in': null,
          'transition_out': null,
        },
      },
      'timeline_start': {'numerator': 0, 'denominator': 1},
      'timeline_duration': {'numerator': 1, 'denominator': 2},
    },
  ],
  'limit': 100,
  'offset': 0,
  'total_count': 1,
  'track_id': _trackId,
};

/// A host that answers `timeline.clips` with the fixture above and records commands.
class _ClipPageHost implements RemoteProjectTransport {
  _ClipPageHost({Map<String, Object?>? entry}) : _entry = entry ?? _clipEntry();

  final Map<String, Object?> _entry;
  final List<Map<String, Object?>> commands = [];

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
    if (path == '/api/command') {
      commands.add(Map<String, Object?>.from(body));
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
    return {
      'result': {'timeline_clip_page_v2': _entry},
    };
  }

  @override
  Stream<Map<String, Object?>> events() =>
      const Stream<Map<String, Object?>>.empty();
}

void main() {
  test('a reverse switch restates the clip with one key changed', () async {
    final host = _ClipPageHost();
    final gateway = RemoteProjectGateway(transport: host);
    final session = await gateway.openProject('');
    final current = await gateway.summary(session);

    await gateway.setTimelineClipReversed(
      session,
      current,
      trackId: _trackId,
      clipId: _clipId,
      reversed: true,
    );

    final request = host.commands.single['request']! as Map<String, Object?>;
    expect(request['command_id'], 'timeline.clip.update');
    final arguments = request['arguments']! as Map<String, Object?>;
    expect(arguments['clip_id'], _clipId);
    expect(arguments['timeline_duration'], {
      'numerator': 1,
      'denominator': 2,
    }, reason: 'the length travels as the host wrote it');
    final content = arguments['content']! as Map<String, Object?>;
    expect(content.keys, ['media']);
    final media = content['media']! as Map<String, Object?>;
    expect(media['reversed'], isTrue);
    expect(
      media['media_id'],
      '258f10af-4926-4e69-a85d-80578d531aec',
      reason: 'one key changed, and the rest of the document is the host\'s',
    );
    expect(media['source_range'], {
      'start': {'numerator': 0, 'denominator': 1},
      'duration': {'numerator': 1, 'denominator': 2},
    });
    final settings = arguments['settings']! as Map<String, Object?>;
    expect(settings.keys, ['visual']);
    final visual = settings['visual']! as Map<String, Object?>;
    expect(
      (visual['audio']! as Map<String, Object?>)['gain_millidecibels'],
      -300,
      reason: 'the settings travel as the host wrote them, not as a default',
    );
  });

  test('a freeze switch patches the other key, not the same one', () async {
    final host = _ClipPageHost();
    final gateway = RemoteProjectGateway(transport: host);
    final session = await gateway.openProject('');
    final current = await gateway.summary(session);

    await gateway.setTimelineClipFrozen(
      session,
      current,
      trackId: _trackId,
      clipId: _clipId,
      frozen: false,
    );

    final arguments =
        (host.commands.single['request']! as Map<String, Object?>)['arguments']!
            as Map<String, Object?>;
    final media =
        (arguments['content']! as Map<String, Object?>)['media']!
            as Map<String, Object?>;
    expect(media['frozen'], isFalse);
    expect(
      media.containsKey('reversed'),
      isFalse,
      reason: 'a freeze must not carry a reverse the project never had',
    );
  });

  test('a text clip is refused by name rather than restated', () async {
    final host = _ClipPageHost(
      entry: {
        'items': [
          {
            'clip_id': _clipId,
            'content': {'type': 'text', 'text': 'A caption'},
            'settings': {
              'kind': 'visual',
              'value': {'audio': <String, Object?>{}},
            },
            'timeline_start': {'numerator': 0, 'denominator': 1},
            'timeline_duration': {'numerator': 1, 'denominator': 1},
          },
        ],
        'limit': 100,
        'offset': 0,
        'total_count': 1,
        'track_id': _trackId,
      },
    );
    final gateway = RemoteProjectGateway(transport: host);
    final session = await gateway.openProject('');
    final current = await gateway.summary(session);

    await expectLater(
      () => gateway.setTimelineClipReversed(
        session,
        current,
        trackId: _trackId,
        clipId: _clipId,
        reversed: true,
      ),
      throwsA(
        isA<ProjectGatewayException>().having(
          (error) => error.code,
          'code',
          'WEB_CLIP_FLAG_NEEDS_MEDIA',
        ),
      ),
    );
    expect(
      host.commands,
      isEmpty,
      reason: 'a refusal must not send a command the engine would apply',
    );
  });
}
