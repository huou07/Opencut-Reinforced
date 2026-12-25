import 'dart:async';
import 'dart:js_interop';

import 'package:web/web.dart' as web;

import 'preview_audio_guard.dart';
import 'preview_audio_sink_base.dart';

PreviewAudioSink createPreviewAudioSink() => _WebPreviewAudioSink();

/// Plays the programme mix the host mixes and sends in compressed audio windows.
///
/// The host clock is the only clock: a window starts at the host playhead, the
/// element is anchored to that playhead once its decode begins, and a long drift
/// re-anchors it — a seek per frame stalls the element instead of fixing it.
///
/// The next window is prefetched into a second element and swapped in just before
/// the current one ends, so a window boundary no longer tears down the only
/// element and re-buffers from the network.
class _WebPreviewAudioSink implements PreviewAudioSink {
  static const double _windowSeconds = 6;
  static const double _driftSeconds = 1.25;
  static const double _swapLeadSeconds = 0.15;
  static const double _prefetchLeadSeconds = 1.0;
  static const int _correctionCooldownMs = 2500;

  web.HTMLAudioElement? _audio;
  web.HTMLAudioElement? _nextAudio;
  bool _wantPlaying = false;
  double _chunkStart = 0;
  double _chunkEnd = 0;
  double _nextChunkStart = 0;
  double _nextChunkEnd = 0;
  double _contentEnd = 0;
  double _lastPosition = 0;
  int _lastCorrectionMs = 0;
  Timer? _clockTimer;
  int _driftCount = 0;
  final PreviewAudioFailureGuard _failureGuard = PreviewAudioFailureGuard();
  final PreviewAudioFailureGuard _prefetchGuard = PreviewAudioFailureGuard();
  bool _elementFailed = false;

  @override
  void sync({
    required bool playing,
    required double positionSeconds,
    required double contentEndSeconds,
  }) {
    _contentEnd = contentEndSeconds;
    if (!playing || !positionSeconds.isFinite || positionSeconds < 0) {
      if (_wantPlaying) _stop();
      return;
    }
    _lastPosition = positionSeconds;
    final end = contentEndSeconds.isFinite
        ? contentEndSeconds
        : double.infinity;
    if (end <= 0 || positionSeconds >= end) {
      if (_wantPlaying) _stop();
      return;
    }
    if (!_wantPlaying || _audio == null) {
      _start(positionSeconds);
      return;
    }
    final beforeWindow = positionSeconds < _chunkStart - _driftSeconds;
    if (beforeWindow || positionSeconds >= _chunkEnd + 0.05) {
      _start(positionSeconds);
      return;
    }
    final audio = _audio;
    if (audio == null) return;
    final inWindow = positionSeconds - _chunkStart;
    // A delayed video tick must never pull the audio element backwards. Only a
    // real seek/scrub outside the window restarts it; small timing differences
    // are handled by the audio element's own clock.
    if (inWindow < -0.25 || inWindow > (_chunkEnd - _chunkStart) + 0.25) {
      _start(positionSeconds);
      return;
    }
    final hasMore = !end.isFinite || _chunkEnd < end - 0.05;
    final remaining = _chunkEnd - positionSeconds;
    if (hasMore && remaining <= _prefetchLeadSeconds && _nextAudio == null) {
      _prefetchNext(_chunkEnd, end);
    }
    final drift = audio.currentTime - inWindow;
    if (drift.abs() > 2.0) {
      _driftCount += 1;
    } else {
      _driftCount = 0;
    }
    final now = DateTime.now().millisecondsSinceEpoch;
    if (_driftCount >= 3 && now - _lastCorrectionMs > _correctionCooldownMs) {
      _driftCount = 0;
      _lastCorrectionMs = now;
      try {
        audio.currentTime = inWindow.clamp(0.0, _chunkEnd - _chunkStart);
      } catch (_) {
        // A browser that has not buffered enough refuses the seek; the next
        // window re-anchors it.
      }
    }
  }

