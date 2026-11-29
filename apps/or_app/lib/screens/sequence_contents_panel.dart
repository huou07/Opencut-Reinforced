import 'package:flutter/material.dart';

import 'package:or_app/design/or_colors.dart';
import 'package:or_app/design/or_spacing.dart';
import 'package:or_app/design/or_typography.dart';
import 'package:or_app/project/project_gateway.dart';
import 'package:or_app/screens/editor_panel_header.dart';

/// What a sequence a compound clip draws actually contains.
///
/// The reason this panel exists: a compound clip reaches the timeline as ONE block. What
/// it is made of is a timeline the person authored and cannot see, so placing one is a
/// guess and a wrong one is invisible until the frame is drawn. The engine has always
/// held the answer; this is the answer where the person is looking.
///
/// It is not a SECOND editor. The two edits it offers — adding a track and taking a clip
/// out — are dispatched through `timeline.sequences.command`, so the validation, the
/// capacity bounds and the undo entry are the timeline's own and a stack edited here
/// undoes the same way it does there.
///
/// What it deliberately does NOT offer is the spatial half: no move, no trim, no ripple.
/// Those are answers to "where", and where is a question only a timeline lane can put to
/// a person — a list of rows with durations has no playhead to ripple from and nothing to
/// snap to, so offering them here would be offering a worse answer to a question the
/// timeline already answers well.
class SequenceContentsPanel extends StatelessWidget {
  const SequenceContentsPanel({
    super.key,
    required this.sequence,
    this.loading = false,
    this.error,
    this.onRefresh,
    this.onClose,
    this.onAddTrack,
    this.onRemoveClip,
    this.busy = false,
  });

  /// The sequence's own timeline, whole.
  ///
  /// Not a summary: the panel draws the tracks and the clips on them, and a summary
  /// carries only their counts.
  final ProjectSequenceTimeline? sequence;

  final bool loading;

  /// Why the read failed, in the app's own words.
  final String? error;

  /// Re-reads the sequence. Absent rather than inert with no session.
  final VoidCallback? onRefresh;

  /// Leaves the sequence and returns to the root timeline.
  final VoidCallback? onClose;

  /// Adds a track inside this sequence.
  ///
  /// The empty state needs ONE thing and had nothing: a sequence with no tracks draws
  /// transparent, and a panel that only said so left the person with a fact and no way
  /// past it. Absent rather than inert without a session.
  final ValueChanged<ProjectTimelineTrackKind>? onAddTrack;

  /// Takes a clip out of this sequence.
  ///
  /// Not a clip-list copy of the timeline's own rules: it names a clip and the engine
  /// removes it through `timeline.clip.remove`, so the undo entry, the validation and
  /// the capacity checks are the timeline's.
  final ValueChanged<ProjectTimelineClip>? onRemoveClip;

  final bool busy;

