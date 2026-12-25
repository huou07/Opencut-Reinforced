import 'dart:async';
import 'dart:js_interop';
import 'dart:typed_data';

import 'package:web/web.dart' as web;

import '../support/web_audio_quality.dart';
import '../support/web_low_data.dart';
import '../support/web_preview_cache.dart';
import 'preview_audio_guard.dart';
import 'preview_audio_scheduler.dart';
import 'preview_audio_sink_base.dart';

PreviewAudioSink createPreviewAudioSink() => _WebPreviewAudioSink();

/// Plays the programme mix through Web Audio when the browser supports it, with
/// the two-element [HTMLAudioElement] ping-pong as the fallback.
///
/// Every window is aligned to the quality tier's grid (6 s standard, 12 s
/// low/saver) and loaded through the gateway cache, so a replay or seek inside
/// a cached window issues no HTTP request. Window boundaries are scheduled with
/// `AudioBufferSourceNode.start(when, offset, duration)` at the exact previous
/// `endWhen`, trimming the WebM container's trailing padding.
class _WebPreviewAudioSink implements PreviewAudioSink {
  PreviewAudioConfig? _config;
  String? _scopeKey;
  RemoteAudioQuality _quality = RemoteAudioQuality.standard;
  bool _wantPlaying = false;
  bool _unlocked = false;
  bool _fallbackActive = false;
  bool _buffering = false;
  double _position = 0;
  double _contentEnd = double.infinity;
  _WebAudioBackend? _webAudio;
  _HtmlPingPongBackend? _htmlBackend;

  void _stopBackends() {
    _webAudio?.stop();
    _htmlBackend?.stop();
  }

  void _switchToFallback() {
    if (_fallbackActive) return;
    _fallbackActive = true;
    _webAudio?.dispose();
    _webAudio = null;
    if (!_buffering && _wantPlaying && _quality.enabled && _config != null) {
      final html = _htmlBackend ??= _HtmlPingPongBackend();
      html.sync(
        config: _config!,
        quality: _quality,
        lowData: webLowDataMode().enabled,
        positionSeconds: _position,
        contentEndSeconds: _contentEnd,
        playing: true,
      );
    }
  }

  _WebAudioBackend _ensureWebBackend() {
    return _webAudio ??= _WebAudioBackend(onFallback: _switchToFallback);
  }

  @override
  void configure(PreviewAudioConfig config) {
    final nextScope = '${config.projectKey}:${config.revision}';
    if (_scopeKey != null && _scopeKey != nextScope) {
      _stopBackends();
      _webAudio?.dispose();
      _webAudio = null;
      _fallbackActive = false;
    }
    _scopeKey = nextScope;
    _config = config;
  }

  @override
  void unlock() {
    _unlocked = true;
    if (_buffering) return;
    if (webAudioQuality().quality.enabled && !_fallbackActive) {
      try {
        _ensureWebBackend().unlock();
      } catch (_) {
        _switchToFallback();
      }
    }
  }

  @override
  void setBuffering(bool buffering) {
    if (_buffering == buffering) return;
    _buffering = buffering;
    if (buffering) {
      _wantPlaying = false;
      _stopBackends();
    }
  }

  @override
  void reset() {
    _wantPlaying = false;
    _stopBackends();
  }

  @override
  void sync({
    required bool playing,
    required double positionSeconds,
    required double contentEndSeconds,
  }) {
    _quality = webAudioQuality().quality;
    _contentEnd = contentEndSeconds;
    final config = _config;
    if (_buffering) {
      _wantPlaying = false;
      _stopBackends();
      return;
    }
    if (!playing ||
        !_quality.enabled ||
        config == null ||
        !positionSeconds.isFinite ||
        positionSeconds < 0 ||
        (contentEndSeconds.isFinite && positionSeconds >= contentEndSeconds)) {
      _wantPlaying = false;
      _stopBackends();
      return;
    }
    _wantPlaying = true;
    _position = positionSeconds;
    if (_fallbackActive) {
      final html = _htmlBackend ??= _HtmlPingPongBackend();
      html.sync(
        config: config,
        quality: _quality,
        lowData: webLowDataMode().enabled,
        positionSeconds: positionSeconds,
        contentEndSeconds: contentEndSeconds,
        playing: true,
      );
      return;
    }
    try {
      final backend = _ensureWebBackend();
      backend.sync(
        config: config,
        quality: _quality,
        lowData: webLowDataMode().enabled,
        positionSeconds: positionSeconds,
        contentEndSeconds: contentEndSeconds,
        playing: true,
        unlocked: _unlocked,
      );
    } catch (_) {
      _switchToFallback();
    }
  }

