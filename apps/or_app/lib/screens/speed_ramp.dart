import 'dart:math' as math;

import '../project/project_error_message.dart';
import '../project/project_gateway.dart';

/// The result of asking for a ramp, in the same shape the gateway's actions use.
class SpeedRampOutcome {
  const SpeedRampOutcome({
    required this.succeeded,
    this.errorCode = '',
    this.message = '',
  });

  final bool succeeded;
  final String errorCode;
  final String message;

  bool get failed => !succeeded;
}

/// Builds a stepped speed ramp out of ordinary timeline clips.
///
/// The core plays one exact rate per clip, and its preview and export already
/// sample that rate everywhere. A ramp is therefore the existing pieces in the
/// order a person expects: split the clip into [segments] pieces, give each the
/// rate its position on the ramp asks for, and move the pieces back into one
/// contiguous run. Every step is an ordinary undoable command; the helper keeps
/// each command's revision current so the host never refuses the next one as
/// stale, and it stages the pieces out of the way while their lengths change so
/// no intermediate layout overlaps.
///
/// The rates are snapped to whole sixteenth-steps, which keeps every duration an
/// exact rational the engine can validate instead of a repeating decimal.
Future<SpeedRampOutcome> applySegmentedSpeedRamp({
  required ProjectGateway gateway,
  required ProjectSessionHandle session,
  required String trackId,
  required String clipId,
  required ProjectTimelineClip clip,
  required double startRate,
  required double endRate,
  int segments = 4,
}) async {
  if (clip.contentKind != ProjectTimelineClipContentKind.media) {
    return const SpeedRampOutcome(
      succeeded: false,
      errorCode: 'UNSUPPORTED_CLIP_CONTENT',
      message: 'A speed ramp needs a video or audio media clip.',
    );
  }
  if (clip.frozen) {
    return const SpeedRampOutcome(
      succeeded: false,
      errorCode: 'INVALID_PLAYBACK_RATE',
      message: 'A frozen clip holds one frame; unfreeze it before ramping.',
    );
  }
  if (segments < 2 || segments > 8) {
    return const SpeedRampOutcome(
      succeeded: false,
      errorCode: 'INVALID_PLAYBACK_RATE',
      message: 'A ramp needs between 2 and 8 segments.',
    );
  }
  final rates = [
    for (var i = 0; i < segments; i++)
      _rateFor(startRate + (endRate - startRate) * (i / (segments - 1))),
  ];
  for (final rate in rates) {
    final value = rate.numerator / rate.denominator;
    if (value < 1 / 16 || value > 16) {
      return SpeedRampOutcome(
        succeeded: false,
        errorCode: 'INVALID_PLAYBACK_RATE',
        message:
            'Rates must stay between 1/16× and 16×; the ramp asked for ${value.toStringAsFixed(2)}×.',
      );
    }
  }

  final originalStart = clip.timelineStart.secondsForDisplay;
  final originalDuration = clip.timelineDuration.secondsForDisplay;
  if (originalDuration <= 0) {
    return const SpeedRampOutcome(
      succeeded: false,
      errorCode: 'INVALID_PLAYBACK_RATE',
      message: 'The clip has no duration to ramp.',
    );
  }
  final originalEnd = originalStart + originalDuration;
  final originalRate =
      clip.playbackRate.numerator / clip.playbackRate.denominator;

  ProjectReadModel current;
  try {
    current = await gateway.summary(session);
  } on ProjectGatewayException catch (error) {
    return _fromError(error);
  }

  SpeedRampOutcome failure(ProjectActionResult result) => SpeedRampOutcome(
    succeeded: false,
    errorCode: result.errorCode,
    message: result.message,
  );

  Future<ProjectReadModel> refresh() async => await gateway.summary(session);

  // 1. Split at evenly spaced timeline positions. The clip covering each cut is
  // looked up fresh because a split changes the right-hand piece's identity.
  for (var cutIndex = 1; cutIndex < segments; cutIndex++) {
    final cutSeconds = originalStart + originalDuration * cutIndex / segments;
    final clips = await _trackClips(gateway, session, trackId);
    final target = _clipCovering(clips, cutSeconds);
    if (target == null) {
      return SpeedRampOutcome(
        succeeded: false,
        errorCode: 'TIMELINE_CLIP_NOT_FOUND',
        message:
            'No clip covered ${cutSeconds.toStringAsFixed(3)}s for the ramp split.',
      );
    }
    final result = await gateway.splitTimelineClip(
      session,
      current,
      clipId: target.clipId,
      timelineTime: _time(cutSeconds),
    );
    if (!result.succeeded) return failure(result);
    current = result.view ?? await refresh();
  }

  // 2. Read the pieces the split produced, in timeline order.
  var clips = await _trackClips(gateway, session, trackId);
  final pieces =
      clips
          .where(
            (item) =>
                item.timelineStart.secondsForDisplay >=
                    originalStart - 0.0005 &&
                item.timelineStart.secondsForDisplay < originalEnd - 0.0005,
          )
          .toList()
        ..sort((a, b) => a.timelineStart.compareTo(b.timelineStart));
  if (pieces.length != segments) {
    return SpeedRampOutcome(
      succeeded: false,
      errorCode: 'INVALID_PLAYBACK_RATE',
      message:
          'The ramp split expected $segments pieces but the timeline holds ${pieces.length}.',
    );
  }

  // 3. Estimate how long each piece becomes at its new rate.
  final sourcePerPiece = originalDuration * originalRate / segments;
  final newDurations = [
    for (final rate in rates)
      sourcePerPiece / (rate.numerator / rate.denominator),
  ];
  final newTotal = newDurations.fold<double>(0, (sum, value) => sum + value);
  final growth = newTotal - originalDuration;

  Future<List<ProjectTimelineClip>> followingClips() async {
    final all = await _trackClips(gateway, session, trackId);
    return all
        .where(
          (item) =>
              item.timelineStart.secondsForDisplay >= originalEnd - 0.0005 &&
              !pieces.any((piece) => piece.clipId == item.clipId),
        )
        .toList()
      ..sort((a, b) => a.timelineStart.compareTo(b.timelineStart));
  }

  Future<SpeedRampOutcome?> moveClip(
    String targetClipId,
    double startSeconds,
  ) async {
    final result = await gateway.moveTimelineClip(
      session,
      current,
      clipId: targetClipId,
      trackId: trackId,
      timelineStart: _time(startSeconds),
    );
    if (!result.succeeded) return failure(result);
    current = result.view ?? await refresh();
    return null;
  }

  // 4. Growing needs the space opened before anything moves into it. Shrinking
  // waits until the ramp's own area is empty (step 6) so a neighbour never
  // moves onto a piece that is still sitting there.
  if (growth > 0.0005) {
    final following = await followingClips();
    for (final item in following.reversed) {
      final moved = await moveClip(
        item.clipId,
        item.timelineStart.secondsForDisplay + growth,
      );
      if (moved != null) return moved;
    }
  }

  // 5. Stage every piece far to the right so no length change can collide with
  // its neighbour. Pieces keep their relative order while staged.
  clips = await _trackClips(gateway, session, trackId);
  var furthest = originalEnd;
  for (final item in clips) {
    furthest = math.max(
      furthest,
      item.timelineStart.secondsForDisplay +
          item.timelineDuration.secondsForDisplay,
    );
  }
  final stageBase = furthest + 2.0;
  final gap = math.max(originalDuration, newTotal) + 2.0;
  for (var i = pieces.length - 1; i >= 0; i--) {
    final piece = pieces[i];
    final currentClip = clips.firstWhere((item) => item.clipId == piece.clipId);
    final stage = stageBase + i * gap;
    if ((stage - currentClip.timelineStart.secondsForDisplay).abs() <= 0.0005) {
      continue;
    }
    final moved = await moveClip(piece.clipId, stage);
    if (moved != null) return moved;
  }

  // 6. Shrinking closes the space the ramp no longer needs now that its pieces
  // are staged away; the following clips move left as one run.
  if (growth < -0.0005) {
    final following = await followingClips();
    for (final item in following) {
      final moved = await moveClip(
        item.clipId,
        item.timelineStart.secondsForDisplay + growth,
      );
      if (moved != null) return moved;
    }
  }

  // 7. Set each piece's rate. The bridge computes the exact new duration from
  // the piece's source span, so the host validates the arithmetic itself.
  for (var i = 0; i < pieces.length; i++) {
    final result = await gateway.updateTimelineClipPlaybackRate(
      session,
      current,
      trackId: trackId,
      clipId: pieces[i].clipId,
      rate: rates[i],
    );
    if (!result.succeeded) return failure(result);
    current = result.view ?? await refresh();
  }

  // 8. Pack the retimed pieces back into one contiguous run starting where the
  // original clip started, using the durations the host actually produced.
  clips = await _trackClips(gateway, session, trackId);
  var cursor = originalStart;
  for (final piece in pieces) {
    final currentClip = clips.firstWhere((item) => item.clipId == piece.clipId);
    if ((cursor - currentClip.timelineStart.secondsForDisplay).abs() > 0.0005) {
      final moved = await moveClip(piece.clipId, cursor);
      if (moved != null) return moved;
    }
    cursor += currentClip.timelineDuration.secondsForDisplay;
  }
  return const SpeedRampOutcome(succeeded: true);
}