  Widget _body(BuildContext context) {
    final read = sequence;
    if (error != null) {
      return Padding(
        padding: const EdgeInsets.all(OrSpacing.x4),
        child: Text(
          error!,
          key: const ValueKey('sequence-contents-error'),
          style: TextStyle(
            color: OrColors.danger,
            fontSize: OrType.metadataCompactSize,
          ),
        ),
      );
    }
    if (read == null) {
      return Padding(
        padding: const EdgeInsets.all(OrSpacing.x4),
        child: Text(
          loading
              ? 'Reading the sequence…'
              : 'Open a sequence clip to see what it holds.',
          key: const ValueKey('sequence-contents-placeholder'),
          style: TextStyle(
            color: OrColors.text,
            fontSize: OrType.metadataCompactSize,
          ),
        ),
      );
    }
    if (read.tracks.isEmpty) {
      // An empty sequence is a fact worth stating rather than a blank panel: a person
      // who placed a compound clip of nothing should learn that here, not from a frame
      // that draws transparent. The way PAST the fact is offered beside it, because a
      // panel that states a problem and stops is a panel that wasted the trip.
      return Padding(
        padding: const EdgeInsets.all(OrSpacing.x4),
        child: Column(
          key: const ValueKey('sequence-contents-empty'),
          crossAxisAlignment: CrossAxisAlignment.start,
          children: [
            Text(
              'This sequence is empty. A clip that draws it will be transparent.',
              style: TextStyle(
                color: OrColors.text,
                fontSize: OrType.metadataCompactSize,
              ),
            ),
            if (onAddTrack != null) ...[
              const SizedBox(height: OrSpacing.x3),
              Wrap(
                spacing: OrSpacing.x2,
                runSpacing: OrSpacing.x2,
                children: [
                  for (final kind in const [
                    ProjectTimelineTrackKind.video,
                    ProjectTimelineTrackKind.audio,
                    ProjectTimelineTrackKind.text,
                  ])
                    OutlinedButton(
                      key: ValueKey('sequence-add-${kind.name}-track'),
                      onPressed: busy ? null : () => onAddTrack!(kind),
                      child: Text(
                        'Add a ${_kindLabel(kind).toLowerCase()} track',
                      ),
                    ),
                ],
              ),
            ],
          ],
        ),
      );
    }
    return ListView(
      key: const ValueKey('sequence-contents-tracks'),
      padding: const EdgeInsets.symmetric(
        horizontal: OrSpacing.x2,
        vertical: OrSpacing.x1,
      ),
      children: [for (final track in read.tracks) _trackRow(context, track)],
    );
  }

  Widget _trackRow(BuildContext context, ProjectSequenceTrack track) {
    return Column(
      key: ValueKey('sequence-track-${track.trackId}'),
      crossAxisAlignment: CrossAxisAlignment.start,
      children: [
        Padding(
          padding: const EdgeInsets.only(
            left: OrSpacing.x2,
            right: OrSpacing.x2,
            top: OrSpacing.x2,
            bottom: OrSpacing.x1,
          ),
          child: Row(
            children: [
              Expanded(
                child: Text(
                  '${_kindLabel(track.kind)} track',
                  style: TextStyle(
                    color: OrColors.textSecondary,
                    fontSize: OrType.metadataCompactSize,
                    fontWeight: FontWeight.w600,
                  ),
                ),
              ),
              // A locked track is a fact that changes what a person can do, so it is
              // drawn on the track rather than on each clip.
              if (track.state.locked)
                Icon(Icons.lock_outline, size: 14, color: OrColors.textMuted),
              if (track.state.muted)
                Icon(
                  Icons.volume_off_outlined,
                  size: 14,
                  color: OrColors.textMuted,
                ),
            ],
          ),
        ),
        if (track.clips.isEmpty)
          Padding(
            padding: const EdgeInsets.only(
              left: OrSpacing.x4,
              bottom: OrSpacing.x1,
            ),
            child: Text(
              'no clips',
              style: TextStyle(
                color: OrColors.textMuted,
                fontSize: OrType.metadataCompactSize,
              ),
            ),
          ),
        for (final clip in track.clips)
          Padding(
            // Keyed by track AND clip: a sequence can hold the same clip id twice in a
            // way a list of keys would collapse, and two rows collapsing into one is a
            // clip a person cannot see.
            key: ValueKey('sequence-clip-${track.trackId}-${clip.clipId}'),
            padding: const EdgeInsets.only(
              left: OrSpacing.x4,
              right: OrSpacing.x2,
              bottom: OrSpacing.x1,
            ),
            child: Row(
              children: [
                Expanded(
                  child: Text(
                    _clipLabel(clip),
                    style: TextStyle(
                      color: OrColors.text,
                      fontSize: OrType.metadataCompactSize,
                    ),
                    overflow: TextOverflow.ellipsis,
                  ),
                ),
                Text(
                  _durationLabel(clip.timelineDuration),
                  style: TextStyle(
                    color: OrColors.textMuted,
                    fontSize: OrType.metadataCompactSize,
                  ),
                ),
                if (onRemoveClip != null)
                  IconButton(
                    key: ValueKey(
                      'sequence-remove-${track.trackId}-${clip.clipId}',
                    ),
                    tooltip: 'Take this clip out of the sequence',
                    visualDensity: VisualDensity.compact,
                    padding: EdgeInsets.zero,
                    constraints: const BoxConstraints(
                      minWidth: 24,
                      minHeight: 24,
                    ),
                    onPressed: busy ? null : () => onRemoveClip!(clip),
                    icon: const Icon(Icons.remove_circle_outline, size: 14),
                  ),
              ],
            ),
          ),
      ],
    );
  }

