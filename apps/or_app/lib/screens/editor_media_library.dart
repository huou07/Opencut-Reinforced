import 'dart:async';

import 'package:flutter/foundation.dart';
import 'package:flutter/material.dart';

import '../design/or_colors.dart';
import '../design/or_spacing.dart';
import '../design/or_typography.dart';
import '../project/project_gateway.dart';
import 'editor_media_preview.dart';
import 'media_provenance_dialog.dart';
import 'editor_panel_header.dart';

/// Number of `EditorMediaLibraryPanel` builds, for rebuild-cost tests.
int mediaLibraryPanelBuilds = 0;

/// What an empty filtered library says, given how much of it is loaded.
///
/// The filter runs over the rows in hand, never over the library, so the honest
/// answer depends on whether more pages exist. A panel holding fifty of two hundred
/// and twelve items cannot say "no media matches" — that is a claim about the whole
/// library — and the sentence has to name the part it did look at, with the load
/// button beside it as the way to widen the search.
String _emptySearchSentence(String needle, ProjectMediaPage? page) {
  final loaded = page?.items.length ?? 0;
  final total = page?.totalCount ?? 0;
  final more = page?.nextOffset != null;
  if (more) {
    return 'No match among the $loaded of $total items loaded so far. '
        'Load more to keep searching.';
  }
  if (needle.isEmpty) {
    return 'No media matches this search.';
  }
  return 'No media matches "$needle".';
}

class EditorMediaLibraryPanel extends StatelessWidget {
  const EditorMediaLibraryPanel({
    super.key,
    required this.page,
    required this.previews,
    this.previewUpdates,
    required this.loading,
    required this.loadingMore,
    required this.error,
    required this.onImport,
    required this.onImportFolder,
    required this.onLoadMore,
    required this.onRefresh,
    this.onRetryPreview,
    required this.onRemove,
    required this.onRelink,
    this.onRelinkMissing,
    required this.onGenerateCaptions,
    this.onManageSpeechModel,
    required this.onCleanUpAudio,
    this.onInsertMedia,
    this.onClose,
    this.showTitle = true,
    this.searchController,
    this.onSearch,
  });

  final ProjectMediaPage? page;
  final Map<String, ProjectMediaPreview> previews;

  /// Live previews painted without waiting for a shell rebuild.
  final ValueListenable<Map<String, ProjectMediaPreview>>? previewUpdates;
  final bool loading;
  final bool loadingMore;
  final String? error;
  final VoidCallback? onImport;
  final VoidCallback? onImportFolder;
  final VoidCallback? onLoadMore;
  final VoidCallback? onRefresh;

  /// Re-requests one failed preview instead of waiting for a full refresh.
  final ValueChanged<ProjectMediaItem>? onRetryPreview;
  final ValueChanged<ProjectMediaItem>? onRemove;
  final ValueChanged<ProjectMediaItem>? onRelink;

  /// Offered when the page holds at least one source this host cannot see.
  ///
  /// The per-row menu fixes one file, which is right for one file; a folder that
  /// moved breaks every file in it, and the CLI answers that case in one command.
  /// A surface that only offered the per-row route would make the same work a
  /// person's problem purely because they are in the app.
  final VoidCallback? onRelinkMissing;
  final Future<void> Function(ProjectMediaItem media)? onGenerateCaptions;
  final VoidCallback? onManageSpeechModel;
  final Future<void> Function(ProjectMediaItem media)? onCleanUpAudio;
  final Future<void> Function(ProjectMediaItem media)? onInsertMedia;
  final VoidCallback? onClose;

  /// Hidden when the tab strip already names the category.
  final bool showTitle;

  /// A library of a hundred clips is unusable without a filter. The field owns
  /// a controller so a keystroke re-filters without rebuilding the editor.
  final TextEditingController? searchController;

  /// Asks the engine to search the WHOLE library for this text.
  ///
  /// Without it the field can only filter the pages this panel has loaded, which is
  /// why an empty result used to read as a fact about a library nobody had read:
  /// the panel never sees the rows it did not load, so no amount of care here could
  /// answer "is there anything else". With it, the page that comes back IS the
  /// answer, and its `totalCount` is a count of matches rather than of rows seen.
  final ValueChanged<String>? onSearch;

