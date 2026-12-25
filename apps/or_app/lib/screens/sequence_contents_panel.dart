import 'package:flutter/material.dart';

import 'package:or_app/design/or_colors.dart';
import 'package:or_app/design/or_spacing.dart';
import 'package:or_app/design/or_typography.dart';
import 'package:or_app/project/project_gateway.dart';
import 'package:or_app/screens/editor_panel_header.dart';
import 'package:or_app/screens/sequence_output_dialog.dart';
import 'package:or_app/support/timeline_labels.dart';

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
/// Which track of a sequence a new title should land on.
///
/// A record rather than a bare track id, because the panel also has to say WHY there is
/// nowhere to put it: a sequence with no text track needs one before a title can exist,
/// and "no track" is a state the panel must describe rather than a null it must guess at.
class ProjectSequenceTitleTarget {
  const ProjectSequenceTitleTarget({
    required this.trackId,
    required this.timelineStart,
    required this.timelineDuration,
  });

  final String trackId;
  final ProjectRationalTime timelineStart;
  final ProjectRationalTime timelineDuration;
}

/// One clip inside a sequence, named well enough to edit it.
class ProjectSequenceClipTarget {
  const ProjectSequenceClipTarget({
    required this.trackId,
    required this.clipId,
    required this.timelineStart,
    required this.timelineDuration,
  });

