// Putting a piece of a media file on a track, from the page.
//
// The page names the new clip's id: the engine's answer says which revision the project
// reached, not which id it made, so a page that did not name it could not select what it just
// inserted. `source_range` travels as the project stores it — `{start, duration}` — because the
// engine compares that span against what the file actually holds and refuses a clip that asks
// for more (measured: `a clip cannot use more of its source than the source has`).
import 'package:flutter_test/flutter_test.dart';
import 'package:or_app/project/project_gateway.dart' show ProjectRationalTime;
import 'package:or_app/project/remote_project_gateway.dart';

class _Host implements RemoteProjectTransport {
  final List<Map<String, Object?>> posts = [];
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
    final before = revision;
    revision += 1;
    return {
      'result': {
        'command_id': 'timeline.clip.insert',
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

Map<String, Object?> _inner(Map<String, Object?> sent) =>
    (sent['request']! as Map<String, Object?>)['arguments']!
        as Map<String, Object?>;

void main() {
  test('an insert names its own clip and carries the span the project stores', () async {
    final host = _Host();
    final gateway = RemoteProjectGateway(transport: host);
    final session = await gateway.openProject('');
    final current = await gateway.summary(session);

    final result = await gateway.insertTimelineClip(
      session,
      current,
      trackId: 'track-2',
      mediaId: 'media-9',
      timelineStart: ProjectRationalTime(BigInt.zero, 1),
      sourceStart: ProjectRationalTime(BigInt.from(1), 2),
      duration: ProjectRationalTime(BigInt.from(3), 2),
    );

    final arguments = _inner(host.posts.single);
    expect(arguments['track_id'], 'track-2');
    expect(arguments['media_id'], 'media-9');
    expect(arguments['timeline_start'], {'numerator': 0, 'denominator': 1});
    expect(arguments['source_range'], {
      'start': {'numerator': 1, 'denominator': 2},
      'duration': {'numerator': 3, 'denominator': 2},
    });
    expect(
      arguments['clip_id'],
      matches(
        RegExp(
          r'^[0-9a-f]{8}-[0-9a-f]{4}-4[0-9a-f]{3}-[89ab][0-9a-f]{3}-[0-9a-f]{12}$',
        ),
      ),
      reason: 'a v4 id, so two inserts in one session cannot collide',
    );
    expect(
      arguments.containsKey('mode'),
      isFalse,
      reason:
          'an unstated mode is the engine default, not a word the page invents',
    );
    expect(arguments.containsKey('overwrite_split_clip_id'), isFalse);
    expect(result.succeeded, isTrue);
  });

  test('a stated mode and split id travel as the engine words them', () async {
    final host = _Host();
    final gateway = RemoteProjectGateway(transport: host);
    final session = await gateway.openProject('');
    final current = await gateway.summary(session);

    await gateway.insertTimelineClip(
      session,
      current,
      trackId: 'track-2',
      mediaId: 'media-9',
      timelineStart: ProjectRationalTime(BigInt.zero, 1),
      sourceStart: ProjectRationalTime(BigInt.zero, 1),
      duration: ProjectRationalTime(BigInt.one, 1),
      mode: 'overwrite',
      overwriteSplitClipId: 'clip-4',
    );

    final arguments = _inner(host.posts.single);
    expect(arguments['mode'], 'overwrite');
    expect(arguments['overwrite_split_clip_id'], 'clip-4');
  });
}