  @override
  double? get playbackSeconds => _fallbackActive
      ? _htmlBackend?.playbackSeconds
      : _webAudio?.playbackSeconds;

  @override
  void dispose() {
    _wantPlaying = false;
    _stopBackends();
    _webAudio?.dispose();
    _webAudio = null;
    _htmlBackend?.dispose();
    _htmlBackend = null;
  }
}

class _AudioDecodeFailure implements Exception {}

class _StaleAudioLoad implements Exception {}

class _DecodedAudioWindow {
  _DecodedAudioWindow({
    required this.key,
    required this.buffer,
    required this.format,
  });

  final String key;
  final web.AudioBuffer buffer;
  final String format;
}

class _ScheduledNode {
  _ScheduledNode({
    required this.startMs,
    required this.durationMs,
    required this.when,
    required this.duration,
    required this.source,
  });

  final int startMs;
  final int durationMs;
  final double when;
  final double duration;
  final web.AudioBufferSourceNode source;

  double get endWhen => when + duration;
  int get endMs => startMs + durationMs;
}

/// Web Audio backend: AudioContext + decodeAudioData + AudioBufferSourceNode.
class _WebAudioBackend {
  _WebAudioBackend({required this.onFallback});

  final void Function() onFallback;
  web.AudioContext? _context;
  PreviewAudioConfig? _config;
  RemoteAudioQuality _quality = RemoteAudioQuality.standard;
  bool _lowData = false;
  bool _playing = false;
  double _position = 0;
  double _contentEnd = double.infinity;
  String? _preferredFormat;
  PreviewAudioScheduler _scheduler = PreviewAudioScheduler();
  final List<_ScheduledNode> _nodes = <_ScheduledNode>[];
  final Set<web.AudioBufferSourceNode> _liveSources =
      <web.AudioBufferSourceNode>{};
  final Map<String, Future<_DecodedAudioWindow>> _loading =
      <String, Future<_DecodedAudioWindow>>{};
  int _generation = 0;
  double? _anchorHostSeconds;
  double? _anchorContextTime;
  Timer? _pumpTimer;
  bool _failed = false;

  double get _windowSeconds => _quality.windowSeconds;

  static bool? _opusSupportedCache;

  static bool _opusSupported() {
    final cached = _opusSupportedCache;
    if (cached != null) return cached;
    try {
      final probe = web.HTMLAudioElement();
      final kind = probe.canPlayType('audio/webm; codecs="opus"');
      return _opusSupportedCache = kind == 'probably' || kind == 'maybe';
    } catch (_) {
      return _opusSupportedCache = false;
    }
  }

  web.AudioContext _ensureContext() {
    final existing = _context;
    if (existing != null) return existing;
    try {
      final context = web.AudioContext();
      _context = context;
      return context;
    } catch (_) {
      _failed = true;
      onFallback();
      rethrow;
    }
  }

  void unlock() {
    if (_failed) return;
    try {
      final context = _ensureContext();
      if (context.state != 'running') {
        unawaited(context.resume().toDart.catchError((Object _) => null));
      }
    } catch (_) {
      _failed = true;
      onFallback();
    }
  }

  static String _windowId(PreviewAudioWindowBounds bounds) =>
      '${bounds.startMs}:${bounds.durationMs}';

  void _ensurePump() {
    _pumpTimer ??= Timer.periodic(
      const Duration(milliseconds: 50),
      (_) => _pump(),
    );
  }

