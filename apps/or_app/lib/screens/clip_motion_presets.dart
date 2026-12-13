import 'dart:math' as math;

import '../project/project_gateway.dart';

/// One-tap motion built from ordinary keyframes.
///
/// A preset is only a starting point: it writes the same animation command the
/// manual controls use, so the result can be edited or cleared afterwards and
/// the project file stores keyframes, not a preset name.
class MotionPreset {
  const MotionPreset({
    required this.wire,
    required this.label,
    required this.build,
  });

  /// Stable identifier for tests and widget keys.
  final String wire;
  final String label;

  /// `current` keeps the channels the preset does not touch, `span` is how long
  /// the animation lasts, `delay` moves it later from the clip's own start, and
  /// `clipSeconds` is the clip's whole length, which an exit needs in order to
  /// place its last keyframe on the clip's own end.
  final ProjectClipAnimation Function(
    ProjectClipAnimation current, {
    required double span,
    required double delay,
    required double clipSeconds,
  })
  build;
}

/// The entrance presets the inspector offers and the stagger action repeats.
const List<MotionPreset> motionPresets = [
  MotionPreset(wire: 'fade-in', label: 'Fade in', build: fadeInMotion),
  MotionPreset(wire: 'slide-up', label: 'Slide up', build: slideUpMotion),
  MotionPreset(wire: 'zoom-in', label: 'Zoom in', build: zoomInMotion),
  MotionPreset(wire: 'pop', label: 'Pop', build: popMotion),
];

/// The exits the inspector offers beside the entrances. An exit reads the clip's
/// own length, so its last keyframe lands on the clip's end rather than a fixed
/// offset: a 0.4 s fade on a 12 s clip leaves 11.6 s untouched.
const List<MotionPreset> motionExitPresets = [
  MotionPreset(wire: 'fade-out', label: 'Fade out', build: fadeOutMotion),
  MotionPreset(wire: 'zoom-out', label: 'Zoom out', build: zoomOutMotion),
  MotionPreset(wire: 'slide-down', label: 'Slide down', build: slideDownMotion),
];

/// A keyframe at [at] seconds from the clip start, in the millisecond basis the
/// animation view accepts.
ProjectKeyframe motionKeyframe(
  double at,
  int value,
  ProjectKeyframeEasing easing,
) => ProjectKeyframe(at: motionTime(at), value: value, easing: easing);

ProjectRationalTime motionTime(double seconds) =>
    ProjectRationalTime(BigInt.from((seconds * 1000).round()), 1000);

/// The entrance length that fits a clip, short enough to read on a cut and long
/// enough not to be a single-frame flash.
double motionSpanFor(double clipDurationSeconds) =>
    clipDurationSeconds.clamp(minimumStaggerSpan, maximumStaggerSpan);

/// The shortest entrance worth writing: below this the value never visibly
/// travels, so a stagger skips the clip instead of writing a stutter.
const double minimumStaggerSpan = 0.05;

/// The longest entrance a preset uses even on a long clip.
const double maximumStaggerSpan = 0.7;

ProjectClipAnimation fadeInMotion(
  ProjectClipAnimation current, {
  required double span,
  required double delay,
  required double clipSeconds,
}) => current.copyWith(
  opacityBasisPoints: [
    motionKeyframe(delay, 0, ProjectKeyframeEasing.easeOut),
    motionKeyframe(delay + span, 10000, ProjectKeyframeEasing.linear),
  ],
);

ProjectClipAnimation slideUpMotion(
  ProjectClipAnimation current, {
  required double span,
  required double delay,
  required double clipSeconds,
}) => current.copyWith(
  yMilliCanvas: [
    motionKeyframe(delay, 120, ProjectKeyframeEasing.easeOut),
    motionKeyframe(delay + span, 0, ProjectKeyframeEasing.linear),
  ],
);

