// Changing a text clip's words, from the page.
//
// `timeline.clip.update` replaces `content` and `settings` together
// (`crates/or_core/src/application/types.rs:602`), so the write starts from what the project
// stores and replaces only the two fields a person edited. The shapes below are measured from
// `or timeline clips --json` on 2026-12-10, including the default visual settings document that
// a text clip is inserted with.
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
        ProjectTimelineTextContent;
import 'package:or_app/project/remote_project_gateway.dart';

const _clip = {
  'clip_id': 'clip-1',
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
  'settings': {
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
    if ((request['arguments']! as Map<String, Object?>)['limit'] != null) {
      // A clips page: the lane's clip, then no more pages.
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

const _formatting = ProjectTextFormatting(
  font: ProjectFontIdentity.beVietnamPro,
  sizeMilliPoints: 32000,
  weight: ProjectTextWeight.bold,
  alignment: ProjectTextAlignment.start,
  color: ProjectTextColor(red: 16, green: 32, blue: 48, alpha: 255),
  anchor: ProjectTextVerticalAnchor.top,
  offsetXBasisPoints: 250,
  offsetYBasisPoints: -150,
  background: null,
  opacityBasisPoints: 8000,
  lineHeightPermille: 1200,
  letterSpacingMilliPoints: 0,
);

void main() {
  test(
    'a text update restates the clip it read and replaces only the words',
    () async {
      final host = _Host();
      final gateway = RemoteProjectGateway(transport: host);
      final session = await gateway.openProject('');
      final current = await gateway.summary(session);

      await gateway.updateTimelineTextClip(
        session,
        current,
        trackId: 'track-text',
        clipId: 'clip-1',
        content: const ProjectTimelineTextContent(
          kind: ProjectTimelineClipContentKind.text,
          text: 'Goodbye',
          formatting: _formatting,
        ),
        timelineDuration: ProjectRationalTime(BigInt.from(3), 1),
      );

      final arguments = _arguments(host.posts.last);
      expect(arguments['clip_id'], 'clip-1');
      expect(arguments['timeline_duration'], {
        'numerator': 3,
        'denominator': 1,
      });
      final content = arguments['content']! as Map<String, Object?>;
      expect(content['text'], 'Goodbye');
      expect(content['formatting'], {
        'font': 'be_vietnam_pro',
        'size_milli_points': 32000,
        'weight': 'bold',
        'alignment': 'start',
        'color': {'red': 16, 'green': 32, 'blue': 48, 'alpha': 255},
        'anchor': 'top',
        'offset_x_basis_points': 250,
        'offset_y_basis_points': -150,
        'background': null,
        'opacity_basis_points': 8000,
        'line_height_permille': 1200,
        'letter_spacing_milli_points': 0,
      });
      expect(
        content['text' == 'text' ? 'formatting' : 'text'],
        isNot('Hello'),
        reason: 'the words replaced are the ones sent, not the ones read',
      );
      final settings = arguments['settings']! as Map<String, Object?>;
      expect(
        settings['value'],
        (_clip['settings']! as Map<String, Object?>)['value'],
        reason: 'the settings travel back exactly as read, transform and all',
      );
    },
  );

  test('a clip the host does not hold as text is refused by name', () async {
    final host = _Host(
      clip: const {
        'clip_id': 'clip-1',
        'content': {
          'media_id': 'media-1',
          'source_range': {
            'duration': {'denominator': 1, 'numerator': 1},
            'start': {'denominator': 1, 'numerator': 0},
          },
          'type': 'media',
        },
        'settings': {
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
        },
        'timeline_duration': {'denominator': 1, 'numerator': 1},
        'timeline_start': {'denominator': 1, 'numerator': 0},
      },
    );
    final gateway = RemoteProjectGateway(transport: host);
    final session = await gateway.openProject('');
    final current = await gateway.summary(session);

    await expectLater(
      () => gateway.updateTimelineTextClip(
        session,
        current,
        trackId: 'track-text',
        clipId: 'clip-1',
        content: const ProjectTimelineTextContent(
          kind: ProjectTimelineClipContentKind.text,
          text: 'Goodbye',
          formatting: _formatting,
        ),
        timelineDuration: ProjectRationalTime(BigInt.from(3), 1),
      ),
      throwsA(
        isA<ProjectGatewayException>().having(
          (error) => error.code,
          'code',
          'WEB_TEXT_KIND_MISMATCH',
        ),
      ),
    );
    expect(host.posts.length, 1, reason: 'only the read travelled');
  });
}
