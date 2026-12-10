// Reading and making a sequence: the list a panel draws and the command that adds one.
//
// `project.sequences` answers `project_sequences: [{id, name, tracks, clips,
// sequence_frame_rate?, sequence_canvas?}]` (`crates/or_core/src/application/types.rs:2828`),
// measured with `or timeline sequences --json` on 2026-12-10. The counts come with the names
// because a panel that showed names alone would make a person open each sequence to learn
// which has content.
import 'package:flutter_test/flutter_test.dart';
import 'package:or_app/project/project_gateway.dart'
    show ProjectGatewayException;
import 'package:or_app/project/remote_project_gateway.dart';

class _Host implements RemoteProjectTransport {
  _Host({this.sequences = const []});

  final List<Map<String, Object?>> sequences;
  final List<Map<String, Object?>> posts = [];

  /// The revision each command answers with: a real host moves it by one per command, and a
  /// fake that answered the same number every time would hide a stale-revision bug.
  int revision = 7;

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
    posts.add(Map<String, Object?>.from(body));
    if (path == '/api/query') {
      return {
        'result': {
          'project_id': 'a7f1',
          'project_instance_id': 'b8e2',
          'project_revision': 7,
          'project_sequences': sequences,
        },
      };
    }
    final before = revision;
    revision += 1;
    return {
      'result': {
        'command_id': 'timeline.sequences.create',
        'changed': true,
        'before_revision': before,
        'after_revision': revision,
        'summary': {
          'project_revision': revision,
          'name': 'Fixture',
          'dirty': true,
        },
      },
    };
  }

  @override
  Stream<Map<String, Object?>> events() =>
      const Stream<Map<String, Object?>>.empty();
}

void main() {
  test(
    'the list is names with their size, and the shapes are optional',
    () async {
      final host = _Host(
        sequences: const [
          {
            'id': 'sequence-3',
            'name': 'Act one',
            'tracks': 2,
            'clips': 5,
            'sequence_frame_rate': {'numerator': 24, 'denominator': 1},
            'sequence_canvas': {'width': 1920, 'height': 1080},
          },
          {'id': 'sequence-4', 'name': 'Outro', 'tracks': 0, 'clips': 0},
        ],
      );
      final gateway = RemoteProjectGateway(transport: host);
      final session = await gateway.openProject('');

      final listed = await gateway.listProjectSequences(session);

      expect(listed.items, hasLength(2));
      expect(listed.items.first.name, 'Act one');
      expect(listed.items.first.tracks, 2);
      expect(listed.items.first.clips, 5);
      expect(listed.items.first.sequenceFrameRate?.numerator, 24);
      expect(listed.items.first.sequenceCanvas?.width, 1920);
      expect(
        listed.items.last.sequenceFrameRate,
        isNull,
        reason: 'a sequence that inherits the project has no rate of its own',
      );
      expect(
        (host.posts.single['request']! as Map<String, Object?>)['query_id'],
        'project.sequences',
      );
    },
  );

  test('creating a sequence names it, rates it and sizes it', () async {
    final host = _Host();
    final gateway = RemoteProjectGateway(transport: host);
    final session = await gateway.openProject('');
    final current = await gateway.summary(session);

    await gateway.createTimelineSequence(
      session,
      current,
      name: 'Act one',
      frameRateNumerator: 24,
      frameRateDenominator: 1,
      canvasWidth: 1920,
      canvasHeight: 1080,
    );

    final request = host.posts.single['request']! as Map<String, Object?>;
    expect(request['command_id'], 'timeline.sequences.create');
    final arguments = request['arguments']! as Map<String, Object?>;
    expect(arguments['name'], 'Act one');
    expect(arguments['frame_rate'], {'numerator': 24, 'denominator': 1});
    expect(arguments['canvas'], {'width': 1920, 'height': 1080});
    expect(
      arguments['sequence_id'],
      matches(
        RegExp(
          r'^[0-9a-f]{8}-[0-9a-f]{4}-4[0-9a-f]{3}-[89ab][0-9a-f]{3}-[0-9a-f]{12}$',
        ),
      ),
    );
  });

  test('a half-stated shape is refused before it reaches the host', () async {
    final host = _Host();
    final gateway = RemoteProjectGateway(transport: host);
    final session = await gateway.openProject('');
    final current = await gateway.summary(session);

    await expectLater(
      () => gateway.createTimelineSequence(
        session,
        current,
        name: 'Act one',
        frameRateNumerator: 0,
        frameRateDenominator: 1,
        canvasWidth: 1920,
        canvasHeight: 1080,
      ),
      throwsA(
        isA<ProjectGatewayException>().having(
          (error) => error.code,
          'code',
          'WEB_SEQUENCE_SHAPE_INVALID',
        ),
      ),
    );
    expect(
      host.posts,
      isEmpty,
      reason: 'a shape the engine would refuse must not travel',
    );
  });

  test('one gesture is three commands, in the order the bridge uses', () async {
    final host = _Host();
    final gateway = RemoteProjectGateway(transport: host);
    final session = await gateway.openProject('');
    final current = await gateway.summary(session);

    await gateway.setSequenceOutput(
      session,
      current,
      sequenceId: 'sequence-3',
      canvasWidth: 1920,
      canvasHeight: 1080,
      frameRateNumerator: 24,
      frameRateDenominator: 1,
      shutterBasisPoints: 5000,
    );

    List<Map<String, Object?>> arguments() => [
      for (final sent in host.posts)
        ((sent['request']! as Map<String, Object?>)['arguments']!
                as Map<String, Object?>)['command']!
            as Map<String, Object?>,
    ];
    expect(
      [for (final inner in arguments()) inner['command_id']],
      [
        'timeline.sequence.set_canvas',
        'timeline.sequence.set_frame_rate',
        'timeline.sequence.set_shutter',
      ],
      reason: 'canvas first, then the rate, then the shutter',
    );
    expect(arguments()[0]['arguments'], {
      'sequence_canvas': {'width': 1920, 'height': 1080},
    });
    expect(arguments()[1]['arguments'], {
      'sequence_frame_rate': {'numerator': 24, 'denominator': 1},
    });
    expect(arguments()[2]['arguments'], {'fraction_basis_points': 5000});
    expect(
      [
        for (final sent in host.posts)
          (sent['request']!
              as Map<String, Object?>)['expected_project_revision'],
      ],
      [7, 8, 9],
      reason: 'each write asks against the revision the previous one reported',
    );
  });

  test('asking for nothing is not an edit and sends nothing', () async {
    final host = _Host();
    final gateway = RemoteProjectGateway(transport: host);
    final session = await gateway.openProject('');
    final current = await gateway.summary(session);

    final result = await gateway.setSequenceOutput(
      session,
      current,
      sequenceId: 'sequence-3',
    );

    expect(result.succeeded, isTrue);
    expect(host.posts, isEmpty);
  });

  test('half of one shape is refused before anything is written', () async {
    final host = _Host();
    final gateway = RemoteProjectGateway(transport: host);
    final session = await gateway.openProject('');
    final current = await gateway.summary(session);

    await expectLater(
      () => gateway.setSequenceOutput(
        session,
        current,
        sequenceId: 'sequence-3',
        frameRateNumerator: 24,
      ),
      throwsA(
        isA<ProjectGatewayException>().having(
          (error) => error.code,
          'code',
          'WEB_SEQUENCE_SHAPE_INVALID',
        ),
      ),
    );
    expect(host.posts, isEmpty);
  });
}