  @override
  Widget build(BuildContext context) {
    final controller = searchController;
    final updates = previewUpdates;
    if (controller == null) {
      if (updates == null) return _panel(context, '');
      return ValueListenableBuilder<Map<String, ProjectMediaPreview>>(
        valueListenable: updates,
        builder: (context, live, _) => _panel(context, '', liveUpdates: live),
      );
    }
    // Setting `text` programmatically does NOT fire `onChanged`, so clearing has to
    // tell the engine itself: without this the field went empty, the local filter
    // showed every loaded row, and the engine's page stayed the one answer it gave
    // for the search that was just erased.
    void clearSearch() {
      controller
        ..text = ''
        ..selection = const TextSelection.collapsed(offset: 0);
      onSearch?.call('');
    }

    if (updates == null) {
      return ValueListenableBuilder<TextEditingValue>(
        valueListenable: controller,
        builder: (context, value, _) =>
            _panel(context, value.text, onClearSearch: clearSearch),
      );
    }
    return ValueListenableBuilder<TextEditingValue>(
      valueListenable: controller,
      builder: (context, value, _) =>
          ValueListenableBuilder<Map<String, ProjectMediaPreview>>(
            valueListenable: updates,
            builder: (context, live, _) => _panel(
              context,
              value.text,
              liveUpdates: live,
              onClearSearch: clearSearch,
            ),
          ),
    );
  }