  void _ensureClock() {
    _clockTimer ??= Timer.periodic(
      const Duration(milliseconds: 50),
      (_) => _onAudioClock(),
    );
  }

  /// Advances the ping-pong from the audio element's own clock, independent of
  /// how slowly video tick-frame responses arrive.
  int _nowMs() => DateTime.now().millisecondsSinceEpoch;

  void _onAudioClock() {
    if (!_wantPlaying) return;
    final audio = _audio;
    if (audio == null) return;
    final end = _contentEnd.isFinite ? _contentEnd : double.infinity;
    final hasClock = _elementClock(audio);
    if (hasClock == null) {
      if (audio.error != null ||
          (audio.readyState >= 1 && !_durationLooksValid(audio))) {
        _handleFailure(audio);
      }
      return;
    }
    final remaining = _chunkEnd - hasClock;
    final hasMore = !end.isFinite || _chunkEnd < end - 0.05;
    if (hasMore && remaining <= _swapLeadSeconds && _nextAudio != null) {
      _promoteNext(hasClock, end);
    } else if (hasMore &&
        remaining <= _prefetchLeadSeconds &&
        _nextAudio == null) {
      _prefetchNext(_chunkEnd, end);
    }
  }

  double? _elementClock(web.HTMLAudioElement audio) {
    if (audio.error != null) return null;
    return checkedAudioPlaybackSeconds(
      currentTime: audio.currentTime,
      duration: audio.duration,
      chunkStart: _chunkStart,
      chunkEnd: _chunkEnd,
    );
  }

  bool _durationLooksValid(web.HTMLAudioElement audio) {
    final duration = audio.duration;
    if (!duration.isFinite || duration <= 0) return false;
    final chunk = _chunkEnd - _chunkStart;
    if (chunk <= 0.001) return true;
    final tolerance = chunk * 0.5 > 2.0 ? chunk * 0.5 : 2.0;
    return duration <= chunk + tolerance && duration >= chunk * 0.25;
  }

  void _handleFailure(web.HTMLAudioElement audio) {
    if (identical(audio, _audio)) {
      _failureGuard.noteFailure(_nowMs());
      _elementFailed = true;
      _wantPlaying = false;
      _stopAudio();
    } else if (identical(audio, _nextAudio)) {
      _prefetchGuard.noteFailure(_nowMs());
      _discardNext();
    }
  }

  static bool _opusSupported() {
    try {
      final probe = web.HTMLAudioElement();
      final kind = probe.canPlayType('audio/webm; codecs="opus"');
      return kind == 'probably' || kind == 'maybe';
    } catch (_) {
      return false;
    }
  }

  String _windowUrl(double startSeconds, double durationSeconds) {
    final startUnits = (startSeconds * 48000).round();
    final durationUnits = (durationSeconds * 48000).round();
    final format = _opusSupported() ? '&format=opus' : '';
    return '/api/preview/audio'
        '?start_numerator=$startUnits&start_denominator=48000'
        '&duration_numerator=$durationUnits&duration_denominator=48000$format';
  }

  web.HTMLAudioElement _makeAudio(String url) {
    final audio = web.HTMLAudioElement()
      ..src = url
      ..preload = 'auto';
    audio.onerror = ((web.Event _) {
      _handleFailure(audio);
    }).toJS;
    return audio;
  }

  void _prefetchNext(double startSeconds, double endSeconds) {
    if (!_prefetchGuard.canAttempt(_nowMs())) return;
    _discardNext();
    final remaining = endSeconds.isFinite
        ? endSeconds - startSeconds
        : double.infinity;
    final duration = remaining.isFinite
        ? (remaining < _windowSeconds ? remaining : _windowSeconds)
        : _windowSeconds;
    if (duration <= 0.001) return;
    final next = _makeAudio(_windowUrl(startSeconds, duration));
    try {
      next.load();
    } catch (_) {}
    _nextAudio = next;
    _nextChunkStart = startSeconds;
    _nextChunkEnd = startSeconds + duration;
    // Unlock the prefetched element during the user's Play gesture on mobile
    // Chrome without producing audible sound or playback progress.
    if (_wantPlaying) {
      try {
        next.muted = true;
        unawaited(
          next.play().toDart.then<void>(
            (_) {
              if (!identical(_nextAudio, next)) return;
              _prefetchGuard.noteHealthy();
              try {
                next.pause();
                next.currentTime = 0;
              } catch (_) {}
              next.muted = false;
            },
            onError: (Object _) {
              next.muted = false;
            },
          ),
        );
      } catch (_) {
        next.muted = false;
      }
    }
  }

