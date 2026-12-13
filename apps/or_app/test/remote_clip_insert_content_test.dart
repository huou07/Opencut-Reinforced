// The page's four insert verbs that spell a clip's content, not a media id.
//
// `timeline.clip.insert_content` takes `{clip_id, track_id, timeline_start,
// timeline_duration, content, settings}` and `ClipContent` is internally tagged
// (`{"type": "text", …}`) while `ClipSettings` is adjacently tagged
// (`{"kind": "visual", "value": {…}}`). The two sequence doors wrap the same
// command in `timeline.sequences.command`. The settings the page sends is the
// engine's own `VisualSettings::default()` document — a text or compound clip
// has no look a caller has authored yet, and omitting a required key (transform,
// crop, opacity, effects, transitions, audio) would be refused.
import 'package:flutter_test/flutter_test.dart';
import 'package:or_app/project/project_gateway.dart'
    show
        ProjectFontIdentity,
        ProjectRationalTime,
        ProjectTextAlignment,
        ProjectTextColor,
        ProjectTextFormatting,
        ProjectTimelineClipContentKind,
        ProjectTimelineTextContent;
import 'package:or_app/project/remote_project_gateway.dart';

class _Host implements RemoteProjectTransport {
  final List<Map<String, Object?>> commands = [];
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
    commands.add(Map<String, Object?>.from(body));
    final before = revision;
    revision += 1;
    return {
      'result': {
        'command_id': (body['request']! as Map<String, Object?>)['command_id'],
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

Map<String, Object?> _arguments(Map<String, Object?> sent) =>
    (sent['request']! as Map<String, Object?>)['arguments']!
        as Map<String, Object?>;

void main() {
  test('a title insert sends the engine\'s default visual document', () async {
    final host = _Host();
    final gateway = RemoteProjectGateway(transport: host);
    final session = await gateway.openProject('');
    final current = await gateway.summary(session);

    await gateway.insertTimelineTextClip(
      session,
      current,
      trackId: 'track-text',
      timelineStart: ProjectRationalTime(BigInt.from(0), 1),
      timelineDuration: ProjectRationalTime(BigInt.from(2), 1),
      content: const ProjectTimelineTextContent(
        kind: ProjectTimelineClipContentKind.text,
        text: 'Hello',
        formatting: ProjectTextFormatting.defaults,
      ),
    );

    final sent = host.commands.single;
    expect(
      (sent['request']! as Map<String, Object?>)['command_id'],
      'timeline.clip.insert_content',
    );
    final arguments = _arguments(sent);
    expect(
      arguments['clip_id'],
      matches(
        RegExp(
          r'^[0-9a-f]{8}-[0-9a-f]{4}-4[0-9a-f]{3}-[89ab][0-9a-f]{3}-[0-9a-f]{12}$',
        ),
      ),
      reason: 'the page names the clip, and the name is a v4 id',
    );
    expect(arguments['track_id'], 'track-text');
    expect(arguments['timeline_start'], {'numerator': 0, 'denominator': 1});
    expect(arguments['timeline_duration'], {'numerator': 2, 'denominator': 1});
    expect(arguments['content'], {
      'type': 'text',
      'text': 'Hello',
      'formatting': {
        'font': 'bundled_inter',
        'size_milli_points': 48000,
        'weight': 'regular',
        'alignment': 'center',
        'color': {'red': 255, 'green': 255, 'blue': 255, 'alpha': 255},
        'anchor': 'center',
        'offset_x_basis_points': 0,
        'offset_y_basis_points': 0,
        'background': null,
        'opacity_basis_points': 10000,
        'line_height_permille': 1320,
        'letter_spacing_milli_points': 0,
      },
    });
    final settings = arguments['settings']! as Map<String, Object?>;
    expect(settings['kind'], 'visual');
    expect(settings['value'], {
      'transform': {
        'x_milli_canvas': 0,
        'y_milli_canvas': 0,
        'scale_x_milli': 1000,
        'scale_y_milli': 1000,
        'rotation_milli_degrees': 0,
        'anchor_x_basis_points': 5000,
        'anchor_y_basis_points': 5000,
      },
      'crop': {
        'left_basis_points': 0,
        'top_basis_points': 0,
        'right_basis_points': 0,
        'bottom_basis_points': 0,
      },
      'opacity': {'basis_points': 10000},
      'effects': <Object?>[],
      'transition_in': null,
      'transition_out': null,
      'audio': {
        'gain_millidecibels': 0,
        'pan_basis_points': 0,
        'fade_in': {'numerator': 0, 'denominator': 1},
        'fade_out': {'numerator': 0, 'denominator': 1},
        'noise_reduction_decibels': 0,
      },
    });
  });

  test('a compound insert names the sequence under the wire key', () async {
    final host = _Host();
    final gateway = RemoteProjectGateway(transport: host);
    final session = await gateway.openProject('');
    final current = await gateway.summary(session);

    await gateway.insertTimelineCompoundClip(
      session,
      current,
      trackId: 'track-video',
      sequenceId: 'sequence-9',
      timelineStart: ProjectRationalTime(BigInt.from(0), 1),
      timelineDuration: ProjectRationalTime(BigInt.from(3), 1),
    );

    final arguments = _arguments(host.commands.single);
    final content = arguments['content']! as Map<String, Object?>;
    expect(content['type'], 'compound');
    expect(
      content['sequence'],
      'sequence-9',
      reason: '`ClipContent::Compound` renames `sequence_id` to `sequence`',
    );
    expect(
      content.containsKey('sequence_id'),
      isFalse,
      reason: 'the field is the renamed `sequence`, not the Rust field name',
    );
  });

  test('a sequence title wraps the same command with an inner id', () async {
    final host = _Host();
    final gateway = RemoteProjectGateway(transport: host);
    final session = await gateway.openProject('');
    final current = await gateway.summary(session);

    await gateway.insertSequenceTextClip(
      session,
      current,
      sequenceId: 'sequence-3',
      trackId: 'track-text',
      timelineStart: ProjectRationalTime(BigInt.from(0), 1),
      timelineDuration: ProjectRationalTime(BigInt.from(1), 1),
      text: 'Hi',
    );

    final sent = host.commands.single;
    expect(
      (sent['request']! as Map<String, Object?>)['command_id'],
      'timeline.sequences.command',
    );
    final arguments = _arguments(sent);
    expect(arguments['sequence_id'], 'sequence-3');
    final inner = arguments['command']! as Map<String, Object?>;
    expect(inner['command_id'], 'timeline.clip.insert_content');
    final innerArgs = inner['arguments']! as Map<String, Object?>;
    expect(innerArgs['content'], {
      'type': 'text',
      'text': 'Hi',
      'formatting': {
        'font': 'bundled_inter',
        'size_milli_points': 48000,
        'weight': 'regular',
        'alignment': 'center',
        'color': {'red': 255, 'green': 255, 'blue': 255, 'alpha': 255},
        'anchor': 'center',
        'offset_x_basis_points': 0,
        'offset_y_basis_points': 0,
        'background': null,
        'opacity_basis_points': 10000,
        'line_height_permille': 1320,
        'letter_spacing_milli_points': 0,
      },
    });
  });

  test(
    'a sequence caption is the same envelope with the caption kind',
    () async {
      final host = _Host();
      final gateway = RemoteProjectGateway(transport: host);
      final session = await gateway.openProject('');
      final current = await gateway.summary(session);

      await gateway.insertSequenceCaptionClip(
        session,
        current,
        sequenceId: 'sequence-3',
        trackId: 'track-caption',
        timelineStart: ProjectRationalTime(BigInt.from(0), 1),
        timelineDuration: ProjectRationalTime(BigInt.from(1), 1),
        text: 'Caption',
      );

      final arguments = _arguments(host.commands.single);
      final inner = arguments['command']! as Map<String, Object?>;
      final innerArgs = inner['arguments']! as Map<String, Object?>;
      expect(
        (innerArgs['content']! as Map<String, Object?>)['type'],
        'caption',
      );
    },
  );
}
