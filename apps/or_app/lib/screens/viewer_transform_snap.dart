import 'dart:math' as math;

import 'package:flutter/widgets.dart';

import '../project/project_gateway.dart';
import 'viewer_overlay_geometry.dart';

/// Magnetically snaps a viewer transform while keeping the raw gesture value
/// separate from the value that is drawn.
///
/// Every gesture frame computes a raw transform from the snapshot taken at
/// pointer-down plus the total pointer delta, then asks this snapper for a
/// display transform. The snapper never feeds its own snapped output back into
/// the next frame: the lock only remembers which guide line caught the raw
/// value, so dragging past [releaseDistance] leaves the guide smoothly instead
/// of pinning the asset to it.
class ViewerTransformSnapper {
  ViewerTransformSnapper({
    this.snapDistance = 8,
    this.releaseDistance = 10,
    this.rotationStepDegrees = 15,
    this.rotationSnapDegrees = 5,
    this.rotationReleaseDegrees = 6,
  }) : assert(releaseDistance >= snapDistance),
       assert(rotationReleaseDegrees >= rotationSnapDegrees);

  /// How close, in display pixels, a feature must be to a guide line to snap.
  final double snapDistance;

  /// How far the raw feature must travel past the guide before the snap breaks.
  ///
  /// A small hysteresis stops flicker at the threshold while still releasing
  /// within a couple of pixels of continued movement.
  final double releaseDistance;

  /// Angle grid for rotation snapping (includes 0, 45, 90, 180, 270 degrees).
  final double rotationStepDegrees;
  final double rotationSnapDegrees;
  final double rotationReleaseDegrees;

  _AxisLock? _moveX;
  _AxisLock? _moveY;
  _AxisLock? _resizeX;
  _AxisLock? _resizeY;
  double? _rotationTarget;

  void reset() {
    _moveX = null;
    _moveY = null;
    _resizeX = null;
    _resizeY = null;
    _rotationTarget = null;
  }

  /// Snap a move against the canvas and any other clip bounds, all in display
  /// coordinates. [baseRect] is the untransformed clip rect in display pixels.
  ViewerTransformSnapResult snapMove({
    required ProjectTimelineVisualSettings raw,
    required Rect baseRect,
    required Size display,
    List<Rect> otherBounds = const [],
    bool bypass = false,
  }) {
    if (bypass || display.width <= 0 || display.height <= 0) {
      _moveX = null;
      _moveY = null;
      return ViewerTransformSnapResult(settings: raw);
    }
    final corners = transformCorners(baseRect, display, raw);
    final bounds = boundingRectOf(corners);
    final featuresX = [bounds.left, bounds.center.dx, bounds.right];
    final featuresY = [bounds.top, bounds.center.dy, bounds.bottom];
    final targetsX = _axisTargets(
      display.width,
      otherBounds.map((rect) => [rect.left, rect.center.dx, rect.right]),
    );
    final targetsY = _axisTargets(
      display.height,
      otherBounds.map((rect) => [rect.top, rect.center.dy, rect.bottom]),
    );
    final x = _snapFeature(
      raw.xMilliCanvas.toDouble(),
      featuresX,
      targetsX,
      _moveX,
      1000 / display.width,
      display.width / 2000,
    );
    final y = _snapFeature(
      raw.yMilliCanvas.toDouble(),
      featuresY,
      targetsY,
      _moveY,
      1000 / display.height,
      display.height / 2000,
    );
    _moveX = x.lock;
    _moveY = y.lock;
    return ViewerTransformSnapResult(
      settings: withTransform(
        raw,
        xMilliCanvas: x.adjusted,
        yMilliCanvas: y.adjusted,
      ),
      guideX: x.guide,
      guideY: y.guide,
    );
  }

  /// Snap a corner-resize. [rawCorner] is the dragged base corner shifted by the
  /// total pointer delta in display pixels; the snapped corner is what feeds the
  /// scale factor, so the asset tracks the pointer once the snap releases.
  ViewerTransformSnapResult snapResize({
    required ProjectTimelineVisualSettings base,
    required Offset rawCorner,
    required Offset anchor,
    required double startDistance,
    required Size display,
    List<Rect> otherBounds = const [],
    bool bypass = false,
  }) {
    if (bypass || display.width <= 0 || display.height <= 0) {
      _resizeX = null;
      _resizeY = null;
    } else {
      final targetsX = _axisTargets(
        display.width,
        otherBounds.map((rect) => [rect.left, rect.center.dx, rect.right]),
      );
      final targetsY = _axisTargets(
        display.height,
        otherBounds.map((rect) => [rect.top, rect.center.dy, rect.bottom]),
      );
      final x = _snapCoordinate(
        rawCorner.dx,
        targetsX,
        _resizeX,
        display.width / 2000,
      );
      final y = _snapCoordinate(
        rawCorner.dy,
        targetsY,
        _resizeY,
        display.height / 2000,
      );
      _resizeX = x.lock;
      _resizeY = y.lock;
      final corner = Offset(x.value, y.value);
      final factor = math.max(
        (corner - anchor).distance / math.max(startDistance, 1),
        0.001,
      );
      final scaleX = (base.scaleXMilli * factor)
          .clamp(1.0, 8000.0)
          .round()
          .toDouble();
      final scaleY = (base.scaleYMilli * factor)
          .clamp(1.0, 8000.0)
          .round()
          .toDouble();
      return ViewerTransformSnapResult(
        settings: withTransform(base, scaleXMilli: scaleX, scaleYMilli: scaleY),
        guideX: x.guide,
        guideY: y.guide,
      );
    }
    final factor = math.max(
      (rawCorner - anchor).distance / math.max(startDistance, 1),
      0.001,
    );
    final scaleX = (base.scaleXMilli * factor)
        .clamp(1.0, 8000.0)
        .round()
        .toDouble();
    final scaleY = (base.scaleYMilli * factor)
        .clamp(1.0, 8000.0)
        .round()
        .toDouble();
    return ViewerTransformSnapResult(
      settings: withTransform(base, scaleXMilli: scaleX, scaleYMilli: scaleY),
    );
  }

