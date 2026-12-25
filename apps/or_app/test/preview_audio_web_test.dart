@TestOn('browser')
library;

import 'dart:typed_data';

import 'package:flutter_test/flutter_test.dart';
import 'package:or_app/screens/preview_audio_sink.dart';
import 'package:or_app/support/web_audio_quality.dart';
import 'package:or_app/support/web_low_data.dart';
import 'package:or_app/support/web_cache_limit.dart';
import 'package:or_app/support/web_preview_cache.dart';
import 'package:web/web.dart' as web;

Uint8List _wavTone() {
  const sampleRate = 48000;
  const frames = 24000; // 0.5 s is enough to decode and schedule
  final dataBytes = frames * 2;
  final bytes = Uint8List(44 + dataBytes);
  final data = ByteData.sublistView(bytes);
  bytes.setRange(0, 4, 'RIFF'.codeUnits);
  data.setUint32(4, 36 + dataBytes, Endian.little);
  bytes.setRange(8, 12, 'WAVE'.codeUnits);
  bytes.setRange(12, 16, 'fmt '.codeUnits);
  data.setUint32(16, 16, Endian.little);
  data.setUint16(20, 1, Endian.little);
  data.setUint16(22, 1, Endian.little);
  data.setUint32(24, sampleRate, Endian.little);
  data.setUint32(28, sampleRate * 2, Endian.little);
  data.setUint16(32, 2, Endian.little);
  data.setUint16(34, 16, Endian.little);
  bytes.setRange(36, 40, 'data'.codeUnits);
  data.setUint32(40, dataBytes, Endian.little);
  return bytes;
}

PreviewAudioPayload _payload(
  PreviewAudioWindowRequest request,
  Uint8List bytes,
) => PreviewAudioPayload(
  key: previewAudioCacheKey(
    projectKey: request.projectKey,
    revision: request.revision,
    audioQuality: request.quality,
    format: request.format,
    startMs: request.startMs,
    durationMs: request.durationMs,
  ),
  bytes: bytes,
  format: request.format,
  mimeType: 'audio/webm',
  buffer: null,
  source: PreviewAudioCacheSource.network,
);

bool _audioContextAvailable() {
  try {
    final context = web.AudioContext();
    context.close();
    return true;
  } catch (_) {
    return false;
  }
}

void main() {
  tearDown(() async {
    await webAudioQuality().setQuality(RemoteAudioQuality.standard);
    await webCacheLimit().setLimitMb(null);
    await webLowDataMode().setEnabled(false);
  });

  test('off audio quality makes zero audio requests', () async {
    await webAudioQuality().setQuality(RemoteAudioQuality.off);
    final calls = <PreviewAudioWindowRequest>[];
    final sink = createPreviewAudioSink();
    sink.configure(
      PreviewAudioConfig(
        projectKey: 'p',
        revision: 1,
        loadWindow: (request) async {
          calls.add(request);
          return _payload(request, Uint8List.fromList([1, 2, 3, 4]));
        },
        storeDecodedBuffer: (_, _) {},
      ),
    );
    sink.unlock();
    sink.sync(playing: true, positionSeconds: 1, contentEndSeconds: 30);
    await Future<void>.delayed(const Duration(milliseconds: 250));
    expect(calls, isEmpty);
    expect(sink.playbackSeconds, isNull);
    sink.dispose();
  });

  test('decode failure falls back to the HTML element path', () async {
    await webAudioQuality().setQuality(RemoteAudioQuality.standard);
    final calls = <PreviewAudioWindowRequest>[];
    final sink = createPreviewAudioSink();
    sink.configure(
      PreviewAudioConfig(
        projectKey: 'p',
        revision: 1,
        loadWindow: (request) async {
          calls.add(request);
          // Invalid payload: decodeAudioData must reject and trigger fallback.
          return _payload(request, Uint8List.fromList([1, 2, 3, 4, 5]));
        },
        storeDecodedBuffer: (_, _) {},
      ),
    );
    sink.unlock();
    sink.sync(playing: true, positionSeconds: 0.2, contentEndSeconds: 30);
    await Future<void>.delayed(const Duration(milliseconds: 500));
    final expectedMinimum = _audioContextAvailable() ? 2 : 1;
    expect(
      calls.length,
      greaterThanOrEqualTo(expectedMinimum),
      reason: 'decode failure must re-enter through the HTML fallback',
    );
    sink.sync(playing: false, positionSeconds: 0.2, contentEndSeconds: 30);
    sink.dispose();
  });

  test('valid WAV window decodes and schedules through Web Audio', () async {
    await webAudioQuality().setQuality(RemoteAudioQuality.standard);
    final wav = _wavTone();
    var stored = 0;
    final sink = createPreviewAudioSink();
    sink.configure(
      PreviewAudioConfig(
        projectKey: 'p',
        revision: 1,
        loadWindow: (request) async => PreviewAudioPayload(
          key: previewAudioCacheKey(
            projectKey: request.projectKey,
            revision: request.revision,
            audioQuality: request.quality,
            format: 'wav',
            startMs: request.startMs,
            durationMs: request.durationMs,
          ),
          bytes: wav,
          format: 'wav',
          mimeType: 'audio/wav',
          buffer: null,
          source: PreviewAudioCacheSource.network,
        ),
        storeDecodedBuffer: (_, _) => stored++,
      ),
    );
    sink.unlock();
    sink.sync(playing: true, positionSeconds: 0.2, contentEndSeconds: 30);
    await Future<void>.delayed(const Duration(milliseconds: 400));
    expect(stored, greaterThanOrEqualTo(1));
    sink.sync(playing: false, positionSeconds: 0.2, contentEndSeconds: 30);
    sink.dispose();
  });

  test(
    'low-data playback prefetches exactly the next aligned window',
    () async {
      await webAudioQuality().setQuality(RemoteAudioQuality.saver);
      await webLowDataMode().setEnabled(true);
      final wav = _wavTone();
      final calls = <PreviewAudioWindowRequest>[];
      final sink = createPreviewAudioSink();
      sink.configure(
        PreviewAudioConfig(
          projectKey: 'p',
          revision: 1,
          loadWindow: (request) async {
            calls.add(request);
            return PreviewAudioPayload(
              key: previewAudioCacheKey(
                projectKey: request.projectKey,
                revision: request.revision,
                audioQuality: request.quality,
                format: 'wav',
                startMs: request.startMs,
                durationMs: request.durationMs,
              ),
              bytes: wav,
              format: 'wav',
              mimeType: 'audio/wav',
              buffer: null,
              source: PreviewAudioCacheSource.network,
            );
          },
          storeDecodedBuffer: (_, _) {},
        ),
      );
      sink.unlock();
      sink.sync(playing: true, positionSeconds: 0.0, contentEndSeconds: 60);
      await Future<void>.delayed(const Duration(milliseconds: 500));
      expect(calls.map((c) => c.startMs).toList(), [0, 12000]);
      expect(calls.every((c) => c.durationMs == 12000), isTrue);
      sink.sync(playing: false, positionSeconds: 0.0, contentEndSeconds: 60);
      sink.dispose();
    },
  );

  test('audio quality and cache limit persist in localStorage', () async {
    await webAudioQuality().setQuality(RemoteAudioQuality.saver);
    expect(webAudioQuality().quality, RemoteAudioQuality.saver);
    expect(web.window.localStorage.getItem('or.remoteAudioQuality'), 'saver');

    await webCacheLimit().setLimitMb(128);
    expect(webCacheLimit().limitMb, 128);
    expect(web.window.localStorage.getItem('or.remoteCacheLimitMb'), '128');
  });
}