  Widget _panel(
    BuildContext context,
    String searchQuery, {
    Map<String, ProjectMediaPreview> liveUpdates = const {},
    VoidCallback? onClearSearch,
  }) {
    assert(() {
      mediaLibraryPanelBuilds += 1;
      return true;
    }());
    final library = page?.items ?? const <ProjectMediaItem>[];
    // Counted from the page the panel already holds, not passed in: a second caller
    // computing the same number is a second thing that can disagree with the rows a
    // person can see.
    final missingCount = library.where((item) => !item.sourceAvailable).length;
    final needle = searchQuery.trim().toLowerCase();
    final items = needle.isEmpty
        ? library
        : library
              .where(
                (item) =>
                    mediaDisplayName(item.sourceUri)
                        .toLowerCase()
                        .contains(needle),
              )
              .toList(growable: false);
    final filtering = needle.isNotEmpty;
    // The actions are built once and laid out two ways. Wide enough, they Wrap,
    // so a narrow column stacks them rather than pushing one off the edge.
    // Shorter than their own two lines, they become one scrolling row instead:
    // measured 2026-12-07 at 1440x320 with a 200 % text setting the panel was
    // given 90.6 px and the wrapped pair needed 108, so the containing Column
    // overflowed by 17 px over the empty state's hint. A row that scrolls keeps
    // both actions at full size and at one line; neither is dropped.
    final actions = <Widget>[
      OutlinedButton.icon(
        key: const ValueKey('media-import'),
        onPressed: onImport,
        icon: const Icon(Icons.add, size: 16),
        label: const Text('Import Media'),
      ),
      OutlinedButton.icon(
        key: const ValueKey('media-import-folder'),
        onPressed: onImportFolder,
        icon: const Icon(Icons.create_new_folder_outlined, size: 16),
        label: const Text('Import Folder'),
      ),
      // Drawn only when something is actually missing: a repair button on a
      // healthy library is a control that teaches people it does nothing, and
      // the count goes in the label so the row says how much work it is about
      // to do.
      if (onRelinkMissing != null && missingCount > 0)
        OutlinedButton.icon(
          key: const ValueKey('media-relink-missing'),
          onPressed: onRelinkMissing,
          icon: const Icon(Icons.link_off, size: 16),
          label: Text('Relink $missingCount Missing…'),
        ),
    ];
    return ColoredBox(
      key: const ValueKey('project-media-panel'),
      color: OrColors.backgroundRaised,
      child: LayoutBuilder(
        // The panel is the tool column's share of the window, which at a 200 %
        // text setting and a short window is less than its own header. It
        // DROPS the search field and the count when there is no room for them,
        // by the same rule the timeline uses for its control row: a convenience
        // over the list yields to the list, the import buttons and the way into
        // a missing file. Measured 2026-12-07 at 1024x360 with 200 % text, the
        // tool column was given 114.6 px and the top-level Column overflowed by
        // 45 px over the empty state's own hint.
        builder: (context, constraints) {
          // The threshold scales with the text, because what it measures is how
          // many lines of text the panel's own furniture takes. It was a constant
          // 180 chosen at 200 %, and at 300 % on a 320x440 window the panel was
          // given 318.8 px while its header, wrapped actions and empty state needed
          // 361.8 — `A RenderFlex overflowed by 43 pixels on the bottom` from the
          // Column at `:229` (measured 2026-12-08). The cap is 2.0 because past it
          // the extra height a scale claims is larger than the furniture ever grows:
          // the actions become one sideways-scrolling row at that point.
          final scale = MediaQuery.textScalerOf(context)
              .scale(1)
              .clamp(1.0, 2.0);
          final roomy = constraints.maxHeight >= 180 * scale;
          return Column(
            crossAxisAlignment: CrossAxisAlignment.stretch,
            children: [
              if (showTitle) ...[
                EditorPanelHeader(
                  title: 'Media',
                  trailing: onClose == null
                      ? null
                      : IconButton(
                          key: const ValueKey('mobile-tool-sheet-close'),
                          tooltip: 'Close tool panel',
                          onPressed: onClose,
                          icon: const Icon(Icons.close_outlined),
                        ),
                ),
                const Divider(height: 1),
              ] else if (onClose != null)
                Align(
                  alignment: Alignment.centerRight,
                  child: IconButton(
                    key: const ValueKey('mobile-tool-sheet-close'),
                    tooltip: 'Close tool panel',
                    onPressed: onClose,
                    icon: const Icon(Icons.close_outlined),
                  ),
                ),
              Padding(
                padding: const EdgeInsets.fromLTRB(
                  OrSpacing.x2,
                  OrSpacing.x2,
                  OrSpacing.x2,
                  0,
                ),
                // The three import actions are controls, not prose, and a control
                // that triples in height takes the room the list was going to get:
                // measured 2026-12-08 at `text_scale: 3.0` in a 320 px tool column
                // 578 px tall, each button was 98 px, the wrapped column took 294
                // of them and the media list was left 14 px -- so the row a person
                // opened the panel for was one sliver, and `relink-credit` could
                // not reach its own `media-actions-…` button under the timeline.
                // Clamping here is the same trade the timeline's track header makes
                // (`_trackHeaderMaxTextScale` in
                // `apps/or_app/lib/screens/editor_timeline_panel.dart`): the label
                // grows as far as its row allows instead of pushing the list away.
                child: MediaQuery.withClampedTextScaling(
                  maxScaleFactor: 2.0,
                  child: roomy
                      ? Wrap(
                          spacing: OrSpacing.x1,
                          runSpacing: OrSpacing.x1,
                          children: actions,
                        )
                      : SingleChildScrollView(
                          scrollDirection: Axis.horizontal,
                          child: Row(
                            children: [
                              for (final action in actions) ...[
                                action,
                                const SizedBox(width: OrSpacing.x1),
                              ],
                            ],
                          ),
                        ),
                ),
              ),
              // The FIELD is drawn whenever there is a page, not only when the page has
              // rows. While a search is in flight the panel narrows to nothing — the
              // local filter runs over the rows the new page has not arrived for — and a
              // field that disappeared at that moment took its own value with it: the
              // cursor, the selection and any further typing. Measured by a lane that
              // types one character at a time, which lost its input after the second.
              if (page != null && roomy)
                Padding(
                  padding: const EdgeInsets.fromLTRB(
                    OrSpacing.x2,
                    OrSpacing.x2,
                    OrSpacing.x2,
                    0,
                  ),
                  child: TextField(
                    key: const ValueKey('media-search'),
                    controller: searchController,
                    // The engine searches the whole library; the local filter below is
                    // what keeps the field responsive while that answer is in flight, so
                    // the two are not alternatives. `onSearch` carries every keystroke
                    // because a search a person has to press Enter for is not the same
                    // control as a filter that answers as they type.
                    onChanged: onSearch,
                    textInputAction: TextInputAction.search,
                    style: const TextStyle(
                      color: OrColors.text,
                      fontSize: OrType.metadataCompactSize,
                    ),
                    decoration: InputDecoration(
                      isDense: true,
                      hintText: 'Search media',
                      hintStyle: const TextStyle(
                        color: OrColors.textMuted,
                        fontSize: OrType.metadataCompactSize,
                      ),
                      prefixIcon: const Icon(
                        Icons.search,
                        size: 16,
                        color: OrColors.textMuted,
                      ),
                      prefixIconConstraints: const BoxConstraints(
                        minWidth: 30,
                        minHeight: 30,
                      ),
                      contentPadding: const EdgeInsets.symmetric(
                        horizontal: OrSpacing.x2,
                        vertical: OrSpacing.x1,
                      ),
                      border: OutlineInputBorder(
                        borderRadius: BorderRadius.circular(OrRadii.small),
                        borderSide: const BorderSide(color: OrColors.border),
                      ),
                      enabledBorder: OutlineInputBorder(
                        borderRadius: BorderRadius.circular(OrRadii.small),
                        borderSide: const BorderSide(color: OrColors.border),
                      ),
                      focusedBorder: OutlineInputBorder(
                        borderRadius: BorderRadius.circular(OrRadii.small),
                        borderSide: const BorderSide(color: OrColors.selection),
                      ),
                    ),
                  ),
                ),
              if (page != null && roomy)
                Padding(
                  padding: const EdgeInsets.fromLTRB(
                    OrSpacing.x3,
                    OrSpacing.x2,
                    OrSpacing.x3,
                    0,
                  ),
                  child: Text(
                    // A search is answered by the ENGINE over the whole library, so the
                    // page in hand is a page of matches and its `totalCount` counts
                    // matches. That is why the filtered line says "match" rather than
                    // "of N items": the number beside it is the answer, not the size of
                    // the library. An unfiltered page is still a slice of everything, so
                    // it keeps saying how much of it is on screen.
                    switch ((filtering, page?.nextOffset != null)) {
                      (true, true) =>
                        '${items.length} of ${page?.totalCount ?? items.length} '
                            'matches · more available',
                      (true, false) =>
                        '${page?.totalCount ?? items.length} '
                            '${(page?.totalCount ?? items.length) == 1 ? 'match' : 'matches'}',
                      (false, true) =>
                        '${library.length} '
                            '${library.length == 1 ? 'item' : 'items'} · more available',
                      (false, false) =>
                        '${library.length} '
                            '${library.length == 1 ? 'item' : 'items'}',
                    },
                    key: const ValueKey('media-count'),
                    style: const TextStyle(
                      color: OrColors.textMuted,
                      fontSize: OrType.tinySize,
                    ),
                  ),
                ),
              if (loading && items.isEmpty)
                const Expanded(
                  child: Center(
                    child: CircularProgressIndicator(strokeWidth: 2),
                  ),
                )
              else if (items.isEmpty && error == null && filtering)
                Expanded(
                  // A sentence about the search, drawn in whatever height the panel
                  // has left. At a 200 % text setting the sentence wraps to four
                  // lines and the button under it no longer fit: measured
                  // 2026-12-07 at 1024x600 with 200 % text, `A RenderFlex
                  // overflowed by 52 pixels on the bottom.` from
                  // `editor_media_library.dart:365`. The hint scrolls, so a longer
                  // sentence costs scroll rather than losing its own Clear search
                  // button — which is the way OUT of the state the sentence is
                  // about.
                  child: SingleChildScrollView(
                    child: Align(
                      alignment: Alignment.topCenter,
                      child: Padding(
                        padding: const EdgeInsets.fromLTRB(
                          OrSpacing.x3,
                          OrSpacing.x4,
                          OrSpacing.x3,
                          0,
                        ),
                        child: Column(
                          mainAxisSize: MainAxisSize.min,
                          children: [
                            Text(
                              // A filter runs over the pages this panel has LOADED, so an
                              // empty result is a fact about those rows, not about the
                              // library: saying "no media matches" while fifty of two
                              // hundred and twelve items are in hand is the same wrong
                              // answer the CLI's bounded folder walk had to stop giving.
                              // When more pages exist the sentence says what was searched
                              // and the button beside it loads the rest.
                              _emptySearchSentence(
                                searchController?.text ?? '',
                                page,
                              ),
                              textAlign: TextAlign.center,
                              style: TextStyle(
                                color: OrColors.textMuted,
                                fontSize: OrType.metadataCompactSize,
                              ),
                            ),
                            if (onClearSearch != null) ...[
                              const SizedBox(height: OrSpacing.x2),
                              TextButton(
                                key: const ValueKey('media-search-clear'),
                                onPressed: onClearSearch,
                                child: const Text('Clear search'),
                              ),
                            ],
                          ],
                        ),
                      ),
                    ),
                  ),
                )
              else if (items.isEmpty && error == null)
                // A centred sentence in the middle of a tall panel reads as a
                // broken panel. The hint sits under the actions that resolve it.
                //
                // It scrolls for the same reason as the filtered branch above: the
                // hint and its own instruction are taller than a short panel under
                // a large text setting.
                const Expanded(
                  child: SingleChildScrollView(
                    child: Align(
                      alignment: Alignment.topCenter,
                      child: Padding(
                        padding: EdgeInsets.fromLTRB(
                          OrSpacing.x3,
                          OrSpacing.x4,
                          OrSpacing.x3,
                          0,
                        ),
                        child: Column(
                          mainAxisSize: MainAxisSize.min,
                          children: [
                            Icon(
                              Icons.video_library_outlined,
                              size: 22,
                              color: OrColors.textMuted,
                            ),
                            SizedBox(height: OrSpacing.x2),
                            Text(
                              'Import a video, image or audio file to start.',
                              key: ValueKey('media-library-empty'),
                              textAlign: TextAlign.center,
                              style: TextStyle(
                                color: OrColors.textMuted,
                                fontSize: OrType.metadataCompactSize,
                              ),
                            ),
                          ],
                        ),
                      ),
                    ),
                  ),
                )
              else
                Expanded(
                  child: ListView(
                    key: const ValueKey('media-list'),
                    padding: const EdgeInsets.all(OrSpacing.x2),
                    children: [
                      for (final item in items)
                        Padding(
                          padding: const EdgeInsets.only(bottom: OrSpacing.x2),
                          child: EditorMediaLibraryItem(
                            item: item,
                            preview:
                                liveUpdates[item.mediaId] ??
                                previews[item.mediaId],
                            onRetry: onRetryPreview == null
                                ? null
                                : () => onRetryPreview!(item),
                            onAddToTimeline: onInsertMedia == null
                                ? null
                                : () => unawaited(onInsertMedia!(item)),
                            onRemove: onRemove == null
                                ? null
                                : () => onRemove!(item),
                            onRelink: onRelink == null
                                ? null
                                : () => onRelink!(item),
                            onGenerateCaptions:
                                onGenerateCaptions == null ||
                                    item.audioDetails == null
                                ? null
                                : () => unawaited(onGenerateCaptions!(item)),
                            onManageSpeechModel: onManageSpeechModel,
                            onCleanUpAudio:
                                onCleanUpAudio == null ||
                                    item.audioDetails == null
                                ? null
                                : () => unawaited(onCleanUpAudio!(item)),
                          ),
                        ),
                      if (error != null) ...[
                        Padding(
                          padding: const EdgeInsets.all(OrSpacing.x2),
                          child: Semantics(
                            liveRegion: true,
                            child: Text(
                              error!,
                              key: const ValueKey('media-library-error'),
                              style: const TextStyle(
                                color: OrColors.textSecondary,
                                fontSize: OrType.tinySize,
                              ),
                            ),
                          ),
                        ),
                        TextButton(
                          key: const ValueKey('media-library-retry'),
                          // A retry while another page request is in flight would
                          // queue the same load twice and reset the appended page.
                          onPressed: loading || loadingMore ? null : onRefresh,
                          child: const Text('Retry'),
                        ),
                      ],
                      if (page?.nextOffset != null)
                        TextButton.icon(
                          key: const ValueKey('media-load-more'),
                          onPressed: loadingMore ? null : onLoadMore,
                          icon: loadingMore
                              ? const SizedBox.square(
                                  dimension: 14,
                                  child: CircularProgressIndicator(
                                    strokeWidth: 2,
                                  ),
                                )
                              : const Icon(Icons.expand_more, size: 17),
                          label: const Text('Load more'),
                        ),
                    ],
                  ),
                ),
            ],
          );
        },
      ),
    );
  }
}

