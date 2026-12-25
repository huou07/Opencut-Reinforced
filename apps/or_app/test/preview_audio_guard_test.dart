import 'dart:typed_data';

import 'package:flutter_test/flutter_test.dart';
import 'package:or_app/screens/preview_audio_guard.dart';
import 'package:or_app/support/web_preview_ring_buffer.dart';

void main() {
  test('audio failure guard backs off instead of retrying every tick', () {
    final guard = PreviewAudioFailureGuard(baseCooldownMs: 1000);
    expect(guard.canAttempt(0), isTrue);
    guard.noteFailure(100);
    expect(guard.canAttempt(200), isFalse);
    expect(guard.canAttempt(1099), isFalse);
    expect(guard.canAttempt(1100), isTrue);
    guard.noteFailure(1200);
    expect(guard.canAttempt(2600), isFalse, reason: 'second failure doubles');
    expect(guard.canAttempt(3200), isTrue);
    guard.noteHealthy();
    expect(guard.canAttempt(3201), isTrue);
    expect(guard.consecutiveFailures, 0);
  });

  test('malformed WebM duration is rejected as an audio clock', () {
    expect(
      checkedAudioPlaybackSeconds(
        currentTime: 1.0,
        duration: 288.312,
        chunkStart: 50,
        chunkEnd: 56,
      ),
      isNull,
    );
    expect(
      checkedAudioPlaybackSeconds(
        currentTime: double.nan,
        duration: 6.0,
        chunkStart: 50,
        chunkEnd: 56,
      ),
      isNull,
    );
    expect(
      checkedAudioPlaybackSeconds(
        currentTime: 1.5,
        duration: 6.0,
        chunkStart: 50,
        chunkEnd: 56,
      ),
      51.5,
    );
    expect(
      checkedAudioPlaybackSeconds(
        currentTime: 1.5,
        duration: double.infinity,
        chunkStart: 50,
        chunkEnd: 56,
      ),
      isNull,
    );
  });

  test('playback clock falls back to local when audio stalls or jumps', () {
    final guard = PreviewPlaybackClockGuard();
    var local = 10.0;
    expect(
      guard.select(audioSeconds: 10.0, localSeconds: local, nowMs: 0),
      10.0,
    );
    local += 0.4;
    expect(
      guard.select(audioSeconds: 10.4, localSeconds: local, nowMs: 400),
      10.4,
    );
    // Audio stalled while 0.4 s of local time passed: use local monotonic.
    local += 0.5;
    expect(
      guard.select(audioSeconds: 10.4, localSeconds: local, nowMs: 900),
      local,
    );
    // Backwards jump is ignored too.
    expect(
      guard.select(audioSeconds: 9.0, localSeconds: local, nowMs: 950),
      local,
    );
    // A wild forward jump is ignored.
    expect(
      guard.select(audioSeconds: 60.0, localSeconds: local, nowMs: 1000),
      local,
    );
    // Healthy audio matching local is accepted again.
    expect(
      guard.select(audioSeconds: local + 0.1, localSeconds: local, nowMs: 1050),
      local + 0.1,
    );
  });

  test('ring buffer keeps frames alive with a stalled audio clock', () {
    final dropped = <String>[];
    final ring = PreviewRingBuffer(capacity: 30);
    for (var i = 0; i < 20; i++) {
      ring.add(
        PreviewPlaybackFrame(
          key: 'f$i',
          bytes: Uint8List(0),
          timestampSeconds: 10 + i * 0.05,
        ),
      );
    }
    // Broken audio parked at 10.0 would previously drop every frame later
    // than 10.35 s. The guarded local clock still advances and presents them.
    final guard = PreviewPlaybackClockGuard();
    var local = 10.0;
    var presented = 0;
    for (var tick = 0; tick < 22; tick++) {
      local = 10 + tick * 0.05;
      final clock = guard.select(
        audioSeconds: 10.0,
        localSeconds: local,
        nowMs: tick * 50,
      );
      final frame = ring.takeDue(
        clock,
        onDrop: (f) {
          dropped.add(f.key);
        },
      );
      if (frame != null) presented++;
    }
    expect(presented, 20);
    expect(dropped, isEmpty);
  });

  test('video starvation guard enters buffering after the stall window', () {
    final guard = PreviewPlaybackBufferGuard(stallMs: 300);
    guard.reset(nowMs: 1000);
    expect(guard.noteStarved(1100), isFalse);
    expect(guard.noteStarved(1299), isFalse);
    expect(guard.noteStarved(1300), isTrue);
    expect(guard.buffering, isTrue);
    guard.noteFrame(1350);
    expect(guard.buffering, isFalse);
    guard.reset(nowMs: 2000, buffering: true);
    expect(guard.buffering, isTrue);
  });
}
