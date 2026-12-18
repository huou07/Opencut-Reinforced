import 'dart:convert';
import 'dart:math' as math;
import 'dart:ui' show Offset, Size;

/// Exact rational time as stored in a MotionScene.
class MotionRational {
  const MotionRational(this.numerator, this.denominator);

  factory MotionRational.fromJson(Object? value) {
    if (value is Map) {
      final n = value['numerator'];
      final d = value['denominator'];
      if (n is num && d is num && d != 0) {
        return MotionRational(n.toInt(), d.toInt());
      }
    }
    return const MotionRational(0, 1);
  }

  factory MotionRational.fromSeconds(double seconds) {
    final clamped = seconds.isFinite ? seconds : 0.0;
    return MotionRational((clamped * 1000).round(), 1000);
  }

  final int numerator;
  final int denominator;

  double get seconds => denominator == 0 ? 0 : numerator / denominator;

  Map<String, Object?> toJson() => {
    'numerator': numerator,
    'denominator': denominator,
  };
}

const motionProperties = [
  ('translation_x', 'Translation X'),
  ('translation_y', 'Translation Y'),
  ('scale', 'Scale'),
  ('rotation', 'Rotation'),
  ('opacity', 'Opacity'),
  ('width', 'Width'),
  ('height', 'Height'),
];

const motionEasings = [
  ('linear', 'Linear'),
  ('ease_in', 'Ease in'),
  ('ease_out', 'Ease out'),
  ('ease_in_out', 'Ease in/out'),
  ('ease_out_back', 'Overshoot'),
  ('ease_out_bounce', 'Bounce'),
  ('hold', 'Hold'),
];

String motionPropertyLabel(String property) {
  for (final entry in motionProperties) {
    if (entry.$1 == property) return entry.$2;
  }
  return property;
}

String motionEasingLabel(String easing) {
  for (final entry in motionEasings) {
    if (entry.$1 == easing) return entry.$2;
  }
  return easing;
}

List<double>? _parseCurve(Object? raw) {
  if (raw is! List || raw.length != 4) return null;
  final values = <double>[];
  for (final item in raw) {
    if (item is! num || !item.toDouble().isFinite) return null;
    values.add(item.toDouble());
  }
  if (values[0] < 0 || values[0] > 1 || values[2] < 0 || values[2] > 1) {
    return null;
  }
  return values;
}

/// `ease_curve` at `progress`, matching `or_motion::ease_curve`: bisection on
/// time and the cubic value, so preview and renderer read the same number.
double motionEaseCurve(List<double> curve, double progress) {
  final p = progress.clamp(0.0, 1.0);
  if (p <= 0) return 0;
  if (p >= 1) return 1;
  final p1x = curve[0], p1y = curve[1], p2x = curve[2], p2y = curve[3];
  double bezier(double first, double second, double t) {
    final inverse = 1 - t;
    return 3 * inverse * inverse * t * first +
        3 * inverse * t * t * second +
        t * t * t;
  }

  var low = 0.0;
  var high = 1.0;
  for (var i = 0; i < 60; i++) {
    final middle = 0.5 * (low + high);
    if (bezier(p1x, p2x, middle) < p) {
      low = middle;
    } else {
      high = middle;
    }
  }
  return bezier(p1y, p2y, 0.5 * (low + high));
}