  /// What a clip is, in the words a person would use.
  ///
  /// A media clip names its FILE, because a media id is an internal identifier — the
  /// defect `media_name` exists to prevent. A compound clip names the sequence it draws,
  /// and a text clip shows the first of its text, because that is what a person wrote.
  static String _clipLabel(ProjectTimelineClip clip) {
    switch (clip.contentKind) {
      case ProjectTimelineClipContentKind.media:
        return clip.mediaName ?? 'Media';
      case ProjectTimelineClipContentKind.text:
        final text = clip.text?.trim();
        return text == null || text.isEmpty ? 'Title' : _firstLine(text);
      case ProjectTimelineClipContentKind.caption:
        final text = clip.text?.trim();
        return text == null || text.isEmpty ? 'Caption' : _firstLine(text);
      case ProjectTimelineClipContentKind.compound:
        return clip.sequenceId == null
            ? 'Sequence'
            : 'Sequence ${clip.sequenceId}';
    }
  }

  static String _firstLine(String text) {
    final line = text.split('\n').first;
    return line.length <= 40 ? line : '${line.substring(0, 40)}…';
  }

  static String _kindLabel(ProjectTimelineTrackKind kind) => switch (kind) {
    ProjectTimelineTrackKind.video => 'Video',
    ProjectTimelineTrackKind.audio => 'Audio',
    ProjectTimelineTrackKind.text => 'Text',
    ProjectTimelineTrackKind.caption => 'Caption',
  };

  /// A duration as seconds, because a sequence is read in seconds.
  static String _durationLabel(ProjectRationalTime duration) {
    final denominator = duration.denominator;
    if (denominator == 0) return '0.0 s';
    final seconds = duration.numerator.toDouble() / denominator;
    return '${seconds.toStringAsFixed(1)} s';
  }

  @override
  Widget build(BuildContext context) {
    final read = sequence;
    return Column(
      key: const ValueKey('sequence-contents-panel'),
      crossAxisAlignment: CrossAxisAlignment.stretch,
      children: [
        EditorPanelHeader(
          title: read == null ? 'Sequence' : read.name,
          trailing: Row(
            mainAxisSize: MainAxisSize.min,
            children: [
              if (onRefresh != null)
                IconButton(
                  key: const ValueKey('sequence-contents-refresh'),
                  tooltip: 'Read the sequence again',
                  onPressed: onRefresh,
                  icon: const Icon(Icons.refresh, size: 16),
                ),
              if (onClose != null)
                IconButton(
                  key: const ValueKey('sequence-contents-close'),
                  tooltip: 'Back to the timeline',
                  onPressed: onClose,
                  icon: const Icon(Icons.close, size: 16),
                ),
            ],
          ),
        ),
        if (read != null)
          Padding(
            padding: const EdgeInsets.symmetric(horizontal: OrSpacing.x4),
            child: Text(
              '${read.tracks.length} track(s) · ${read.clipCount} clip(s)',
              key: const ValueKey('sequence-contents-counts'),
              style: TextStyle(
                color: OrColors.textMuted,
                fontSize: OrType.metadataCompactSize,
              ),
            ),
          ),
        Expanded(child: _body(context)),
      ],
    );
  }
}