  void sync({
    required PreviewAudioConfig config,
    required RemoteAudioQuality quality,
    required bool lowData,
    required double positionSeconds,
    required double contentEndSeconds,
    required bool playing,
    required bool unlocked,
  }) {
    if (_failed) return;
    final scopeChanged =
        _config?.projectKey != config.projectKey ||
        _config?.revision != config.revision;
    final qualityChanged = _quality != quality || _lowData != lowData;
    _config = config;
    _quality = quality;
    _lowData = lowData;
    _contentEnd = contentEndSeconds;
    if (scopeChanged || qualityChanged) {
      _generation++;
      _resetPlayback();
      _loading.clear();
      if (scopeChanged) _preferredFormat = null;
    }
    if (!playing) {
      stop();
      return;
    }
    _playing = true;
    _position = positionSeconds;
    final context = _ensureContext();
    if (unlocked && context.state != 'running') {
      unawaited(context.resume().toDart.catchError((Object _) => null));
    }
    final expected = playbackSeconds;
    if (expected != null && (positionSeconds - expected).abs() > 0.75) {
      _generation++;
      _resetPlayback();
      _loading.clear();
    }
    _ensurePump();
    _pump();
  }

  void _stopSource(web.AudioBufferSourceNode source) {
    try {
      source.stop();
    } catch (_) {}
    try {
      source.disconnect();
    } catch (_) {}
    _liveSources.remove(source);
  }

  void _resetPlayback() {
    final sources = <web.AudioBufferSourceNode>{
      for (final node in _nodes) node.source,
      ..._liveSources,
    };
    for (final source in sources) {
      _stopSource(source);
    }
    _liveSources.clear();
    _nodes.clear();
    _scheduler = PreviewAudioScheduler();
    _anchorHostSeconds = null;
    _anchorContextTime = null;
  }

  void stop() {
    _playing = false;
    _generation++;
    _loading.clear();
    _resetPlayback();
    _pumpTimer?.cancel();
    _pumpTimer = null;
    final context = _context;
    if (context != null && context.state == 'running') {
      unawaited(context.suspend().toDart.catchError((Object _) => null));
    }
  }

  void dispose() {
    stop();
    final context = _context;
    _context = null;
    if (context != null) {
      unawaited(context.close().toDart.catchError((Object _) => null));
    }
  }

  String get _format {
    final preferred = _preferredFormat;
    if (preferred != null) return preferred;
    return _opusSupported() ? 'opus' : 'wav';
  }

  Future<_DecodedAudioWindow> _loadWindow(
    PreviewAudioWindowBounds bounds,
    int generation,
  ) async {
    final config = _config;
    final context = _context;
    if (config == null || context == null) throw _AudioDecodeFailure();
    final format = _format;
    final requestedQuality = _quality;
    final payload = await config.loadWindow(
      PreviewAudioWindowRequest(
        projectKey: config.projectKey,
        revision: config.revision,
        quality: requestedQuality.wireName,
        format: format,
        startMs: bounds.startMs,
        durationMs: bounds.durationMs,
      ),
    );
    if (generation != _generation || requestedQuality != _quality) {
      throw _StaleAudioLoad();
    }
    if (payload.format != format) _preferredFormat = payload.format;
    final cached = payload.buffer;
    if (cached != null) {
      try {
        final buffer = cached as web.AudioBuffer;
        return _DecodedAudioWindow(
          key: payload.key,
          buffer: buffer,
          format: payload.format,
        );
      } catch (_) {
        // A non-browser test double is ignored; real bytes decode below.
      }
    }
    final bytes = payload.bytes;
    if (bytes.isEmpty) throw _AudioDecodeFailure();
    web.AudioBuffer buffer;
    try {
      final copy = Uint8List.fromList(bytes);
      buffer = await context.decodeAudioData(copy.buffer.toJS).toDart;
    } catch (_) {
      throw _AudioDecodeFailure();
    }
    if (generation != _generation || requestedQuality != _quality) {
      throw _StaleAudioLoad();
    }
    config.storeDecodedBuffer(payload.key, buffer);
    return _DecodedAudioWindow(
      key: payload.key,
      buffer: buffer,
      format: payload.format,
    );
  }

