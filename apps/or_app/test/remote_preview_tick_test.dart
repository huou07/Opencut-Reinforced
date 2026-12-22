// How often a browser reads the host's transport, measured rather than hoped.
//
// `editor_viewer_panel.dart` ticks `previewTick` on a 16 ms timer. Over the surface
// `/api/preview/state` is a cheap read now that rendering moved to `/api/preview/tick`,
// so the gateway holds one read in flight at a time and a 12 ms floor. The clock is
// injected here so the rate can be counted instead of timed.
import 'dart:async';
import 'dart:convert';
import 'dart:io';
import 'dart:typed_data';

import 'package:flutter_test/flutter_test.dart';
import 'package:or_app/project/project_gateway.dart';
import 'package:or_app/project/remote_project_gateway.dart';
import 'package:or_app/support/web_preview_quality.dart';

class _Host implements RemoteProjectTransport {
  _Host(this.state);

  final Map<String, Object?> state;
  int stateReads = 0;
  int tickPosts = 0;

  @override
  Future<Map<String, Object?>> get(String path) async {
    if (path == '/api/preview/state') {
      stateReads += 1;
      return state;
    }
    return {
      'project_id': 'a7f1',
      'project_instance_id': 'b8e2',
      'project_revision': 1,
      'name': 'Fixture',
      'dirty': false,
    };
  }

  @override
  Future<Map<String, Object?>> post(
    String path,
    Map<String, Object?> body,
  ) async {
    if (path == '/api/preview/tick') tickPosts += 1;
    return const {};
  }

  @override
  Stream<Map<String, Object?>> events() => const Stream.empty();
}

Map<String, Object?> _state() =>
    jsonDecode(File('test/fixtures/preview-state.json').readAsStringSync())
        as Map<String, Object?>;

void main() {
  setUp(() async {
    await webPreviewQuality().setPreset(RemotePreviewPreset.p720);
    await webPreviewQuality().setFpsOverride(null);
  });

  test('tick requests follow the selected frame rate', () async {
    final host = _Host(_state());
    final gateway = RemoteProjectGateway(transport: host);
    var millis = 0;
    gateway.now = () =>
        DateTime.utc(2026, 12, 9).add(Duration(milliseconds: millis));
    final session = await gateway.openProject('');

    // One second of the viewer's own clock: 60 ticks at 16 ms. Auto for the
    // 720p preset is 24 fps, so the host tick is paced to that target.
    for (var tick = 0; tick < 60; tick += 1) {
      millis += 16;
      await gateway.previewTick(session);
    }
    expect(
      host.stateReads,
      1,
      reason: 'only the first read has no cached state',
    );
    expect(host.tickPosts, lessThanOrEqualTo(26));
    expect(host.tickPosts, greaterThanOrEqualTo(16));

    await webPreviewQuality().setFpsOverride(60);
    final fastHost = _Host(_state());
    final fastGateway = RemoteProjectGateway(transport: fastHost);
    var fastMillis = 0;
    fastGateway.now = () =>
        DateTime.utc(2026, 12, 9).add(Duration(milliseconds: fastMillis));
    final fastSession = await fastGateway.openProject('');
    for (var tick = 0; tick < 60; tick += 1) {
      fastMillis += 16;
      await fastGateway.previewTick(fastSession);
    }
    expect(fastHost.stateReads, 1);
    expect(
      fastHost.tickPosts,
      greaterThanOrEqualTo(55),
      reason: 'an explicit 60 fps target uses every 16 ms tick',
    );
  });

  test('a read already in flight is shared, not multiplied', () async {
    final host = _SlowHost(_state());
    final gateway = RemoteProjectGateway(transport: host);
    final session = await gateway.openProject('');

    // Six ticks before the first read can answer: one request, six answers.
    final ticks = [
      for (var tick = 0; tick < 6; tick += 1) gateway.previewTick(session),
    ];
    host.release();
    final states = await Future.wait(ticks);

    expect(host.stateReads, 1, reason: 'one request in flight at a time');
    expect(states, hasLength(6));
    expect(states.first.position.numerator, BigInt.from(3));
  });

  test(
    'a playing state drives one host tick at the chosen frame rate',
    () async {
      final host = _TickHost(_state());
      final gateway = RemoteProjectGateway(transport: host);
      var millis = 0;
      gateway.now = () =>
          DateTime.utc(2026, 12, 9).add(Duration(milliseconds: millis));
      final session = await gateway.openProject('');
      await gateway.previewTick(session);
      host.stateReads = 0;
      host.tickPosts = 0;

      millis = 16;
      final first = gateway.previewTick(session);
      await Future<void>.delayed(Duration.zero);
      expect(host.tickPosts, 1);
      millis = 32;
      final second = gateway.previewTick(session);
      expect(host.tickPosts, 1, reason: 'the render is still in flight');

      host.release();
      await Future.wait([first, second]);
      millis = 64;
      await gateway.previewTick(session);
      expect(host.tickPosts, 2, reason: 'a finished tick may start the next');

      await webPreviewQuality().setFpsOverride(60);
      final fastHost = _Host(_state());
      final fastGateway = RemoteProjectGateway(transport: fastHost);
      var fastMillis = 0;
      fastGateway.now = () =>
          DateTime.utc(2026, 12, 9).add(Duration(milliseconds: fastMillis));
      final fastSession = await fastGateway.openProject('');
      await fastGateway.previewTick(fastSession);
      fastHost.tickPosts = 0;
      fastMillis = 16;
      await fastGateway.previewTick(fastSession);
      fastMillis = 32;
      await fastGateway.previewTick(fastSession);
      expect(
        fastHost.tickPosts,
        2,
        reason: '60 fps allows the next 16 ms tick',
      );
    },
  );

  test('a playing tick uses one combined tick-frame reply', () async {
    final host = _CombinedHost(_state());
    final gateway = RemoteProjectGateway(transport: host);
    var millis = 0;
    gateway.now = () =>
        DateTime.utc(2026, 12, 9).add(Duration(milliseconds: millis));
    final session = await gateway.openProject('');
    await gateway.previewTick(session);
    expect(host.combinedPosts, 0);
    millis = 100;
    final state = await gateway.previewTick(session);
    expect(host.combinedPosts, 1);
    expect(
      host.tickPosts,
      0,
      reason: 'the combined reply replaces the JSON tick',
    );
    expect(state.frameSequence, BigInt.from(42));

    final readsBefore = host.stateReads;
    final frame = await gateway.previewFramePng(
      session,
      state.position,
      cache: false,
    );
    expect(frame, _CombinedHost.frameBytes);
    expect(
      host.stateReads,
      readsBefore,
      reason: 'the combined reply already carried the picture; no frame GET',
    );
    expect(gateway.previewStats?.totalBytes, _CombinedHost.frameBytes.length);

    // Displayed feedback counts distinct keys only, and updates the shown rate.
    gateway.recordPreviewFrameDisplayed('7:42');
    gateway.recordPreviewFrameDisplayed('7:42');
    millis = 160;
    gateway.recordPreviewFrameDisplayed('7:43');
    expect(gateway.previewStats?.displayedFps, closeTo(1000 / 60, 0.01));
  });

  test('a missing combined route falls back to the JSON tick', () async {
    final host = _MissingCombinedHost(_state());
    final gateway = RemoteProjectGateway(transport: host);
    var millis = 0;
    gateway.now = () =>
        DateTime.utc(2026, 12, 9).add(Duration(milliseconds: millis));
    final session = await gateway.openProject('');
    await gateway.previewTick(session);
    millis = 100;
    final state = await gateway.previewTick(session);
    expect(host.combinedPosts, 1);
    expect(host.tickPosts, 1);
    expect(state.playing, isTrue);
  });

  test('a paused state does not drive the host tick', () async {
    final state = Map<String, Object?>.of(_state())..['playing'] = false;
    final host = _Host(state);
    final gateway = RemoteProjectGateway(transport: host);
    final session = await gateway.openProject('');
    host.stateReads = 0;
    host.tickPosts = 0;

    await gateway.previewTick(session);
    expect(host.stateReads, 1);
    expect(host.tickPosts, 0);
  });
}

