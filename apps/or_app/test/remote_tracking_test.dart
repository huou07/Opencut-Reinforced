// A clip's tracking report, read from the host that ran the walk.
import 'package:flutter_test/flutter_test.dart';
import 'package:or_app/project/project_gateway.dart'
    show ProjectGatewayException, ProjectReadModel;
import 'package:or_app/project/remote_project_gateway.dart';

class _JsonOnly implements RemoteProjectTransport {
  @override
  Future<Map<String, Object?>> get(String path) async => {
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
  ) async => const {};

  @override
  Stream<Map<String, Object?>> events() => const Stream.empty();
}

class _Reports extends _JsonOnly {
  _Reports({this.refusal});

  final ProjectGatewayException? refusal;
  final List<String> asked = [];

  @override
  Future<Map<String, Object?>> get(String path) async {
    if (!path.startsWith('/api/preview/track')) return super.get(path);
    asked.add(path);
    final refusal = this.refusal;
    if (refusal != null) throw refusal;
    return {
      'succeeded': true,
      'error_code': '',
      'message': '',
      'keyframes': 42,
      'moved_pixels_x': 3.5,
      'moved_pixels_y': -1.25,
      'measured_frames': 60,
      'source_width': 1280,
      'source_height': 720,
      'working_factor': 2,
      'gaps': 1,
      'steady': true,
    };
  }
}

ProjectReadModel _current() => ProjectReadModel(
  projectId: 'a7f1',
  projectInstanceId: 'b8e2',
  revision: BigInt.from(7),
  name: 'Fixture',
  dirty: false,
  descriptorPath: '',
);

void main() {
  test(
    'the walk is asked for with the clip, the mode and the stride',
    () async {
      final host = _Reports();
      final gateway = RemoteProjectGateway(transport: host);
      final session = await gateway.openProject('');

      final report = await gateway.trackTimelineClip(
        session,
        _current(),
        trackId: 'track-1',
        clipId: 'clip-2',
        stabilise: true,
        strideFrames: 3,
      );

      expect(report.succeeded, isTrue);
      expect(report.keyframes, 42);
      expect(report.movedPixelsX, 3.5);
      expect(report.measuredFrames, 60);
      expect(report.workingFactor, 2);
      expect(report.steady, isTrue);
      final asked = host.asked.single;
      expect(asked, contains('track_id=track-1'));
      expect(asked, contains('clip_id=clip-2'));
      expect(asked, contains('stabilise=true'));
      expect(asked, contains('stride_frames=3'));
    },
  );

  test('a refused walk answers the code, not an exception', () async {
    final host = _Reports(
      refusal: const ProjectGatewayException(
        'NO_SEQUENCE_RATE',
        'This sequence has no frame rate to sample at.',
      ),
    );
    final gateway = RemoteProjectGateway(transport: host);
    final session = await gateway.openProject('');

    final report = await gateway.trackTimelineClip(
      session,
      _current(),
      trackId: 'track-1',
      clipId: 'clip-2',
      stabilise: false,
    );

    expect(report.succeeded, isFalse);
    expect(report.errorCode, 'NO_SEQUENCE_RATE');
    expect(report.steady, isFalse);
  });
}