  /// Snap a raw rotation in degrees to the angle grid.
  double snapRotation({required double rawDegrees, bool bypass = false}) {
    if (bypass) {
      _rotationTarget = null;
      return rawDegrees;
    }
    double? target;
    final locked = _rotationTarget;
    if (locked != null &&
        (rawDegrees - locked).abs() <= rotationReleaseDegrees) {
      target = locked;
    } else {
      final nearest =
          (rawDegrees / rotationStepDegrees).round() * rotationStepDegrees;
      if ((rawDegrees - nearest).abs() <= rotationSnapDegrees) {
        target = nearest;
      }
    }
    _rotationTarget = target;
    return target ?? rawDegrees;
  }

  List<double> _axisTargets(
    double extent,
    Iterable<List<double>> otherFeatures,
  ) {
    final targets = <double>[0, extent / 2, extent];
    for (final features in otherFeatures) {
      targets.addAll(features);
    }
    targets.sort();
    return targets;
  }

  _FeatureSnap _snapFeature(
    double rawAxisValue,
    List<double> features,
    List<double> targets,
    _AxisLock? lock,
    double milliPerPixel,
    double roundingTolerance,
  ) {
    if (lock != null && lock.featureIndex >= 0 && lock.featureIndex < 3) {
      final feature = features[lock.featureIndex];
      if ((feature - lock.target).abs() <=
          releaseDistance + roundingTolerance) {
        return _FeatureSnap(
          adjusted: rawAxisValue + (lock.target - feature) * milliPerPixel,
          guide: lock.target,
          lock: lock,
        );
      }
    }
    var bestDistance = double.infinity;
    int? bestFeature;
    double? bestTarget;
    for (var index = 0; index < features.length; index++) {
      final feature = features[index];
      for (final target in targets) {
        final distance = (feature - target).abs();
        if (distance < bestDistance) {
          bestDistance = distance;
          bestFeature = index;
          bestTarget = target;
        }
      }
    }
    if (bestFeature == null ||
        bestTarget == null ||
        bestDistance > snapDistance + roundingTolerance) {
      return _FeatureSnap(adjusted: rawAxisValue, lock: null);
    }
    return _FeatureSnap(
      adjusted:
          rawAxisValue + (bestTarget - features[bestFeature]) * milliPerPixel,
      guide: bestTarget,
      lock: _AxisLock(bestFeature, bestTarget),
    );
  }

  _CoordSnap _snapCoordinate(
    double rawValue,
    List<double> targets,
    _AxisLock? lock,
    double roundingTolerance,
  ) {
    if (lock != null &&
        (rawValue - lock.target).abs() <= releaseDistance + roundingTolerance) {
      return _CoordSnap(lock.target, lock.target, lock);
    }
    var bestDistance = double.infinity;
    double? bestTarget;
    for (final target in targets) {
      final distance = (rawValue - target).abs();
      if (distance < bestDistance) {
        bestDistance = distance;
        bestTarget = target;
      }
    }
    if (bestTarget == null || bestDistance > snapDistance + roundingTolerance) {
      return _CoordSnap(rawValue, null, null);
    }
    return _CoordSnap(bestTarget, bestTarget, _AxisLock(0, bestTarget));
  }
}

class ViewerTransformSnapResult {
  const ViewerTransformSnapResult({
    required this.settings,
    this.guideX,
    this.guideY,
  });

  final ProjectTimelineVisualSettings settings;

  /// Display coordinate of the active vertical/horizontal guide, or null.
  final double? guideX;
  final double? guideY;

  bool get snappedX => guideX != null;
  bool get snappedY => guideY != null;
}

class _AxisLock {
  const _AxisLock(this.featureIndex, this.target);

  final int featureIndex;
  final double target;
}

class _FeatureSnap {
  const _FeatureSnap({required this.adjusted, this.guide, this.lock});

  final double adjusted;
  final double? guide;
  final _AxisLock? lock;
}

class _CoordSnap {
  const _CoordSnap(this.value, this.guide, this.lock);

  final double value;
  final double? guide;
  final _AxisLock? lock;
}
