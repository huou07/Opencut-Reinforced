/// Which timeline a panel is showing, and therefore which timeline its edits address.
///
/// It is ONE value per panel rather than a parameter on every callback, because a panel
/// draws ONE timeline: a per-callback scope would let one control address a different
/// timeline from the one on screen, and there is no type error for that — both scopes are
/// valid everywhere. With one value there is one source, and it is derived from the panel's
/// own state (`_openSequence == null ? root : sequence(...)`).
///
/// This is a Flutter-side word only. The engine's equivalent is `TimelineScope`
/// (`crates/or_core/src/timeline.rs`), and the two meet at exactly one place: the shell's
/// single edit resolver, which turns a sequence scope into the scoped verb. Nothing maps
/// command names between the two languages.
sealed class TimelineEditTarget {
  const TimelineEditTarget();

  /// The project's own timeline: what an unqualified edit means.
  static const TimelineEditTarget root = TimelineEditTargetRoot();

  /// A sequence the project holds, named rather than embedded.
  const factory TimelineEditTarget.sequence(String sequenceId) =
      TimelineEditTargetSequence;

  /// The sequence this target names, if it names one.
  String? get sequenceId;

  /// Whether this target is the project's own timeline.
  bool get isRoot => sequenceId == null;
}

final class TimelineEditTargetRoot extends TimelineEditTarget {
  const TimelineEditTargetRoot();

  @override
  String? get sequenceId => null;
}

final class TimelineEditTargetSequence extends TimelineEditTarget {
  const TimelineEditTargetSequence(this.sequenceId);

  @override
  final String sequenceId;
}
