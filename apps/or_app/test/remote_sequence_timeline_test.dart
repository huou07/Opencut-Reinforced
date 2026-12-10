// One held sequence's whole timeline, as the browser panel draws it.
//
// The shapes are measured from `or timeline sequence-timeline --json` and
// `or timeline clips --json` on 2026-12-10: a track's `state` is the whole TrackState (the
// gain and pan below were set with `timeline.track.set_state` and read back), a media clip's
// omitted `playback_rate`/`reversed`/`frozen` ARE the defaults, and a text clip's omitted
// formatting fields are `TextFormatting::DEFAULT` (crates/or_core/src/timeline.rs:825).
import 'package:flutter_test/flutter_test.dart';
import 'package:or_app/project/project_gateway.dart'
    show
        ProjectFontIdentity,
        ProjectGatewayException,
        ProjectTextAlignment,
        ProjectTextVerticalAnchor,
        ProjectTimelineClipContentKind;
import 'package:or_app/project/remote_project_gateway.dart';

final _media = {
  'id': 'media-9',
  'metadata': {
    'streams': [
      {
        'kind': 'video',
        'metadata': {'height': 24, 'width': 32},
      },
      {
        'kind': 'audio',
        'metadata': {'channels': 1},
      },
    ],
  },
  'source': {
    'kind': 'local_file',
    'uri': 'file:///home/u/fixtures/my%20clip%20%232.mp4',
  },
};