  final String trackId;
  final String clipId;
  final ProjectRationalTime timelineStart;
  final ProjectRationalTime timelineDuration;
}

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
    this.onRename,
    this.onRemove,
    this.onEditOutput,
    this.onAskTitle,
    this.onAskCaption,
    this.onAskMedia,
    this.onAskMove,
    this.onTrimClip,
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
  /// removes it through `timeline.clip.delete`, so the undo entry, the validation and
  /// the capacity checks are the timeline's.
  final ValueChanged<ProjectTimelineClip>? onRemoveClip;

  /// Asks the screen for this sequence's own canvas, frame rate and shutter.
  ///
  /// The three values the nested programme reads. Opening one makes the restate reachable
  /// from the panel a person is already looking at, rather than from a dialog they would
  /// have to know about.
  final VoidCallback? onEditOutput;

  /// Renames this sequence.
  ///
  /// A name is what a person picks a shot by, and it is the one thing about a sequence that
  /// has nothing to do with what it draws — so a first guess has to be changeable. Absent
  /// rather than inert without a session, like every other edit here.
  final VoidCallback? onRename;

  /// Removes this sequence from the project.
  ///
  /// The engine could always do it (`timeline.sequences.remove` /
  /// `or timeline remove-sequence` / `ProjectHostHandle::remove_timeline_sequence`), and
  /// the panel is the one surface that knows which sequence a person is looking at, so a
  /// shot made by mistake used to be removable only from a terminal while its name stayed
  /// in the picker for ever.
  ///
  /// The screen asks the question and runs the verb: the refusal that matters — a
  /// compound clip still draws it (`TIMELINE_SEQUENCE_IN_USE`) — is the engine's, and it
  /// arrives as a sentence the screen prints. Absent rather than inert without a session.
  final VoidCallback? onRemove;

  /// Asks for a title for this sequence, on the track it is given.
  ///
  /// The gap this closes: adding a track and taking a clip out existed, but nothing
  /// could add one — so a sequence made in this window stayed empty for ever, and the
  /// compound clip drawing it stayed transparent. A title is what a person can type with
  /// nothing else on screen, and it is enough to stop the sequence being an empty
  /// rectangle.
  ///
  /// Async and answering the TEXT rather than a target: the words are the one thing this
  /// panel cannot know, so the screen asks for them and builds the target itself once it
  /// has them. Absent rather than inert without a session.
  final Future<void> Function(ProjectSequenceTitleTarget target)? onAskTitle;

  /// Asks for a caption's words and puts them inside a held sequence.
  ///
  /// The same target shape as a title's, because the panel knows WHICH track and WHERE and the
  /// screen asks WHAT — the difference between the two is the track kind and the content kind,
  /// both of which the caller derives from the track it was given.
  final Future<void> Function(ProjectSequenceTitleTarget target)? onAskCaption;

  /// Opens the media picker and inserts a chosen media clip into this sequence.
  final Future<void> Function()? onAskMedia;

  /// Asks where a clip should start, then moves it there.
  ///
  /// A callback rather than a text field in the row: a time is a rational, and a row that
  /// parsed free text would accept `1.5` and then have to decide what that means. The screen
  /// asks with the project's own time control, exactly as the root timeline's move does.
  ///
  /// Absent rather than inert without a session, like every other edit here.
  final Future<void> Function(ProjectSequenceClipTarget target)? onAskMove;

  /// Trims one edge of a clip by a fixed step.
  ///
  /// Two buttons rather than a drag: this panel is a list, and a drag would be a second
  /// gesture language beside the timeline's. The STEP is deliberate — one second in, one
  /// second out — because a person editing inside a sequence wants to shorten a shot, not to
  /// dial a frame.
  final void Function(ProjectSequenceClipTarget target, String edge)?
  onTrimClip;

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
      // The empty state is a sentence plus three "Add … track" buttons, which
      // is taller than the room a short window leaves inside an Expanded.
      // Measured 2026-12-07 at 320x440 with a 200 % text setting: `A RenderFlex
      // overflowed by 2.0 pixels on the bottom.` from
      // `sequence_contents_panel.dart:214`, with the third button cut off — the
      // one that adds the text track a title needs. Scrolled rather than
      // shrunk, so all three stay at their own size.
      return SingleChildScrollView(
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
                        'Add a ${trackKindLabel(kind).toLowerCase()} track',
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
      children: [
        if (_titleOffer(read) != null ||
            _captionOffer(read) != null ||
            onAskMedia != null)
          Padding(
            padding: const EdgeInsets.only(
              left: OrSpacing.x2,
              right: OrSpacing.x2,
              bottom: OrSpacing.x1,
            ),
            child: Wrap(
              spacing: OrSpacing.x2,
              runSpacing: OrSpacing.x2,
              children: [
                if (onAskMedia != null)
                  OutlinedButton.icon(
                    key: const ValueKey('sequence-insert-media'),
                    onPressed: busy ? null : () => onAskMedia!(),
                    icon: const Icon(Icons.movie_outlined, size: 16),
                    label: const Text('Add media…'),
                  ),
                if (_titleOffer(read) != null) _titleOffer(read)!,
                if (_captionOffer(read) != null) _captionOffer(read)!,
              ],
            ),
          ),
        for (final track in read.tracks) _trackRow(context, track),
      ],
    );
  }

  /// The "Add a title" button, or `null` when there is nowhere to put one.
  ///
  /// A sequence with a text track but no clip on it is NOT empty — it has a track — so
  /// offering the button only in the empty state made the one path that matters ("add a
  /// text track, then a title") unreachable. This is the button as its own widget so the
  /// same offer can sit above the tracks, where it is reachable from both states.
  /// The "Add a caption" button, or `null` when the sequence has no caption track.
  ///
  /// A caption on a TEXT track is refused by the engine's own pair rule, and a title on a
  /// CAPTION track is refused the same way, so the two buttons are gated on their own track and
  /// neither can be pressed into a refusal.
  Widget? _captionOffer(ProjectSequenceTimeline read) {
    final track = _firstCaptionTrack(read);
    final ask = onAskCaption;
    if (ask == null || track == null) return null;
    return Align(
      alignment: Alignment.centerLeft,
      child: OutlinedButton(
        key: const ValueKey('sequence-insert-caption'),
        onPressed: busy
            ? null
            : () => ask(
                ProjectSequenceTitleTarget(
                  trackId: track.trackId,
                  timelineStart: _endOfSequence(read),
                  timelineDuration: ProjectRationalTime(BigInt.two, 1),
                ),
              ),
        child: const Text('Add a caption'),
      ),
    );
  }

  Widget? _titleOffer(ProjectSequenceTimeline read) {
    final track = _firstTextTrack(read);
    final ask = onAskTitle;
    if (ask == null || track == null) return null;
    return Align(
      alignment: Alignment.centerLeft,
      child: OutlinedButton(
        key: const ValueKey('sequence-insert-title'),
        // The button hands the target over and does not await anything: the screen asks
        // for the words and inserts, and a panel that awaited would have to know what a
        // successful insert does to its own state.
        onPressed: busy
            ? null
            : () => ask(
                ProjectSequenceTitleTarget(
                  trackId: track.trackId,
                  timelineStart: _endOfSequence(read),
                  timelineDuration: ProjectRationalTime(BigInt.two, 1),
                ),
              ),
        child: const Text('Add a title'),
      ),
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
                  '${trackKindLabel(track.kind)} track',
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
                if (onAskMove != null)
                  IconButton(
                    key: ValueKey(
                      'sequence-move-${track.trackId}-${clip.clipId}',
                    ),
                    tooltip: 'Change where this clip starts',
                    visualDensity: VisualDensity.compact,
                    padding: EdgeInsets.zero,
                    constraints: const BoxConstraints(
                      minWidth: 24,
                      minHeight: 24,
                    ),
                    onPressed: busy
                        ? null
                        : () => onAskMove!(
                            ProjectSequenceClipTarget(
                              trackId: track.trackId,
                              clipId: clip.clipId,
                              timelineStart: clip.timelineStart,
                              timelineDuration: clip.timelineDuration,
                            ),
                          ),
                    icon: const Icon(Icons.schedule, size: 14),
                  ),
                if (onTrimClip != null) ...[
                  IconButton(
                    key: ValueKey(
                      'sequence-trim-in-${track.trackId}-${clip.clipId}',
                    ),
                    tooltip: 'Shorten this clip from its start',
                    visualDensity: VisualDensity.compact,
                    padding: EdgeInsets.zero,
                    constraints: const BoxConstraints(
                      minWidth: 24,
                      minHeight: 24,
                    ),
                    onPressed: busy
                        ? null
                        : () => onTrimClip!(
                            ProjectSequenceClipTarget(
                              trackId: track.trackId,
                              clipId: clip.clipId,
                              timelineStart: clip.timelineStart,
                              timelineDuration: clip.timelineDuration,
                            ),
                            'start',
                          ),
                    icon: const Icon(Icons.first_page, size: 14),
                  ),
                  IconButton(
                    key: ValueKey(
                      'sequence-trim-out-${track.trackId}-${clip.clipId}',
                    ),
                    tooltip: 'Shorten this clip from its end',
                    visualDensity: VisualDensity.compact,
                    padding: EdgeInsets.zero,
                    constraints: const BoxConstraints(
                      minWidth: 24,
                      minHeight: 24,
                    ),
                    onPressed: busy
                        ? null
                        : () => onTrimClip!(
                            ProjectSequenceClipTarget(
                              trackId: track.trackId,
                              clipId: clip.clipId,
                              timelineStart: clip.timelineStart,
                              timelineDuration: clip.timelineDuration,
                            ),
                            'end',
                          ),
                    icon: const Icon(Icons.last_page, size: 14),
                  ),
                ],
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

  /// The track a new title should go on, or `null` when the sequence has none.
  ///
  /// The FIRST text track in document order, which is the one the timeline draws first and
  /// therefore the one a person sees on top. Picking the last would put a title behind a
  /// background card, which reads as "the button did nothing".
  static ProjectSequenceTrack? _firstTextTrack(
    ProjectSequenceTimeline sequence,
  ) {
    for (final track in sequence.tracks) {
      if (track.kind == ProjectTimelineTrackKind.text) return track;
    }
    return null;
  }

  /// The track a new caption should go on, or `null` when the sequence has none.
  static ProjectSequenceTrack? _firstCaptionTrack(
    ProjectSequenceTimeline sequence,
  ) {
    for (final track in sequence.tracks) {
      if (track.kind == ProjectTimelineTrackKind.caption) return track;
    }
    return null;
  }

  /// Where a new title should start: after everything already in the sequence.
  ///
  /// Appending rather than starting at zero, because a title dropped at zero lands on top
  /// of whatever is there and the result is an overlap the engine refuses — a button that
  /// disappears the moment the sequence has content. A sequence with nothing in it starts
  /// at zero, which is what an empty timeline means.
  static ProjectRationalTime _endOfSequence(ProjectSequenceTimeline sequence) {
    ProjectRationalTime? end;
    for (final track in sequence.tracks) {
      for (final clip in track.clips) {
        // `add` rather than `+`, and `compareTo` rather than `>`: a rational time is a
        // VALUE with its own arithmetic, and Dart answers an undefined operator with a
        // type error rather than a wrong number — which is the good failure, but only
        // once somebody writes the operator.
        final clipEnd = clip.timelineStart.add(clip.timelineDuration);
        if (end == null || clipEnd.compareTo(end) > 0) end = clipEnd;
      }
    }
    return end ?? ProjectRationalTime(BigInt.zero, 1);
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
        // The sequence's NAME, never its id.
        //
        // This label used to read `Sequence 02426a3e-bc39-41f3-96b2-38e3db6eeb3f` on the one
        // surface that exists to say what a clip contains — the same defect `mediaName`
        // prevents for a media clip, in the place a person is most likely to look. A
        // reference the project no longer holds answers `null`, so a dangling name reads as
        // "Sequence" rather than as an identifier.
        final name = clip.sequenceName?.trim();
        return name == null || name.isEmpty ? 'Sequence' : name;
    }
  }

  static String _firstLine(String text) {
    final line = text.split('\n').first;
    return line.length <= 40 ? line : '${line.substring(0, 40)}…';
  }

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
    return LayoutBuilder(
      builder: (context, panel) {
        // The header and the counts line are fixed rows above an Expanded body,
        // so a panel shorter than both overflows before the body is reached.
        // Measured 2026-12-07 at 1024x360 with a 200 % text setting: the panel
        // was given 114.6 px and `A RenderFlex overflowed by 98 pixels on the
        // bottom.` from this Column, with the track list it exists for pushed
        // off the bottom. The counts line is the row that goes — the header
        // still names the sequence and still holds every action.
        final roomy = panel.maxHeight >= 160;
        return Column(
          key: const ValueKey('sequence-contents-panel'),
          crossAxisAlignment: CrossAxisAlignment.stretch,
          children: [
            EditorPanelHeader(
              title: read == null ? 'Sequence' : read.name,
              trailing: Row(
                mainAxisSize: MainAxisSize.min,
                children: [
                  if (onEditOutput != null)
                    IconButton(
                      key: const ValueKey('sequence-contents-output'),
                      tooltip: 'This sequence\'s rate, shape and shutter',
                      onPressed: onEditOutput,
                      icon: const Icon(Icons.aspect_ratio, size: 16),
                    ),
                  if (onRename != null)
                    IconButton(
                      key: const ValueKey('sequence-contents-rename'),
                      tooltip: 'Rename this sequence',
                      onPressed: onRename,
                      icon: const Icon(Icons.edit_outlined, size: 16),
                    ),
                  // Beside the rename, because it is the other thing about a
                  // sequence that is not about what it draws. Drawn only when a
                  // handler arrived, like every other control here.
                  if (onRemove != null)
                    IconButton(
                      key: const ValueKey('sequence-contents-remove'),
                      tooltip: 'Remove this sequence from the project',
                      onPressed: busy ? null : onRemove,
                      icon: const Icon(Icons.delete_outline, size: 16),
                    ),
                  if (onRefresh != null)
                    IconButton(
                      key: const ValueKey('sequence-contents-refresh'),
                      tooltip: 'Read the sequence again',
                      onPressed: onRefresh,
                      icon: const Icon(Icons.refresh, size: 16),
                    ),
                  if (onClose != null)
                    // Labelled, not only tooltipped: a browser exposes the tooltip
                    // as a message on a node with no name, so a screen reader and a
                    // probe could see the panel open but not name the way out.
                    Semantics(
                      button: true,
                      label: 'Back to the timeline',
                      child: IconButton(
                        key: const ValueKey('sequence-contents-close'),
                        tooltip: 'Back to the timeline',
                        onPressed: onClose,
                        icon: const Icon(Icons.close, size: 16),
                      ),
                    ),
                ],
              ),
            ),
            if (read != null && roomy)
              Padding(
                padding: const EdgeInsets.symmetric(horizontal: OrSpacing.x4),
                child: Text(
                  '${read.tracks.length} track(s) · ${read.clipCount} clip(s) · '
                  '${read.sequenceCanvas == null ? "no canvas" : "${read.sequenceCanvas!.width}x${read.sequenceCanvas!.height}"} · '
                  '${read.sequenceFrameRate == null ? "no rate" : "${read.sequenceFrameRate!.numerator}/${read.sequenceFrameRate!.denominator} fps"} · '
                  '${read.shutterBasisPoints == 0 ? "closed shutter" : "${shutterAngleLabel(read.shutterBasisPoints)} shutter"}',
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
      },
    );
  }
}
