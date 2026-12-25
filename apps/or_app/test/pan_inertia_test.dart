import 'package:flutter_test/flutter_test.dart';
import 'package:or_app/support/pan_inertia.dart';

void main() {
  test('velocity uses the recent sliding window and clamps a wild fling', () {
    final sampler = PanVelocitySampler();
    // An old fast movement far outside the 100 ms window must not leak in.
    sampler.add(Duration.zero, Offset.zero);
    sampler.add(const Duration(milliseconds: 10), const Offset(5000, 0));
    for (var i = 0; i < 6; i++) {
      sampler.add(Duration(milliseconds: 300 + i * 20), Offset(i * 20.0, 0));
    }
    final velocity = sampler.velocity(now: const Duration(milliseconds: 420));
    // 20 px per 20 ms = 1000 px/s.
    expect(velocity.dx, closeTo(1000, 1));
    expect(velocity.dy, 0);

    final clampSampler = PanVelocitySampler();
    clampSampler.add(Duration.zero, Offset.zero);
    clampSampler.add(const Duration(milliseconds: 10), const Offset(10000, 0));
    final clamped = clampSampler.velocity(
      now: const Duration(milliseconds: 20),
    );
    expect(clamped.dx, lessThanOrEqualTo(maxPanVelocity));
    expect(clamped.dx, greaterThan(0));

    // A release long after the last move is a stop, not a fling.
    expect(
      clampSampler.velocity(now: const Duration(milliseconds: 500)),
      Offset.zero,
    );
  });

  test('a short pause does not erase a release within the window', () {
    final sampler = PanVelocitySampler();
    sampler.add(const Duration(milliseconds: 20), Offset.zero);
    sampler.add(const Duration(milliseconds: 60), const Offset(-50, 0));
    sampler.add(const Duration(milliseconds: 100), const Offset(-90, 0));
    final velocity = sampler.velocity(now: const Duration(milliseconds: 120));
    expect(velocity.dx, lessThan(-500));
  });

  test('fewer than two samples produces no fling velocity', () {
    final sampler = PanVelocitySampler();
    expect(sampler.velocity(), Offset.zero);
    sampler.add(Duration.zero, const Offset(10, 10));
    expect(sampler.velocity(), Offset.zero);
  });
}
