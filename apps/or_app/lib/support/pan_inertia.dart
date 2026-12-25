import 'dart:ui' show Offset;

/// The velocity window used to estimate the release velocity.
const Duration panVelocityWindow = Duration(milliseconds: 100);

/// A release older than this is treated as stopped rather than as a fling.
const Duration panVelocityStaleAfter = Duration(milliseconds: 120);

/// Clamp on release velocity so a synthetic or jittery pointer cannot launch
/// the content across the whole viewport.
const double maxPanVelocity = 3200.0;

/// Velocity below which a release is a deliberate stop rather than a fling.
const double minPanReleaseVelocity = 90.0;

/// Estimates the pointer velocity from a sliding window of recent samples.
///
/// Using the whole 100 ms window instead of only the last frame keeps a brief
/// slow frame just before `pointerup` from erasing the momentum, while still
/// discarding movement older than the window. The returned velocity is handed
/// to Flutter's own [ScrollPosition.goBallistic], so standard platform physics
/// owns the decay and the bounds.
class PanVelocitySampler {
  static const int _maxSamples = 32;
  final List<({Duration time, Offset position})> _samples = [];

  void clear() => _samples.clear();

  void add(Duration time, Offset position) {
    if (_samples.isNotEmpty && time < _samples.last.time) return;
    if (_samples.isNotEmpty && time == _samples.last.time) {
      _samples[_samples.length - 1] = (time: time, position: position);
    } else {
      _samples.add((time: time, position: position));
      if (_samples.length > _maxSamples) _samples.removeAt(0);
    }
    final cutoff = time - panVelocityWindow;
    while (_samples.length > 1 && _samples.first.time < cutoff) {
      _samples.removeAt(0);
    }
  }

  /// The estimated velocity in logical pixels per second.
  Offset velocity({Duration? now}) {
    if (_samples.length < 2) return Offset.zero;
    final newest = _samples.last;
    if (now != null && now - newest.time > panVelocityStaleAfter) {
      return Offset.zero;
    }
    final oldest = _samples.first;
    final dtUs = (newest.time - oldest.time).inMicroseconds;
    if (dtUs <= 0) return Offset.zero;
    // Least-squares slope over the samples in the window. It uses every recent
    // sample instead of two endpoints, so a single dropped frame does not skew
    // the release speed.
    final n = _samples.length;
    final newestUs = newest.time.inMicroseconds.toDouble();
    var sumT = 0.0;
    var sumT2 = 0.0;
    var sumX = 0.0;
    var sumY = 0.0;
    var sumTX = 0.0;
    var sumTY = 0.0;
    for (final sample in _samples) {
      final t = (sample.time.inMicroseconds - newestUs) / 1e6;
      final x = sample.position.dx;
      final y = sample.position.dy;
      sumT += t;
      sumT2 += t * t;
      sumX += x;
      sumY += y;
      sumTX += t * x;
      sumTY += t * y;
    }
    final denominator = n * sumT2 - sumT * sumT;
    if (denominator.abs() < 1e-12) return Offset.zero;
    final vx = (n * sumTX - sumT * sumX) / denominator;
    final vy = (n * sumTY - sumT * sumY) / denominator;
    return _clampVelocity(Offset(vx, vy));
  }
}

Offset _clampVelocity(Offset velocity) {
  final speed = velocity.distance;
  if (!speed.isFinite || speed <= 0) return Offset.zero;
  if (speed <= maxPanVelocity) return velocity;
  return velocity * (maxPanVelocity / speed);
}
