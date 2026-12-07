import 'package:flutter/material.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:or_app/production/local_tts_service.dart';
import 'package:or_app/production/narration_settings.dart';
import 'package:or_app/production/voiceover_dialog.dart';
import 'package:or_app/production/voiceover_service.dart';
import 'package:or_app/project/project_gateway.dart';
import 'package:or_app/support/host_platform.dart';

/// A narration source whose INSTALLED voice list fails the way a Linux host
/// without `espeak-ng` fails, and which records whether the local server was
/// ever asked.
class _NoSystemVoices extends VoiceoverService {
  _NoSystemVoices()
    : super(
        platform: const HostPlatform(
          isWindows: false,
          isMacOS: false,
          isLinux: true,
          environment: {'HOME': '/home/nobody'},
          executablePath: '/opt/or/or',
        ),
      );

  @override
  Future<List<VoiceOption>>
  listVoices() async => throw const VoiceoverException(
    'The system voice needs espeak-ng on Linux. Install it with your package '
    'manager, for example `sudo apt install espeak-ng`, or use a local voice '
    'server instead.',
  );
}

/// A loopback client that answers without a socket.
class _AnsweringServer extends LocalTtsService {
  _AnsweringServer()
    : super(httpClientFactory: () => throw StateError('no socket'));

  int probes = 0;

  @override
  Future<LocalTtsStatus> probe(String baseUrl) async {
    probes += 1;
    return const LocalTtsStatus(
      health: LocalTtsHealth(
        backend: 'fake',
        sampleRate: 24000,
        maxStreams: 1,
        active: 0,
        waiting: 0,
      ),
      voices: [LocalTtsVoice(id: 'fake-linh', name: 'Linh', description: '')],
    );
  }
}

class _Session implements ProjectSessionHandle {}

void main() {
  testWidgets(
    'a saved local server is used even when the installed voices cannot be read',
    (tester) async {
      // This is the state a person reaches by choosing the local server on a Linux
      // box without espeak-ng: the choice is written to the settings file, and the
      // next time the dialog opens the installed-voice list throws. The saved
      // choices used to be read INSIDE the same `try` as that list, so the throw
      // skipped them and the dialog fell back to `system` with an empty picker —
      // the local server the person had chosen was never even probed.
      final server = _AnsweringServer();
      final settings = NarrationSettingsStore(
        loader: () async => const NarrationSettings(
          provider: 'local',
          localBaseUrl: 'http://127.0.0.1:8000',
          localVoiceId: 'fake-linh',
        ),
        saver: (_) async {},
      );

      await tester.pumpWidget(
        MaterialApp(
          home: Scaffold(
            body: VoiceoverDialog(
              gateway: _UnusedGateway(),
              session: _Session(),
              project: ProjectReadModel(
                projectId: '00000000-0000-4000-8000-000000000001',
                projectInstanceId: '00000000-0000-4000-8000-000000000002',
                revision: BigInt.zero,
                name: 'Voice',
                dirty: false,
                descriptorPath: '/tmp/voice.project.json',
              ),
              voiceover: _NoSystemVoices(),
              settings: settings,
              localTts: server,
            ),
          ),
        ),
      );
      await tester.pumpAndSettle();

      expect(
        server.probes,
        1,
        reason:
            'the saved local server must be probed even though the '
            'installed voice list threw',
      );
      expect(
        find.textContaining('Connected'),
        findsOneWidget,
        reason:
            'the dialog says the local server answered, so Generate will '
            'narrate through it',
      );
    },
  );
  testWidgets('a phone at 200 % text keeps the local server controls', (
    tester,
  ) async {
    // The local-server branch put a TextField, "Choose clip…", "Record…", a
    // clone-name field and "Enrol voice" each in a `Row` beside their own words.
    // Measured 2026-12-07 at 320 wide with a 200 % text setting:
    // `A RenderFlex overflowed by 9.6 pixels on the right.`
    // (`voiceover_dialog.dart:1090`), `… by 378 pixels` (`:1220`) and
    // `… by 124 pixels` (`:1277`) — Connect, both clip buttons and "Enrol voice"
    // were drawn past the dialog's own edge.
    tester.view.devicePixelRatio = 1;
    tester.view.physicalSize = const Size(320, 640);
    addTearDown(tester.view.reset);
    tester.platformDispatcher.textScaleFactorTestValue = 2;
    addTearDown(tester.platformDispatcher.clearTextScaleFactorTestValue);
    await tester.pumpWidget(
      MaterialApp(
        home: Scaffold(
          body: VoiceoverDialog(
            gateway: _UnusedGateway(),
            session: _Session(),
            project: ProjectReadModel(
              projectId: '00000000-0000-4000-8000-000000000001',
              projectInstanceId: '00000000-0000-4000-8000-000000000002',
              revision: BigInt.zero,
              name: 'Voice',
              dirty: false,
              descriptorPath: '/tmp/voice.project.json',
            ),
            voiceover: _NoSystemVoices(),
            settings: NarrationSettingsStore(
              loader: () async => const NarrationSettings(
                provider: 'local',
                localBaseUrl: 'http://127.0.0.1:8000',
                localVoiceId: 'fake-linh',
              ),
              saver: (_) async {},
            ),
            localTts: _AnsweringServer(),
          ),
        ),
      ),
    );
    await tester.pump(const Duration(milliseconds: 200));
    expect(tester.takeException(), isNull);
    for (final key in const [
      'voiceover-local-url',
      'voiceover-local-connect',
      'voiceover-local-choose-clip',
      'voiceover-local-record-clip',
      'voiceover-local-clone-name',
      'voiceover-local-enroll',
    ]) {
      expect(
        find.byKey(ValueKey(key), skipOffstage: false),
        findsOneWidget,
        reason: '$key must survive a phone at 200 % text',
      );
    }
  });
}

/// The dialog reads no project state on open; this exists so the widget can be
/// mounted without a bridge.
class _UnusedGateway implements ProjectGateway {
  @override
  dynamic noSuchMethod(Invocation invocation) => super.noSuchMethod(invocation);
}