final _timeline = {
  'name': 'Act one',
  'sequence_canvas': {'height': 1080, 'width': 1920},
  'sequence_frame_rate': {'denominator': 1, 'numerator': 24},
  'sequence_id': 'sequence-3',
  'shutter': {'fraction_basis_points': 5000},
  'markers': [
    {
      'label': 'Chapter one',
      'marker_id': 'marker-1',
      'timeline_time': {'denominator': 1, 'numerator': 2},
    },
  ],
  'tracks': [
    {
      'clips': [
        {
          'clip_id': 'clip-media',
          'content': {
            'media_id': 'media-9',
            'playback_rate': {'denominator': 1, 'numerator': 2},
            'source_range': {
              'duration': {'denominator': 2, 'numerator': 1},
              'start': {'denominator': 1, 'numerator': 1},
            },
            'type': 'media',
          },
          'settings': {
            'kind': 'visual',
            'value': {
              'animation': {
                'opacity_basis_points': {
                  'keyframes': [
                    {
                      'at': {'denominator': 1, 'numerator': 0},
                      'easing': 'linear',
                      'value': 5000,
                    },
                  ],
                },
              },
            },
          },
          'timeline_duration': {'denominator': 1, 'numerator': 3},
          'timeline_start': {'denominator': 1, 'numerator': 0},
        },
        {
          'clip_id': 'clip-text',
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
          'settings': {'kind': 'visual', 'value': <String, Object?>{}},
          'timeline_duration': {'denominator': 1, 'numerator': 1},
          'timeline_start': {'denominator': 1, 'numerator': 3},
        },
        {
          'clip_id': 'clip-compound',
          'content': {'sequence': 'sequence-8', 'type': 'compound'},
          'settings': {'kind': 'visual', 'value': <String, Object?>{}},
          'timeline_duration': {'denominator': 1, 'numerator': 1},
          'timeline_start': {'denominator': 1, 'numerator': 4},
        },
      ],
      'kind': 'video',
      'state': {
        'locked': false,
        'muted': false,
        'solo': false,
        'visible': true,
      },
      'track_id': 'track-video',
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
  _Host({Map<String, Object?>? timeline, this.describesSequence = true})
    : timeline = timeline ?? _timeline;

  final Map<String, Object?> timeline;
  final bool describesSequence;
  final List<String> queries = [];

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
    final request = body['request']! as Map<String, Object?>;
    final id = request['query_id'];
    queries.add('$id');
    return switch (id) {
      'project.sequence.timeline' => {
        'result': {
          'project_id': 'a7f1',
          'project_instance_id': 'b8e2',
          'project_revision': 7,
          if (describesSequence) 'sequence_timeline': timeline,
        },
      },
      'media.list' => {
        'result': {
          'project_id': 'a7f1',
          'project_instance_id': 'b8e2',
          'project_revision': 7,
          'media_page': {
            'items': [_media],
            'limit': 200,
            'offset': 0,
            'total_count': 1,
          },
        },
      },
      'project.sequences' => {
        'result': {
          'project_id': 'a7f1',
          'project_instance_id': 'b8e2',
          'project_revision': 7,
          'project_sequences': [
            {'id': 'sequence-8', 'name': 'Inside', 'tracks': 0, 'clips': 0},
          ],
        },
      },
      _ => {
        'result': {
          'project_id': 'a7f1',
          'project_instance_id': 'b8e2',
          'project_revision': 7,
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
    'a sequence arrives whole, with its tracks, clips and markers',
    () async {
      final host = _Host();
      final gateway = RemoteProjectGateway(transport: host);
      final session = await gateway.openProject('');

      final timeline = await gateway.sequenceTimeline(session, 'sequence-3');

      expect(timeline.sequenceId, 'sequence-3');
      expect(timeline.sequenceFrameRate!.numerator, 24);
      expect(timeline.sequenceCanvas!.label, '1920 × 1080');
      expect(timeline.shutterBasisPoints, 5000);
      expect(timeline.markers.single.label, 'Chapter one');
      expect(timeline.markers.single.timelineTime.numerator, BigInt.from(2));
      expect(timeline.tracks.map((track) => track.trackId), [
        'track-video',
        'track-audio',
      ]);
      expect(
        timeline.tracks.last.state.gainMillidecibels,
        -600,
        reason: 'the fader the sequence holds, not the root timeline\'s',
      );
      expect(timeline.tracks.last.state.panBasisPoints, 2500);

      final clips = timeline.tracks.first.clips;
      expect(clips.map((clip) => clip.clipId), [
        'clip-media',
        'clip-text',
        'clip-compound',
      ]);

      final media = clips[0];
      expect(media.contentKind, ProjectTimelineClipContentKind.media);
      expect(media.mediaId, 'media-9');
      expect(
        media.mediaName,
        'my clip #2.mp4',
        reason: 'the media page\'s own name derivation, percent-decoded',
      );
      expect(media.hasAudio, isTrue, reason: 'from the media\'s streams');
      expect(media.playbackRate.numerator, 2);
      expect(media.playbackRate.denominator, 1);
      expect(media.reversed, isFalse, reason: 'an omitted flag IS false');
      expect(media.frozen, isFalse);
      expect(media.animated, isTrue, reason: 'one channel holds a keyframe');
      expect(media.sourceStart!.numerator, BigInt.from(1));

      final text = clips[1];
      expect(text.contentKind, ProjectTimelineClipContentKind.text);
      expect(text.text, 'Hello');
      expect(
        text.formatting!.font,
        ProjectFontIdentity.bundledInter,
        reason: 'an omitted formatting is TextFormatting::DEFAULT',
      );
      expect(text.formatting!.sizeMilliPoints, 48000);
      expect(text.formatting!.alignment, ProjectTextAlignment.center);
      expect(text.formatting!.anchor, ProjectTextVerticalAnchor.center);
      expect(text.formatting!.opacityBasisPoints, 10000);
      expect(text.formatting!.lineHeightPermille, 1320);
      expect(text.animated, isFalse);

      final compound = clips[2];
      expect(compound.contentKind, ProjectTimelineClipContentKind.compound);
      expect(compound.sequenceId, 'sequence-8');
      expect(compound.sequenceName, 'Inside');
    },
  );

  test('a caption with no stated anchor sits at the bottom', () async {
    final host = _Host(
      timeline: {
        'sequence_id': 'sequence-3',
        'name': 'Captions',
        'tracks': [
          {
            'clips': [
              {
                'clip_id': 'clip-caption',
                'content': {
                  'formatting': {
                    'alignment': 'center',
                    'color': {
                      'alpha': 255,
                      'blue': 255,
                      'green': 255,
                      'red': 255,
                    },
                    'font': 'bundled_inter',
                    'size_milli_points': 48000,
                    'weight': 'regular',
                  },
                  'text': 'Spoken',
                  'type': 'caption',
                },
                'settings': {'kind': 'visual', 'value': <String, Object?>{}},
                'timeline_duration': {'denominator': 1, 'numerator': 1},
                'timeline_start': {'denominator': 1, 'numerator': 0},
              },
            ],
            'kind': 'caption',
            'state': {'visible': true},
            'track_id': 'track-caption',
          },
        ],
      },
    );
    final gateway = RemoteProjectGateway(transport: host);
    final session = await gateway.openProject('');

    final timeline = await gateway.sequenceTimeline(session, 'sequence-3');
    final caption = timeline.tracks.single.clips.single;

    expect(caption.contentKind, ProjectTimelineClipContentKind.caption);
    expect(
      caption.formatting!.anchor,
      ProjectTextVerticalAnchor.bottom,
      reason: 'TextFormatting::CAPTION_DEFAULT puts words low on the frame',
    );
    expect(timeline.markers, isEmpty);
    expect(
      host.queries.contains('project.sequences'),
      isFalse,
      reason: 'no compound clip, so no sequence names to join',
    );
  });

  test('an answer with no sequence is refused by name', () async {
    final host = _Host(describesSequence: false);
    final gateway = RemoteProjectGateway(transport: host);
    final session = await gateway.openProject('');

    await expectLater(
      () => gateway.sequenceTimeline(session, 'sequence-3'),
      throwsA(
        isA<ProjectGatewayException>().having(
          (error) => error.code,
          'code',
          'WEB_SEQUENCE_UNREADABLE',
        ),
      ),
    );
  });
}
