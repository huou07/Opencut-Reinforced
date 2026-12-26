import 'dart:async';
import 'dart:convert';
import 'dart:typed_data';
import 'dart:ui' as ui;

import 'package:flutter_test/flutter_test.dart';
import 'package:or_app/project/project_gateway.dart';
import 'package:or_app/project/remote_project_gateway.dart';
import 'package:or_app/support/web_media_cache_base.dart';
import 'package:or_app/support/web_preview_cache.dart';
import 'package:or_app/support/web_preview_quality.dart';
import 'package:or_app/support/web_preview_ring_buffer.dart';

class _FakeImageHandle implements PreviewImageHandle {
  _FakeImageHandle({this.width = 640, this.height = 360});

  @override
  final int width;
  @override
  final int height;
  int disposeCount = 0;
  int _refs = 1;
  bool _disposed = false;

  @override
  ui.Image? get uiImage => null;

  @override
  void retain() {
    if (_disposed) return;
    _refs++;
  }

  @override
  void release() {
    if (_disposed) return;
    _refs--;
    if (_refs > 0) return;
    _disposed = true;
    disposeCount++;
  }

  @override
  void dispose() => release();
}

class _MemoryMediaCache implements WebMediaCache {
  final Map<String, Uint8List> values = {};

  @override
  Future<Uint8List?> get(String key) async => values[key];

  @override
  Future<void> put(
    String key,
    Uint8List bytes, {
    String mimeType = 'image/png',
  }) async {
    values[key] = bytes;
  }

  @override
  Future<void> remove(String key) async {
    values.remove(key);
  }

  @override
  Future<void> removePrefix(String prefix) async {
    values.removeWhere((key, _) => key.startsWith(prefix));
  }

  @override
  Future<List<String>> keysWithPrefix(String prefix) async => [
    for (final key in values.keys)
      if (key.startsWith(prefix)) key,
  ];

  @override
  Future<int> totalBytes() async =>
      values.values.fold<int>(0, (sum, bytes) => sum + bytes.length);

  @override
  Future<void> clear() async => values.clear();
}

Map<String, Object?> _state({
  required double seconds,
  int sequence = 10,
  bool playing = false,
  int frameRate = 24,
}) => {
  'position': {'numerator': (seconds * 1000).round(), 'denominator': 1000},
  'playing': playing,
  'width': 1280,
  'height': 720,
  'generation': 1,
  'frame_sequence': sequence,
  'carries_sound': true,
  'content_end': {'numerator': 30, 'denominator': 1},
  'frame_rate': {'numerator': frameRate, 'denominator': 1},
};

class _FrameHost implements RemoteProjectTransport {
  _FrameHost({
    this.playing = false,
    this.positionSeconds = 0,
    this.frameRate = 24,
  });

  final bool playing;
  final double positionSeconds;
  final int frameRate;
  int seekFramePosts = 0;
  int tickFramePosts = 0;
  int stateGets = 0;
  int frameGets = 0;
  int tickJsonPosts = 0;

