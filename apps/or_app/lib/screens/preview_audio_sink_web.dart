import 'dart:async';
import 'dart:js_interop';

import 'package:web/web.dart' as web;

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
    final remaining = _chunkEnd - positionSeconds;
    final hasMore = !end.isFinite || _chunkEnd < end - 0.05;
    if (hasMore && remaining <= _swapLeadSeconds) {
      final next = _nextAudio;
      if (next != null) {
        _promoteNext(positionSeconds, end);
        return;
      }
      _start(positionSeconds);
      return;
    }
    if (hasMore && remaining <= _prefetchLeadSeconds && _nextAudio == null) {
      _prefetchNext(_chunkEnd, end);
    }
    final audio = _audio;
    if (audio == null) return;
    final inWindow = positionSeconds - _chunkStart;
    if (inWindow < 0 || inWindow >= _chunkEnd - _chunkStart) return;
    final now = DateTime.now().millisecondsSinceEpoch;
    if ((audio.currentTime - inWindow).abs() > _driftSeconds &&
        now - _lastCorrectionMs > _correctionCooldownMs) {
      _lastCorrectionMs = now;
      try {
        audio.currentTime = inWindow;
      } catch (_) {
        // A browser that has not buffered enough refuses the seek; the next
        // window re-anchors it.
      }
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
    return web.HTMLAudioElement()
      ..src = url
      ..preload = 'auto';
  }

  void _prefetchNext(double startSeconds, double endSeconds) {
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
    _stopAudio();
  }

  @override
  void dispose() {
    _stop();
  }
}
