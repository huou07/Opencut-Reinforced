import 'package:flutter_test/flutter_test.dart';
import 'package:or_app/screens/curve_editor.dart';

/// The editor draws its own monotone cubic, because a paint callback cannot call
/// the Rust sampler per pixel. These tests hold it to the same answers the engine
/// gives, so the graph a person drags is the curve the renderer applies.
void main() {
  test('an untouched curve is the diagonal', () {
    final points = parseCurvePoints('');
    expect(points, const [
      ProjectCurvePoint(input: 0, output: 0),
      ProjectCurvePoint(input: 255, output: 255),
    ]);
    expect(curvePointsAreIdentity(points), isTrue);
    expect(formatCurvePoints(points), '0:0,255:255');
  });

  test(
    'a shaped curve is not the identity and reads back as it was written',
    () {
      final points = parseCurvePoints('0:0, 128:150 ,255:255');
      expect(points.length, 3);
      expect(points[1], const ProjectCurvePoint(input: 128, output: 150));
      expect(curvePointsAreIdentity(points), isFalse);
      expect(formatCurvePoints(points), '0:0,128:150,255:255');
    },
  );

  test('a midpoint lifts the middle without moving the ends', () {
    final points = parseCurvePoints('0:0,128:150,255:255');
    expect(_sample(points, 0), 0);
    expect(_sample(points, 255), 255);
    expect(_sample(points, 128), 150);
    // The curve rises across its whole span: a monotone interpolant cannot dip
    // below a level it has already passed.
    var previous = -1;
    for (var level = 0; level <= 255; level++) {
      final value = _sample(points, level);
      expect(value, greaterThanOrEqualTo(previous));
      previous = value;
    }
  });

  test('the graph and the engine agree at every level', () {
    // The painter re-implements the cubic because a paint callback cannot call
    // Rust per pixel. A drift between the two would show a shape the export does
    // not draw, so the sampled answers are pinned here: these are the numbers
    // `crates/or_core/src/tone_curve.rs` gives for the same points.
    final points = parseCurvePoints('0:0,64:90,128:150,192:210,255:255');
    const expected = {
      0: 0,
      32: 47,
      64: 90,
      96: 122,
      128: 150,
      192: 210,
      224: 234,
      255: 255,
    };
    for (final entry in expected.entries) {
      expect(
        _sample(points, entry.key),
        entry.value,
        reason: 'level ${entry.key}',
      );
    }
  });

  test('a symmetric three-point curve is symmetric about its middle', () {
    // 16,128,240 mapped to 16,126,240: the engine's own arithmetic gives 126 at
    // the midpoint, and a painter that answered 142 would be drawing a different
    // curve from the one applied.
    final points = parseCurvePoints('16:16,128:126,240:240');
    expect(_sample(points, 128), 126);
    final low = _sample(points, 72) - 72;
    final high = 184 - _sample(points, 184);
    expect((low - high).abs(), lessThanOrEqualTo(2));
  });

  test('a malformed pair is skipped rather than crashing the panel', () {
    final points = parseCurvePoints('0:0, nonsense, 300:5, 255:255');
    expect(points, const [
      ProjectCurvePoint(input: 0, output: 0),
      ProjectCurvePoint(input: 255, output: 255),
    ]);
  });

  test('points are sorted even when the text is not', () {
    final points = parseCurvePoints('255:255,128:150,0:0');
    expect(points.map((point) => point.input), [0, 128, 255]);
  });
}

/// The painter's sampler, which is what the graph is drawn from.
int _sample(List<ProjectCurvePoint> points, int input) =>
    CurveEditorSampler.sample(points, input);