  void _promoteNext(double positionSeconds, double endSeconds) {
    final next = _nextAudio;
    if (next == null) {
      _start(positionSeconds);
      return;
    }
    final old = _audio;
    _audio = next;
    _nextAudio = null;
    _elementFailed = false;
    _failureGuard.noteHealthy();
    _prefetchGuard.noteHealthy();
    _chunkStart = _nextChunkStart;
    _chunkEnd = _nextChunkEnd;
    _lastCorrectionMs = 0;
    if (old != null) {
      try {
        old.pause();
        old.removeAttribute('src');
        old.load();
      } catch (_) {}
    }
    final hasMore = !endSeconds.isFinite || _chunkEnd < endSeconds - 0.05;
    if (hasMore) _prefetchNext(_chunkEnd, endSeconds);
    final target = _lastPosition - _chunkStart;
    try {
      if (target > 0.02) next.currentTime = target;
    } catch (_) {}
    _play(next);
  }

  void _play(web.HTMLAudioElement audio) {
    try {
      unawaited(
        audio.play().toDart.then<void>((_) {
          if (!identical(_audio, audio)) return;
          final target = _lastPosition - _chunkStart;
          if (target > 0.05 && (audio.currentTime - target).abs() > 0.15) {
            try {
              audio.currentTime = target;
            } catch (_) {}
          }
        }, onError: (Object _) {}),
      );
    } catch (_) {
      // The browser may refuse autoplay when the click was not the last
      // gesture; the picture still advances and the next press retries.
    }
  }

  void _start(double positionSeconds) {
    if (!_failureGuard.canAttempt(_nowMs())) return;
    _elementFailed = false;
    _stopAudio();
    final end = _contentEnd.isFinite ? _contentEnd : double.infinity;
    final remaining = end - positionSeconds;
    final duration = remaining.isFinite
        ? (remaining < _windowSeconds ? remaining : _windowSeconds)
        : _windowSeconds;
    if (duration <= 0.001) return;
    final audio = _makeAudio(_windowUrl(positionSeconds, duration));
    _audio = audio;
    _wantPlaying = true;
    _chunkStart = positionSeconds;
    _chunkEnd = positionSeconds + duration;
    _lastCorrectionMs = 0;
    _driftCount = 0;
    _ensureClock();
    final hasMore = !end.isFinite || _chunkEnd < end - 0.05;
    if (hasMore) _prefetchNext(_chunkEnd, end);
    _play(audio);
  }

  void _discardNext() {
    final next = _nextAudio;
    _nextAudio = null;
    if (next == null) return;
    try {
      next.pause();
      next.removeAttribute('src');
      next.load();
    } catch (_) {}
  }

  void _stopAudio() {
    final audio = _audio;
    _audio = null;
    _discardNext();
    if (audio == null) return;
    try {
      audio.pause();
      audio.removeAttribute('src');
      audio.load();
    } catch (_) {
      // A browser tearing the element down can refuse one of these; the element
      // is dropped either way.
    }
  }

  void _stop() {
    _wantPlaying = false;
    _clockTimer?.cancel();
    _clockTimer = null;
    _stopAudio();
  }

  @override
  double? get playbackSeconds {
    final audio = _audio;
    if (!_wantPlaying || audio == null || _elementFailed) return null;
    return _elementClock(audio);
  }

  @override
  void dispose() {
    _stop();
  }
}
