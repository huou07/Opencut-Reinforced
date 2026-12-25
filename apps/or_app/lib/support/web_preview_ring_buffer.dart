import 'dart:typed_data';

/// One decoded playback frame waiting for its presentation instant.
class PreviewPlaybackFrame {
  const PreviewPlaybackFrame({
    required this.key,
    required this.bytes,
    required this.timestampSeconds,
    this.frameIndex = 0,
    this.image,
  });

  final String key;
  final Uint8List bytes;
  final double timestampSeconds;
  final int frameIndex;

  /// Optional decoded frame. Ownership stays with the producer/cache; the
  /// buffer never disposes it so the cache can keep a displayed frame alive.
  final Object? image;
}

/// Small ordered jitter/ring buffer for Play.
///
/// Frames are inserted by timestamp and shown in order; frames that are already
/// older than the master clock tolerance are discarded rather than flashed
/// late. The capacity is deliberately tiny (3-5 frames) so playback does not
/// prefetch many mobile-data frames ahead.
class PreviewRingBuffer {
  PreviewRingBuffer({this.capacity = 5}) : assert(capacity >= 1);

  final int capacity;
  final List<PreviewPlaybackFrame> _frames = <PreviewPlaybackFrame>[];

  int get length => _frames.length;
  bool get isEmpty => _frames.isEmpty;
  List<PreviewPlaybackFrame> get frames => List.unmodifiable(_frames);

  /// Inserts a frame and returns the evicted frame when the ring was full.
  PreviewPlaybackFrame? add(PreviewPlaybackFrame frame) {
    if (_frames.any((existing) => existing.key == frame.key)) return null;
    _frames.add(frame);
    _frames.sort((a, b) {
      final order = a.timestampSeconds.compareTo(b.timestampSeconds);
      if (order != 0) return order;
      return a.key.compareTo(b.key);
    });
    PreviewPlaybackFrame? dropped;
    while (_frames.length > capacity) {
      dropped = _frames.removeAt(0);
    }
    return dropped;
  }

  /// Returns the next due frame, dropping frames late beyond [lateTolerance].
  PreviewPlaybackFrame? takeDue(
    double clockSeconds, {
    double leadSeconds = 0.08,
    double lateTolerance = 0.35,
    void Function(PreviewPlaybackFrame frame)? onDrop,
  }) {
    final late = _frames
        .where((frame) => frame.timestampSeconds < clockSeconds - lateTolerance)
        .toList(growable: false);
    for (final frame in late) {
      if (onDrop != null) onDrop(frame);
    }
    _frames.removeWhere(
      (frame) => frame.timestampSeconds < clockSeconds - lateTolerance,
    );
    if (_frames.isEmpty) return null;
    if (_frames.first.timestampSeconds > clockSeconds + leadSeconds) {
      return null;
    }
    return _frames.removeAt(0);
  }

  void clear({void Function(PreviewPlaybackFrame frame)? onDrop}) {
    if (onDrop != null) {
      for (final frame in _frames) {
        onDrop(frame);
      }
    }
    _frames.clear();
  }
}

/// Latest-wins token for scrub responses: a new scrub bumps the generation and
/// any older response that arrives late is dropped instead of painted.
class PreviewMailbox {
  int _generation = 0;

  int begin() => ++_generation;

  bool isLatest(int generation) => generation == _generation;

  void reset() {
    _generation++;
  }
}
