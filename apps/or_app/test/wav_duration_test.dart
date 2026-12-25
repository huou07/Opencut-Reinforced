import 'dart:typed_data';

import 'package:flutter_test/flutter_test.dart';

import 'package:or_app/production/cloud_voice_service.dart';
import 'package:or_app/production/voiceover_service.dart';
import 'package:or_app/support/wav_duration.dart';

/// One parser for two workflows, and the two sentences it gets wrapped in.
///
/// The local narrator and the cloud voice providers each used to carry their own
/// copy of this walk over the RIFF chunks — identical byte for byte except for the
/// exception type — so a fix to one left the other reading a wrong duration from
/// the same file. The parser now lives in `lib/support/wav_duration.dart` and
/// reports WHY it refused; each workflow turns that into the sentence its own
/// reader needs.
Uint8List _wav(
  Uint8List pcm, {
  int sampleRate = 44100,
  int channels = 1,
  int? declaredSize,
  List<int> extraBeforeData = const [],
}) {
  final fmt = ByteData(24)
    ..setUint8(0, 1) // PCM
    ..setUint16(2, channels, Endian.little)
    ..setUint32(4, sampleRate, Endian.little)
    ..setUint16(14, 16, Endian.little);
  final bytes = BytesBuilder();
  bytes.add('RIFF'.codeUnits);
  bytes.add(Uint8List(4));
  bytes.add('WAVE'.codeUnits);
  bytes.add('fmt '.codeUnits);
  bytes.add(Uint8List.fromList(const [16, 0, 0, 0]));
  bytes.add(fmt.buffer.asUint8List(0, 16));
  bytes.add(extraBeforeData);
  bytes.add('data'.codeUnits);
  final declared = declaredSize ?? pcm.length;
  bytes.add(
    Uint8List.fromList([
      declared & 0xFF,
      (declared >> 8) & 0xFF,
      (declared >> 16) & 0xFF,
      (declared >> 24) & 0xFF,
    ]),
  );
  bytes.add(pcm);
  final raw = bytes.toBytes();
  final riffSize = raw.length - 8;
  raw.setRange(4, 8, [
    riffSize & 0xFF,
    (riffSize >> 8) & 0xFF,
    (riffSize >> 16) & 0xFF,
    (riffSize >> 24) & 0xFF,
  ]);
  return Uint8List.fromList(raw);
}

void main() {
  test('a second of 44.1 kHz mono s16 is a second', () {
    final pcm = Uint8List(44100 * 2);
    expect(wavDurationMsOfPcm(_wav(pcm)), 1000);
  });

  test('stereo halves the frames, so the same bytes are half as long', () {
    final pcm = Uint8List(44100 * 4);
    expect(wavDurationMsOfPcm(_wav(pcm, channels: 2)), 1000);
  });

  test('a data chunk that declares more than it holds uses what is there', () {
    // A truncated download: the header claims one second, 0.1 s arrived.
    final pcm = Uint8List(4410 * 2);
    final wav = _wav(pcm, declaredSize: 44100 * 2);
    expect(
      wavDurationMsOfPcm(wav),
      100,
      reason:
          'the bytes that are there are the truth; reading the declared length '
          'places a clip longer than its file',
    );
  });

  test('a chunk between fmt and data is skipped, pad byte included', () {
    // An odd-sized chunk: `LIST` with three bytes of body and one pad byte.
    final extra = <int>[
      ...'LIST'.codeUnits,
      3, 0, 0, 0,
      1, 2, 3,
      0, // the pad
    ];
    final pcm = Uint8List(44100 * 2);
    expect(wavDurationMsOfPcm(_wav(pcm, extraBeforeData: extra)), 1000);
  });

  test('a file that is not RIFF/WAVE is refused as such', () {
    expect(
      () => wavDurationMsOfPcm(Uint8List.fromList([1, 2, 3, 4])),
      throwsA(
        isA<WavFormatException>().having(
          (error) => error.problem,
          'problem',
          WavFormatProblem.notRiffWave,
        ),
      ),
    );
  });

  test('a WAVE with no fmt chunk is refused as having no PCM format', () {
    final bytes = BytesBuilder();
    bytes.add('RIFF'.codeUnits);
    bytes.add(Uint8List.fromList(const [36, 0, 0, 0]));
    bytes.add('WAVE'.codeUnits);
    bytes.add('data'.codeUnits);
    // Long enough to be a plausible WAV (the parser refuses anything under 44
    // bytes as "not RIFF/WAVE" before it walks a chunk, which is its own rule).
    bytes.add(Uint8List.fromList(const [24, 0, 0, 0]));
    bytes.add(Uint8List(24));
    expect(
      () => wavDurationMsOfPcm(bytes.toBytes()),
      throwsA(
        isA<WavFormatException>().having(
          (error) => error.problem,
          'problem',
          WavFormatProblem.noPcmFormat,
        ),
      ),
    );
  });

  test('a float WAV is refused as not 16-bit PCM', () {
    final fmt = ByteData(16)
      ..setUint8(0, 3) // IEEE float
      ..setUint16(2, 1, Endian.little)
      ..setUint32(4, 44100, Endian.little)
      ..setUint16(14, 32, Endian.little);
    final bytes = BytesBuilder();
    bytes.add('RIFF'.codeUnits);
    bytes.add(Uint8List(4));
    bytes.add('WAVE'.codeUnits);
    bytes.add('fmt '.codeUnits);
    bytes.add(Uint8List.fromList(const [16, 0, 0, 0]));
    bytes.add(fmt.buffer.asUint8List());
    bytes.add('data'.codeUnits);
    bytes.add(Uint8List.fromList(const [8, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0]));
    expect(
      () => wavDurationMsOfPcm(bytes.toBytes()),
      throwsA(
        isA<WavFormatException>().having(
          (error) => error.problem,
          'problem',
          WavFormatProblem.not16BitPcm,
        ),
      ),
    );
  });

  test('each workflow names the refusal its own reader needs', () {
    final notWav = Uint8List.fromList([1, 2, 3, 4]);
    expect(
      () => wavDurationMsFromBytes(notWav),
      throwsA(
        isA<VoiceoverException>().having(
          (error) => error.message,
          'message',
          contains('say did not write a RIFF/WAVE file'),
        ),
      ),
    );
    expect(
      () => wavDurationMs(notWav),
      throwsA(
        isA<CloudVoiceException>()
            .having((error) => error.code, 'code', 'INVALID_AUDIO')
            .having(
              (error) => error.message,
              'message',
              contains('The provider did not return a WAV file'),
            ),
      ),
    );
  });

  test('both workflows agree on the same file', () {
    final wav = _wav(Uint8List(44100 * 2));
    expect(wavDurationMsFromBytes(wav), wavDurationMs(wav));
    expect(wavDurationMsFromBytes(wav), 1000);
  });
}
