// How often a browser reads the host's transport, measured rather than hoped.
//
// `editor_viewer_panel.dart` ticks `previewTick` on a 16 ms timer. Over the surface
// `/api/preview/state` is a cheap read now that rendering moved to `/api/preview/tick`,
// so the gateway holds one read in flight at a time and a 12 ms floor. The clock is
// injected here so the rate can be counted instead of timed.
import 'dart:async';
import 'dart:convert';
import 'dart:io';

import 'package:flutter_test/flutter_test.dart';
import 'package:or_app/project/remote_project_gateway.dart';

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
  test('sixty ticks of a 16 ms clock are not sixty reads', () async {
    final host = _Host(_state());
    final gateway = RemoteProjectGateway(transport: host);
    var millis = 0;
    gateway.now = () =>
        DateTime.utc(2026, 12, 9).add(Duration(milliseconds: millis));
    final session = await gateway.openProject('');
    host.stateReads = 0;

    // One second of the viewer's own clock: 60 ticks at 16 ms.
    for (var tick = 0; tick < 60; tick += 1) {
      millis += 16;
      await gateway.previewTick(session);
    }

    expect(
      host.stateReads,
      lessThanOrEqualTo(60),
      reason: 'one read per 16 ms tick is the ceiling',
    );
    expect(
      host.stateReads,
      greaterThanOrEqualTo(56),
      reason: 'the 12 ms floor does not skip a 16 ms tick',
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

  test('a playing state drives one host tick without waiting for it', () async {
    final host = _TickHost(_state());
    final gateway = RemoteProjectGateway(transport: host);
    final session = await gateway.openProject('');
    host.stateReads = 0;

    await gateway.previewTick(session);
    expect(host.tickPosts, 1);
    await gateway.previewTick(session);
    expect(host.tickPosts, 1, reason: 'the render is still in flight');

    host.release();
    await Future<void>.delayed(Duration.zero);
    await gateway.previewTick(session);
    expect(host.tickPosts, 2, reason: 'a finished tick may start the next');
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