  @override
  Future<Map<String, Object?>> get(String path) async {
    if (path == '/api/preview/state') {
      stateGets++;
      return _state(
        seconds: positionSeconds,
        sequence: 10,
        playing: playing,
        frameRate: frameRate,
      );
    }
    if (path.startsWith('/api/preview/frame')) {
      frameGets++;
      return const {};
    }
    return {
      'project_id': 'project-1',
      'project_instance_id': 'instance-1',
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
    if (path == '/api/preview/tick') tickJsonPosts++;
    return _state(
      seconds: positionSeconds,
      sequence: 11,
      playing: playing,
      frameRate: frameRate,
    );
  }

  @override
  Stream<Map<String, Object?>> events() => const Stream.empty();
}

class _MetaFrameHost extends _FrameHost
    implements
        RemoteBinaryTransport,
        RemoteBinaryMetaTransport,
        RemoteBinaryPostMetaTransport,
        RemoteBinaryPostJsonMetaTransport {
  _MetaFrameHost({super.playing, super.positionSeconds, super.frameRate});

  final Uint8List frameBytes = Uint8List.fromList([1, 2, 3, 4, 5, 6, 7, 8]);

  RemoteBinaryReply _reply({
    required bool playing,
    required double seconds,
    int sequence = 11,
  }) {
    return RemoteBinaryReply(
      bytes: frameBytes,
      headers: {
        'content-type': 'image/jpeg',
        'x-or-preview-width': '640',
        'x-or-preview-height': '360',
        'x-or-preview-sequence': '$sequence',
        'x-or-preview-cached': '0',
        'x-or-preview-state-playing': playing ? '1' : '0',
        'x-or-preview-position-numerator': '${(seconds * 1000).round()}',
        'x-or-preview-position-denominator': '1000',
        'x-or-preview-generation': '1',
        'x-or-preview-carries-sound': '1',
        'x-or-preview-content-end-numerator': '30',
        'x-or-preview-content-end-denominator': '1',
        'x-or-preview-frame-rate-numerator': '$frameRate',
        'x-or-preview-frame-rate-denominator': '1',
        'x-or-server-ms': '8.0',
      },
    );
  }

  @override
  Future<RemoteBinaryReply> postBytesJsonWithMeta(
    String path,
    Map<String, Object?> body,
  ) async {
    // The browser transport JSON-encodes this map; a leaked BigInt throws here
    // exactly as `dart:convert` does in the release Web build.
    jsonEncode(body);
    seekFramePosts++;
    final position = body['position'] as Map<String, Object?>?;
    final rawNumerator = position?['numerator'];
    final rawDenominator = position?['denominator'];
    final numerator = rawNumerator is BigInt
        ? rawNumerator.toDouble()
        : (rawNumerator as num?)?.toDouble() ?? 0;
    final denominator = rawDenominator is BigInt
        ? rawDenominator.toDouble()
        : (rawDenominator as num?)?.toDouble() ?? 1;
    return _reply(playing: false, seconds: numerator / denominator);
  }

  @override
  Future<RemoteBinaryReply> postBytesWithMeta(String path) async {
    tickFramePosts++;
    return _reply(playing: true, seconds: 1 / 24, sequence: 12);
  }

  @override
  Future<RemoteBinaryReply> getBytesWithMeta(String path) async {
    frameGets++;
    return _reply(playing: false, seconds: positionSeconds);
  }

  @override
  Future<Uint8List> getBytes(String path) async {
    frameGets++;
    return frameBytes;
  }
}

class _AudioHost extends _FrameHost
    implements RemoteBinaryMetaTransport, RemoteBinaryTransport {
  _AudioHost({super.playing, super.positionSeconds});

  final List<String> audioPaths = [];
  final Uint8List frameBytes = Uint8List.fromList([1, 2, 3, 4, 5, 6, 7, 8]);

  @override
  Future<RemoteBinaryReply> getBytesWithMeta(String path) async {
    if (path.startsWith('/api/preview/audio')) {
      audioPaths.add(path);
      final isOpus = path.contains('format=opus');
      final count = path.contains('audio_quality=low')
          ? 24
          : path.contains('audio_quality=saver')
          ? 48
          : 112;
      return RemoteBinaryReply(
        bytes: Uint8List.fromList(List<int>.filled(count, 7)),
        headers: {
          'content-type': isOpus ? 'audio/webm' : 'audio/wav',
          if (isOpus) 'x-or-audio-format': 'opus',
        },
      );
    }
    return RemoteBinaryReply(
      bytes: frameBytes,
      headers: const {'content-type': 'image/jpeg'},
    );
  }

  @override
  Future<Uint8List> getBytes(String path) async =>
      (await getBytesWithMeta(path)).bytes;
}

class _SeekRaceHost extends _FrameHost
    implements RemoteBinaryPostMetaTransport, RemoteBinaryTransport {
  _SeekRaceHost() : super(playing: true, positionSeconds: 0) {
    _stateMap = _state(
      seconds: 0,
      sequence: 10,
      playing: true,
      frameRate: 30,
    ).map((key, value) => MapEntry(key, value));
    _stateMap['generation'] = 1;
  }

  late Map<String, Object?> _stateMap;
  final List<Completer<RemoteBinaryReply>> ticks = [];

  @override
  Future<Map<String, Object?>> get(String path) async {
    if (path == '/api/preview/state') {
      return Map<String, Object?>.from(_stateMap);
    }
    return super.get(path);
  }

  @override
  Future<Map<String, Object?>> post(
    String path,
    Map<String, Object?> body,
  ) async {
    if (path == '/api/preview/transport') {
      final action = body['action'];
      if (action == 'seek') {
        final position = body['position'] as Map<String, Object?>;
        double number(Object? value) =>
            value is BigInt ? value.toDouble() : (value as num).toDouble();
        final numerator = number(position['numerator']);
        final denominator = number(position['denominator']);
        _stateMap = _state(
          seconds: numerator / denominator,
          sequence: 30,
          playing: false,
          frameRate: 30,
        ).map((key, value) => MapEntry(key, value));
        _stateMap['generation'] = 2;
        return Map<String, Object?>.from(_stateMap);
      }
    }
    return Map<String, Object?>.from(_stateMap);
  }

  @override
  Future<Uint8List> getBytes(String path) async => Uint8List.fromList([1]);

  @override
  Future<RemoteBinaryReply> postBytesWithMeta(String path) {
    final completer = Completer<RemoteBinaryReply>();
    ticks.add(completer);
    return completer.future;
  }

  RemoteBinaryReply staleReply({int sequence = 11}) => RemoteBinaryReply(
    bytes: Uint8List.fromList([9, 9, 9]),
    headers: {
      'content-type': 'image/jpeg',
      'x-or-preview-width': '640',
      'x-or-preview-height': '360',
      'x-or-preview-sequence': '$sequence',
      'x-or-preview-cached': '0',
      'x-or-preview-state-playing': '1',
      'x-or-preview-position-numerator': '42',
      'x-or-preview-position-denominator': '1000',
      'x-or-preview-generation': '1',
      'x-or-preview-carries-sound': '1',
      'x-or-preview-content-end-numerator': '30',
      'x-or-preview-content-end-denominator': '1',
      'x-or-preview-frame-rate-numerator': '30',
      'x-or-preview-frame-rate-denominator': '1',
      'x-or-server-ms': '5.0',
    },
  );
}

class _AdaptiveHost extends _FrameHost
    implements RemoteBinaryPostMetaTransport, RemoteBinaryTransport {
  _AdaptiveHost() : super(playing: true, positionSeconds: 0);

  final List<Completer<RemoteBinaryReply>> requests = [];

  @override
  Future<Uint8List> getBytes(String path) async => Uint8List.fromList([99]);

  @override
  Future<RemoteBinaryReply> postBytesWithMeta(String path) {
    final completer = Completer<RemoteBinaryReply>();
    requests.add(completer);
    return completer.future;
  }

  RemoteBinaryReply reply({
    required int sequence,
    required double seconds,
    required int byteValue,
  }) {
    return RemoteBinaryReply(
      bytes: Uint8List.fromList([byteValue, byteValue, byteValue]),
      headers: {
        'content-type': 'image/jpeg',
        'x-or-preview-width': '640',
        'x-or-preview-height': '360',
        'x-or-preview-sequence': '$sequence',
        'x-or-preview-cached': '0',
        'x-or-preview-state-playing': '1',
        'x-or-preview-position-numerator': '${(seconds * 1000).round()}',
        'x-or-preview-position-denominator': '1000',
        'x-or-preview-generation': '1',
        'x-or-preview-carries-sound': '1',
        'x-or-preview-content-end-numerator': '30',
        'x-or-preview-content-end-denominator': '1',
        'x-or-preview-frame-rate-numerator': '24',
        'x-or-preview-frame-rate-denominator': '1',
        'x-or-server-ms': '5.0',
      },
    );
  }
}

Future<void> _settle() => Future<void>.delayed(Duration.zero);

void main() {
  setUp(() async {
    await webPreviewQuality().setPreset(RemotePreviewPreset.p360);
    await webPreviewQuality().setFpsOverride(null);
  });

  tearDown(() async {
    await webPreviewQuality().setPreset(RemotePreviewPreset.p720);
    await webPreviewQuality().setFpsOverride(null);
  });

  test('snapped cache key treats millisecond jitter as the same frame', () {
    final a = previewFrameIndexForSeconds(0.504, 24);
    final b = previewFrameIndexForSeconds(0.507, 24);
    final c = previewFrameIndexForSeconds(0.55, 24);
    expect(a, b);
    expect(c, greaterThan(a));
    expect(
      previewFrameCacheKey(
        projectKey: 'p',
        revision: 3,
        preset: '360p',
        frameIndex: a,
      ),
      'frame:v2:p:3:360p:$a',
    );
  });

  test(
    'a scrub within the same frame costs zero extra HTTP frame requests',
    () async {
      final host = _MetaFrameHost(playing: false);
      final persistent = _MemoryMediaCache();
      final cache = WebPreviewCache(
        persistent: persistent,
        lowData: () => false,
        decode: (bytes) async => _FakeImageHandle(),
      );
      final gateway = RemoteProjectGateway(
        transport: host,
        previewCache: cache,
      );
      final session = await gateway.openProject('');
      final first = await gateway.previewSeekFrame(
        session,
        ProjectRationalTime(BigInt.from(500), 1000),
      );
      expect(first, isNotNull);
      expect(host.seekFramePosts, 1);

      // Same frame index (12) with a few milliseconds of jitter.
      final second = await gateway.previewSeekFrame(
        session,
        ProjectRationalTime(BigInt.from(504), 1000),
      );
      expect(second, isNotNull);
      expect(second!.bytes, first!.bytes);
      expect(host.seekFramePosts, 1, reason: 'snapped frame cache hit');
      expect(gateway.previewStats?.cacheHits, greaterThan(0));
      expect(gateway.previewStats?.kbps, 0);

      // Tier 3 survives clearing both RAM tiers and still hits with zero HTTP.
      cache.clearImages();
      cache.clearBytes();
      final third = await gateway.previewSeekFrame(
        session,
        ProjectRationalTime(BigInt.from(501), 1000),
      );
      expect(third!.bytes, first.bytes);
      expect(host.seekFramePosts, 1, reason: 'IndexedDB hit must not fetch');
      expect(cache.persistentCacheHits, greaterThan(0));
    },
  );

  test('play checks the three-tier cache before sending tick-frame', () async {
    final host = _MetaFrameHost(playing: true, positionSeconds: 0);
    final persistent = _MemoryMediaCache();
    final cache = WebPreviewCache(
      persistent: persistent,
      lowData: () => false,
      decode: (bytes) async => _FakeImageHandle(),
    );
    final gateway = RemoteProjectGateway(transport: host, previewCache: cache);
    final session = await gateway.openProject('');
    var now = DateTime(2026, 1, 1, 12);
    gateway.now = () => now;
    // Seed the playing state through the cheap state read path.
    final state = await gateway.previewTick(session);
    expect(state.playing, isTrue);
    expect(host.tickFramePosts, 0);

    // Cache the next frame (index 1 at 24 fps) locally.
    final key = previewFrameCacheKey(
      projectKey: 'instance-1',
      revision: 1,
      preset: '360p',
      frameIndex: 1,
    );
    await cache.store(
      key,
      Uint8List.fromList(List<int>.filled(256, 7)),
      width: 640,
      height: 360,
    );
    await _settle();

    now = now.add(const Duration(milliseconds: 50));
    final ticked = await gateway.previewTick(session);
    expect(
      host.tickFramePosts,
      0,
      reason: 'cached play frame must not hit HTTP',
    );
    expect(ticked.frameSequence, BigInt.from(11));
    expect(ticked.position.numerator, BigInt.one);
    expect(ticked.position.denominator, 24);
    expect(gateway.previewStats?.cacheHits, greaterThan(0));
    expect(gateway.previewStats?.kbps, 0);

    final bytes = await gateway.previewFramePng(
      session,
      ticked.position,
      cache: false,
    );
    expect(bytes.length, 256);
    expect(host.frameGets, 0);
  });

  test(
    'LRU tiers stay bounded and dispose every evicted decoded image',
    () async {
      final handles = <_FakeImageHandle>[];
      final cache = WebPreviewCache(
        persistent: _MemoryMediaCache(),
        lowData: () => false,
        decode: (bytes) async {
          final handle = _FakeImageHandle(width: 4, height: 4);
          handles.add(handle);
          return handle;
        },
        imageMaxFrames: 2,
        imageMaxBytes: 1 << 20,
        maxBytes: 12,
        lowDataMaxBytes: 8,
      );
      for (var i = 0; i < 4; i++) {
        await cache.store(
          'frame:v2:p:1:360p:$i',
          Uint8List.fromList(List<int>.filled(8, i)),
          width: 640,
          height: 360,
        );
        await _settle();
      }
      await _settle();
      expect(cache.imageEntries, 2);
      expect(cache.ramBytes, lessThanOrEqualTo(12));
      expect(
        handles.where((h) => h.disposeCount > 0).length,
        greaterThanOrEqualTo(2),
      );

      cache.clearImages();
      expect(cache.imageEntries, 0);
      expect(handles.every((h) => h.disposeCount > 0), isTrue);
    },
  );

  test(
    'invalidating a project disposes images and removes its persistent keys',
    () async {
      final handle = _FakeImageHandle();
      final persistent = _MemoryMediaCache();
      final cache = WebPreviewCache(
        persistent: persistent,
        lowData: () => false,
        decode: (bytes) async => handle,
      );
      final key = previewFrameCacheKey(
        projectKey: 'instance-1',
        revision: 1,
        preset: '360p',
        frameIndex: 0,
      );
      await cache.store(key, Uint8List.fromList([1, 2, 3]));
      await _settle();
      expect(persistent.values.containsKey(key), isTrue);
      cache.invalidateProject('instance-1');
      await _settle();
      expect(handle.disposeCount, 1);
      expect(cache.imageEntries, 0);
      expect(cache.byteEntries, 0);
      expect(persistent.values.containsKey(key), isFalse);
    },
  );

  test('cached replay takes sparse 30 fps saves from a 24 fps client without misses', () async {
    final host = _MetaFrameHost(
      playing: true,
      positionSeconds: 0,
      frameRate: 30,
    );
    final persistent = _MemoryMediaCache();
    final cache = WebPreviewCache(
      persistent: persistent,
      lowData: () => false,
      decode: (bytes) async => _FakeImageHandle(),
    );
    final gateway = RemoteProjectGateway(transport: host, previewCache: cache);
    final session = await gateway.openProject('');
    var now = DateTime(2026, 1, 1, 12);
    gateway.now = () => now;
    // Seed the playing state through the cheap state read path.
    await gateway.previewTick(session);
    expect(host.tickFramePosts, 0);

    const saved = [1, 2, 4, 5, 6, 8, 9, 11, 13, 15, 17, 19, 21, 23, 25, 27, 29];
    final prefix = previewFrameKeyPrefix(
      projectKey: 'instance-1',
      revision: 1,
      preset: '360p',
    );
    for (final index in saved) {
      await cache.store(
        '$prefix$index',
        Uint8List.fromList(List<int>.filled(16, index)),
        width: 640,
        height: 360,
      );
    }
    await _settle();

    final playedSeconds = <double>[];
    for (var i = 0; i < 12; i++) {
      now = now.add(const Duration(milliseconds: 50));
      final state = await gateway.previewTick(session);
      playedSeconds.add(state.position.secondsForDisplay);
    }
    for (var i = 1; i < playedSeconds.length; i++) {
      expect(
        playedSeconds[i],
        greaterThanOrEqualTo(playedSeconds[i - 1]),
        reason: 'cached replay timeline must never move backwards',
      );
    }
    final distinct = playedSeconds.toSet();
    expect(distinct.length, greaterThanOrEqualTo(8));
    for (final seconds in distinct) {
      expect(
        saved.any((index) => (seconds - index / 30).abs() < 1e-6),
        isTrue,
        reason: 'the playhead names the cached frame that is actually shown',
      );
    }
    expect(
      host.tickFramePosts,
      0,
      reason: 'every sparse cached frame replays without HTTP',
    );
    expect(gateway.previewStats?.cacheHits, greaterThanOrEqualTo(8));
    expect(gateway.previewStats?.cacheMisses, 0);

    // Tier 3 lookup also finds the next sparse key after RAM is cleared.
    cache.clearImages();
    cache.clearBytes();
    final next = await cache.getNext(prefix, 10, maxAdvance: 4);
    expect(next, isNotNull);
    expect(next!.key, '${prefix}11');
    expect(next.source, PreviewCacheSource.indexedDb);
  });

  test('ring buffer orders frames, drops late ones and honours capacity', () {
    final dropped = <String>[];
    final ring = PreviewRingBuffer(capacity: 3);
    ring.add(
      PreviewPlaybackFrame(key: 'b', bytes: Uint8List(0), timestampSeconds: 2),
    );
    ring.add(
      PreviewPlaybackFrame(key: 'a', bytes: Uint8List(0), timestampSeconds: 1),
    );
    expect(
      ring.add(
        PreviewPlaybackFrame(
          key: 'c',
          bytes: Uint8List(0),
          timestampSeconds: 3,
        ),
      ),
      isNull,
    );
    expect(ring.frames.map((f) => f.key).toList(), ['a', 'b', 'c']);
    expect(
      ring
          .add(
            PreviewPlaybackFrame(
              key: 'd',
              bytes: Uint8List(0),
              timestampSeconds: 4,
            ),
          )
          ?.key,
      'a',
    );
    final first = ring.takeDue(2.0, onDrop: (f) => dropped.add(f.key));
    expect(first?.key, 'b');
    expect(ring.takeDue(10.0, onDrop: (f) => dropped.add(f.key)), isNull);
    expect(dropped, containsAll(['c', 'd']));
  });

  test('scrub mailbox drops an old response once a newer scrub starts', () {
    final mailbox = PreviewMailbox();
    final old = mailbox.begin();
    final fresh = mailbox.begin();
    expect(mailbox.isLatest(old), isFalse);
    expect(mailbox.isLatest(fresh), isTrue);
    mailbox.reset();
    expect(mailbox.isLatest(fresh), isFalse);
  });
  test('two ticks may overlap only when server_ms is under the frame budget', () async {
    final host = _AdaptiveHost();
    final gateway = RemoteProjectGateway(transport: host);
    var now = DateTime(2026, 1, 1, 12);
    gateway.now = () => now;
    final session = await gateway.openProject('');
    // Seed the playing state without a video request.
    await gateway.previewTick(session);
    now = now.add(const Duration(milliseconds: 50));

    final first = gateway.previewTick(session);
    await _settle();
    expect(host.requests.length, 1);
    host.requests[0].complete(
      host.reply(sequence: 11, seconds: 1 / 24, byteValue: 1),
    );
    await first;

    now = now.add(const Duration(milliseconds: 50));
    final second = gateway.previewTick(session);
    await _settle();
    expect(host.requests.length, 2);
    now = now.add(const Duration(milliseconds: 50));
    final third = gateway.previewTick(session);
    await _settle();
    expect(host.requests.length, 3, reason: 'low server_ms opens 2 in flight');

    // The newer response arrives first; the older one must not rewind state or
    // replace the stream bytes.
    host.requests[2].complete(
      host.reply(sequence: 13, seconds: 3 / 24, byteValue: 3),
    );
    final newest = await third;
    host.requests[1].complete(
      host.reply(sequence: 12, seconds: 2 / 24, byteValue: 2),
    );
    final late = await second;
    expect(newest.frameSequence, BigInt.from(13));
    expect(late.frameSequence, BigInt.from(13));
    final bytes = await gateway.previewFramePng(
      session,
      newest.position,
      cache: false,
    );
    expect(bytes.first, 3);
  });

  test('audio windows hit RAM then IndexedDB with zero HTTP and separate quality keys', () async {
    final host = _AudioHost(playing: true, positionSeconds: 0);
    final persistent = _MemoryMediaCache();
    final cache = WebPreviewCache(
      persistent: persistent,
      lowData: () => false,
      decode: (bytes) async => _FakeImageHandle(),
    );
    final gateway = RemoteProjectGateway(transport: host, previewCache: cache);
    await gateway.openProject('');
    const low = PreviewAudioWindowRequest(
      projectKey: 'instance-1',
      revision: 1,
      quality: 'low',
      format: 'opus',
      startMs: 0,
      durationMs: 12000,
    );
    final first = await gateway.previewAudioWindow(low);
    await _settle();
    expect(host.audioPaths, hasLength(1));
    expect(first.source, PreviewAudioCacheSource.network);
    expect(first.format, 'opus');

    final second = await gateway.previewAudioWindow(low);
    expect(host.audioPaths, hasLength(1), reason: 'RAM hit costs 0 HTTP');
    expect(second.source, PreviewAudioCacheSource.ramBytes);
    expect(second.bytes, first.bytes);

    cache.clearAudioBytes();
    cache.clearAudioBuffers();
    final third = await gateway.previewAudioWindow(low);
    expect(
      host.audioPaths,
      hasLength(1),
      reason: 'IndexedDB hit costs 0 HTTP after RAM clear',
    );
    expect(third.source, PreviewAudioCacheSource.indexedDb);
    expect(third.bytes, first.bytes);

    const saver = PreviewAudioWindowRequest(
      projectKey: 'instance-1',
      revision: 1,
      quality: 'saver',
      format: 'opus',
      startMs: 0,
      durationMs: 12000,
    );
    final different = await gateway.previewAudioWindow(saver);
    expect(
      host.audioPaths,
      hasLength(2),
      reason: 'another audioQuality must not hit the low cache row',
    );
    expect(different.bytes.length, isNot(first.bytes.length));
    expect(
      previewAudioCacheKey(
        projectKey: 'instance-1',
        revision: 1,
        audioQuality: 'low',
        format: 'opus',
        startMs: 0,
        durationMs: 12000,
      ),
      'audio:instance-1:1:low:opus:0:12000',
    );
  });

  test(
    'clear remote cache disposes decoded images and empties RAM and IndexedDB',
    () async {
      final handle = _FakeImageHandle();
      final persistent = _MemoryMediaCache();
      final cache = WebPreviewCache(
        persistent: persistent,
        lowData: () => false,
        decode: (bytes) async => handle,
      );
      final host = _AudioHost(playing: false, positionSeconds: 0);
      final gateway = RemoteProjectGateway(
        transport: host,
        previewCache: cache,
      );
      final session = await gateway.openProject('');
      await cache.store(
        'frame:v2:instance-1:1:360p:0',
        Uint8List.fromList([1, 2, 3]),
        width: 640,
        height: 360,
      );
      await _settle();
      await gateway.previewAudioWindow(
        const PreviewAudioWindowRequest(
          projectKey: 'instance-1',
          revision: 1,
          quality: 'saver',
          format: 'opus',
          startMs: 0,
          durationMs: 12000,
        ),
      );
      await _settle();
      final before = await gateway.remoteCacheUsage();
      expect(before.ramBytes, greaterThan(0));
      expect(before.persistentBytes, greaterThan(0));
      expect(handle.disposeCount, 0);

      await gateway.clearRemoteCache();
      await _settle();
      expect(handle.disposeCount, 1);
      expect(persistent.values, isEmpty);
      final after = await gateway.remoteCacheUsage();
      expect(after.ramBytes, 0);
      expect(after.persistentBytes, 0);
      expect(after.totalBytes, 0);
      expect(cache.audioBufferEntries, 0);
      expect(cache.imageEntries, 0);
      expect(session, isNotNull);
    },
  );

  test(
    'decoded audio buffer LRU is bounded and served ahead of bytes',
    () async {
      final persistent = _MemoryMediaCache();
      final cache = WebPreviewCache(
        persistent: persistent,
        lowData: () => false,
        audioBufferMaxEntries: 2,
      );
      for (var i = 0; i < 4; i++) {
        final key = previewAudioCacheKey(
          projectKey: 'p',
          revision: 1,
          audioQuality: 'low',
          format: 'opus',
          startMs: i * 12000,
          durationMs: 12000,
        );
        await cache.storeAudio(
          key,
          Uint8List.fromList([i, i, i]),
          format: 'opus',
          decodedBuffer: 'buffer-$i',
        );
        cache.putAudioBuffer(key, 'buffer-$i');
      }
      expect(cache.audioBufferEntries, 2);
      final newest = previewAudioCacheKey(
        projectKey: 'p',
        revision: 1,
        audioQuality: 'low',
        format: 'opus',
        startMs: 36000,
        durationMs: 12000,
      );
      final hit = await cache.getAudio(newest);
      expect(hit!.source, PreviewAudioCacheSource.ramBuffer);
      expect(hit.buffer, 'buffer-3');
      expect(hit.bytes, Uint8List.fromList([3, 3, 3]));
    },
  );

  test('preview cache defaults keep larger but bounded RAM budgets', () {
    final normal = WebPreviewCache(lowData: () => false);
    final low = WebPreviewCache(lowData: () => true);
    expect(normal.maxRamBytes, 96 * 1024 * 1024);
    expect(low.maxRamBytes, 64 * 1024 * 1024);
    expect(normal.imageMaxBytes, 64 * 1024 * 1024);
    expect(normal.imageMaxFrames, 60);
    expect(normal.audioBufferMaxEntries, 6);
  });

  test('a stale tick-frame response after seek cannot overwrite the new state or picture', () async {
    final host = _SeekRaceHost();
    final gateway = RemoteProjectGateway(transport: host);
    var clock = DateTime(2026, 1, 1, 12);
    gateway.now = () => clock;
    final session = await gateway.openProject('');
    await gateway.previewTick(session);
    clock = clock.add(const Duration(milliseconds: 50));
    final oldTick = gateway.previewTick(session);
    await _settle();
    expect(host.ticks, hasLength(1));

    await gateway.previewSeek(session, ProjectRationalTime(BigInt.from(5), 1));
    host.ticks.single.complete(host.staleReply());
    final result = await oldTick;
    expect(result.playing, isFalse);
    expect(result.generation, BigInt.from(2));
    expect(result.position.secondsForDisplay, 5.0);

    final frame = await gateway.previewFrameWithState(
      session,
      result.position,
      cache: false,
    );
    expect(frame.bytes, isNot([9, 9, 9]));
    expect(frame.state.playing, isFalse);
  });

  test(
    'a cache hit carries its state atomically and advances one interval',
    () async {
      final host = _SeekRaceHost();
      final persistent = _MemoryMediaCache();
      final cache = WebPreviewCache(
        persistent: persistent,
        lowData: () => false,
        decode: (bytes) async => _FakeImageHandle(),
      );
      final gateway = RemoteProjectGateway(
        transport: host,
        previewCache: cache,
      );
      var clock = DateTime(2026, 1, 1, 12);
      gateway.now = () => clock;
      final session = await gateway.openProject('');
      await gateway.previewTick(session);
      final key = previewFrameCacheKey(
        projectKey: 'instance-1',
        revision: 1,
        preset: '360p',
        frameIndex: previewFrameIndexForSeconds(1 / 24, 30),
      );
      await cache.store(
        key,
        Uint8List.fromList([7, 7, 7]),
        width: 640,
        height: 360,
      );
      clock = clock.add(const Duration(milliseconds: 50));
      final cached = await gateway.previewTick(session);
      expect(cached.position.secondsForDisplay, closeTo(1 / 30, 1e-9));
      final payload = await gateway.previewFrameWithState(
        session,
        cached.position,
        cache: false,
      );
      expect(payload.bytes, [7, 7, 7]);
      expect(payload.state.frameSequence, cached.frameSequence);
      expect(payload.state.position.secondsForDisplay, closeTo(1 / 30, 1e-9));
    },
  );

  test(
    'ring buffer never displays a frame older than an already displayed one',
    () {
      final dropped = <String>[];
      final ring = PreviewRingBuffer(capacity: 4);
      ring.add(
        PreviewPlaybackFrame(
          key: 'newer',
          bytes: Uint8List(0),
          timestampSeconds: 2.0,
        ),
      );
      expect(ring.takeDue(2.0)?.key, 'newer');
      ring.add(
        PreviewPlaybackFrame(
          key: 'late-older',
          bytes: Uint8List(0),
          timestampSeconds: 1.8,
        ),
      );
      expect(
        ring.takeDue(
          2.05,
          lateTolerance: 0.35,
          onDrop: (f) => dropped.add(f.key),
        ),
        isNull,
      );
      expect(dropped, contains('late-older'));
      ring.clear();
      ring.add(
        PreviewPlaybackFrame(
          key: 'seek-back',
          bytes: Uint8List(0),
          timestampSeconds: 0.5,
        ),
      );
      expect(ring.takeDue(0.5)?.key, 'seek-back');
    },
  );

  test(
    'cache eviction keeps a retained displayed image alive until release',
    () async {
      final handle = _FakeImageHandle(width: 4, height: 4);
      final cache = WebPreviewCache(
        persistent: _MemoryMediaCache(),
        lowData: () => false,
        decode: (bytes) async => handle,
        imageMaxFrames: 1,
      );
      await cache.store(
        'frame:v2:p:1:360p:0',
        Uint8List.fromList([1]),
        width: 4,
        height: 4,
      );
      await _settle();
      final shown = (await cache.get('frame:v2:p:1:360p:0'))!.image!;
      shown.retain();
      await cache.store(
        'frame:v2:p:1:360p:1',
        Uint8List.fromList([2]),
        width: 4,
        height: 4,
      );
      await _settle();
      expect(cache.imageEntries, 1);
      expect(
        handle.disposeCount,
        0,
        reason: 'the displayed frame still holds a reference',
      );
      shown.release();
      expect(handle.disposeCount, 1);
    },
  );

  test(
    'out-of-order delivery across 20 scrub cycles never displays backwards',
    () {
      for (var cycle = 0; cycle < 20; cycle++) {
        final ring = PreviewRingBuffer(capacity: 8);
        // Frames arrive shuffled and with gaps; the ring only exposes them in
        // monotonic presentation order.
        final order = [4, 0, 6, 2, 5, 1, 7, 3];
        final displayed = <double>[];
        var added = 0;
        for (var step = 0; step < 16; step++) {
          if (added < order.length) {
            final index = order[(added + cycle) % order.length];
            ring.add(
              PreviewPlaybackFrame(
                key: 'c$cycle-$index',
                bytes: Uint8List(0),
                timestampSeconds: index / 24,
              ),
            );
            added++;
          }
          final frame = ring.takeDue(step / 24);
          if (frame != null) displayed.add(frame.timestampSeconds);
        }
        for (var i = 1; i < displayed.length; i++) {
          expect(displayed[i], greaterThan(displayed[i - 1]));
        }
        ring.clear();
        ring.add(
          PreviewPlaybackFrame(
            key: 'seek-$cycle',
            bytes: Uint8List(0),
            timestampSeconds: cycle / 10,
          ),
        );
        expect(ring.takeDue(cycle / 10)?.timestampSeconds, cycle / 10);
      }
    },
  );
}
