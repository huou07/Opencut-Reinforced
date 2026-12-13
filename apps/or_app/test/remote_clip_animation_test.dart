// A clip's keyframes, read and written from the page.
//
// The animation lives inside the clip's settings (`settings.value.animation.<channel>
// .keyframes`, measured 2026-12-10): a clip with one opacity keyframe carried eleven channel
// objects, ten of them empty. So a channel nobody touched is an empty list, not an absence.
import 'dart:convert';

import 'package:flutter_test/flutter_test.dart';
import 'package:or_app/project/project_gateway.dart'
    show
        ProjectClipAnimation,
        ProjectGatewayException,
        ProjectKeyframe,
        ProjectKeyframeEasing,
        ProjectRationalTime;
import 'package:or_app/project/remote_project_gateway.dart';

Map<String, Object?> _channel(List<Object?> keyframes) => {
  'keyframes': keyframes,
};

final _clip = {
  'clip_id': 'clip-1',
  'content': {
    'media_id': 'media-9',
    'source_range': {
      'duration': {'denominator': 1, 'numerator': 1},
      'start': {'denominator': 1, 'numerator': 0},
    },
    'type': 'media',
  },
  'settings': {
    'kind': 'visual',
    'value': {
      'opacity': {'basis_points': 10000},
      'animation': {
        'opacity_basis_points': _channel([
          {
            'at': {'denominator': 2, 'numerator': 1},
            'easing': 'ease_in_out',
            'value': 5000,
          },
        ]),
        'x_milli_canvas': _channel(<Object?>[]),
        'y_milli_canvas': _channel(<Object?>[]),
        'scale_x_milli': _channel(<Object?>[]),
        'scale_y_milli': _channel(<Object?>[]),
        'rotation_milli_degrees': _channel(<Object?>[]),
        'mask_centre_x_basis_points': _channel(<Object?>[]),
        'mask_centre_y_basis_points': _channel(<Object?>[]),
        'mask_width_basis_points': _channel(<Object?>[]),
        'mask_height_basis_points': _channel(<Object?>[]),
        'mask_rotation_milli_degrees': _channel(<Object?>[]),
      },
    },
  },
  'timeline_duration': {'denominator': 1, 'numerator': 2},
  'timeline_start': {'denominator': 1, 'numerator': 0},
};

class _Host implements RemoteProjectTransport {
  _Host({Map<String, Object?>? clip}) : clip = clip ?? _clip;