/// The locked easing set, mirroring `or_motion::ease`.
double motionEase(String easing, double progress) {
  final p = progress.clamp(0.0, 1.0);
  switch (easing) {
    case 'hold':
      return p >= 1 ? 1 : 0;
    case 'ease_in':
      return p * p;
    case 'ease_out':
      return 1 - (1 - p) * (1 - p);
    case 'ease_in_out':
      return p < 0.5 ? 2 * p * p : 1 - 2 * (1 - p) * (1 - p);
    case 'ease_out_back':
      const c1 = 1.70158;
      const c3 = c1 + 1;
      final shifted = p - 1;
      return 1 + c3 * shifted * shifted * shifted + c1 * shifted * shifted;
    case 'ease_out_bounce':
      const n1 = 7.5625;
      const d1 = 2.75;
      if (p < 1 / d1) return n1 * p * p;
      if (p < 2 / d1) {
        final shifted = p - 1.5 / d1;
        return n1 * shifted * shifted + 0.75;
      }
      if (p < 2.5 / d1) {
        final shifted = p - 2.25 / d1;
        return n1 * shifted * shifted + 0.9375;
      }
      final shifted = p - 2.625 / d1;
      return n1 * shifted * shifted + 0.984375;
    case 'linear':
    default:
      return p;
  }
}

/// The default control points the graph starts from when a named easing is
/// turned into an editable curve. They approximate ease-in-out.
const motionDefaultEasingCurve = <double>[0.42, 0.0, 0.58, 1.0];

class MotionCurveKey {
  const MotionCurveKey({
    required this.at,
    required this.value,
    this.easing,
    this.easingCurve,
  });

  factory MotionCurveKey.fromJson(Map<String, Object?> json) => MotionCurveKey(
    at: MotionRational.fromJson(json['at']),
    value: (json['value'] as num?)?.toDouble() ?? 0,
    easing: json['easing'] is String ? json['easing'] as String : null,
    easingCurve: _parseCurve(json['easing_curve']),
  );

  final MotionRational at;
  final double value;
  final String? easing;
  final List<double>? easingCurve;

  double get seconds => at.seconds;

  MotionCurveKey copyWith({
    MotionRational? at,
    double? value,
    Object? easing = _keep,
    Object? easingCurve = _keep,
  }) => MotionCurveKey(
    at: at ?? this.at,
    value: value ?? this.value,
    easing: identical(easing, _keep) ? this.easing : easing as String?,
    easingCurve: identical(easingCurve, _keep)
        ? this.easingCurve
        : easingCurve as List<double>?,
  );

  Map<String, Object?> toJson() => {
    'at': at.toJson(),
    'value': value,
    if (easing != null) 'easing': easing,
    if (easingCurve != null) 'easing_curve': easingCurve,
  };
}

const _keep = Object();

class MotionAnimationCurve {
  const MotionAnimationCurve({
    required this.nodeId,
    required this.property,
    required this.keyframes,
    this.easing = 'linear',
    this.easingCurve,
  });

  factory MotionAnimationCurve.fromJson(Map<String, Object?> json) =>
      MotionAnimationCurve(
        nodeId: (json['node_id'] as String?) ?? '',
        property: (json['property'] as String?) ?? 'opacity',
        keyframes: [
          for (final key in (json['keyframes'] as List? ?? const []))
            if (key is Map) MotionCurveKey.fromJson(_map(key)),
        ],
        easing: (json['easing'] as String?) ?? 'linear',
        easingCurve: _parseCurve(json['easing_curve']),
      );

  final String nodeId;
  final String property;
  final List<MotionCurveKey> keyframes;
  final String easing;
  final List<double>? easingCurve;

  String get id => 'animation:$nodeId:$property';

  String get label => '$nodeId · ${motionPropertyLabel(property)}';

  String effectiveEasing(int segment) {
    if (segment < 0 || segment >= keyframes.length) return easing;
    return keyframes[segment].easing ?? easing;
  }

  List<double>? effectiveCurve(int segment) {
    if (segment < 0 || segment >= keyframes.length) return easingCurve;
    return keyframes[segment].easingCurve ?? easingCurve;
  }

  MotionAnimationCurve copyWith({
    List<MotionCurveKey>? keyframes,
    String? easing,
    List<double>? easingCurve,
    bool clearEasingCurve = false,
  }) => MotionAnimationCurve(
    nodeId: nodeId,
    property: property,
    keyframes: keyframes ?? this.keyframes,
    easing: easing ?? this.easing,
    easingCurve: clearEasingCurve ? null : (easingCurve ?? this.easingCurve),
  );

