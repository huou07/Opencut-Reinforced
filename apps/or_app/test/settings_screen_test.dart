import 'dart:async';

import 'package:flutter/material.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:or_app/core_gateway.dart';
import 'package:or_app/design/or_theme.dart';
import 'package:or_app/screens/settings_screen.dart';
import 'package:or_app/project/project_gateway.dart';

/// A gateway that answers nothing: these lanes are about layout, and the
/// screens they mount read their diagnostics through a future that never has to
/// resolve for the placeholder rows to be drawn.
class _QuietGateway implements CoreGateway {
  /// Never completes, so each section stays on its own placeholder for the whole
  /// lane — which is the moment this lane is about.
  final _pending = Completer<Never>();

  @override
  Future<AppInfo> appInfo() => _pending.future;

  @override
  Future<HealthStatus> health() => _pending.future;

  @override
  Future<List<Capability>> capabilities() => _pending.future;

  @override
  dynamic noSuchMethod(Invocation invocation) => super.noSuchMethod(invocation);
}

/// A session that stands for an open project without opening one: the Settings
/// row only needs an identity to hand the gateway back.
class _StubSession implements ProjectSessionHandle {
  const _StubSession();
}

/// A gateway that answers the web surface's three calls from memory.
///
/// No socket and no Rust: this lane is about the row's layout and its wording, not
/// about the server, whose own lanes run against a real project.
class _StubProjectGateway implements ProjectGateway, DetachedWebSurfaceGateway {
  _StubProjectGateway({this.startAnswer});

  /// The state a start answers with, or the exception it throws.
  final ProjectWebSurfaceState? startAnswer;
  final List<(String, int)> starts = [];
  final List<(String, int)> detachedStarts = [];
  int detachedStops = 0;

  @override
  Future<ProjectWebSurfaceState> startWebSurface(
    ProjectSessionHandle session, {
    required String host,
    required int port,
  }) async {
    starts.add((host, port));
    final answer = startAnswer;
    if (answer == null) {
      throw const ProjectGatewayException('WEB_BIND_FAILED', 'port is in use');
    }
    return answer;
  }

  @override
  Future<ProjectWebSurfaceState> stopWebSurface(
    ProjectSessionHandle session,
  ) async => const ProjectWebSurfaceState.stopped();

  @override
  Future<ProjectWebSurfaceState> webSurfaceState(
    ProjectSessionHandle session,
  ) async => const ProjectWebSurfaceState.stopped();

  @override
  Future<ProjectWebSurfaceState> startDetachedWebSurface({
    required String host,
    required int port,
  }) async {
    detachedStarts.add((host, port));
    return startAnswer ??
        const ProjectWebSurfaceState(
          running: true,
          host: '127.0.0.1',
          port: 8737,
          address: '127.0.0.1:8737',
          connections: 0,
        );
  }

  @override
  Future<ProjectWebSurfaceState> stopDetachedWebSurface() async {
    detachedStops++;
    return const ProjectWebSurfaceState.stopped();
  }

  @override
  Future<ProjectWebSurfaceState> webSurfaceStateDetached() async =>
      const ProjectWebSurfaceState.stopped();

  @override
  dynamic noSuchMethod(Invocation invocation) => super.noSuchMethod(invocation);
}

Future<void> _mount(
  WidgetTester tester,
  String section, {
  ProjectGateway? projectGateway,
  ProjectSessionHandle? session,
}) async {
  // Two placeholder rows put a spinner beside a bare `Text` in a `Row`, and
  // Flutter lays a non-flex child out with `maxWidth: infinity`. Measured
  // 2026-12-07 at 320 wide with a 200 % text setting: `Reading this
  // installation…` was drawn 2 270 px past a 254 px panel and `Loading Rust core
  // diagnostics…` 2 654 px past it, so both surfaces opened with a warning stripe
  // instead of the sentence that says what is happening.
  tester.view.devicePixelRatio = 1;
  tester.view.physicalSize = const Size(320, 640);
  addTearDown(tester.view.reset);
  tester.platformDispatcher.textScaleFactorTestValue = 2;
  addTearDown(tester.platformDispatcher.clearTextScaleFactorTestValue);
  // This screen reads live diagnostics through the real gateway, so a fake one
  // makes unrelated panels assert about their own missing data. The defect this
  // lane exists for is a LAYOUT stripe, so it records every error raised while the
  // tree is built and fails only on the ones that name an overflow.
  overflows.clear();
  final previous = FlutterError.onError;
  FlutterError.onError = (details) {
    final text = details.toString();
    final match = RegExp(r'overflowed by ([0-9.]+) pixels[^.]*')
        .firstMatch(text);
    if (match == null) return;
    final creator = text
        .split('\n')
        .firstWhere(
          (line) => line.contains('file:///home/huou07/Projects/OR/apps'),
          orElse: () => '',
        )
        .trim();
    overflows.add('${match.group(0)} @ $creator');
  };
  await tester.pumpWidget(
    MaterialApp(
      theme: OrTheme.dark,
      home: Scaffold(
        body: SettingsScreen(
          gateway: _QuietGateway(),
          project: null,
          initialSection: SettingsSection.values.firstWhere(
            (value) => value.name == section,
          ),
          onCopyDescriptor: () {},
          onOpenEditorPreview: () {},
          projectGateway: projectGateway,
          session: session,
        ),
      ),
    ),
  );
  await tester.pump(const Duration(milliseconds: 200));
  FlutterError.onError = previous;
  // The fake gateway makes the panels themselves complain; only the overflow
  // stripe is this lane's business, and `overflows` already holds those.
  tester.takeException();
}

