// A clip write carries the whole clip, so the page reads first and patches one map.
//
// `timeline.clip.update` is `{clip_id, timeline_duration, content, settings}` and its
// struct is `deny_unknown_fields`: a page that sent only the number a slider moved would
// erase the crop, the transform, the opacity and the effect stack beside it. The answer to
// `timeline.clips` already carries every field the command needs, and
// `test/fixtures/timeline-clips-v2.json` is a real body — `or timeline clips … --json`
// against a project with one media clip — so the lane compares what was sent against what
// the host said, not against a hand-written expectation.
import 'dart:convert';
import 'dart:io';

import 'package:flutter_test/flutter_test.dart';
import 'package:or_app/project/project_gateway.dart';
import 'package:or_app/project/remote_project_gateway.dart';

class _Host implements RemoteProjectTransport {
  _Host(this.result);

  final Map<String, Object?> result;
  final List<Map<String, Object?>> commands = [];

  @override
  Future<Map<String, Object?>> post(
    String path,
    Map<String, Object?> body,
  ) async {
    if (body['kind'] == 'query') {
      return {'kind': 'query', 'result': result};
    }
    commands.add(body);
    return {
      'kind': 'command',
      'result': {'changed': true, 'after_revision': 4},
    };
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

const _track = '3a8f814e-d8c3-4a88-a6b2-4ce27681e1c6';
const _clip = '87524118-74d5-4b94-b8a9-ef2d94d01f29';

Map<String, Object?> _fixture() =>
    jsonDecode(File('test/fixtures/timeline-clips-v2.json').readAsStringSync())
        as Map<String, Object?>;

Map<String, Object?> _entry() =>
    ((_fixture()['timeline_clip_page_v2']! as Map<String, Object?>)['items']!
                as List<Object?>)
            .single!
        as Map<String, Object?>;

Map<String, Object?> _sentArguments(_Host host) =>
    host.commands.single['request']! is Map<String, Object?>
    ? ((host.commands.single['request']! as Map<String, Object?>)['arguments']!
          as Map<String, Object?>)
    : throw StateError('no command was sent');

void main() {
  test(
    'a clip\'s audio half reads back from the clip the host pages',
    () async {
      final host = _Host(_fixture());
      final gateway = RemoteProjectGateway(transport: host);

      final audio = await gateway.getTimelineClipAudioSettings(
        await gateway.openProject(''),
        await gateway.summary(await gateway.openProject('')),
        trackId: _track,
        clipId: _clip,
      );

      expect(audio.gainMilliDecibels, 0);
      expect(audio.panBasisPoints, 0);
      expect(audio.noiseReductionDecibels, 0);
      expect(audio.fadeIn.numerator, BigInt.zero);
      expect(
        audio.fadeIn.denominator,
        1,
        reason: 'the host writes a zero fade as 0/1, and the page keeps the precision',
      );
      expect(audio.fadeOut.denominator, 1);
    },
  );

  test('a gain change restates the clip the host described', () async {
    final host = _Host(_fixture());
    final gateway = RemoteProjectGateway(transport: host);
    final session = await gateway.openProject('');
    final current = await gateway.summary(session);

    await gateway.updateTimelineClipAudioSettings(
      session,
      current,
      trackId: _track,
      clipId: _clip,
      settings: ProjectTimelineAudioSettings(
        gainMilliDecibels: -600,
        panBasisPoints: -2500,
        fadeIn: ProjectRationalTime(BigInt.one, 2),
        fadeOut: ProjectRationalTime(BigInt.one, 4),
        noiseReductionDecibels: 12,
      ),
    );

    final request = host.commands.single['request']! as Map<String, Object?>;
    expect(request['command_id'], 'timeline.clip.update');
    final arguments = _sentArguments(host);
    expect(arguments['clip_id'], _clip);
    final sent = _entry();
    expect(
      arguments['timeline_duration'],
      sent['timeline_duration'],
      reason: 'the page does not touch the clip\'s length',
    );

    final content = arguments['content']! as Map<String, Object?>;
    expect(
      content.keys,
      ['media'],
      reason:
          'the answer tags the content with "type" and the command wants the variant as '
          'the key',
    );
    expect((content['media']! as Map<String, Object?>), {
      'media_id': (sent['content']! as Map<String, Object?>)['media_id'],
      'source_range':
          (sent['content']! as Map<String, Object?>)['source_range'],
    });

    final settings = arguments['settings']! as Map<String, Object?>;
    expect(settings.keys, ['visual']);
    final visual = settings['visual']! as Map<String, Object?>;
    final before =
        (sent['settings']! as Map<String, Object?>)['value']!
            as Map<String, Object?>;
    expect(
      visual['crop'],
      before['crop'],
      reason: 'a fader move must not erase the crop beside it',
    );
    expect(visual['transform'], before['transform']);
    expect(visual['opacity'], before['opacity']);
    expect(visual['effects'], before['effects']);
    expect(visual['transition_in'], before['transition_in']);
    expect(
      visual['audio'],
      {
        'gain_millidecibels': -600,
        'pan_basis_points': -2500,
        'fade_in': {'numerator': 1, 'denominator': 2},
        'fade_out': {'numerator': 1, 'denominator': 4},
        'noise_reduction_decibels': 12,
      },
      reason: 'the four scalars the panel offers, and nothing else in the audio map',
    );
  });

  test('a playback rate writes the length the engine will check', () async {
    final host = _Host(_fixture());
    final gateway = RemoteProjectGateway(transport: host);
    final session = await gateway.openProject('');
    final current = await gateway.summary(session);

    await gateway.updateTimelineClipPlaybackRate(
      session,
      current,
      trackId: _track,
      clipId: _clip,
      rate: const ProjectRationalRate(2, 1),
    );

    final arguments = _sentArguments(host);
    expect(arguments['clip_id'], _clip);
    expect(
      arguments['timeline_duration'],
      {'numerator': 1, 'denominator': 4},
      reason:
          'measured on the CLI: a source span of 1/2 played at 2/1 is 1/4, and the '
          'engine refuses the write if the two disagree',
    );
    final content = arguments['content']! as Map<String, Object?>;
    expect((content['media']! as Map<String, Object?>)['playback_rate'], {
      'numerator': 2,
      'denominator': 1,
    });
    expect(
      (content['media']! as Map<String, Object?>)['source_range'],
      (_entry()['content']! as Map<String, Object?>)['source_range'],
      reason: 'the source span is what the clip reads, not what it plays',
    );
  });

  test('a rate on a clip that holds no media is refused by name', () async {
    final host = _Host(_fixture());
    final gateway = RemoteProjectGateway(transport: host);
    final session = await gateway.openProject('');
    final current = await gateway.summary(session);

    await expectLater(
      gateway.updateTimelineClipPlaybackRate(
        session,
        current,
        trackId: _track,
        clipId: _clip,
        rate: const ProjectRationalRate(0, 1),
      ),
      throwsA(
        isA<ProjectGatewayException>().having(
          (error) => error.code,
          'code',
          'WEB_CLIP_RATE_INVALID',
        ),
      ),
    );
    expect(host.commands, isEmpty);
  });

  test('a stage this page cannot restate is refused by name', () async {
    final host = _Host(_fixture());
    final gateway = RemoteProjectGateway(transport: host);
    final session = await gateway.openProject('');
    final current = await gateway.summary(session);

    await expectLater(
      gateway.updateTimelineClipAudioSettings(
        session,
        current,
        trackId: _track,
        clipId: _clip,
        settings: ProjectTimelineAudioSettings(
          gainMilliDecibels: 0,
          panBasisPoints: 0,
          fadeIn: ProjectRationalTime(BigInt.zero, 1),
          fadeOut: ProjectRationalTime(BigInt.zero, 1),
          noiseReductionDecibels: 0,
          updateEq: true,
        ),
      ),
      throwsA(
        isA<ProjectGatewayException>()
            .having(
              (error) => error.code,
              'code',
              'WEB_CLIP_AUDIO_STAGE_NOT_RESTATED',
            )
            .having(
              (error) => error.message,
              'message',
              contains('the equaliser'),
            ),
      ),
    );
    expect(
      host.commands,
      isEmpty,
      reason:
          'a partial write that would drop a stage must not reach the project',
    );
  });
}