class _CombinedHost extends _Host
    implements RemoteBinaryPostMetaTransport, RemoteBinaryTransport {
  _CombinedHost(super.state);

  static final Uint8List frameBytes = Uint8List.fromList([1, 2, 3]);
  int combinedPosts = 0;

  @override
  Future<Uint8List> getBytes(String path) async => frameBytes;

  @override
  Future<RemoteBinaryReply> postBytesWithMeta(String path) async {
    combinedPosts += 1;
    return RemoteBinaryReply(
      bytes: frameBytes,
      headers: const {
        'x-or-preview-width': '256',
        'x-or-preview-height': '144',
        'x-or-preview-sequence': '42',
        'x-or-preview-cached': '0',
        'x-or-preview-state-playing': '1',
        'x-or-preview-position-numerator': '5',
        'x-or-preview-position-denominator': '2',
        'x-or-preview-generation': '7',
        'x-or-preview-carries-sound': '1',
        'x-or-preview-content-end-numerator': '30',
        'x-or-preview-content-end-denominator': '1',
        'x-or-preview-frame-rate-numerator': '25',
        'x-or-preview-frame-rate-denominator': '25',
      },
    );
  }
}

class _MissingCombinedHost extends _Host
    implements RemoteBinaryPostMetaTransport {
  _MissingCombinedHost(super.state);

  int combinedPosts = 0;

  @override
  Future<RemoteBinaryReply> postBytesWithMeta(String path) async {
    combinedPosts += 1;
    throw const ProjectGatewayException('WEB_HTTP_404', 'no combined route');
  }
}

class _TickHost extends _Host {
  _TickHost(super.state);

  final _gate = Completer<void>();

  void release() => _gate.complete();

  @override
  Future<Map<String, Object?>> post(
    String path,
    Map<String, Object?> body,
  ) async {
    if (path == '/api/preview/tick') {
      tickPosts += 1;
      await _gate.future;
      return const {};
    }
    return super.post(path, body);
  }
}

class _SlowHost extends _Host {
  _SlowHost(super.state);

  final _gate = Completer<void>();

  void release() => _gate.complete();

  @override
  Future<Map<String, Object?>> get(String path) async {
    if (path == '/api/preview/state') {
      stateReads += 1;
      await _gate.future;
      return state;
    }
    return super.get(path);
  }
}