  double _currentHostSeconds(double now) {
    final anchorHost = _anchorHostSeconds;
    final anchorCtx = _anchorContextTime;
    final context = _context;
    if (anchorHost != null &&
        anchorCtx != null &&
        context != null &&
        context.state == 'running') {
      final value = anchorHost + (now - anchorCtx);
      if (value.isFinite && value >= 0) return value;
    }
    return _position;
  }

  void _pump() {
    if (!_playing || _failed) return;
    final context = _context;
    final config = _config;
    if (context == null || config == null) return;
    final now = context.currentTime;
    _nodes.removeWhere((node) {
      if (node.endWhen < now - 0.25) {
        _stopSource(node.source);
        return true;
      }
      return false;
    });
    final currentHost = _currentHostSeconds(now);
    if (_contentEnd.isFinite && currentHost >= _contentEnd) {
      return;
    }
    var bounds = alignedPreviewAudioWindow(
      positionSeconds: currentHost,
      contentEndSeconds: _contentEnd,
      windowSeconds: _windowSeconds,
    );
    // A playhead in the last few milliseconds of a window belongs to the next
    // window once the 50 ms scheduling lead is included; otherwise the offset
    // would consume the whole window and schedule silence.
    if (bounds.startSeconds + bounds.durationSeconds - currentHost <= 0.06) {
      final next = _nextBounds(bounds);
      if (next != null) bounds = next;
    }
    if (bounds.durationMs <= 0) {
      stop();
      return;
    }
    final id = _windowId(bounds);
    final currentCovered = _nodes.any(
      (node) => node.startMs == bounds.startMs && node.endMs > bounds.startMs,
    );
    if (!currentCovered && !_loading.containsKey(id)) {
      _requestWindow(config, bounds, _generation);
    }
    final next = _nextBounds(bounds);
    if (next != null) {
      final nextId = _windowId(next);
      final nextScheduled = _nodes.any(
        (node) =>
            node.startMs == next.startMs && node.durationMs == next.durationMs,
      );
      if (!nextScheduled && !_loading.containsKey(nextId)) {
        _requestWindow(config, next, _generation);
      }
    }
  }

  PreviewAudioWindowBounds? _nextBounds(PreviewAudioWindowBounds current) {
    final startMs = current.endMs;
    if (_contentEnd.isFinite && startMs >= (_contentEnd * 1000).ceil()) {
      return null;
    }
    final next = alignedPreviewAudioWindow(
      positionSeconds: startMs / 1000.0,
      contentEndSeconds: _contentEnd,
      windowSeconds: _windowSeconds,
    );
    if (next.startMs != startMs || next.durationMs <= 0) return null;
    return next;
  }

  void _requestWindow(
    PreviewAudioConfig config,
    PreviewAudioWindowBounds bounds,
    int generation,
  ) {
    final id = _windowId(bounds);
    final future = _loadWindow(bounds, generation);
    _loading[id] = future;
    unawaited(
      future.then<void>(
        (decoded) {
          if (generation != _generation) return;
          _loading.remove(id);
          _scheduleDecoded(decoded, bounds);
          _pump();
        },
        onError: (Object error, StackTrace stack) {
          if (generation != _generation) return;
          _loading.remove(id);
          if (error is _StaleAudioLoad) return;
          if (error is _AudioDecodeFailure) {
            _failed = true;
            onFallback();
          }
        },
      ),
    );
  }