  final Map<String, Object?> clip;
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
    if (arguments['limit'] != null) {
      return {
        'result': {
          'project_id': 'a7f1',
          'project_instance_id': 'b8e2',
          'project_revision': 7,
          'timeline_clip_page_v2': {
            'items': [clip],
            'limit': 200,
            'offset': 0,
            'total_count': 1,
          },
        },
      };
    }
    return {
      'result': {
        'command_id': 'timeline.clip.update',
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

Map<String, Object?> _arguments(Map<String, Object?> sent) =>
    (sent['request']! as Map<String, Object?>)['arguments']!
        as Map<String, Object?>;

void main() {
  test('a clip\'s keyframes come back channel by channel', () async {
    final host = _Host();
    final gateway = RemoteProjectGateway(transport: host);
    final session = await gateway.openProject('');
    final current = await gateway.summary(session);

    final animation = await gateway.getTimelineClipAnimation(
      session,
      current,
      trackId: 'track-1',
      clipId: 'clip-1',
    );

    expect(animation.opacityBasisPoints.single.value, 5000);
    expect(animation.opacityBasisPoints.single.at.numerator, BigInt.one);
    expect(animation.opacityBasisPoints.single.at.denominator, 2);
    expect(
      animation.opacityBasisPoints.single.easing,
      ProjectKeyframeEasing.easeInOut,
    );
    expect(
      animation.xMilliCanvas,
      isEmpty,
      reason: 'a channel nobody touched is an empty list, not an absence',
    );
    expect(animation.maskRotationMilliDegrees, isEmpty);
  });

  test('a step easing survives the trip in both directions', () async {
    final clip = jsonDecode(jsonEncode(_clip)) as Map<String, Object?>;
    final settings = clip['settings']! as Map<String, Object?>;
    final value = settings['value']! as Map<String, Object?>;
    final animation = value['animation']! as Map<String, Object?>;
    (animation['opacity_basis_points']!
        as Map<String, Object?>)['keyframes'] = [
      {
        'at': {'denominator': 1, 'numerator': 0},
        'easing': 'constant',
        'value': 2500,
      },
    ];
    final host = _Host(clip: clip);
    final gateway = RemoteProjectGateway(transport: host);
    final session = await gateway.openProject('');
    final current = await gateway.summary(session);

    final read = await gateway.getTimelineClipAnimation(
      session,
      current,
      trackId: 'track-1',
      clipId: 'clip-1',
    );
    expect(
      read.opacityBasisPoints.single.easing,
      ProjectKeyframeEasing.constant,
    );

    // Writing the same animation back names the step rather than the default,
    // so a project saved from the page keeps holding after it is reopened.
    await gateway.updateTimelineClipAnimation(
      session,
      current,
      trackId: 'track-1',
      clipId: 'clip-1',
      animation: read,
    );
    final sent =
        _arguments(host.posts.last)['settings']! as Map<String, Object?>;
    final sentValue = sent['value']! as Map<String, Object?>;
    final sentAnimation = sentValue['animation']! as Map<String, Object?>;
    final opacity =
        sentAnimation['opacity_basis_points']! as Map<String, Object?>;
    expect(opacity['keyframes'], [
      {
        'at': {'numerator': 0, 'denominator': 1},
        'value': 2500,
        'easing': 'constant',
      },
    ]);
  });

  test('a write swaps the animation inside the settings it read', () async {
    final host = _Host();
    final gateway = RemoteProjectGateway(transport: host);
    final session = await gateway.openProject('');
    final current = await gateway.summary(session);

    await gateway.updateTimelineClipAnimation(
      session,
      current,
      trackId: 'track-1',
      clipId: 'clip-1',
      animation: ProjectClipAnimationFixture.animation,
    );

    final arguments = _arguments(host.posts.last);
    final settings = arguments['settings']! as Map<String, Object?>;
    expect(settings['kind'], 'visual');
    final value = settings['value']! as Map<String, Object?>;
    expect(value['opacity'], {
      'basis_points': 10000,
    }, reason: 'the rest of the settings travel back as they arrived');
    final animation = value['animation']! as Map<String, Object?>;
    expect(
      animation.keys.length,
      11,
      reason: 'all eleven channels are written',
    );
    final opacity = animation['opacity_basis_points']! as Map<String, Object?>;
    expect(opacity['keyframes'], [
      {
        'at': {'numerator': 0, 'denominator': 1},
        'value': 2500,
        'easing': 'ease_out_bounce',
      },
    ]);
    expect(
      (animation['x_milli_canvas']! as Map<String, Object?>)['keyframes'],
      isEmpty,
    );
    final content = arguments['content']! as Map<String, Object?>;
    expect(
      content['type'],
      'media',
      reason: 'the content is restated, not rebuilt',
    );
    expect(arguments['timeline_duration'], {'numerator': 2, 'denominator': 1});
  });

  test('a clip whose settings are not visual is refused by name', () async {
    final host = _Host(
      clip: {
        ..._clip,
        'settings': {'kind': 'audio', 'value': <String, Object?>{}},
      },
    );
    final gateway = RemoteProjectGateway(transport: host);
    final session = await gateway.openProject('');
    final current = await gateway.summary(session);

    await expectLater(
      () => gateway.getTimelineClipAnimation(
        session,
        current,
        trackId: 'track-1',
        clipId: 'clip-1',
      ),
      throwsA(
        isA<ProjectGatewayException>().having(
          (error) => error.code,
          'code',
          'WEB_CLIP_NEEDS_VISUAL',
        ),
      ),
    );
  });
}

class ProjectClipAnimationFixture {
  static final animation = ProjectClipAnimation(
    opacityBasisPoints: [
      ProjectKeyframe(
        at: ProjectRationalTime(BigInt.zero, 1),
        value: 2500,
        easing: ProjectKeyframeEasing.easeOutBounce,
      ),
    ],
  );
}