/// Lets the screen's own five-second diagnostics timeout expire.
///
/// The screen reads diagnostics through a future, and a lane that ends while
/// that timer is pending fails on the pending timer rather than on layout. Called
/// AFTER the assertions: once it fires, the section draws its loaded state and
/// the placeholder this lane is about is gone.
Future<void> _drainDiagnosticsTimeout(WidgetTester tester) async {
  await tester.pump(const Duration(seconds: 6));
  tester.takeException();
}

/// Lets the General section's own background reads finish.
///
/// The cloud-voice panel asks the keychain once per provider with a ten-second
/// budget, and a lane that ends before it answers fails on the pending timer
/// rather than on the row it came for. Eleven seconds is that budget plus the
/// screen's own diagnostics timeout.
Future<void> _drainGeneralTimeout(WidgetTester tester) async {
  await tester.pump(const Duration(seconds: 11));
  tester.takeException();
}

/// Every overflow the last [_mount] produced, with the row that drew it.
final overflows = <String>[];

void main() {
  testWidgets('the resources placeholder fits a phone at 200 % text', (
    tester,
  ) async {
    await _mount(tester, 'resources');
    expect(overflows, isEmpty);
    expect(
      find.textContaining('Reading this installation', skipOffstage: false),
      findsOneWidget,
    );
    await _drainDiagnosticsTimeout(tester);
  });

  testWidgets('the diagnostics placeholder fits a phone at 200 % text', (
    tester,
  ) async {
    await _mount(tester, 'advanced');
    expect(overflows, isEmpty);
    expect(
      find.textContaining('Loading Rust core diagnostics', skipOffstage: false),
      findsOneWidget,
    );
    await _drainDiagnosticsTimeout(tester);
  });

  testWidgets('the General section carries no web row without a project', (
    tester,
  ) async {
    // A build that was handed a gateway but no session still has no project to
    // serve, and the row says so rather than offering a switch that would fail.
    await _mount(
      tester,
      'general',
      projectGateway: _StubProjectGateway(),
      session: const _StubSession(),
    );
    expect(overflows, isEmpty);
    expect(find.byKey(const ValueKey('settings-web-surface')), findsOneWidget);
    expect(find.text('Remote (web)'), findsOneWidget);
    await _drainGeneralTimeout(tester);
  });

  testWidgets('the web toggle works at Home before any project is open', (
    tester,
  ) async {
    final gateway = _StubProjectGateway();
    await _mount(tester, 'general', projectGateway: gateway);
    final toggle = find.byKey(const ValueKey('settings-web-surface-toggle'));
    expect(toggle, findsOneWidget);
    await tester.ensureVisible(toggle);
    await tester.tap(toggle);
    await tester.pumpAndSettle();
    expect(gateway.detachedStarts, [('127.0.0.1', 8737)]);
    await tester.ensureVisible(toggle);
    await tester.tap(toggle);
    await tester.pumpAndSettle();
    expect(gateway.detachedStops, 1);
    expect(overflows, isEmpty);
    await _drainGeneralTimeout(tester);
  });

  testWidgets('the web row is absent when the screen has no project gateway', (
    tester,
  ) async {
    await _mount(tester, 'general');
    expect(find.byKey(const ValueKey('settings-web-surface')), findsNothing);
    await _drainGeneralTimeout(tester);
  });

  testWidgets('turning the row on starts a surface on every interface', (
    tester,
  ) async {
    final gateway = _StubProjectGateway(
      startAnswer: const ProjectWebSurfaceState(
        running: true,
        host: 'auto',
        port: 8737,
        address: '192.168.1.20:8737',
        connections: 0,
      ),
    );
    await _mount(
      tester,
      'general',
      projectGateway: gateway,
      session: const _StubSession(),
    );
    final toggle = find.byKey(const ValueKey('settings-web-surface-toggle'));
    await tester.ensureVisible(toggle);
    await tester.tap(toggle);
    await tester.pumpAndSettle();
    // Loopback only by default: the host's relay (Turtle Shell) forwards the
    // VPN address to it, so the two never fight over 10.8.0.1:8737.
    expect(gateway.starts, [('127.0.0.1', 8737)]);
    expect(
      find.textContaining('http://192.168.1.20:8737/', skipOffstage: false),
      findsOneWidget,
    );
    expect(overflows, isEmpty);
    await _drainGeneralTimeout(tester);
  });

  testWidgets('a taken port is named as a taken port', (tester) async {
    // The stub throws the code the core raises when bind fails; the row turns it
    // into the sentence a person can act on instead of the code.
    await _mount(
      tester,
      'general',
      projectGateway: _StubProjectGateway(),
      session: const _StubSession(),
    );
    final toggle = find.byKey(const ValueKey('settings-web-surface-toggle'));
    await tester.ensureVisible(toggle);
    await tester.tap(toggle);
    await tester.pumpAndSettle();
    expect(
      find.textContaining(
        'Port 8737 is already in use on this machine.',
        skipOffstage: false,
      ),
      findsOneWidget,
    );
    await _drainGeneralTimeout(tester);
  });
}