ProjectClipAnimation zoomInMotion(
  ProjectClipAnimation current, {
  required double span,
  required double delay,
  required double clipSeconds,
}) => current.copyWith(
  scaleXMilli: [
    motionKeyframe(delay, 850, ProjectKeyframeEasing.easeOut),
    motionKeyframe(delay + span, 1000, ProjectKeyframeEasing.linear),
  ],
  scaleYMilli: [
    motionKeyframe(delay, 850, ProjectKeyframeEasing.easeOut),
    motionKeyframe(delay + span, 1000, ProjectKeyframeEasing.linear),
  ],
);

ProjectClipAnimation popMotion(
  ProjectClipAnimation current, {
  required double span,
  required double delay,
  required double clipSeconds,
}) => current.copyWith(
  scaleXMilli: [
    motionKeyframe(delay, 1000, ProjectKeyframeEasing.easeOut),
    motionKeyframe(delay + span / 2, 1120, ProjectKeyframeEasing.easeInOut),
    motionKeyframe(delay + span, 1000, ProjectKeyframeEasing.linear),
  ],
  scaleYMilli: [
    motionKeyframe(delay, 1000, ProjectKeyframeEasing.easeOut),
    motionKeyframe(delay + span / 2, 1120, ProjectKeyframeEasing.easeInOut),
    motionKeyframe(delay + span, 1000, ProjectKeyframeEasing.linear),
  ],
);

/// Where an exit starts: the last `span` of the clip, moved earlier by `delay`.
double exitStart(double clipSeconds, double span, double delay) =>
    math.max(0, clipSeconds - span - delay);

ProjectClipAnimation fadeOutMotion(
  ProjectClipAnimation current, {
  required double span,
  required double delay,
  required double clipSeconds,
}) {
  final start = exitStart(clipSeconds, span, delay);
  return current.copyWith(
    opacityBasisPoints: [
      motionKeyframe(start, 10000, ProjectKeyframeEasing.linear),
      motionKeyframe(start + span, 0, ProjectKeyframeEasing.easeIn),
    ],
  );
}

ProjectClipAnimation zoomOutMotion(
  ProjectClipAnimation current, {
  required double span,
  required double delay,
  required double clipSeconds,
}) {
  final start = exitStart(clipSeconds, span, delay);
  return current.copyWith(
    scaleXMilli: [
      motionKeyframe(start, 1000, ProjectKeyframeEasing.linear),
      motionKeyframe(start + span, 850, ProjectKeyframeEasing.easeIn),
    ],
    scaleYMilli: [
      motionKeyframe(start, 1000, ProjectKeyframeEasing.linear),
      motionKeyframe(start + span, 850, ProjectKeyframeEasing.easeIn),
    ],
  );
}

ProjectClipAnimation slideDownMotion(
  ProjectClipAnimation current, {
  required double span,
  required double delay,
  required double clipSeconds,
}) {
  final start = exitStart(clipSeconds, span, delay);
  return current.copyWith(
    yMilliCanvas: [
      motionKeyframe(start, 0, ProjectKeyframeEasing.linear),
      motionKeyframe(start + span, 120, ProjectKeyframeEasing.easeIn),
    ],
  );
}

/// The loops the inspector offers. A loop is a series of whole pulses across the
/// clip: the cycle count is chosen so the last pulse lands on the clip's end, and
/// the channel stays under the animation view's sixty-four-keyframe cap.
const List<MotionPreset> motionLoopPresets = [
  MotionPreset(wire: 'pulse-loop', label: 'Pulse loop', build: pulseLoopMotion),
];

/// One pulse's own length: short enough to read as a beat, long enough that the
/// peak is not a single frame.
const double pulseLoopPeriod = 0.7;

/// The pulse peak, in milli-units of scale.
const int pulseLoopPeak = 1120;

