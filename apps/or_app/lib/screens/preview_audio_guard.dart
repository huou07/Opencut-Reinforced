import 'dart:math' as math;

/// Backoff for a browser audio element that failed to load or decode.
///
/// A broken window must not make every 16 ms video tick tear down and recreate
/// the element: retries are spaced out and grow up to a small ceiling.
class PreviewAudioFailureGuard {
  PreviewAudioFailureGuard({this.baseCooldownMs = 2000});

  final int baseCooldownMs;
  int? _failedAtMs;
  int _consecutiveFailures = 0;

  int get consecutiveFailures => _consecutiveFailures;

  int get cooldownMs =>
      baseCooldownMs * _consecutiveFailures.clamp(1, 4).toInt();

  /// Whether a new element/play/seek attempt is allowed at [nowMs].
  bool canAttempt(int nowMs) {
    final failedAt = _failedAtMs;
    if (failedAt == null) return true;
    if (nowMs - failedAt >= cooldownMs) {
      _failedAtMs = null;
      return true;
    }
    return false;
  }

  void noteFailure(int nowMs) {
    _failedAtMs = nowMs;
    _consecutiveFailures += 1;
  }

  void noteHealthy() {
    _failedAtMs = null;
    _consecutiveFailures = 0;
  }
}

/// Reads the element clock only when the container's duration agrees with the
/// requested window.
///
/// A malformed WebM/Opus mux (timestamps in the wrong time base) reports a
/// duration many times longer than the six-second window; that must be treated
/// as an unhealthy clock so playback falls back to the monotonic local clock
/// instead of letting the ring buffer drop every frame.
double? checkedAudioPlaybackSeconds({
  required double? currentTime,
  required double? duration,
  required double chunkStart,
  required double chunkEnd,
}) {
  if (currentTime == null ||
      !currentTime.isFinite ||
      currentTime < 0 ||
      duration == null ||
      !duration.isFinite ||
      duration <= 0) {
    return null;
  }
  final chunk = chunkEnd - chunkStart;
  if (chunk > 0.001) {
    final tolerance = math.max(2.0, chunk * 0.5);
    if (duration > chunk + tolerance) return null;
    if (duration < chunk * 0.25) return null;
  }
  if (currentTime > duration + 0.5) return null;
  return chunkStart + currentTime;
}

/// Guards playback pacing against an audio clock that stalls, jumps backwards
/// or diverges from the monotonic local clock.
class PreviewPlaybackClockGuard {
  double? _lastAudio;
  int? _lastAudioAtMs;
  double? _rejectedAudio;
  int _stalledMs = 0;

  double select({
    required double? audioSeconds,
    required double localSeconds,
    required int nowMs,
  }) {
    if (audioSeconds == null || !audioSeconds.isFinite || audioSeconds < 0) {
      reset();
      return localSeconds;
    }
    final rejected = _rejectedAudio;
    if (rejected != null) {
      // Stay on the local clock until the element's own clock actually moves
      // again; otherwise a stalled element parked near local time would be
      // re-adopted every other tick and starve the ring buffer.
      if ((audioSeconds - rejected).abs() < 0.01) {
        return localSeconds;
      }
      _rejectedAudio = null;
    }
    final last = _lastAudio;
    final lastAt = _lastAudioAtMs;
    if (last != null && lastAt != null) {
      final elapsedMs = nowMs - lastAt;
      final delta = audioSeconds - last;
      if (delta < -0.05) {
        _reject(audioSeconds);
        return localSeconds;
      }
      if (delta.abs() < 0.005) {
        _stalledMs += elapsedMs < 0 ? 0 : elapsedMs;
      } else {
        _stalledMs = 0;
      }
      if (_stalledMs >= 150) {
        _reject(audioSeconds);
        return localSeconds;
      }
    }
    if ((audioSeconds - localSeconds).abs() > 0.35) {
      _reject(audioSeconds);
      return localSeconds;
    }
    _lastAudio = audioSeconds;
    _lastAudioAtMs = nowMs;
    return audioSeconds;
  }

  void _reject(double audioSeconds) {
    _rejectedAudio = audioSeconds;
    _lastAudio = null;
    _lastAudioAtMs = null;
    _stalledMs = 0;
  }

  void reset() {
    _lastAudio = null;
    _lastAudioAtMs = null;
    _rejectedAudio = null;
    _stalledMs = 0;
  }
}

/// Holds playback when video frames stop arriving while audio keeps running.
///
/// Play is allowed to continue for a short network/render jitter window; once
/// no frame has been presented for [stallMs] the viewer holds the playhead and
/// pauses/mutes audio until a frame near the live playhead is ready again.
class PreviewPlaybackBufferGuard {
  PreviewPlaybackBufferGuard({this.stallMs = 300});

  final int stallMs;
  int? _lastFrameAtMs;
  bool _buffering = false;

  bool get buffering => _buffering;

  void reset({int? nowMs, bool buffering = false}) {
    _lastFrameAtMs = nowMs;
    _buffering = buffering;
  }

  /// Records a presented frame and leaves buffering.
  void noteFrame(int nowMs) {
    _lastFrameAtMs = nowMs;
    _buffering = false;
  }

  /// Records a tick where no frame was presented; enters buffering once the
  /// stall window elapses.
  bool noteStarved(int nowMs) {
    final last = _lastFrameAtMs;
    if (last == null) {
      _lastFrameAtMs = nowMs;
      return _buffering;
    }
    if (nowMs - last >= stallMs) {
      _buffering = true;
    }
    return _buffering;
  }

  void hold() {
    _buffering = true;
  }
}