SpeedRampOutcome _fromError(ProjectGatewayException error) => SpeedRampOutcome(
  succeeded: false,
  errorCode: error.code,
  message: projectErrorMessage(error),
);

ProjectRationalRate _rateFor(double value) {
  final clamped = value.clamp(1 / 16, 16);
  final sixteenths = (clamped * 16).round().clamp(1, 256);
  if (sixteenths % 16 == 0) {
    return ProjectRationalRate(sixteenths ~/ 16, 1);
  }
  var numerator = sixteenths;
  var denominator = 16;
  while (numerator.isEven && denominator.isEven) {
    numerator ~/= 2;
    denominator ~/= 2;
  }
  return ProjectRationalRate(numerator, denominator);
}

ProjectRationalTime _time(double seconds) =>
    ProjectRationalTime(BigInt.from((seconds * 24000).round()), 24000);

ProjectTimelineClip? _clipCovering(
  List<ProjectTimelineClip> clips,
  double seconds,
) {
  for (final clip in clips) {
    final start = clip.timelineStart.secondsForDisplay;
    final end = start + clip.timelineDuration.secondsForDisplay;
    if (seconds > start + 0.0005 && seconds < end - 0.0005) return clip;
  }
  return null;
}

Future<List<ProjectTimelineClip>> _trackClips(
  ProjectGateway gateway,
  ProjectSessionHandle session,
  String trackId,
) async {
  final clips = <ProjectTimelineClip>[];
  var offset = 0;
  for (;;) {
    final page = await gateway.listTimelineClips(
      session,
      trackId: trackId,
      offset: offset,
      limit: 100,
    );
    clips.addAll(page.items);
    final next = page.nextOffset;
    if (next == null || page.items.isEmpty) break;
    offset = next;
  }
  return clips;
}