/// How many whole pulses fit a clip of [clipSeconds] for a given period, with
/// the count capped so the pulses stay under [maxKeyframes]. A clip shorter than
/// one period still gets one pulse, placed at its own start.
///
/// Each pulse after the first shares its start with the previous pulse's return,
/// so a pulse adds two keyframes: the run reads start 0, peak .35, return .7,
/// peak 1.05, return 1.4, and so on to the clip's end. Writing both the return
/// and the next start would put two keyframes on one instant, which the
/// animation validator refuses.
int pulseLoopCount(
  double clipSeconds, {
  double period = pulseLoopPeriod,
  int maxKeyframes = 64,
}) {
  final fits = (clipSeconds / period).floor();
  return fits.clamp(1, (maxKeyframes - 1) ~/ 2);
}

ProjectClipAnimation pulseLoopMotion(
  ProjectClipAnimation current, {
  required double span,
  required double delay,
  required double clipSeconds,
}) {
  final count = pulseLoopCount(clipSeconds);
  final period = clipSeconds > 0 ? clipSeconds / count : pulseLoopPeriod;
  // The pulses share the clip evenly and the last one's return lands on its end,
  // so a loop on a chopped clip does not end mid-beat.
  final x = <ProjectKeyframe>[];
  final y = <ProjectKeyframe>[];
  for (var i = 0; i < count; i += 1) {
    final start = delay + i * period;
    // The return of the previous pulse IS this pulse's start: one keyframe at
    // that instant, not two.
    if (i == 0) {
      x.add(motionKeyframe(start, 1000, ProjectKeyframeEasing.easeOut));
      y.add(motionKeyframe(start, 1000, ProjectKeyframeEasing.easeOut));
    }
    x.add(
      motionKeyframe(
        start + period / 2,
        pulseLoopPeak,
        ProjectKeyframeEasing.easeInOut,
      ),
    );
    x.add(motionKeyframe(start + period, 1000, ProjectKeyframeEasing.linear));
    y.add(
      motionKeyframe(
        start + period / 2,
        pulseLoopPeak,
        ProjectKeyframeEasing.easeInOut,
      ),
    );
    y.add(motionKeyframe(start + period, 1000, ProjectKeyframeEasing.linear));
  }
  return current.copyWith(scaleXMilli: x, scaleYMilli: y);
}

/// Tiles the keyframes already on a clip so the pattern runs to the clip's end.
///
/// A repeated pattern restarts at the point where the previous copy ended; a
/// mirrored one plays it backwards between copies, so two copies meet on the
/// same value and the motion does not jump at the seam. Keyframes past the clip's
/// end are dropped, and a pattern that would need more than 64 keyframes on any
/// channel leaves the clip untouched (returns null) instead of truncating motion
/// into a visible jump.
ProjectClipAnimation? loopPatternMotion(
  ProjectClipAnimation current, {
  required double clipSeconds,
  required bool mirror,
}) {
  final tracks = <List<ProjectKeyframe>>[
    current.opacityBasisPoints,
    current.xMilliCanvas,
    current.yMilliCanvas,
    current.scaleXMilli,
    current.scaleYMilli,
    current.rotationMilliDegrees,
    current.maskCentreXBasisPoints,
    current.maskCentreYBasisPoints,
    current.maskWidthBasisPoints,
    current.maskHeightBasisPoints,
    current.maskRotationMilliDegrees,
  ];
  final tiled = <List<ProjectKeyframe>>[];
  var changed = false;
  for (final track in tracks) {
    final next = _tileTrack(track, clipSeconds, mirror);
    if (next == null) return null;
    tiled.add(next);
    changed = changed || next.length != track.length;
  }
  if (!changed) return current;
  return ProjectClipAnimation(
    opacityBasisPoints: tiled[0],
    xMilliCanvas: tiled[1],
    yMilliCanvas: tiled[2],
    scaleXMilli: tiled[3],
    scaleYMilli: tiled[4],
    rotationMilliDegrees: tiled[5],
    maskCentreXBasisPoints: tiled[6],
    maskCentreYBasisPoints: tiled[7],
    maskWidthBasisPoints: tiled[8],
    maskHeightBasisPoints: tiled[9],
    maskRotationMilliDegrees: tiled[10],
  );
}