  double sampleAt(double seconds) {
    if (keyframes.isEmpty) return 0;
    if (seconds <= keyframes.first.seconds) return keyframes.first.value;
    if (seconds >= keyframes.last.seconds) return keyframes.last.value;
    for (var i = 0; i + 1 < keyframes.length; i++) {
      final start = keyframes[i];
      final end = keyframes[i + 1];
      if (seconds >= start.seconds && seconds <= end.seconds) {
        final span = end.seconds - start.seconds;
        if (span <= 0) return start.value;
        final progress = ((seconds - start.seconds) / span).clamp(0.0, 1.0);
        final curve = effectiveCurve(i);
        final eased = curve != null
            ? motionEaseCurve(curve, progress)
            : motionEase(effectiveEasing(i), progress);
        return start.value + (end.value - start.value) * eased;
      }
    }
    return keyframes.last.value;
  }

  Map<String, Object?> toJson() => {
    'node_id': nodeId,
    'property': property,
    'keyframes': [for (final key in keyframes) key.toJson()],
    'easing': easing,
    if (easingCurve != null) 'easing_curve': easingCurve,
  };
}

class MotionCameraKey {
  const MotionCameraKey({
    required this.at,
    this.panX = 0,
    this.panY = 0,
    this.zoom = 1,
    this.rotationDegrees = 0,
  });

  factory MotionCameraKey.fromJson(Map<String, Object?> json) =>
      MotionCameraKey(
        at: MotionRational.fromJson(json['at']),
        panX: (json['pan_x'] as num?)?.toDouble() ?? 0,
        panY: (json['pan_y'] as num?)?.toDouble() ?? 0,
        zoom: (json['zoom'] as num?)?.toDouble() ?? 1,
        rotationDegrees: (json['rotation_degrees'] as num?)?.toDouble() ?? 0,
      );

  final MotionRational at;
  final double panX;
  final double panY;
  final double zoom;
  final double rotationDegrees;

  double get seconds => at.seconds;

  double channel(String name) => switch (name) {
    'pan_x' => panX,
    'pan_y' => panY,
    'zoom' => zoom,
    'rotation_degrees' => rotationDegrees,
    _ => zoom,
  };

  MotionCameraKey withChannel(String name, double value) => MotionCameraKey(
    at: at,
    panX: name == 'pan_x' ? value : panX,
    panY: name == 'pan_y' ? value : panY,
    zoom: name == 'zoom' ? value : zoom,
    rotationDegrees: name == 'rotation_degrees' ? value : rotationDegrees,
  );

  MotionCameraKey copyWith({
    MotionRational? at,
    double? panX,
    double? panY,
    double? zoom,
    double? rotationDegrees,
  }) => MotionCameraKey(
    at: at ?? this.at,
    panX: panX ?? this.panX,
    panY: panY ?? this.panY,
    zoom: zoom ?? this.zoom,
    rotationDegrees: rotationDegrees ?? this.rotationDegrees,
  );

  Map<String, Object?> toJson() => {
    'at': at.toJson(),
    'pan_x': panX,
    'pan_y': panY,
    'zoom': zoom,
    'rotation_degrees': rotationDegrees,
  };
}

const motionCameraChannels = [
  ('zoom', 'Zoom'),
  ('pan_x', 'Pan X'),
  ('pan_y', 'Pan Y'),
  ('rotation_degrees', 'Rotation'),
];

class MotionCameraCurve {
  const MotionCameraCurve({
    required this.keyframes,
    this.easing = 'linear',
    this.easingCurve,
  });

  factory MotionCameraCurve.fromJson(Map<String, Object?> json) =>
      MotionCameraCurve(
        keyframes: [
          for (final key in (json['keyframes'] as List? ?? const []))
            if (key is Map) MotionCameraKey.fromJson(_map(key)),
        ],
        easing: (json['easing'] as String?) ?? 'linear',
        easingCurve: _parseCurve(json['easing_curve']),
      );

