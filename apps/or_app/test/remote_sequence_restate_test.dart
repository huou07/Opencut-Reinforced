// Writing a sequence's clip or track, starting from what the sequence reports.
//
// A sequence's tracks and clips are NOT in the root timeline: `project.sequence.timeline`
// (schema 1) answers them in one document, so the page reads there before it restates. Shapes
// below are measured from `or timeline sequence-timeline --json` on 2026-12-10, including a
// track whose gain and pan were set (-600 mB, 2500 basis points).
import 'package:flutter_test/flutter_test.dart';
import 'package:or_app/project/project_gateway.dart'
    show
        ProjectFontIdentity,
        ProjectGatewayException,
        ProjectRationalTime,
        ProjectTextAlignment,
        ProjectTextColor,
        ProjectTextFormatting,
        ProjectTextVerticalAnchor,
        ProjectTextWeight,
        ProjectTimelineClipContentKind,
        ProjectTimelineTextContent,
        ProjectTimelineTrackState;
import 'package:or_app/project/remote_project_gateway.dart';

const _settings = {
  'kind': 'visual',
  'value': {
    'audio': {
      'fade_in': {'denominator': 1, 'numerator': 0},
      'fade_out': {'denominator': 1, 'numerator': 0},
      'gain_millidecibels': 0,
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
};

final _sequence = {
  'sequence_canvas': {'height': 1080, 'width': 1920},
  'sequence_frame_rate': {'denominator': 1, 'numerator': 24},
  'sequence_id': 'sequence-3',
  'shutter': {'fraction_basis_points': 0},
  'tracks': [
    {
      'clips': [
        {
          'clip_id': 'clip-7',
          'content': {
            'formatting': {
              'alignment': 'center',
              'anchor': 'center',
              'color': {'alpha': 255, 'blue': 255, 'green': 255, 'red': 255},
              'font': 'bundled_inter',
              'size_milli_points': 48000,
              'weight': 'regular',
            },
            'text': 'Hello',
            'type': 'text',
          },
          'settings': _settings,
          'timeline_duration': {'denominator': 1, 'numerator': 2},
          'timeline_start': {'denominator': 1, 'numerator': 0},
        },
      ],
      'kind': 'text',
      'state': {
        'locked': false,
        'muted': false,
        'solo': false,
        'visible': true,
      },
      'track_id': 'track-text',
    },
    {
      'clips': <Object?>[],
      'kind': 'audio',
      'state': {
        'gain_millidecibels': -600,
        'locked': false,
        'muted': false,
        'pan_basis_points': 2500,
        'solo': false,
        'visible': true,
      },
      'track_id': 'track-audio',
    },
  ],
};

class _Host implements RemoteProjectTransport {
  final List<Map<String, Object?>> posts = [];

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
    final request = body['request']! as Map<String, Object?>;
    final arguments = request['arguments']! as Map<String, Object?>;
    if (request['query_id'] == 'project.sequence.timeline') {
      return {
        'result': {
          'project_id': 'a7f1',
          'project_instance_id': 'b8e2',
          'project_revision': 7,
          'sequence_timeline': _sequence,
        },
      };
    }
    expect(arguments['sequence_id'], 'sequence-3');
    return {
      'result': {
        'command_id': 'timeline.sequences.command',
        'changed': true,
        'before_revision': 7,
        'after_revision': 8,
        'summary': {'project_revision': 8, 'name': 'Fixture', 'dirty': true},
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
  test(
    'a sequence clip write starts from the sequence and restates it',
    () async {
      final host = _Host();
      final gateway = RemoteProjectGateway(transport: host);
      final session = await gateway.openProject('');
      final current = await gateway.summary(session);

      await gateway.updateSequenceTextClip(
        session,
        current,
        sequenceId: 'sequence-3',
        clipId: 'clip-7',
        timelineDuration: ProjectRationalTime(BigInt.from(4), 1),
        content: const ProjectTimelineTextContent(
          kind: ProjectTimelineClipContentKind.text,
          text: 'Changed',
          formatting: ProjectTextFormatting(
            font: ProjectFontIdentity.bundledInter,
            sizeMilliPoints: 48000,
            weight: ProjectTextWeight.regular,
            alignment: ProjectTextAlignment.center,
            color: ProjectTextColor(
              red: 255,
              green: 255,
              blue: 255,
              alpha: 255,
            ),
            anchor: ProjectTextVerticalAnchor.center,
            offsetXBasisPoints: 0,
            offsetYBasisPoints: 0,
            background: null,
            opacityBasisPoints: 10000,
            lineHeightPermille: 1000,
            letterSpacingMilliPoints: 0,
          ),
        ),
      );

      final wrapper = _inner(host.posts.last);
      expect(wrapper['sequence_id'], 'sequence-3');
      final command = wrapper['command']! as Map<String, Object?>;
      expect(command['command_id'], 'timeline.clip.update');
      final arguments = command['arguments']! as Map<String, Object?>;
      expect(arguments['clip_id'], 'clip-7');
      expect(arguments['timeline_duration'], {
        'numerator': 4,
        'denominator': 1,
      });
      final content = arguments['content']! as Map<String, Object?>;
      expect(content['type'], 'text');
      expect(content['text'], 'Changed');
      expect(
        arguments['settings'],
        _settings,
        reason: 'the sequence clip\'s settings travel back exactly as read',
      );
    },
  );

  test('a sequence track write starts from the state the sequence reports', () async {
    final host = _Host();
    final gateway = RemoteProjectGateway(transport: host);
    final session = await gateway.openProject('');
    final current = await gateway.summary(session);

    await gateway.setSequenceTrackState(
      session,
      current,
      sequenceId: 'sequence-3',
      trackId: 'track-audio',
      state: ProjectTimelineTrackState.defaults.copyWith(
        muted: true,
        gainMillidecibels: -1200,
        panBasisPoints: 2500,
      ),
    );

    final command = _inner(host.posts.last)['command']! as Map<String, Object?>;
    expect(command['command_id'], 'timeline.track.set_state');
    final arguments = command['arguments']! as Map<String, Object?>;
    expect(arguments['track_id'], 'track-audio');
    final state = arguments['state']! as Map<String, Object?>;
    expect(state['muted'], isTrue);
    expect(state['gain_millidecibels'], -1200);
    expect(
      state['pan_basis_points'],
      2500,
      reason:
          'the pan the person did not touch keeps the value the sequence holds',
    );
    expect(state['effects'], isEmpty);
    expect(state['bus'], isNull);
  });

  test('a clip the sequence does not hold is refused by name', () async {
    final host = _Host();
    final gateway = RemoteProjectGateway(transport: host);
    final session = await gateway.openProject('');
    final current = await gateway.summary(session);

    await expectLater(
      () => gateway.updateSequenceTextClip(
        session,
        current,
        sequenceId: 'sequence-3',
        clipId: 'clip-missing',
        timelineDuration: ProjectRationalTime(BigInt.one, 1),
        content: const ProjectTimelineTextContent(
          kind: ProjectTimelineClipContentKind.text,
          text: 'x',
          formatting: ProjectTextFormatting(
            font: ProjectFontIdentity.bundledInter,
            sizeMilliPoints: 48000,
            weight: ProjectTextWeight.regular,
            alignment: ProjectTextAlignment.center,
            color: ProjectTextColor(red: 0, green: 0, blue: 0, alpha: 255),
            anchor: ProjectTextVerticalAnchor.center,
            offsetXBasisPoints: 0,
            offsetYBasisPoints: 0,
            background: null,
            opacityBasisPoints: 10000,
            lineHeightPermille: 1000,
            letterSpacingMilliPoints: 0,
          ),
        ),
      ),
      throwsA(
        isA<ProjectGatewayException>().having(
          (error) => error.code,
          'code',
          'TIMELINE_CLIP_NOT_FOUND',
        ),
      ),
    );
  });
}
