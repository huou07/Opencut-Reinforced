import 'dart:io';

import 'package:flutter_test/flutter_test.dart';

/// A widget that offers a door on one mount has to offer it on every mount.
///
/// The panels in this app draw a control only when its callback ARRIVED — a
/// `SequenceContentsPanel` with no `onRemove` draws no bin, a
/// `_EditorToolPanel` with no `onEnsureTrack` answers "Add a compatible Video or
/// Audio track first." — so a mount that forgets an argument does not draw a
/// disabled button. It draws nothing, and nothing anywhere objects: the argument
/// is optional, the widget still compiles, and the other mount keeps working.
///
/// Three defects of exactly this shape were found by hand in one session, each
/// by diffing the two mounts rather than by reading the panel:
///
/// * the compact Inspector sheet's drill-in had no `onRemove`, `onAskTitle` or
///   `onAskCaption` (evidence §69);
/// * the desktop rail's drill-in had no `onEditOutput`, so a shot's canvas, rate
///   and shutter were statable only on a phone (§70);
/// * the compact sheet's tool panel had no `onEnsureTrack`, so adding a clip on
///   an empty timeline printed a chore the rail had already removed (§71).
///
/// This lane is that diff, run on every commit: for each widget class that takes
/// `on…` callbacks, find its construction sites and compare the callbacks each
/// one passes. A class whose sites disagree fails unless the disagreement is in
/// [_deliberate], and an entry that stops disagreeing fails too, so the list
/// cannot quietly grow or rot.
///
/// What it is NOT: it cannot see a callback that reached a mount and was dropped
/// one level lower, and it says nothing about whether the argument's VALUE is the
/// right one. It closes the specific hole three defects came through.
void main() {
  test('every mount of a callback-taking widget passes the same callbacks', () {
    final scan = _scan();
    expect(
      scan.classes,
      greaterThan(50),
      reason:
          'the scan stopped finding widgets: a reader that broke would pass '
          'for ever',
    );

    final unexpected = <String>[];
    for (final entry in scan.drift) {
      final expected = _deliberate[entry.name];
      if (expected == null) {
        unexpected.add(
          '${entry.name} is mounted with different callbacks:\n'
          '${entry.describe()}',
        );
        continue;
      }
      // An allowlisted class is not exempt: its differences must be EXACTLY the
      // ones recorded, so a new omitted callback on the same class still fails.
      if (!_sameSet(expected, entry.omissionSets)) {
        unexpected.add(
          '${entry.name} is mounted with a different set of callbacks than the '
          'one recorded as deliberate:\n'
          'recorded: ${_describeSets(expected)}\n'
          'observed:\n${entry.describe()}',
        );
      }
    }
    expect(
      unexpected,
      isEmpty,
      reason:
          'a mount that omits a callback silently omits the control it draws, '
          'which is how three defects reached the app in one session:\n'
          '${unexpected.join('\n\n')}',
    );
  });

  test('every deliberate difference is still there', () {
    // A record that outlived its difference would hide a NEW difference on the
    // same class, so a class that no longer drifts has to lose its entry.
    final drifting = {for (final entry in _scan().drift) entry.name};
    for (final name in _deliberate.keys) {
      expect(
        drifting,
        contains(name),
        reason:
            'the record for $name no longer describes anything: delete it '
            'rather than leaving a hole with the same name',
      );
    }
  });
}

bool _sameSet(Set<String> recorded, Set<String> observed) =>
    recorded.length == observed.length && recorded.containsAll(observed);

String _describeSets(Set<String> sets) => sets
    .map((set) => set.isEmpty ? '  (nothing omitted)' : '  omits [$set]')
    .join('\n');

