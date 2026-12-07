import 'dart:io';

import 'package:flutter/material.dart';
import 'package:flutter/services.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:or_app/production/record_voice_dialog.dart';
import 'package:or_app/production/voice_recorder.dart';

class _FakeRecorder extends VoiceRecorder {
  _FakeRecorder({this.state = 'granted', this.requestedState = 'granted'});

  String state;
  final String requestedState;

  int permissionReads = 0;
  int requests = 0;
  bool started = false;
  bool stopped = false;
  int stops = 0;
  bool openedSettings = false;
  String? path;

  @override
  Future<String> permission() async {
    permissionReads += 1;
    return state;
  }

  @override
  Future<String> requestPermission() async {
    requests += 1;
    state = requestedState;
    return requestedState;
  }

  @override
  Future<bool> openSystemSettings() async {
    openedSettings = true;
    return true;
  }

  @override
  Future<void> start(File output) async {
    started = true;
    path = output.path;
  }

  @override
  Future<int> stop() async {
    stopped = true;
    stops += 1;
    return 1500;
  }
}

void main() {
  TestWidgetsFlutterBinding.ensureInitialized();

  test('the recorder bridge asks macOS before the first take', () async {
    final calls = <MethodCall>[];
    var granted = false;
    const channel = MethodChannel('or_narration');
    TestDefaultBinaryMessengerBinding.instance.defaultBinaryMessenger
        .setMockMethodCallHandler(channel, (call) async {
          calls.add(call);
          switch (call.method) {
            case 'recordPermission':
              return granted ? 'granted' : 'undetermined';
            case 'recordPermissionRequest':
              granted = true;
              return 'granted';
            case 'recordPermissionSettings':
              return true;
            case 'recordStart':
              return true;
            case 'recordStop':
              return {'duration_ms': 1234};
          }
          return null;
        });
    addTearDown(
      () => TestDefaultBinaryMessengerBinding.instance.defaultBinaryMessenger
          .setMockMethodCallHandler(channel, null),
    );

    const recorder = VoiceRecorder();
    expect(await recorder.permission(), 'undetermined');
    expect(await recorder.requestPermission(), 'granted');
    final directory = await Directory.systemTemp.createTemp('or-recorder-');
    addTearDown(() => directory.delete(recursive: true));
    final file = File('${directory.path}/take.wav');
    await recorder.start(file);
    expect(await recorder.stop(), 1234);
    expect(await recorder.openSystemSettings(), isTrue);

    expect(calls.map((call) => call.method).toList(), <String>[
      'recordPermission',
      'recordPermissionRequest',
      'recordPermission',
      'recordStart',
      'recordStop',
      'recordPermissionSettings',
    ]);
    expect((calls[3].arguments as Map)['path'], file.path);
    // No call carries a keychain account: the microphone path has no credential.
    expect(
      calls.every(
        (call) =>
            call.arguments is Map == false ||
            !(call.arguments as Map).containsKey('account'),
      ),
      isTrue,
    );
  });

  test('a native denial surfaces as a recorder error', () async {
    const channel = MethodChannel('or_narration');
    TestDefaultBinaryMessengerBinding.instance.defaultBinaryMessenger
        .setMockMethodCallHandler(channel, (call) async {
          switch (call.method) {
            case 'recordPermission':
              return 'granted';
            case 'recordStart':
              throw PlatformException(
                code: 'PERMISSION_DENIED',
                message: 'Microphone access is not granted.',
              );
          }
          return null;
        });
    addTearDown(
      () => TestDefaultBinaryMessengerBinding.instance.defaultBinaryMessenger
          .setMockMethodCallHandler(channel, null),
    );

    final directory = await Directory.systemTemp.createTemp('or-recorder-');
    addTearDown(() => directory.delete(recursive: true));
    await expectLater(
      const VoiceRecorder().start(File('${directory.path}/take.wav')),
      throwsA(
        isA<VoiceRecorderException>().having(
          (error) => error.code,
          'code',
          'PERMISSION_DENIED',
        ),
      ),
    );
  });

  testWidgets('the record dialog returns the take with its measured duration', (
    tester,
  ) async {
    final recorder = _FakeRecorder();
    VoiceRecording? result;
    await tester.pumpWidget(
      MaterialApp(
        home: Scaffold(
          body: Builder(
            builder: (context) => Center(
              child: ElevatedButton(
                onPressed: () async {
                  result = await showDialog<VoiceRecording>(
                    context: context,
                    builder: (context) => RecordVoiceDialog(
                      recorder: recorder,
                      temporaryDirectory: () async => Directory.systemTemp,
                      supportDirectory: () async => Directory.systemTemp,
                    ),
                  );
                },
                child: const Text('Open'),
              ),
            ),
          ),
        ),
      ),
    );
    await tester.tap(find.text('Open'));
    await tester.pump();
    await tester.pump(const Duration(milliseconds: 300));
    await tester.tap(find.byKey(const ValueKey('record-voice-toggle')));
    await tester.pump();
    expect(recorder.started, isTrue);
    expect(
      recorder.requests,
      0,
      reason: 'a granted recorder is not asked again',
    );
    await tester.tap(find.byKey(const ValueKey('record-voice-toggle')));
    await tester.pump();
    await tester.pump(const Duration(milliseconds: 100));
    expect(recorder.stopped, isTrue);
    await tester.tap(find.byKey(const ValueKey('record-voice-use')));
    await tester.pump();
    await tester.pump(const Duration(milliseconds: 100));
    expect(result, isNotNull);
    expect(result!.durationMs, 1500);
    expect(result!.path, recorder.path);
  });

  testWidgets('closing mid-take is refused, and a torn-down dialog stops it', (
    tester,
  ) async {
    // Nothing on screen should keep the microphone open: the dialog refuses to
    // close while a take runs, and even a forced teardown stops the recorder.
    final recorder = _FakeRecorder();
    Future<void> open() async {
      await tester.pumpWidget(
        MaterialApp(
          home: Scaffold(
            body: Builder(
              builder: (context) => Center(
                child: ElevatedButton(
                  onPressed: () => showDialog<VoiceRecording>(
                    context: context,
                    builder: (context) => RecordVoiceDialog(
                      recorder: recorder,
                      temporaryDirectory: () async => Directory.systemTemp,
                      supportDirectory: () async => Directory.systemTemp,
                    ),
                  ),
                  child: const Text('Open'),
                ),
              ),
            ),
          ),
        ),
      );
      await tester.tap(find.text('Open'));
      await tester.pump();
      await tester.pump(const Duration(milliseconds: 300));
    }

    await open();
    await tester.tap(find.byKey(const ValueKey('record-voice-toggle')));
    await tester.pump();
    expect(recorder.started, isTrue);

    await tester.tap(find.text('Cancel'));
    await tester.pump();
    await tester.pump(const Duration(milliseconds: 400));
    expect(
      find.byType(AlertDialog),
      findsOneWidget,
      reason: 'an in-flight take cannot be dismissed',
    );
    expect(
      find.text('Stop the take before closing.'),
      findsOneWidget,
      reason: 'the refusal explains itself',
    );

    await tester.tap(find.byKey(const ValueKey('record-voice-toggle')));
    await tester.pump();
    await tester.pump(const Duration(milliseconds: 100));
    expect(recorder.stops, 1);
    await tester.tap(find.text('Cancel'));
    await tester.pumpAndSettle();
    expect(find.byType(AlertDialog), findsNothing);

    // Reopen, start another take, then tear the tree down mid-take.
    await open();
    await tester.tap(find.byKey(const ValueKey('record-voice-toggle')));
    await tester.pump();
    expect(recorder.started, isTrue);
    await tester.pumpWidget(const SizedBox());
    await tester.pump();
    expect(
      recorder.stops,
      2,
      reason: 'disposing the dialog releases the microphone',
    );
  });

  testWidgets('the first take sends the macOS permission request', (
    tester,
  ) async {
    final recorder = _FakeRecorder(
      state: 'undetermined',
      requestedState: 'granted',
    );
    await tester.pumpWidget(
      MaterialApp(
        home: Scaffold(
          body: RecordVoiceDialog(
            recorder: recorder,
            temporaryDirectory: () async => Directory.systemTemp,
            supportDirectory: () async => Directory.systemTemp,
          ),
        ),
      ),
    );
    await tester.pump();
    await tester.pump(const Duration(milliseconds: 100));
    await tester.tap(find.byKey(const ValueKey('record-voice-toggle')));
    await tester.pump();
    await tester.pump(const Duration(milliseconds: 100));

    expect(recorder.requests, 1, reason: 'the system prompt must be requested');
    expect(recorder.started, isTrue);

    await tester.tap(find.byKey(const ValueKey('record-voice-toggle')));
    await tester.pump();
    await tester.pump(const Duration(milliseconds: 100));
  });

  testWidgets('a phone at 200 % text keeps the record button on the dialog', (
    tester,
  ) async {
    // The dialog's content was a bare `Column` in a `SizedBox`: at 320 wide with
    // a 200 % text setting the timer, the buttons, the permission line and the
    // notice came to 930 px more than the dialog had, so the control that starts
    // the take was drawn below the screen with nothing to scroll.
    tester.view.devicePixelRatio = 1;
    tester.view.physicalSize = const Size(320, 640);
    addTearDown(tester.view.reset);
    tester.platformDispatcher.textScaleFactorTestValue = 2;
    addTearDown(tester.platformDispatcher.clearTextScaleFactorTestValue);
    final recorder = _FakeRecorder();
    await tester.pumpWidget(
      MaterialApp(
        home: Scaffold(
          body: RecordVoiceDialog(
            recorder: recorder,
            temporaryDirectory: () async => Directory.systemTemp,
            supportDirectory: () async => Directory.systemTemp,
          ),
        ),
      ),
    );
    await tester.pump();
    await tester.pump(const Duration(milliseconds: 100));
    expect(tester.takeException(), isNull);
    expect(
      find.byKey(const ValueKey('record-voice-toggle'), skipOffstage: false),
      findsOneWidget,
    );
    // And it can still be pressed: a lane that only checks the widget exists
    // would pass with the button laid out under the dialog's own frame. It is
    // scrolled into view first, because the whole point is that the dialog's own
    // content now scrolls rather than clipping what does not fit.
    await tester.ensureVisible(
      find.byKey(const ValueKey('record-voice-toggle'), skipOffstage: false),
    );
    await tester.pump();
    await tester.tap(
      find.byKey(const ValueKey('record-voice-toggle'), skipOffstage: false),
    );
    await tester.pump();
    await tester.pump(const Duration(milliseconds: 100));
    expect(recorder.started, isTrue);
  });

  testWidgets('a denial offers the microphone settings pane', (tester) async {
    final recorder = _FakeRecorder(state: 'denied', requestedState: 'denied');
    await tester.pumpWidget(
      MaterialApp(
        home: Scaffold(
          body: RecordVoiceDialog(
            recorder: recorder,
            temporaryDirectory: () async => Directory.systemTemp,
            supportDirectory: () async => Directory.systemTemp,
          ),
        ),
      ),
    );
    await tester.pump();
    await tester.pump(const Duration(milliseconds: 100));
    expect(find.byKey(const ValueKey('record-voice-open-settings')), findsOne);

    await tester.tap(find.byKey(const ValueKey('record-voice-toggle')));
    await tester.pump();
    await tester.pump(const Duration(milliseconds: 100));
    expect(recorder.requests, 1);
    expect(recorder.started, isFalse);
    expect(find.byKey(const ValueKey('record-voice-error')), findsOne);

    await tester.tap(find.byKey(const ValueKey('record-voice-open-settings')));
    await tester.pump();
    expect(recorder.openedSettings, isTrue);
  });
}