  void _scheduleDecoded(
    _DecodedAudioWindow decoded,
    PreviewAudioWindowBounds bounds,
  ) {
    final context = _context;
    if (context == null || !_playing) return;
    final now = context.currentTime;
    final currentHost = _currentHostSeconds(now);
    final boundsEnd = bounds.startSeconds + bounds.durationSeconds;
    // A decode that completes after its window has already passed must never
    // rewind audio and overlap the window that is playing now.
    if (boundsEnd <= currentHost + 0.005) return;
    final last = _scheduler.last;
    final followPrevious =
        last != null &&
        last.startMs + last.durationMs == bounds.startMs &&
        last.endWhen >= now - 0.005;
    final lead = 0.05;
    final window = _scheduler.schedule(
      startMs: bounds.startMs,
      durationMs: bounds.durationMs,
      positionSeconds: currentHost + lead,
      earliestWhen: now + lead,
      followPrevious: followPrevious,
      nowWhen: now,
    );
    if (window == null) return;
    if (_anchorHostSeconds == null || !followPrevious) {
      _anchorHostSeconds = bounds.startMs / 1000.0 + window.offset;
      _anchorContextTime = window.when;
    }
    try {
      final source = context.createBufferSource();
      source.buffer = decoded.buffer;
      source.connect(context.destination);
      source.start(window.when, window.offset, window.duration);
      _liveSources.add(source);
      _nodes.add(
        _ScheduledNode(
          startMs: bounds.startMs,
          durationMs: bounds.durationMs,
          when: window.when,
          duration: window.duration,
          source: source,
        ),
      );
    } catch (_) {
      _failed = true;
      onFallback();
    }
  }

  double? get playbackSeconds {
    final context = _context;
    final anchorHost = _anchorHostSeconds;
    final anchorCtx = _anchorContextTime;
    if (!_playing ||
        context == null ||
        anchorHost == null ||
        anchorCtx == null ||
        context.state != 'running') {
      return null;
    }
    final value = anchorHost + (context.currentTime - anchorCtx);
    if (!value.isFinite || value < 0) return null;
    if (_contentEnd.isFinite && value > _contentEnd) return _contentEnd;
    return value;
  }
}

class _HtmlWindow {
  _HtmlWindow({
    required this.startMs,
    required this.durationMs,
    required this.audio,
    required this.objectUrl,
  });

  final int startMs;
  final int durationMs;
  final web.HTMLAudioElement audio;
  final String objectUrl;

  double get startSeconds => startMs / 1000.0;
  double get endSeconds => (startMs + durationMs) / 1000.0;
}

/// Two HTMLAudioElement ping-pong fallback, fed from the same cached windows.
class _HtmlPingPongBackend {
  PreviewAudioConfig? _config;
  RemoteAudioQuality _quality = RemoteAudioQuality.standard;
  bool _prefetchInFlight = false;
  double _contentEnd = double.infinity;
  bool _playing = false;
  bool _elementFailed = false;
  String? _preferredFormat;
  int _generation = 0;
  _HtmlWindow? _current;
  _HtmlWindow? _next;
  Timer? _clockTimer;
  int _lastCorrectionMs = 0;
  int _driftCount = 0;
  final PreviewAudioFailureGuard _failureGuard = PreviewAudioFailureGuard();
  final PreviewAudioFailureGuard _prefetchGuard = PreviewAudioFailureGuard();

  static bool? _opusSupportedCache;

  static bool _opusSupported() {
    final cached = _opusSupportedCache;
    if (cached != null) return cached;
    try {
      final probe = web.HTMLAudioElement();
      final kind = probe.canPlayType('audio/webm; codecs="opus"');
      return _opusSupportedCache = kind == 'probably' || kind == 'maybe';
    } catch (_) {
      return _opusSupportedCache = false;
    }
  }

  int _nowMs() => DateTime.now().millisecondsSinceEpoch;

  double get _windowSeconds => _quality.windowSeconds;

  String get _format => _preferredFormat ?? (_opusSupported() ? 'opus' : 'wav');