/// Differences that are the point rather than an omission.
///
/// Keyed by class name, and each entry states the EXACT set of callbacks its
/// mounts omit — one comma-joined sorted list per site, in a set that ignores
/// which site is which. So the record covers the difference it was written about
/// and nothing else: a callback newly dropped on one of these classes changes the
/// observed set and fails. Line numbers are deliberately not part of the key; a
/// class that moves in its file is not a new defect.
final _deliberate = <String, Set<String>>{
  'EditorInspectorPanel': {
    // The compact sheet can be dismissed, the rail beside the viewer cannot.
    'onClose',
    '',
  },
  'EffectBrowserPanel': {
    // A preset is saved against a CLIP, and the track-level browser in the track
    // effects dialog has no clip of its own.
    'onApplyPreset',
    '',
  },
  'EditorShellPreviewScreen': {
    // The screen is also mounted with NO project open, where every callback that
    // needs a session is absent by design: it draws one sentence and a button.
    // Recorded exhaustively rather than by prefix, so a callback newly dropped on
    // the open-project mount cannot hide behind it.
    'onAddAudioTrack,onAddCaptionTrack,onAddMediaToTimeline,onAddScen'
        'e3dClip,onAddSequenceMarker,onAddSequenceTrack,onAddTextTrack,on'
        'AddTimelineMarker,onAddVideoTrack,onAskMoveSequenceClip,onAskTit'
        'leText,onCleanUpAudio,onClose,onCopyClip,onCreateProjectSequence'
        ',onCreateTimelineBus,onDeleteTimelineClip,onDeleteTimelineMarker'
        ',onDetectMediaBeats,onDiscardRecovery,onDuplicateTimelineClip,on'
        'EditSequenceMarker,onEnsureTrack,onExport,onExportCaptions,onGen'
        'erateCaptions,onGenerateMusic,onGenerateVoiceover,onImportCaptio'
        'ns,onImportCompanionOutput,onImportMedia,onImportMediaFolder,onI'
        'nitialMotionStarterConsumed,onInsertMotionClip,onInsertSequenceC'
        'aption,onInsertSequenceMediaClip,onInsertSequenceTitle,onInsertT'
        'imelineCompoundClip,onInsertTimelineTextClip,onListProjectSequen'
        'ces,onLoadMoreMedia,onLoadMoreTimelineClips,onLoadMoreTimelineMa'
        'rkers,onManageSpeechModel,onMoveSequenceClips,onMoveSequenceTrac'
        'k,onMoveTimelineClip,onMoveTimelineClips,onMoveTimelineMarker,on'
        'MoveTimelineTrack,onOpenMotion,onPasteClip,onPreviewScene3d,onPr'
        'eviewSeekConsumed,onProjectChanged,onReadSequenceTimeline,onRedo'
        ',onRefreshMedia,onRefreshTimeline,onRelinkMedia,onRelinkMissingM'
        'edia,onRemoveMedia,onRemoveSequence,onRemoveSequenceClip,onRemov'
        'eSequenceTrack,onRemoveTimelineTrack,onRename,onRenameOpenSequen'
        'ce,onRenameSequence,onRenameTimelineMarker,onResizeTimelineClip,'
        'onResolveTimelineSnap,onRetryMediaPreview,onRippleDeleteSequence'
        'Clip,onRippleDeleteTimelineClip,onRollSequenceClip,onRollTimelin'
        'eClip,onSave,onSearchMedia,onSetSequenceFrameRate,onSetSequenceO'
        'utput,onSetSequenceTrackState,onSetTimelineBusLevel,onSetTimelin'
        'eBusRoom,onSetTimelineBusState,onSetTimelineClipFrozen,onSetTime'
        'lineClipReversed,onSetTimelineTrackState,onSlideSequenceClip,onS'
        'lideTimelineClip,onSlipSequenceClip,onSlipTimelineClip,onSplitSe'
        'quenceClip,onSplitTimelineClip,onTimelineViewChanged,onTrimSeque'
        'nceClip,onTrimTimelineClip,onUndo,onUpdateScene3d,onUpdateSequen'
        'ceTextClip,onUpdateTimelineClipAudioSettings,onUpdateTimelineCli'
        'pPlaybackRate,onUpdateTimelineClipVisualSettings,onUpdateTimelin'
        'eTextClip',
    'onRenameOpenSequence',
  },
  '_EditorToolPanel': {
    // The rail has no Close button; the sheet does.
    'onClose',
    // The sheet REPLACES the whole panel with `SequenceContentsPanel` while a
    // sequence is open (the drill-in is its own branch in `_showMobileToolSheet`),
    // so every sequence door reaches the panel from the compact mount directly
    // rather than through this one. That is why §69 and §70 had to be fixed on
    // `SequenceContentsPanel`'s two mounts instead of here.
    'onAddSequenceTrack,onAskMoveSequenceClip,onAskSequenceCaption,on'
        'AskSequenceMedia,onAskSequenceTitle,onCloseSequence,onEditSequen'
        'ceOutput,onReloadSequence,onRemoveOpenSequence,onRemoveSequenceC'
        'lip,onRenameOpenSequence,onTrimSequenceClip',
  },
  '_TimelinePointerSurface': {
    // Three gestures — move, scrub and trim — each passing only what it uses. The
    // trim handle has no click action of its own, and a double tap on a trim handle
    // must never open the clip's contents: the handle IS the edge.
    'onDoubleTap,onTap,onTapPosition',
    '',
  },
  'ObjectDragDetector': {
    // Two motion handles only drag; one removes both click gestures.
    '',
    'onDoubleTap',
    'onDoubleTap,onTap',
  },
  'ViewerTransformOverlay': {
    // The caption overlay has its own edit gesture; the video overlay is a drag
    // target that does not need preview or double-tap callbacks.
    'onDoubleTap,onPreview',
    'onPreview',
  },
};