  final List<MotionCameraKey> keyframes;
  final String easing;
  final List<double>? easingCurve;

  MotionCameraCurve copyWith({
    List<MotionCameraKey>? keyframes,
    String? easing,
    List<double>? easingCurve,
    bool clearEasingCurve = false,
  }) => MotionCameraCurve(
    keyframes: keyframes ?? this.keyframes,
    easing: easing ?? this.easing,
    easingCurve: clearEasingCurve ? null : (easingCurve ?? this.easingCurve),
  );

  double sampleChannel(String channel, double seconds) {
    if (keyframes.isEmpty) return channel == 'zoom' ? 1 : 0;
    if (seconds <= keyframes.first.seconds) {
      return keyframes.first.channel(channel);
    }
    if (seconds >= keyframes.last.seconds) {
      return keyframes.last.channel(channel);
    }
    for (var i = 0; i + 1 < keyframes.length; i++) {
      final start = keyframes[i];
      final end = keyframes[i + 1];
      if (seconds >= start.seconds && seconds <= end.seconds) {
        final span = end.seconds - start.seconds;
        if (span <= 0) return start.channel(channel);
        final progress = ((seconds - start.seconds) / span).clamp(0.0, 1.0);
        final eased = easingCurve != null
            ? motionEaseCurve(easingCurve!, progress)
            : motionEase(easing, progress);
        final from = start.channel(channel);
        final to = end.channel(channel);
        return from + (to - from) * eased;
      }
    }
    return keyframes.last.channel(channel);
  }

  Map<String, Object?> toJson() => {
    'keyframes': [for (final key in keyframes) key.toJson()],
    'easing': easing,
    if (easingCurve != null) 'easing_curve': easingCurve,
  };
}

class MotionSceneCurves {
  const MotionSceneCurves({
    required this.durationSeconds,
    required this.animations,
    this.camera,
  });

  factory MotionSceneCurves.parse(String? sceneJson) {
    if (sceneJson == null || sceneJson.trim().isEmpty) {
      return const MotionSceneCurves(durationSeconds: 3, animations: []);
    }
    try {
      final decoded = jsonDecode(sceneJson);
      if (decoded is! Map) {
        return const MotionSceneCurves(durationSeconds: 3, animations: []);
      }
      final duration = MotionRational.fromJson(decoded['duration']).seconds;
      final animations = <MotionAnimationCurve>[];
      for (final item in (decoded['animations'] as List? ?? const [])) {
        if (item is Map) {
          animations.add(MotionAnimationCurve.fromJson(_map(item)));
        }
      }
      final cameraRaw = decoded['camera'];
      return MotionSceneCurves(
        durationSeconds: duration > 0 ? duration : 3,
        animations: animations,
        camera: cameraRaw is Map
            ? MotionCameraCurve.fromJson(_map(cameraRaw))
            : null,
      );
    } catch (_) {
      return const MotionSceneCurves(durationSeconds: 3, animations: []);
    }
  }

  final double durationSeconds;
  final List<MotionAnimationCurve> animations;
  final MotionCameraCurve? camera;

  MotionAnimationCurve? animationFor(String nodeId, String property) {
    for (final animation in animations) {
      if (animation.nodeId == nodeId && animation.property == property) {
        return animation;
      }
    }
    return null;
  }
}

Map<String, Object?> _map(Map raw) => {
  for (final entry in raw.entries) entry.key.toString(): entry.value,
};

/// A point in the cubic easing handle box, in 0..1 progress space.
Offset motionCurveHandlePoint(List<double> curve, int handle) {
  if (handle == 0) return Offset(curve[0], curve[1]);
  return Offset(curve[2], curve[3]);
}