List<ProjectKeyframe>? _tileTrack(
  List<ProjectKeyframe> track,
  double clipSeconds,
  bool mirror,
) {
  if (track.length < 2) return track;
  final first = track.first.at.secondsForDisplay;
  final last = track.last.at.secondsForDisplay;
  final span = last - first;
  if (!span.isFinite || span <= 0 || !(clipSeconds > first)) return track;
  final out = <ProjectKeyframe>[];
  for (var copy = 0; copy < 4096; copy += 1) {
    final base = first + copy * span;
    if (base >= clipSeconds + 1e-9) break;
    final forwards = !mirror || copy.isEven;
    final source = forwards ? track : track.reversed;
    for (final frame in source) {
      var at =
          base +
          (forwards
              ? frame.at.secondsForDisplay - first
              : last - frame.at.secondsForDisplay);
      if (at > clipSeconds + 1e-9) continue;
      if (out.isNotEmpty && (out.last.at.secondsForDisplay - at).abs() < 1e-9) {
        // Two copies share an instant. A mirrored copy meets the previous one on
        // the same value, so the shared frame is written once; a repeated copy
        // restarts on a different value, which cannot occupy the same instant —
        // it starts a millisecond later, as a visible cut rather than an
        // illegal duplicate.
        if (out.last.value == frame.value || mirror) continue;
        at += 0.001;
        if (at > clipSeconds + 1e-9) continue;
      }
      out.add(motionKeyframe(at, frame.value, frame.easing));
    }
  }
  if (out.length < 2) return track;
  // A copy cut by the clip's end leaves the pattern mid-way: hold its last value
  // to the end so the motion stops where it reached instead of snapping back.
  if (out.last.at.secondsForDisplay < clipSeconds - 1e-9) {
    out.add(
      motionKeyframe(clipSeconds, out.last.value, ProjectKeyframeEasing.linear),
    );
  }
  if (out.length > 64) return null;
  return out;
}

/// One clip's place in a staggered entrance.
class StaggerStep {
  const StaggerStep({
    required this.clipId,
    required this.delaySeconds,
    required this.spanSeconds,
  });

  final String clipId;
  final double delaySeconds;
  final double spanSeconds;
}

/// Which clips a stagger can animate and when each one starts.
///
/// Clips are listed in the order the cascade follows. A clip that cannot hold
/// the requested delay plus a minimum entrance is skipped rather than given a
/// truncated animation that would pop in mid-clip.
class StaggerPlan {
  const StaggerPlan({required this.steps, required this.skippedClipIds});

  final List<StaggerStep> steps;
  final List<String> skippedClipIds;

  bool get isEmpty => steps.isEmpty;
  int get clipCount => steps.length + skippedClipIds.length;
}

/// Spreads one entrance across clips in timeline order.
///
/// The offset is counted from each clip's own start, so the cascade reads the
/// same whether the clips are adjacent or on separate tracks.
StaggerPlan planStagger({
  required List<String> orderedClipIds,
  required List<double> durationsSeconds,
  required double delaySeconds,
}) {
  assert(orderedClipIds.length == durationsSeconds.length);
  final delay = delaySeconds.isFinite && delaySeconds > 0 ? delaySeconds : 0.0;
  final steps = <StaggerStep>[];
  final skipped = <String>[];
  for (var index = 0; index < orderedClipIds.length; index++) {
    final duration = durationsSeconds[index];
    final at = index * delay;
    if (duration + 1e-9 < at + minimumStaggerSpan) {
      skipped.add(orderedClipIds[index]);
      continue;
    }
    steps.add(
      StaggerStep(
        clipId: orderedClipIds[index],
        delaySeconds: at,
        spanSeconds: math.min(
          maximumStaggerSpan,
          math.max(minimumStaggerSpan, duration - at),
        ),
      ),
    );
  }
  return StaggerPlan(steps: steps, skippedClipIds: skipped);
}
