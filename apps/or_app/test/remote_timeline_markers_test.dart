// The timeline's markers in a browser, and the host's announcements behind them.
//
// `test/fixtures/timeline-markers.json` is what `or timeline markers --json` printed
// for a project with one "Chapter one" marker at 2/1 on 2026-12-09.
import 'dart:convert';
import 'dart:io';

import 'package:flutter_test/flutter_test.dart';
import 'package:or_app/project/remote_project_gateway.dart';

class _Host implements RemoteProjectTransport {
  _Host(this.markers, {this.frames = const []});

  final Map<String, Object?> markers;
  final List<String> frames;

  @override
  Future<Map<String, Object?>> get(String path) async => {
    'project_id': markers['project_id'],
    'project_instance_id': markers['project_instance_id'],
    'project_revision': markers['project_revision'],
    'name': markers['name'],
    'dirty': false,
  };

  @override
  Future<Map<String, Object?>> post(
    String path,
    Map<String, Object?> body,
  ) async => {'kind': 'query', 'result': markers};

  @override
  /// The transport hands over what the browser already decoded from each `data:`
  /// line, so a frame it could not read never reaches this far. What can still reach
  /// here is a readable object holding a key this build does not know, which is what
  /// the second lane sends.
  Stream<Map<String, Object?>> events() => Stream.fromIterable(
    frames.map(jsonDecode).whereType<Map<String, Object?>>(),
  );
}

Map<String, Object?> _fixture() =>
    jsonDecode(File('test/fixtures/timeline-markers.json').readAsStringSync())
        as Map<String, Object?>;

void main() {
  test('a marker keeps its label and its exact time', () async {
    final gateway = RemoteProjectGateway(transport: _Host(_fixture()));
    final page = await gateway.listTimelineMarkers(
      await gateway.openProject(''),
      offset: 0,
      limit: 100,
    );

    expect(page.items, hasLength(1));
    final marker = page.items.single;
    expect(marker.label, 'Chapter one');
    expect(marker.timelineTime.numerator, BigInt.from(2));
    expect(marker.timelineTime.denominator, 1);
    expect(page.totalCount, 1);
  });

  test('an announcement becomes the window\'s own event', () async {
    final gateway = RemoteProjectGateway(
      transport: _Host(
        _fixture(),
        frames: const [
          '{"sequence":4,"kind":"project_changed","project_revision":9,"dirty":true}',
        ],
      ),
    );
    final session = await gateway.openProject('');

    final event = await gateway.watch(session).first;
    expect(event.sequence, BigInt.from(4));
    expect(event.kind, 'project_changed');
    expect(event.revision, BigInt.from(9));
    expect(event.dirty, isTrue);
    expect(
      event.projectId,
      _fixture()['project_id'],
      reason: 'the announcement does not carry the ids; the attach does',
    );
  });

  test('a frame this build does not understand is skipped', () async {
    final gateway = RemoteProjectGateway(
      transport: _Host(
        _fixture(),
        frames: const [
          '{"kind":"project_changed"}',
          '{"sequence":5,"kind":"project_saved","project_revision":10,"dirty":false}',
        ],
      ),
    );
    final session = await gateway.openProject('');

    final events = await gateway.watch(session).toList();
    expect(
      events,
      hasLength(1),
      reason: 'the unreadable frame is not an error',
    );
    expect(events.single.kind, 'project_saved');
  });

  test('media artifacts are a named gap, not a throw', () async {
    final gateway = RemoteProjectGateway(transport: _Host(_fixture()));
    final session = await gateway.openProject('');
    expect(await gateway.watchMediaArtifacts(session).toList(), isEmpty);
  });
}
