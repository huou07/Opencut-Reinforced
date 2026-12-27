/// An aligned audio window on the timeline grid.
class PreviewAudioWindowBounds {
  const PreviewAudioWindowBounds({
    required this.startMs,
    required this.durationMs,
  });

  final int startMs;
  final int durationMs;

  double get startSeconds => startMs / 1000.0;
  double get durationSeconds => durationMs / 1000.0;
  int get endMs => startMs + durationMs;
}

/// Aligns a playhead to a stable [windowSeconds] grid.
///
/// Aligning means a seek inside a segment reuses the exact same cache key the
/// previous playback stored, and each next window starts where the previous
/// one ended.
PreviewAudioWindowBounds alignedPreviewAudioWindow({
  required double positionSeconds,
  required double contentEndSeconds,
  required double windowSeconds,
}) {
  final windowMs = (windowSeconds * 1000).round().clamp(1, 60000);
  final positionMs = positionSeconds.isFinite && positionSeconds > 0
      ? (positionSeconds * 1000).floor()
      : 0;
  final startMs = (positionMs ~/ windowMs) * windowMs;
  var durationMs = windowMs;
  if (contentEndSeconds.isFinite && contentEndSeconds > 0) {
    final endMs = (contentEndSeconds * 1000).ceil();
    final remaining = endMs - startMs;
    if (remaining > 0 && remaining < durationMs) durationMs = remaining;
  }
  return PreviewAudioWindowBounds(startMs: startMs, durationMs: durationMs);
}

/// One scheduled Web Audio window with the exact `start(when, offset, duration)`
/// arguments, trimmed to the requested duration rather than container padding.
class ScheduledAudioWindow {
  const ScheduledAudioWindow({
    required this.startMs,
    required this.durationMs,
    required this.when,
    required this.offset,
    required this.duration,
  });

  final int startMs;
  final int durationMs;
  final double when;
  final double offset;
  final double duration;

  double get endWhen => when + duration;
}

/// Sample-accurate scheduling state for contiguous Web Audio windows.
///
/// The first window starts at [earliestWhen] with an offset matching the live
/// playhead. Each following window is placed at the previous window's exact
/// `endWhen`, so there is no timer/tick jitter and no trailing padding gap.
class PreviewAudioScheduler {
  ScheduledAudioWindow? _last;

  ScheduledAudioWindow? get last => _last;

  ScheduledAudioWindow? schedule({
    required int startMs,
    required int durationMs,
    required double positionSeconds,
    required double earliestWhen,
    required bool followPrevious,
    required double nowWhen,
  }) {
    if (durationMs <= 0) return null;
    final exactDuration = durationMs / 1000.0;
    final startSeconds = startMs / 1000.0;
    if (followPrevious) {
      final last = _last;
      if (last != null &&
          last.startMs + last.durationMs == startMs &&
          last.endWhen >= nowWhen - 0.02) {
        final next = ScheduledAudioWindow(
          startMs: startMs,
          durationMs: durationMs,
          when: last.endWhen,
          offset: 0,
          duration: exactDuration,
        );
        _last = next;
        return next;
      }
    }
    final rawOffset = positionSeconds - startSeconds;
    final offset = rawOffset.clamp(0.0, exactDuration).toDouble();
    final remaining = exactDuration - offset;
    if (remaining <= 0.001) return null;
    final first = ScheduledAudioWindow(
      startMs: startMs,
      durationMs: durationMs,
      when: earliestWhen,
      offset: offset,
      duration: remaining,
    );
    _last = first;
    return first;
  }

  void reset() {
    _last = null;
  }
}
