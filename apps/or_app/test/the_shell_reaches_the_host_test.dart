// The shell's first press, against a host that answers the five read models.
//
// A browser offers one row (`_WindowProjectStore.rowName`), and pressing it used to
// do nothing at all: `_openProjectLocation` began with `_checkFileLifecycleAvailable()`,
// whose picker `isSupported` is false in a browser, so the press was refused with a
// sentence about project storage. The row is not a file — it is the session the window
// already has open — so the shell now attaches instead, and one request is what proves
// it: `/api/session`.
import 'dart:convert';
import 'dart:typed_data';
import 'dart:io';

import 'package:flutter/services.dart' show LogicalKeyboardKey;
import 'package:flutter/widgets.dart' show Size, ValueKey;
import 'package:flutter_test/flutter_test.dart';
import 'package:or_app/core_gateway_web.dart';
import 'package:or_app/main.dart' show OrApp;
import 'package:or_app/project/recent_projects.dart';
import 'package:or_app/project/remote_project_gateway.dart';

class _Host implements RemoteProjectTransport, RemoteBinaryTransport {
  _Host(this.tracks);

  final Map<String, Object?> tracks;
  final List<String> asked = [];
  final List<String> refusals = [];

  /// The write verbs the page sent, in order.
  final List<String> commands = [];

  /// The transport verbs the page sent, in order.
  final List<String> transportActions = [];

  @override
  Future<Map<String, Object?>> get(String path) async {
    asked.add(path);
    if (path == '/api/preview/state') {
      return jsonDecode(
        File('test/fixtures/preview-state.json').readAsStringSync(),
      ) as Map<String, Object?>;
    }
    return {
      'project_id': tracks['project_id'],
      'project_instance_id': tracks['project_instance_id'],
      'project_revision': tracks['project_revision'],
      'name': tracks['name'],
      'dirty': false,
    };
  }

  @override
  Future<Map<String, Object?>> post(
    String path,
    Map<String, Object?> body,
  ) async {
    if (path == '/api/preview/tick') return const {};
    if (path == '/api/preview/transport') {
      transportActions.add(body['action']! as String);
      // The state the runtime answers after the action, in the shape both preview
      // routes use.
      return {
        'position': {'numerator': 0, 'denominator': 1},
        'playing': body['action'] == 'play',
        'width': 640,
        'height': 360,
        'generation': 0,
        'frame_sequence': 0,
        'carries_sound': true,
        'content_end': {'numerator': 30, 'denominator': 1},
        'frame_rate': {'numerator': 25, 'denominator': 25},
      };
    }
    final request = body['request'];
    final queryId = request is Map<String, Object?>
        ? request['query_id']
        : null;
    asked.add('$path ${queryId ?? ''}'.trim());
    // Everything the browser can do today; anything else is a refusal whose name the
    // lane records, which is how the next method to route is chosen rather than guessed.
    final fixtures = <String, String>{
      'timeline.tracks': 'timeline-tracks-v2.json',
      'timeline.clips': 'timeline-clips-v2.json',
      'timeline.markers': 'timeline-markers.json',
      'timeline.sequence.settings': 'timeline-sequence-settings.json',
      'media.list': 'media-page.json',
    };
    if (queryId == 'project.ai_generation') {
      return {
        'kind': 'query',
        'result': {
          'project_id': tracks['project_id'],
          'project_instance_id': tracks['project_instance_id'],
          'project_revision': tracks['project_revision'],
          'project_ai_generation': {
            'settings': null,
            'effective': {
              'width': 1920,
              'height': 1080,
              'frame_rate': {'numerator': 30, 'denominator': 1},
            },
            'generated_assets': [],
          },
        },
      };
    }
    final fixture = fixtures[queryId];
    if (fixture != null) {
      return {
        'kind': 'query',
        'result': jsonDecode(
          File('test/fixtures/$fixture').readAsStringSync(),
        ) as Map<String, Object?>,
      };
    }
    final commandId = request is Map<String, Object?>
        ? request['command_id']
        : null;
    if (commandId is String) {
      commands.add(commandId);
      final revision = tracks['project_revision']! as int;
      return {
        'kind': 'command',
        'result': {
          'command_id': commandId,
          'schema_version': 1,
          'project_id': tracks['project_id'],
          'project_instance_id': tracks['project_instance_id'],
          'before_revision': revision,
          'after_revision': revision + 1,
          'changed': true,
          'change_set': {'revision': revision + 1},
        },
      };
    }
    refusals.add('${queryId ?? '(no query id)'}');
    return const {};
  }

  @override
  Stream<Map<String, Object?>> events() => const Stream.empty();

  /// The picture the host drew, as the frame route sends it.
  final List<String> frameRequests = [];

  @override
  Future<Uint8List> getBytes(String path) async {
    frameRequests.add(path);
    // The picture `crates/or_web/tests/server.rs` proves the route forwards unchanged.
    return File('test/fixtures/preview-frame.png').readAsBytesSync();
  }
}