/// Converts a pointer in a 0..1 easing box (`y` grows downward on screen) to the
/// control point's mathematical coordinates.
List<double> motionCurveWithHandle(
  List<double> curve,
  int handle,
  Offset local,
  Size size, {
  double minY = -1,
  double maxY = 2,
}) {
  final x = (local.dx / size.width).clamp(0.0, 1.0);
  final y = maxY - (local.dy / size.height) * (maxY - minY);
  final next = [...curve];
  if (handle == 0) {
    next[0] = x;
    next[1] = y;
  } else {
    next[2] = x;
    next[3] = y;
  }
  return next;
}

/// The value bounds a graph should use for a property.
({double min, double max}) motionPropertyRange(String property) =>
    switch (property) {
      'opacity' => (min: 0, max: 1),
      'scale' => (min: 0, max: 2.5),
      'rotation' => (min: -180, max: 180),
      'width' || 'height' => (min: 0, max: 1000),
      _ => (min: -100, max: 100),
    };

double motionCameraChannelRangeMin(String channel) => switch (channel) {
  'zoom' => 0.25,
  'rotation_degrees' => -180,
  _ => -300,
};

double motionCameraChannelRangeMax(String channel) => switch (channel) {
  'zoom' => 4,
  'rotation_degrees' => 180,
  _ => 300,
};

/// Parses RGB from a MotionColor map; used when drawing a curve graph swatch.
int? motionColorRgb(Object? raw) {
  if (raw is! Map) return null;
  final r = (raw['red'] as num?)?.toInt();
  final g = (raw['green'] as num?)?.toInt();
  final b = (raw['blue'] as num?)?.toInt();
  if (r == null || g == null || b == null) return null;
  return (r.clamp(0, 255) << 16) | (g.clamp(0, 255) << 8) | b.clamp(0, 255);
}

/// A default value for a property on a node, used when creating a new track.
double motionDefaultPropertyValue(
  String property, {
  double width = 0,
  double height = 0,
}) => switch (property) {
  'opacity' => 1,
  'scale' => 1,
  'width' => width > 0 ? width : 100,
  'height' => height > 0 ? height : 100,
  _ => 0,
};

double clampMotionProperty(String property, double value) {
  final range = motionPropertyRange(property);
  return value.clamp(range.min, range.max).toDouble();
}

double clampMotionCameraChannel(String channel, double value) => value
    .clamp(
      motionCameraChannelRangeMin(channel),
      motionCameraChannelRangeMax(channel),
    )
    .toDouble();

/// Rounds a double for a readable label.
String motionCurveReadout(double value) {
  if ((value - value.roundToDouble()).abs() < 0.0005) {
    return value.round().toString();
  }
  return value.toStringAsFixed(2);
}

/// The value of a cubic Bézier at a progress, for a small preview path.
Offset motionCurvePreviewPoint(List<double> curve, double progress) {
  final x = progress;
  double bezier(double a, double b, double p) {
    final inv = 1 - p;
    return 3 * inv * inv * p * a + 3 * inv * p * p * b + p * p * p;
  }

  // Find t for the requested x so the preview plots the same curve the engine
  // evaluates.
  var low = 0.0;
  var high = 1.0;
  for (var i = 0; i < 40; i++) {
    final mid = 0.5 * (low + high);
    if (bezier(curve[0], curve[2], mid) < progress) {
      low = mid;
    } else {
      high = mid;
    }
  }
  return Offset(x, bezier(curve[1], curve[3], 0.5 * (low + high)));
}

/// Picks a stable graph range around the values.
({double min, double max}) motionDataRange(
  List<double> values, {
  double minimumSpan = 0.2,
}) {
  if (values.isEmpty) return (min: 0, max: 1);
  var low = values.reduce(math.min);
  var high = values.reduce(math.max);
  if ((high - low).abs() < minimumSpan) {
    final middle = (high + low) / 2;
    low = middle - minimumSpan / 2;
    high = middle + minimumSpan / 2;
  }
  final pad = (high - low) * 0.15;
  return (min: low - pad, max: high + pad);
}
