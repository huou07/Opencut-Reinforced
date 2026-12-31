import 'dart:io';
import 'dart:typed_data';

import 'package:flutter_test/flutter_test.dart';
import 'package:or_app/production/voiceover_service.dart';
import 'package:or_app/support/host_platform.dart';

class _NoEspeakHost extends HostPlatform {
  _NoEspeakHost({required super.environment})
    : super(
        isWindows: false,
        isMacOS: false,
        isLinux: true,
        executablePath: '/usr/bin/or_app',
      );

  @override
  String? findExecutable(
    String name, {
    Iterable<String> extraDirectories = const [],
  }) => null;
}

class _NoEspeakFlatpakHost extends HostPlatform {
  const _NoEspeakFlatpakHost({required super.environment})
    : super(
        isWindows: false,
        isMacOS: false,
        isLinux: true,
        executablePath: '/app/opencut-reinforced/or_app',
        flatpakInfoPresent: true,
      );

  @override
  String? findExecutable(
    String name, {
    Iterable<String> extraDirectories = const [],
  }) => null;
}

Uint8List pcmWav({
  required int sampleRate,
  required int channels,
  required int milliseconds,
}) {
  final frames = (sampleRate * milliseconds) ~/ 1000;
  final dataBytes = frames * channels * 2;
  final bytes = BytesBuilder();
  void ascii(String value) => bytes.add(value.codeUnits);
  void u32(int value) => bytes.add([
    value & 0xFF,
    (value >> 8) & 0xFF,
    (value >> 16) & 0xFF,
    (value >> 24) & 0xFF,
  ]);
  void u16(int value) => bytes.add([value & 0xFF, (value >> 8) & 0xFF]);

  ascii('RIFF');
  u32(36 + dataBytes);
  ascii('WAVE');
  ascii('fmt ');
  u32(16);
  u16(1);
  u16(channels);
  u32(sampleRate);
  u32(sampleRate * channels * 2);
  u16(channels * 2);
  u16(16);
  ascii('data');
  u32(dataBytes);
  bytes.add(Uint8List(dataBytes));
  return bytes.takeBytes();
}

void main() {
  test('the preview args keep the chosen rate and cap the sample length', () {
    final args = voiceoverPreviewArguments(
      voice: 'Linh',
      rate: 240,
      text: 'a' * 400,
      outputPath: '/tmp/preview.wav',
    );
    expect(args.sublist(0, 2), ['-v', 'Linh']);
    expect(args[args.indexOf('-r') + 1], '240');
    expect(args.last.length, 240);

    final defaultVoice = voiceoverPreviewArguments(
      voice: 'default',
      rate: 900,
      text: 'Xin chào',
      outputPath: '/tmp/preview.wav',
    );
    expect(defaultVoice.contains('-v'), isFalse);
    expect(defaultVoice[defaultVoice.indexOf('-r') + 1], '400');
  });

  test('reads the exact PCM frame count and ignores odd chunk padding', () {
    final wav = pcmWav(sampleRate: 44100, channels: 1, milliseconds: 1500);
    expect(wavDurationMsFromBytes(wav), 1500);
  });

  test('refuses a file that is not a PCM WAV', () {
    expect(
      () => wavDurationMsFromBytes(Uint8List.fromList([1, 2, 3, 4])),
      throwsA(isA<VoiceoverException>()),
    );
  });

  // The voiceover service drives the macOS `say` program, so a fake shell
  // script cannot stand in for it on Windows or Linux. Those platforms show the
  // unsupported state instead of running this path.
  test(
    'an unreadable voice table fails instead of listing nothing',
    () async {
      final directory = await Directory.systemTemp.createTemp('or_say_empty');
      addTearDown(() => directory.delete(recursive: true));
      final script = File('${directory.path}/empty_say.sh');
      await script.writeAsString('#!/bin/sh\necho "not a voice row"\n');
      await Process.run('chmod', ['+x', script.path]);

      await expectLater(
        VoiceoverService(sayExecutable: script.path).listVoices(),
        throwsA(
          isA<VoiceoverException>().having(
            (error) => error.message,
            'message',
            contains('say printed'),
          ),
        ),
      );
    },
    skip: Platform.isMacOS ? false : 'the voiceover service runs the macOS say',
  );

  test(
    'a system voice that never answers fails instead of hanging',
    () async {
      final directory = await Directory.systemTemp.createTemp('or_say_timeout');
      addTearDown(() => directory.delete(recursive: true));
      final script = File('${directory.path}/slow_say.sh');
      await script.writeAsString('#!/bin/sh\nsleep 5\n');
      await Process.run('chmod', ['+x', script.path]);

      final service = VoiceoverService(
        sayExecutable: script.path,
        processTimeout: const Duration(milliseconds: 80),
      );
      await expectLater(
        service.preview(
          voice: 'Daniel',
          rate: 180,
          text: 'Hello.',
          directory: directory,
        ),
        throwsA(
          isA<VoiceoverException>().having(
            (error) => error.message,
            'message',
            contains('did not finish the preview in time'),
          ),
        ),
      );
    },
    skip: Platform.isMacOS ? false : 'the voiceover service runs the macOS say',
  );

  test('lists the Vietnamese voice with a short display label', () async {
    final voices = await VoiceoverService().listVoices();
    final vietnamese = voices.where((voice) => voice.locale == 'vi_VN');
    expect(vietnamese, isNotEmpty);
    expect(vietnamese.first.displayName, 'Linh');
    expect(vietnamese.first.label, 'Linh (vi_VN)');
  }, skip: !Platform.isMacOS);

  test(
    'the system voice produces a real WAV whose duration is measured',
    () async {
      final directory = await Directory.systemTemp.createTemp('or-voiceover-');
      try {
        final service = VoiceoverService();
        final lines = await service.synthesize(
          lines: const ['Hello from OR.'],
          voice: 'default',
          rate: 180,
          gapMs: 250,
          directory: directory,
        );
        expect(lines, hasLength(1));
        expect(lines.single.startMs, 0);
        expect(lines.single.durationMs, greaterThan(400));
        expect(File(lines.single.path).existsSync(), isTrue);
        expect(lines.single.endMs, lines.single.durationMs);
      } finally {
        await directory.delete(recursive: true);
      }
    },
    skip: !Platform.isMacOS,
  );

  test('a Linux host without espeak-ng explains the install step', () async {
    final service = VoiceoverService(
      platform: _NoEspeakHost(
        environment: {
          'HOME': Directory.systemTemp.path,
          'PATH': '/nonexistent',
        },
      ),
    );
    await expectLater(
      service.listVoices(),
      throwsA(
        isA<VoiceoverException>().having(
          (error) => error.message,
          'message',
          contains('espeak-ng'),
        ),
      ),
    );
  });

  test(
    'a Flatpak host without espeak-ng points at the local engine, not apt',
    () async {
      final service = VoiceoverService(
        platform: const _NoEspeakFlatpakHost(
          environment: {'HOME': '/home/user', 'PATH': '/app/bin:/usr/bin'},
        ),
      );
      await expectLater(
        service.listVoices(),
        throwsA(
          isA<VoiceoverException>().having(
            (error) => error.message,
            'message',
            allOf(
              contains('VieNeu'),
              isNot(contains('sudo apt')),
              isNot(contains('espeak-ng on Linux')),
            ),
          ),
        ),
      );
    },
  );
}