  void sync({
    required PreviewAudioConfig config,
    required RemoteAudioQuality quality,
    required bool lowData,
    required double positionSeconds,
    required double contentEndSeconds,
    required bool playing,
  }) {
    final scopeChanged =
        _config?.projectKey != config.projectKey ||
        _config?.revision != config.revision;
    final qualityChanged = _quality != quality;
    _config = config;
    _quality = quality;
    _contentEnd = contentEndSeconds;
    if (scopeChanged || qualityChanged) {
      _generation++;
      stop();
    }
    if (!playing) {
      stop();
      return;
    }
    _playing = true;
    _ensureClock();
    final bounds = alignedPreviewAudioWindow(
      positionSeconds: positionSeconds,
      contentEndSeconds: contentEndSeconds,
      windowSeconds: _windowSeconds,
    );
    if (_current == null ||
        _current!.startMs != bounds.startMs ||
        _current!.durationMs != bounds.durationMs) {
      _startCurrent(config, bounds, positionSeconds);
      return;
    }
    final audio = _current!.audio;
    final inWindow = positionSeconds - _current!.startSeconds;
    if (inWindow < -0.25 || positionSeconds > _current!.endSeconds + 0.25) {
      _startCurrent(config, bounds, positionSeconds);
      return;
    }
    _ensureNextPrefetched(config, bounds);
    final drift = audio.currentTime - inWindow;
    if (drift.abs() > 2.0) {
      _driftCount++;
    } else {
      _driftCount = 0;
    }
    final now = _nowMs();
    if (_driftCount >= 3 && now - _lastCorrectionMs > 2500) {
      _driftCount = 0;
      _lastCorrectionMs = now;
      try {
        audio.currentTime = inWindow.clamp(0.0, _current!.durationMs / 1000.0);
      } catch (_) {}
    }
  }

  void _ensureClock() {
    _clockTimer ??= Timer.periodic(
      const Duration(milliseconds: 50),
      (_) => _onClock(),
    );
  }

  void _onClock() {
    if (!_playing) return;
    final current = _current;
    final config = _config;
    if (current == null || config == null) return;
    if (current.audio.error != null) {
      _handleFailure(current);
      return;
    }
    final clock = _elementClock(current);
    if (clock == null) return;
    final bounds = alignedPreviewAudioWindow(
      positionSeconds: clock,
      contentEndSeconds: _contentEnd,
      windowSeconds: _windowSeconds,
    );
    final remaining = current.endSeconds - clock;
    if (remaining <= 0.15 && _next != null) {
      _promoteNext(clock, bounds);
    } else {
      _ensureNextPrefetched(config, bounds);
    }
  }

  double? _elementClock(_HtmlWindow window) {
    final audio = window.audio;
    if (audio.error != null) return null;
    return checkedAudioPlaybackSeconds(
      currentTime: audio.currentTime,
      duration: audio.duration,
      chunkStart: window.startSeconds,
      chunkEnd: window.endSeconds,
    );
  }

  void _startCurrent(
    PreviewAudioConfig config,
    PreviewAudioWindowBounds bounds,
    double positionSeconds,
  ) {
    if (!_failureGuard.canAttempt(_nowMs())) return;
    _generation++;
    _prefetchInFlight = false;
    _disposeCurrent();
    _disposeNext();
    _elementFailed = false;
    final generation = _generation;
    _prepareWindow(config, bounds).then<void>(
      (window) {
        if (generation != _generation || !_playing) {
          _disposeWindow(window);
          return;
        }
        _current = window;
        _wireError(window);
        final offset = positionSeconds - window.startSeconds;
        try {
          if (offset > 0.02) window.audio.currentTime = offset;
        } catch (_) {}
        _playElement(window.audio);
        _ensureNextPrefetched(config, bounds);
      },
      onError: (Object error, StackTrace stack) {
        if (generation == _generation) {
          _failureGuard.noteFailure(_nowMs());
        }
      },
    );
  }

  void _ensureNextPrefetched(
    PreviewAudioConfig config,
    PreviewAudioWindowBounds bounds,
  ) {
    if (_next != null ||
        _prefetchInFlight ||
        !_prefetchGuard.canAttempt(_nowMs())) {
      return;
    }
    final startMs = bounds.endMs;
    if (_contentEnd.isFinite && startMs >= (_contentEnd * 1000).ceil()) return;
    final nextBounds = alignedPreviewAudioWindow(
      positionSeconds: startMs / 1000.0,
      contentEndSeconds: _contentEnd,
      windowSeconds: _windowSeconds,
    );
    if (nextBounds.startMs != startMs || nextBounds.durationMs <= 0) return;
    final generation = _generation;
    _prefetchInFlight = true;
    _prepareWindow(config, nextBounds).then<void>(
      (window) {
        if (generation != _generation || !_playing) {
          _disposeWindow(window);
          return;
        }
        _prefetchInFlight = false;
        if (_next != null) {
          _disposeWindow(window);
          return;
        }
        _next = window;
        _wireError(window);
      },
      onError: (Object error, StackTrace stack) {
        if (generation == _generation) {
          _prefetchInFlight = false;
          _prefetchGuard.noteFailure(_nowMs());
        }
      },
    );
  }