class _Drift {
  _Drift(this.name, this.declared, this.sites, this.perSite);

  /// One entry per site: the sorted callbacks that site omits, comma-joined.
  late final Set<String> omissionSets = {
    for (final site in perSite)
      (_sorted(declared.difference(site.value))).join(','),
  };

  final String name;
  final Set<String> declared;

  /// File names plus lines, in scan order, for the key and the message.
  final List<String> sites;
  final List<MapEntry<String, Set<String>>> perSite;

  String describe() => perSite
      .map(
        (site) =>
            '  ${site.key} passes ${site.value.length} of '
            '${declared.length}; omits ${_sorted(declared.difference(site.value))}',
      )
      .join('\n');
}

class _Scan {
  _Scan(this.classes, this.drift);

  final int classes;
  final List<_Drift> drift;
}

List<String> _sorted(Iterable<String> names) => names.toList()..sort();

_Scan _scan() {
  final declarations = <String, (String, Set<String>)>{};
  final sources = <String, String>{};
  for (final file in _dartFiles()) {
    final source = file.readAsStringSync();
    sources[file.path] = source;
    for (final match in RegExp(
      r'class\s+([A-Za-z_][A-Za-z0-9_]*)\s+extends\s+'
      r'(?:StatelessWidget|StatefulWidget)\b',
    ).allMatches(source)) {
      final body = _balanced(source, source.indexOf('{', match.end));
      final declared = <String>{
        for (final parameter in RegExp(
          r'this\.(on[A-Za-z0-9_]*)',
        ).allMatches(body))
          parameter.group(1)!,
      };
      if (declared.isNotEmpty) {
        declarations[match.group(1)!] = (file.path, declared);
      }
    }
  }

  final drift = <_Drift>[];
  for (final MapEntry(key: name, value: (_, declared))
      in declarations.entries) {
    final perSite = <MapEntry<String, Set<String>>>[];
    for (final MapEntry(key: path, value: source) in sources.entries) {
      for (final match in RegExp(
        '(?<![A-Za-z0-9_.])${RegExp.escape(name)}\\(',
      ).allMatches(source)) {
        final arguments = _balanced(source, match.end - 1);
        // The declaration itself, and any named-argument form of it.
        if (arguments.contains('this.')) continue;
        final passed = <String>{
          for (final argument in RegExp(
            r'(?<![A-Za-z0-9_.])(on[A-Za-z0-9_]*)\s*:',
          ).allMatches(arguments))
            if (_depthAt(arguments, argument.start) == 0) argument.group(1)!,
        };
        final line =
            '\n'.allMatches(source.substring(0, match.start)).length + 1;
        perSite.add(
          MapEntry(
            '${path.split('/').last}:$line',
            passed.intersection(declared),
          ),
        );
      }
    }
    if (perSite.length < 2) continue;
    final distinct = {
      for (final site in perSite) _sorted(site.value).join(','),
    };
    if (distinct.length < 2) continue;
    drift.add(
      _Drift(name, declared, [for (final site in perSite) site.key], perSite),
    );
  }
  return _Scan(declarations.length, drift);
}

/// Whether the character at [index] sits at nesting depth zero.
int _depthAt(String source, int index) {
  var depth = 0;
  for (var i = 0; i < index && i < source.length; i += 1) {
    if (source[i] == '(' || source[i] == '[' || source[i] == '{') {
      depth += 1;
    } else if (source[i] == ')' || source[i] == ']' || source[i] == '}') {
      depth -= 1;
    }
  }
  return depth;
}

/// The text between the bracket at [open] and the one that closes it.
///
/// Brace-matched rather than read a fixed number of lines, because the mistake
/// this lane looks for is a long argument list: the two mounts of
/// `_EditorToolPanel` are 106 and 38 arguments long.
String _balanced(String source, int open) {
  final opener = source[open];
  final closer = switch (opener) {
    '(' => ')',
    '{' => '}',
    '[' => ']',
    _ => throw ArgumentError('not a bracket: $opener'),
  };
  var depth = 0;
  for (var i = open; i < source.length; i += 1) {
    if (source[i] == opener) {
      depth += 1;
    } else if (source[i] == closer) {
      depth -= 1;
      if (depth == 0) return source.substring(open + 1, i);
    }
  }
  return source.substring(open + 1);
}

Iterable<File> _dartFiles() sync* {
  for (final entity in Directory('lib').listSync(recursive: true)) {
    if (entity is File && entity.path.endsWith('.dart')) yield entity;
  }
}
