@TestOn('browser')
library;

import 'dart:async';
import 'dart:js_interop';
import 'dart:js_interop_unsafe';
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

void _installAudioProbe() {
  const script = r'''
(() => {
  if (window.__orAudioProbe) return;
  window.__orAudioProbe = true;
  window.__audioNextId = 0;
  window.__audioEvents = [];
  const origCreate = AudioContext.prototype.createBufferSource;
  AudioContext.prototype.createBufferSource = function() {
    const node = origCreate.call(this);
    const context = this;
    const id = ++window.__audioNextId;
    const origStart = node.start;
    node.start = function(when, offset, duration) {
      window.__audioEvents.push({
        op: 'start', id, when: Number(when), offset: Number(offset), duration: Number(duration),
        now: context.currentTime,
      });
      return origStart.apply(this, arguments);
    };
    const origStop = node.stop;
    node.stop = function(when) {
      window.__audioEvents.push({op: 'stop', id, now: context.currentTime});
      return origStop.apply(this, arguments);
    };
    return node;
  };
})();
''';
  globalContext.callMethod('eval'.toJS, script.toJS);
}

void _resetAudioProbe() {
  globalContext.callMethod(
    'eval'.toJS,
    'window.__audioNextId = 0; window.__audioEvents = [];'.toJS,
  );
}

List<Map<String, Object?>> _audioEvents() {
  final raw = globalContext.getProperty('__audioEvents'.toJS) as JSArray;
  final length = (raw.getProperty('length'.toJS) as JSNumber).toDartInt;
  final result = <Map<String, Object?>>[];
  for (var i = 0; i < length; i++) {
    final item = raw.getProperty(i.toJS) as JSObject;
    final map = <String, Object?>{};
    for (final key in ['op', 'id', 'when', 'offset', 'duration', 'now']) {
      final value = item.getProperty(key.toJS);
      if (value == null) continue;
      if (value.isA<JSNumber>()) {
        map[key] = (value as JSNumber).toDartDouble;
      } else {
        map[key] = value.toString();
      }
    }
    result.add(map);
  }
  return result;
}