/// A store with the single row a browser used to get from its host window.
///
/// The row deliberately has no path: this lane keeps testing the attach shape,
/// where the page follows the project the window already has open, while the
/// create/open lanes cover the newer path-bearing rows.
class _WindowProjectStore implements RecentProjectStore {
  static const String rowName = 'The project this window has open';

  @override
  Future<List<RecentProject>> load() async => [
    RecentProject(
      path: '',
      name: rowName,
      lastOpened: DateTime.utc(2026, 12, 15),
    ),
  ];

  @override
  Future<List<RecentProject>> record({
    required String path,
    required String name,
    String? documentUri,
  }) async => load();

  @override
  Future<List<RecentProject>> updateName({
    required String path,
    required String name,
    String? documentUri,
  }) async => load();
}

void main() {
  testWidgets(
    'pressing the window\'s project attaches instead of opening a file',
    (tester) async {
      tester.view.physicalSize = const Size(1440, 1200);
      tester.view.devicePixelRatio = 1.0;
      addTearDown(tester.view.reset);

      final tracks = jsonDecode(
        File('test/fixtures/timeline-tracks-v2.json').readAsStringSync(),
      ) as Map<String, Object?>;
      final host = _Host(tracks);

      await tester.pumpWidget(
        OrApp(
          gateway: WebCoreGateway(host),
          projectGateway: RemoteProjectGateway(transport: host),
          recentProjectStore: _WindowProjectStore(),
        ),
      );
      for (var frame = 0; frame < 10; frame += 1) {
        await tester.pump(const Duration(milliseconds: 50));
      }

      expect(find.text(_WindowProjectStore.rowName), findsOneWidget);
      expect(
        host.asked,
        isEmpty,
        reason: 'nothing is asked until a person presses',
      );

      await tester.tap(find.text(_WindowProjectStore.rowName));
      for (var frame = 0; frame < 40; frame += 1) {
        await tester.pump(const Duration(milliseconds: 50));
      }

      expect(
        host.asked,
        contains('/api/session'),
        reason: 'attaching is one read: the project the window has open',
      );
      expect(
        host.asked.where((path) => path.contains('picker')),
        isEmpty,
        reason: 'a browser never asks for a path',
      );
      expect(
        find.text('The timeline could not load.'),
        findsNothing,
        reason: 'the timeline drew from the host\'s own tracks and markers',
      );
      expect(
        find.text('Fixture'),
        findsWidgets,
        reason: 'the project the host described is the one on screen',
      );
      expect(
        host.refusals,
        isEmpty,
        reason:
            'the editor asked for something this page cannot answer: '
            '${host.refusals.join(', ')}',
      );
      expect(
        host.frameRequests.where((path) => path.contains('/api/preview/frame')),
        isNotEmpty,
        reason:
            'a page cannot read the window\'s texture, so it asks for a still',
      );
      expect(
        find.byKey(const ValueKey('or-viewer-still')),
        findsOneWidget,
        reason: 'the host\'s picture is on the stage',
      );
      expect(
        find.text('Drag a clip to the timeline to preview it'),
        findsNothing,
        reason:
            'the project has content, so the empty-viewer sentence is a lie',
      );
      expect(host.commands, isEmpty, reason: 'attaching writes nothing');

      // The keyboard shortcut the window teaches, pressed on the page.
      await tester.sendKeyDownEvent(LogicalKeyboardKey.controlLeft);
      await tester.sendKeyEvent(LogicalKeyboardKey.keyZ);
      await tester.sendKeyUpEvent(LogicalKeyboardKey.controlLeft);
      for (var frame = 0; frame < 20; frame += 1) {
        await tester.pump(const Duration(milliseconds: 50));
      }

      await tester.sendKeyEvent(LogicalKeyboardKey.space);
      for (var frame = 0; frame < 20; frame += 1) {
        await tester.pump(const Duration(milliseconds: 50));
      }

      // Measured: the viewer seeks to the playhead before it starts, so the sequence is
      // `seek` then a running verb rather than one call. What matters is that the press
      // reaches the host that draws the picture at all — before this it reached
      // `noSuchMethod`, and Space did nothing on the page.
      expect(
        host.transportActions,
        isNotEmpty,
        reason: 'space reached the transport',
      );
      expect(
        host.transportActions.every(
          (action) =>
              const ['play', 'pause', 'seek', 'step', 'speed'].contains(action),
        ),
        isTrue,
        reason: 'only the window\'s own verbs: ${host.transportActions}',
      );
      expect(
        host.commands,
        ['history.undo'],
        reason:
            'one press is one command, at the command channel the host serves',
      );
      expect(
        tester.takeException(),
        isNull,
        reason: 'the shell does not throw on the way into the host\'s project',
      );
    },
  );
}