class EditorMediaLibraryItem extends StatelessWidget {
  const EditorMediaLibraryItem({
    super.key,
    required this.item,
    required this.preview,
    this.onRetry,
    required this.onAddToTimeline,
    required this.onRelink,
    required this.onRemove,
    required this.onGenerateCaptions,
    this.onManageSpeechModel,
    required this.onCleanUpAudio,
  });

  final ProjectMediaItem item;
  final ProjectMediaPreview? preview;

  /// Retries the preview after it failed.
  final VoidCallback? onRetry;
  final VoidCallback? onAddToTimeline;
  final VoidCallback? onRelink;
  final VoidCallback? onRemove;
  final VoidCallback? onGenerateCaptions;
  final VoidCallback? onManageSpeechModel;
  final VoidCallback? onCleanUpAudio;

  @override
  Widget build(BuildContext context) {
    final name = mediaDisplayName(item.sourceUri);
    final supportsTimelineDrag =
        item.videoDetails != null || item.audioDetails != null;
    final details = <String>[
      if (item.formatNames.isNotEmpty) item.formatNames.join(', '),
      if (item.duration != null) item.duration!,
      if (item.videoDetails != null) item.videoDetails!,
      if (item.audioDetails != null) 'Audio · ${item.audioDetails}',
      if (item.provenanceTool != null)
        'From ${item.provenanceTool}'
            '${item.provenanceVersion == null ? '' : ' ${item.provenanceVersion}'}',
      // A file OR generated says so where the file is listed, next to the credit
      // its licence requires — otherwise the only place a person could learn that
      // a sound came from the bundled catalogue is a project JSON.
      if (item.assetId != null)
        item.assetCredit == null
            ? 'From the bundled catalogue'
            : 'Catalogued · credit: ${item.assetCredit}',
    ];
    Widget dragHandle() => Tooltip(
      message: 'Drag to Timeline',
      child: SizedBox(
        key: ValueKey('media-drag-handle-${item.mediaId}'),
        width: 40,
        height: 40,
        child: const Icon(Icons.drag_indicator, size: 18),
      ),
    );
    Widget dragAction() => Draggable<ProjectMediaItem>(
      key: ValueKey('media-drag-${item.mediaId}'),
      data: item,
      affinity: Axis.horizontal,
      dragAnchorStrategy: pointerDragAnchorStrategy,
      feedback: Material(
        color: OrColors.surface,
        borderRadius: BorderRadius.circular(OrRadii.small),
        child: SizedBox(
          width: 220,
          child: Padding(
            padding: const EdgeInsets.all(OrSpacing.x2),
            child: Text(
              'Add ${mediaDisplayName(item.sourceUri)} to Timeline',
              maxLines: 1,
              overflow: TextOverflow.ellipsis,
              style: const TextStyle(
                color: OrColors.text,
                fontSize: OrType.tinySize,
              ),
            ),
          ),
        ),
      ),
      childWhenDragging: Opacity(opacity: 0.45, child: dragHandle()),
      child: dragHandle(),
    );
    List<Widget> actionWidgets() => [
      if (supportsTimelineDrag) dragAction(),
      if (item.videoDetails != null || item.audioDetails != null)
        Semantics(
          container: true,
          button: true,
          label: 'Add to Timeline',
          child: IconButton(
            key: ValueKey('media-add-timeline-${item.mediaId}'),
            tooltip: 'Add to Timeline',
            onPressed: onAddToTimeline,
            visualDensity: VisualDensity.compact,
            icon: const Icon(Icons.playlist_add_outlined, size: 18),
            color: OrColors.textMuted,
          ),
        ),
      Semantics(
        container: true,
        button: true,
        label: 'Media actions',
        child: PopupMenuButton<String>(
          key: ValueKey('media-actions-${item.mediaId}'),
          tooltip: 'Media actions',
          onSelected:
              onRelink == null &&
                  onRemove == null &&
                  onGenerateCaptions == null &&
                  onManageSpeechModel == null &&
                  onCleanUpAudio == null &&
                  item.provenanceTool == null
              ? null
              : (action) {
                  if (action == 'relink') onRelink?.call();
                  if (action == 'remove') onRemove?.call();
                  if (action == 'transcribe') onGenerateCaptions?.call();
                  if (action == 'speech-model') onManageSpeechModel?.call();
                  if (action == 'cleanup') onCleanUpAudio?.call();
                  if (action == 'provenance') {
                    showMediaProvenanceDialog(context, item);
                  }
                },
          itemBuilder: (context) => [
            if (item.provenanceTool != null)
              PopupMenuItem(
                key: ValueKey('media-provenance-${item.mediaId}'),
                value: 'provenance',
                child: const Text('Where This Came From…'),
              ),
            if (onRelink != null)
              PopupMenuItem(
                key: ValueKey('media-relink-${item.mediaId}'),
                value: 'relink',
                child: const Text('Relink Source'),
              ),
            if (onRemove != null)
              PopupMenuItem(
                key: ValueKey('media-remove-${item.mediaId}'),
                value: 'remove',
                child: const Text('Remove from Project'),
              ),
            if (onGenerateCaptions != null)
              PopupMenuItem(
                key: ValueKey('media-generate-captions-${item.mediaId}'),
                value: 'transcribe',
                child: const Text('Generate Captions'),
              ),
            if (onManageSpeechModel != null)
              PopupMenuItem(
                key: ValueKey('media-speech-model-${item.mediaId}'),
                value: 'speech-model',
                child: const Text('Speech Model…'),
              ),
            // Only a file with audio can be cleaned, and the result is a new
            // item rather than a change to this one.
            if (onCleanUpAudio != null && item.audioDetails != null)
              PopupMenuItem(
                key: ValueKey('media-clean-audio-${item.mediaId}'),
                value: 'cleanup',
                child: const Text('Clean up Audio'),
              ),
          ],
          child: const SizedBox(
            width: 40,
            height: 40,
            child: Icon(Icons.more_vert, size: 17, color: OrColors.textMuted),
          ),
        ),
      ),
    ];
    Widget actions() =>
        Row(mainAxisSize: MainAxisSize.min, children: actionWidgets());
    Widget metadata() => Expanded(
      child: Tooltip(
        message: '$name\n${item.sourceUri}',
        child: Padding(
          padding: const EdgeInsets.symmetric(vertical: OrSpacing.x2),
          child: Column(
            crossAxisAlignment: CrossAxisAlignment.start,
            children: [
              Text(
                name,
                key: ValueKey('media-name-${item.mediaId}'),
                maxLines: 1,
                overflow: TextOverflow.ellipsis,
                style: const TextStyle(
                  color: OrColors.text,
                  fontSize: OrType.tinySize,
                  fontWeight: FontWeight.w500,
                ),
              ),
              if (details.isNotEmpty)
                Text(
                  details.join(' · '),
                  maxLines: 3,
                  overflow: TextOverflow.ellipsis,
                  style: const TextStyle(
                    color: OrColors.textMuted,
                    fontSize: OrType.tinySize,
                    height: 1.35,
                  ),
                ),
              // A missing source is the one media state that needs a sentence of
              // its own: the row still lists the file's format and duration, and
              // without this line nothing says the clip will play nothing.
              if (!item.sourceAvailable)
                Padding(
                  padding: const EdgeInsets.only(top: 2),
                  child: Text(
                    'Source file is missing — Relink Source to point at it again',
                    key: ValueKey('media-missing-${item.mediaId}'),
                    maxLines: 2,
                    overflow: TextOverflow.ellipsis,
                    style: const TextStyle(
                      color: OrColors.warning,
                      fontSize: OrType.tinySize,
                      height: 1.3,
                    ),
                  ),
                ),
            ],
          ),
        ),
      ),
    );
    // The tooltip answers "which file is this" when two rows share a name, so it
    // carries the whole source URI — and the file's own name at the top. It used
    // to lead with `Media ID: <uuid>`, which is an internal identifier
    // (docs/design/ux-invariants.md) nobody can act on.
    final card = Container(
      key: ValueKey('media-item-${item.mediaId}'),
      padding: const EdgeInsets.only(left: OrSpacing.x2),
      decoration: BoxDecoration(
        color: OrColors.surface,
        border: Border.all(color: OrColors.border),
        borderRadius: BorderRadius.circular(OrRadii.small),
      ),
      child: LayoutBuilder(
        builder: (context, constraints) {
          final narrow = constraints.maxWidth < 270;
          final leading = [
            EditorMediaItemPreview(
              item: item,
              preview: preview,
              onRetry: onRetry,
            ),
            const SizedBox(width: OrSpacing.x2),
            metadata(),
          ];
          if (narrow) {
            return Column(
              mainAxisSize: MainAxisSize.min,
              children: [
                Row(children: leading),
                Align(alignment: Alignment.centerRight, child: actions()),
              ],
            );
          }
          return Row(children: [...leading, ...actionWidgets()]);
        },
      ),
    );
    return card;
  }
}