/// Maximum number of scheduled source intervals overlapping at one time.
int _maximumSourceOverlap(List<Map<String, Object?>> events) {
  final stops = <int, double>{};
  for (final event in events) {
    if (event['op'] == 'stop') {
      stops[(event['id']! as num).toInt()] = (event['now']! as num).toDouble();
    }
  }
  final intervals = <(double, double)>[];
  for (final event in events) {
    if (event['op'] != 'start') continue;
    final id = (event['id']! as num).toInt();
    final start = (event['when']! as num).toDouble();
    final duration = (event['duration']! as num).toDouble();
    if (duration <= 0.001) continue;
    var end = start + duration;
    final stopAt = stops[id];
    if (stopAt != null && stopAt < start) continue;
    if (stopAt != null && stopAt < end) end = stopAt;
    if (end > start) intervals.add((start, end));
  }
  var maximum = 0;
  for (final (start, _) in intervals) {
    var active = 0;
    for (final (otherStart, otherEnd) in intervals) {
      if (otherStart <= start + 1e-4 && otherEnd > start + 1e-3) active++;
    }
    if (active > maximum) maximum = active;
  }
  return maximum;
}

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

  test(
    'hot quality switching keeps one contiguous audio source stream',
    () async {
      _installAudioProbe();
      _resetAudioProbe();
      await webAudioQuality().setQuality(RemoteAudioQuality.standard);
      final wav = _wavTone();
      final sink = createPreviewAudioSink();
      var stored = 0;
      sink.configure(
        PreviewAudioConfig(
          projectKey: 'p',
          revision: 1,
          loadWindow: (request) async {
            await Future<void>.delayed(const Duration(milliseconds: 10));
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
          storeDecodedBuffer: (_, _) => stored++,
        ),
      );
      sink.unlock();
      final sw = Stopwatch()..start();
      final timer = Timer.periodic(const Duration(milliseconds: 40), (_) {
        final pos = 53.8 + sw.elapsedMilliseconds / 1000.0;
        sink.sync(playing: true, positionSeconds: pos, contentEndSeconds: 132);
      });
      await Future<void>.delayed(const Duration(milliseconds: 260));
      await webAudioQuality().setQuality(RemoteAudioQuality.low);
      await Future<void>.delayed(const Duration(milliseconds: 300));
      await webAudioQuality().setQuality(RemoteAudioQuality.saver);
      await Future<void>.delayed(const Duration(milliseconds: 300));
      await webAudioQuality().setQuality(RemoteAudioQuality.standard);
      await Future<void>.delayed(const Duration(milliseconds: 300));
      await webAudioQuality().setQuality(RemoteAudioQuality.off);
      await Future<void>.delayed(const Duration(milliseconds: 250));
      timer.cancel();
      sink.dispose();
      final events = _audioEvents();
      final starts = events.where((e) => e['op'] == 'start').length;
      expect(stored, greaterThanOrEqualTo(4));
      expect(starts, greaterThanOrEqualTo(4));
      expect(
        _maximumSourceOverlap(events),
        lessThanOrEqualTo(1),
        reason: 'quality changes must stop old nodes before starting new ones',
      );
      final stops = events.where((e) => e['op'] == 'stop').length;
      expect(
        stops,
        greaterThanOrEqualTo(starts - 2),
        reason: 'off/pause must stop scheduled nodes instead of leaking them',
      );
      expect(sink.playbackSeconds, isNull);
    },
  );

  test('ten rapid seeks with delayed decodes drop stale generations', () async {
    _installAudioProbe();
    _resetAudioProbe();
    await webAudioQuality().setQuality(RemoteAudioQuality.standard);
    final wav = _wavTone();
    final sink = createPreviewAudioSink();
    var stored = 0;
    var call = 0;
    sink.configure(
      PreviewAudioConfig(
        projectKey: 'p',
        revision: 1,
        loadWindow: (request) async {
          final delay = 60 + (call++ % 4) * 20;
          await Future<void>.delayed(Duration(milliseconds: delay));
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
        storeDecodedBuffer: (_, _) => stored++,
      ),
    );
    sink.unlock();
    for (var i = 0; i < 10; i++) {
      sink.reset();
      sink.sync(playing: true, positionSeconds: i * 2.0, contentEndSeconds: 60);
      await Future<void>.delayed(const Duration(milliseconds: 8));
    }
    sink.sync(playing: true, positionSeconds: 18.0, contentEndSeconds: 60);
    await Future<void>.delayed(const Duration(milliseconds: 650));
    final events = _audioEvents();
    final starts = events.where((e) => e['op'] == 'start').toList();
    expect(stored, lessThanOrEqualTo(2));
    expect(starts, isNotEmpty);
    expect(starts.length, lessThanOrEqualTo(2));
    expect(_maximumSourceOverlap(events), lessThanOrEqualTo(1));
    sink.dispose();
  });

  test(
    'replaying the same bytes pointer does not decode a detached ArrayBuffer',
    () async {
      _installAudioProbe();
      _resetAudioProbe();
      await webAudioQuality().setQuality(RemoteAudioQuality.standard);
      final wav = _wavTone();
      final originalLength = wav.length;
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
      await Future<void>.delayed(const Duration(milliseconds: 200));
      sink.sync(playing: false, positionSeconds: 0.2, contentEndSeconds: 30);
      sink.sync(playing: true, positionSeconds: 0.2, contentEndSeconds: 30);
      await Future<void>.delayed(const Duration(milliseconds: 250));
      sink.sync(playing: false, positionSeconds: 0.2, contentEndSeconds: 30);
      sink.dispose();
      expect(stored, greaterThanOrEqualTo(2));
      expect(wav.length, originalLength);
    },
  );

  test(
    'buffering stops audio and emits no new sources during starvation',
    () async {
      _installAudioProbe();
      _resetAudioProbe();
      await webAudioQuality().setQuality(RemoteAudioQuality.standard);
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
      sink.sync(playing: true, positionSeconds: 0.2, contentEndSeconds: 30);
      await Future<void>.delayed(const Duration(milliseconds: 250));
      sink.setBuffering(true);
      final callsAtBuffer = calls.length;
      final startsAtBuffer = _audioEvents()
          .where((e) => e['op'] == 'start')
          .length;
      await Future<void>.delayed(const Duration(milliseconds: 500));
      expect(sink.playbackSeconds, isNull);
      expect(calls.length, callsAtBuffer, reason: 'no fetch while buffering');
      expect(
        _audioEvents().where((e) => e['op'] == 'start').length,
        startsAtBuffer,
        reason: 'no source may start while buffering',
      );
      sink.sync(playing: false, positionSeconds: 0.2, contentEndSeconds: 30);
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
