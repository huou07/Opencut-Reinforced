// The loudness correction on the page: a read the page cannot compute for itself.
//
// The host answers `GET /api/preview/loudness?target=…` with the distance its own meter
// measured against the project's own master range, and the sentence it answers with is
// the engine's. These lanes pin the two spellings the engine parses, that a null answer
// is "nothing measured" rather than "on target", and that a refusal keeps its own code.
import 'package:flutter_test/flutter_test.dart';
import 'package:or_app/project/project_gateway.dart'
    show ProjectGatewayException, ProjectLoudnessTarget;
import 'package:or_app/project/remote_project_gateway.dart';

class _Host implements RemoteProjectTransport {
  _Host({this.answer});

  final Map<String, Object?>? answer;
  final List<String> asked = [];

  @override
  Future<Map<String, Object?>> get(String path) async {
    if (!path.startsWith('/api/preview/loudness')) {
      return {
        'project_id': 'a7f1',
        'project_instance_id': 'b8e2',
        'project_revision': 7,
        'name': 'Fixture',
        'dirty': false,
      };
    }
    asked.add(path);
    return answer ??
        {
          'correction': {
            'target': 'broadcast',
            'measured_lufs': -18.5,
            'distance_lu': -4.5,
            'gain_millidecibels': -4500,
            'clamped': false,
            'limiter_engaged': true,
            'actionable': true,
            'summary':
                'Raise 4.5 LU to reach Broadcast (-23.0 LUFS): master -4.5 dB.',
          },
        };
  }

  @override
  Future<Map<String, Object?>> post(
    String path,
    Map<String, Object?> body,
  ) async => const {};

  @override
  Stream<Map<String, Object?>> events() =>
      const Stream<Map<String, Object?>>.empty();
}

void main() {
  test(
    'a correction is the host\'s numbers and the engine\'s sentence',
    () async {
      final host = _Host();
      final gateway = RemoteProjectGateway(transport: host);
      final session = await gateway.openProject('');

      final correction = await gateway.previewLoudnessCorrection(session);

      expect(host.asked.single, '/api/preview/loudness?target=broadcast');
      expect(correction, isNotNull);
      expect(correction!.target, ProjectLoudnessTarget.broadcast);
      expect(correction.measuredLufs, -18.5);
      expect(correction.distanceLu, -4.5);
      expect(correction.gainMillidecibels, -4500);
      expect(correction.clamped, isFalse);
      expect(correction.limiterEngaged, isTrue);
      expect(correction.actionable, isTrue);
      expect(
        correction.summary,
        'Raise 4.5 LU to reach Broadcast (-23.0 LUFS): master -4.5 dB.',
        reason:
            'the page shows the engine\'s sentence, not a wording of its own',
      );
    },
  );

  test('both targets are the spellings the engine parses', () async {
    final host = _Host();
    final gateway = RemoteProjectGateway(transport: host);
    final session = await gateway.openProject('');

    await gateway.previewLoudnessCorrection(session);
    await gateway.previewLoudnessCorrection(
      session,
      target: ProjectLoudnessTarget.streaming,
    );

    expect(host.asked, [
      '/api/preview/loudness?target=broadcast',
      '/api/preview/loudness?target=streaming',
    ]);
    expect(ProjectLoudnessTarget.values.map((target) => target.wireName), [
      'broadcast',
      'streaming',
    ], reason: 'or_core::LoudnessTarget::parse takes exactly these two names');
  });

  test('nothing measured is null, not a zero correction', () async {
    final host = _Host(answer: const {'correction': null});
    final gateway = RemoteProjectGateway(transport: host);
    final session = await gateway.openProject('');

    expect(await gateway.previewLoudnessCorrection(session), isNull);
  });

  test('a refusal keeps the host\'s code', () async {
    final host = _Host(
      answer: const {
        'code': 'WEB_INVALID_TARGET',
        'message': 'target must be broadcast or streaming',
      },
    );
    final gateway = RemoteProjectGateway(transport: host);
    final session = await gateway.openProject('');

    await expectLater(
      () => gateway.previewLoudnessCorrection(session),
      throwsA(
        isA<ProjectGatewayException>().having(
          (error) => error.code,
          'code',
          'WEB_INVALID_TARGET',
        ),
      ),
    );
  });
}
