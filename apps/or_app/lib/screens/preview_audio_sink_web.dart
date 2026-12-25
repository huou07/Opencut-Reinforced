import 'dart:async';
import 'dart:js_interop';

import 'package:web/web.dart' as web;

import 'preview_audio_sink_base.dart';

PreviewAudioSink createPreviewAudioSink() => _WebPreviewAudioSink();

/// Plays the programme mix the host mixes and sends in WAV windows.
///
/// The host clock is the only clock: a window starts at the host playhead, the
/// element is anchored to that playhead once its decode begins, and a long drift
/// re-anchors it — a seek per frame stalls the element instead of fixing it.
class _WebPreviewAudioSink implements PreviewAudioSink {
  static const double _windowSeconds = 4;
  static const double _driftSeconds = 1.0;
  static const double _nextWindowLead = 1.25;
  static const int _correctionCooldownMs = 2000;

  web.HTMLAudioElement? _audio;
  bool _wantPlaying = false;
  double _chunkStart = 0;
  double _chunkEnd = 0;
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
    final hasMore = !end.isFinite || _chunkEnd < end - 0.05;
    final lead = _nextWindowLead.clamp(
      0.35,
      ((_chunkEnd - _chunkStart) * 0.5).clamp(0.35, _nextWindowLead),
    );
    final nearEnd = hasMore && positionSeconds >= _chunkEnd - lead;
    if (beforeWindow || nearEnd) {
      _start(positionSeconds);
      return;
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

  void _start(double positionSeconds) {
    _stopAudio();
    final end = _contentEnd.isFinite ? _contentEnd : double.infinity;
    final remaining = end - positionSeconds;
    final duration = remaining.isFinite
        ? (remaining < _windowSeconds ? remaining : _windowSeconds)
        : _windowSeconds;
    if (duration <= 0.001) return;
    final startUnits = (positionSeconds * 48000).round();
    final durationUnits = (duration * 48000).round();
    final format = _opusSupported() ? '&format=opus' : '';
    final url =
        '/api/preview/audio'
        '?start_numerator=$startUnits&start_denominator=48000'
        '&duration_numerator=$durationUnits&duration_denominator=48000$format';
    final audio = web.HTMLAudioElement()
      ..src = url
      ..preload = 'auto';
    _audio = audio;
    _wantPlaying = true;
    _chunkStart = positionSeconds;
    _chunkEnd = positionSeconds + duration;
    _lastCorrectionMs = 0;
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

  void _stopAudio() {
    final audio = _audio;
    _audio = null;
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