  Future<_HtmlWindow> _prepareWindow(
    PreviewAudioConfig config,
    PreviewAudioWindowBounds bounds,
  ) async {
    final format = _format;
    final payload = await config.loadWindow(
      PreviewAudioWindowRequest(
        projectKey: config.projectKey,
        revision: config.revision,
        quality: _quality.wireName,
        format: format,
        startMs: bounds.startMs,
        durationMs: bounds.durationMs,
      ),
    );
    if (payload.format != format) _preferredFormat = payload.format;
    final bytes = payload.bytes;
    if (bytes.isEmpty) throw StateError('empty audio window');
    final blob = web.Blob(
      [bytes.toJS].toJS,
      web.BlobPropertyBag(type: payload.mimeType),
    );
    final url = web.URL.createObjectURL(blob);
    final audio = web.HTMLAudioElement()
      ..src = url
      ..preload = 'auto';
    return _HtmlWindow(
      startMs: bounds.startMs,
      durationMs: bounds.durationMs,
      audio: audio,
      objectUrl: url,
    );
  }

  void _wireError(_HtmlWindow window) {
    window.audio.onerror = ((web.Event _) {
      if (identical(window, _current)) {
        _handleFailure(window);
      } else if (identical(window, _next)) {
        _prefetchGuard.noteFailure(_nowMs());
        _disposeNext();
      }
    }).toJS;
  }

  void _handleFailure(_HtmlWindow window) {
    if (identical(window, _current)) {
      _failureGuard.noteFailure(_nowMs());
      _elementFailed = true;
      _playing = false;
      _disposeCurrent();
      _disposeNext();
      _clockTimer?.cancel();
      _clockTimer = null;
    }
  }

  void _promoteNext(double positionSeconds, PreviewAudioWindowBounds bounds) {
    final next = _next;
    if (next == null) return;
    final old = _current;
    _current = next;
    _next = null;
    if (old != null) _disposeWindow(old);
    _lastCorrectionMs = 0;
    _failureGuard.noteHealthy();
    _prefetchGuard.noteHealthy();
    final config = _config;
    if (config != null) _ensureNextPrefetched(config, bounds);
    final inWindow = positionSeconds - next.startSeconds;
    try {
      if (inWindow > 0.02) {
        next.audio.currentTime = inWindow.clamp(0.0, next.durationMs / 1000.0);
      }
    } catch (_) {}
    _playElement(next.audio);
  }

  void _playElement(web.HTMLAudioElement audio) {
    try {
      unawaited(
        audio.play().toDart.then<void>(
          (_) {},
          onError: (Object _) {
            final current = _current;
            if (current != null && identical(current.audio, audio)) {
              _handleFailure(current);
            }
          },
        ),
      );
    } catch (_) {}
  }

  double? get playbackSeconds {
    final current = _current;
    if (!_playing || current == null || _elementFailed) return null;
    return _elementClock(current);
  }

  void stop() {
    _playing = false;
    _generation++;
    _prefetchInFlight = false;
    _clockTimer?.cancel();
    _clockTimer = null;
    _disposeCurrent();
    _disposeNext();
  }

  void _disposeCurrent() {
    final current = _current;
    _current = null;
    if (current != null) _disposeWindow(current);
  }

  void _disposeNext() {
    final next = _next;
    _next = null;
    if (next != null) _disposeWindow(next);
  }

  void _disposeWindow(_HtmlWindow window) {
    try {
      window.audio.pause();
      window.audio.removeAttribute('src');
      window.audio.load();
    } catch (_) {}
    try {
      web.URL.revokeObjectURL(window.objectUrl);
    } catch (_) {}
  }

  void dispose() {
    stop();
  }
}
