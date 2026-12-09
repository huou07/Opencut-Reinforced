// The sequence's settings in a browser, from the host's own answer.
//
// `test/fixtures/timeline-sequence-settings.json` is what
// `or timeline settings --project … --json` printed for a project with a 24/1 rate,
// a 1920×1080 canvas and a master ceiling of -100 millidecibels on 2026-12-09.
import 'dart:convert';
import 'dart:io';

import 'package:flutter_test/flutter_test.dart';
import 'package:or_app/project/remote_project_gateway.dart';

class _Host implements RemoteProjectTransport {
  _Host(this.result);

  final Map<String, Object?> result;

  @override
  Future<Map<String, Object?>> post(
    String path,
    Map<String, Object?> body,
  ) async => {'kind': 'query', 'result': result};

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

Map<String, Object?> _fixture() => jsonDecode(
  File('test/fixtures/timeline-sequence-settings.json').readAsStringSync(),
) as Map<String, Object?>;

void main() {
  test('the host\'s sequence settings become the window\'s model', () async {
    final gateway = RemoteProjectGateway(transport: _Host(_fixture()));
    final settings = await gateway.timelineSequenceSettings(
      await gateway.openProject(''),
    );

    expect(settings.sequenceFrameRate?.numerator, 24);
    expect(settings.sequenceFrameRate?.denominator, 1);
    expect(settings.sequenceCanvas?.width, 1920);
    expect(settings.sequenceCanvas?.height, 1080);
    expect(settings.shutterBasisPoints, 0);
    expect(
      settings.masterGainMillidecibels,
      0,
      reason: 'the host sent no gain',
    );
    expect(settings.masterCeilingMillidecibels, -100);
  });

  test(
    'a sequence with no rate and no canvas reads as absent, not as zero',
    () async {
      final fixture = Map<String, Object?>.of(_fixture());
      fixture['timeline_sequence_settings'] = {
        'buses': <Object?>[],
        'master': <String, Object?>{},
        'sequence_canvas': null,
        'sequence_frame_rate': null,
        'shutter': {'fraction_basis_points': 0},
      };
      final gateway = RemoteProjectGateway(transport: _Host(fixture));
      final settings = await gateway.timelineSequenceSettings(
        await gateway.openProject(''),
      );

      expect(settings.sequenceFrameRate, isNull, reason: 'no rate is not 0/0');
      expect(settings.sequenceCanvas, isNull);
      expect(settings.masterCeilingMillidecibels, isNull);
      expect(settings.masterGainMillidecibels, 0);
    },
  );
}
