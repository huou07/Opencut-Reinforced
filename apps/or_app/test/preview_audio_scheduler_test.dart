import 'package:flutter_test/flutter_test.dart';
import 'package:or_app/screens/preview_audio_scheduler.dart';

void main() {
  test('aligned windows snap to the quality grid and clip at content end', () {
    final standard = alignedPreviewAudioWindow(
      positionSeconds: 53.884,
      contentEndSeconds: 132.01,
      windowSeconds: 6,
    );
    expect(standard.startMs, 48000);
    expect(standard.durationMs, 6000);

    final low = alignedPreviewAudioWindow(
      positionSeconds: 53.884,
      contentEndSeconds: 132.01,
      windowSeconds: 12,
    );
    expect(low.startMs, 48000);
    expect(low.durationMs, 12000);

    final tail = alignedPreviewAudioWindow(
      positionSeconds: 130.0,
      contentEndSeconds: 130.01,
      windowSeconds: 6,
    );
    expect(tail.startMs, 126000);
    expect(tail.durationMs, 4010);
  });

  test('scheduler places consecutive windows sample-contiguously and trims padding', () {
    final scheduler = PreviewAudioScheduler();
    final first = scheduler.schedule(
      startMs: 0,
      durationMs: 6000,
      positionSeconds: 1.5,
      earliestWhen: 10.0,
      followPrevious: false,
      nowWhen: 10.0,
    )!;
    expect(first.when, 10.0);
    expect(first.offset, 1.5);
    expect(first.duration, 4.5);
    expect(first.endWhen, 14.5);

    // The decoded WebM buffer is 6.008 s; the scheduler only advances by the
    // exact 6.000 s window, so no 8 ms seam is left between chunks.
    final second = scheduler.schedule(
      startMs: 6000,
      durationMs: 6000,
      positionSeconds: 14.5,
      earliestWhen: 99.0,
      followPrevious: true,
      nowWhen: 14.0,
    )!;
    expect(second.when, 14.5);
    expect(second.when, first.when + first.duration);
    expect(second.offset, 0);
    expect(second.duration, 6.0);

    final third = scheduler.schedule(
      startMs: 12000,
      durationMs: 6000,
      positionSeconds: 20.5,
      earliestWhen: 99.0,
      followPrevious: true,
      nowWhen: 20.0,
    )!;
    expect(third.when, 20.5);
    expect(third.when, second.when + second.duration);
    expect(third.duration, 6.0);
  });

  test('late next window or seek re-anchors at the live playhead', () {
    final scheduler = PreviewAudioScheduler();
    scheduler.schedule(
      startMs: 0,
      durationMs: 6000,
      positionSeconds: 0,
      earliestWhen: 1.0,
      followPrevious: false,
      nowWhen: 1.0,
    );
    final late = scheduler.schedule(
      startMs: 6000,
      durationMs: 6000,
      positionSeconds: 7.25,
      earliestWhen: 12.0,
      followPrevious: true,
      nowWhen: 12.0,
    )!;
    expect(late.when, 12.0);
    expect(late.offset, 1.25);
    expect(late.duration, 4.75);

    scheduler.reset();
    final seek = scheduler.schedule(
      startMs: 12000,
      durationMs: 12000,
      positionSeconds: 12.05,
      earliestWhen: 3.0,
      followPrevious: true,
      nowWhen: 3.0,
    )!;
    expect(seek.offset, closeTo(0.05, 1e-9));
    expect(seek.duration, closeTo(11.95, 1e-9));
  });

  test('a window already past the playhead schedules nothing', () {
    final scheduler = PreviewAudioScheduler();
    expect(
      scheduler.schedule(
        startMs: 0,
        durationMs: 6000,
        positionSeconds: 6.01,
        earliestWhen: 1.0,
        followPrevious: false,
        nowWhen: 1.0,
      ),
      isNull,
    );
  });
}
