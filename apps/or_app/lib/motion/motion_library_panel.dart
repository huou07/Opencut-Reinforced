import 'dart:async';
import 'dart:convert';
import 'dart:io';
import 'dart:math' as math;

import 'package:flutter/foundation.dart' show kIsWeb;
import 'package:flutter/material.dart';
import 'package:or_app_bridge/or_app_bridge.dart';

import '../design/or_colors.dart';
import '../design/or_spacing.dart';
import '../design/or_typography.dart';
import 'motion_insert.dart';
import 'motion_render_failure.dart';
import '../widgets/or_widgets.dart';
import 'motion_insert_log.dart';
import 'motion_library_controller.dart';
import 'motion_library_models.dart';
import 'motion_scene_editor.dart';
import 'motion_starters.dart';

/// The last segment of a host path, without asking dart:io for its separator.
String motionBaseName(String path) {
  final parts = path.split(RegExp(r'[\\/]'));
  return parts.isEmpty ? path : parts.last;
}

const List<String> motionAssetCategories = [
  'background',
  'people',
  'nature',
  'animal',
  'vehicle',
  'object',
  'text',
  'shape',
  'icon',
  'chart',
  'effect',
  'motion',
];

/// The Motion tool panel: browse the asset library, adjust an asset, compose a
/// scene and drag an asset onto the timeline.
/// The largest text scale the Motion panel's pinned bottom block can honour.
///
/// The block is two rows and four tap targets that must stay visible -- it holds
/// the insert action and the way to re-render -- so it cannot buy room by
/// scrolling. At 300 % its own rows painted over each other and over the panel's
/// bottom edge; at 200 % they fit, which is the widest setting the lanes exercise.
const double _pinnedRowMaxTextScale = 2.0;

class MotionLibraryPanel extends StatefulWidget {
  const MotionLibraryPanel({
    super.key,
    required this.controller,
    required this.onInsertClip,
    required this.onNotice,
    required this.onOpenCodeMotion,
    this.outputDirectory,
    this.pickImage,
    this.pickScene,
  });

  final MotionLibraryController controller;

  /// Imports a materialised video and inserts it on the timeline.
  final Future<bool> Function(String path) onInsertClip;
  final ValueChanged<String> onNotice;
  final VoidCallback onOpenCodeMotion;

  /// A project-adjacent folder where materialised videos are written.
  final String? outputDirectory;

  /// Returns one PNG path, or null when the user cancels. The shell supplies
  /// this from the shared file picker so Android SAF and the UI harness work.
  final Future<String?> Function()? pickImage;

  /// Returns one `.ormotion.json` path, or null when the user cancels.
  final Future<String?> Function()? pickScene;

  @override
  State<MotionLibraryPanel> createState() => _MotionLibraryPanelState();
}

class _MotionLibraryPanelState extends State<MotionLibraryPanel> {
  final _search = TextEditingController();
  final _sceneKey = GlobalKey();
  bool _working = false;

  MotionLibraryController get controller => widget.controller;

  @override
  void initState() {
    super.initState();
    controller.addListener(_onChanged);
    controller.insertLog?.addListener(_onChanged);
    unawaited(controller.initialize());
  }

  @override
  void dispose() {
    controller.removeListener(_onChanged);
    controller.insertLog?.removeListener(_onChanged);
    _search.dispose();
    super.dispose();
  }

  void _onChanged() {
    if (mounted) setState(() {});
  }

  Future<void> _importImage() async {
    final pick = widget.pickImage;
    if (pick == null) {
      widget.onNotice('Importing an image is unavailable here.');
      return;
    }
    final path = await pick();
    if (path == null || path.isEmpty) return;
    final name = motionBaseName(path);
    final asset = await controller.importImage(
      path,
      name: name.replaceAll(RegExp(r'\.png$'), ''),
    );
    if (!mounted) return;
    widget.onNotice(
      asset == null
          ? (controller.error ?? 'The image could not be imported.')
          : 'Imported ${asset.name}',
    );
  }

  /// Imports a FOLDER of numbered frames by picking any one of them.
  ///
  /// A folder dialog is one gesture fewer but a worse one here: the platform pickers
  /// this app has ask for files, and the frames of a sequence are files. Picking one
  /// frame and finding its siblings also states which naming pattern to use, which a
  /// folder choice would have to ask for afterwards.
  Future<void> _importSequence() async {
    final pick = widget.pickImage;
    if (pick == null) {
      widget.onNotice('Importing a sequence is unavailable here.');
      return;
    }
    final path = await pick();
    if (path == null || path.isEmpty) return;
    if (kIsWeb) {
      widget.onNotice(
        'A browser cannot list the folder around a frame. Import a single image '
        'here, or open the project on the host to import a sequence.',
      );
      return;
    }
    final separator = path.contains('\\') ? '\\' : '/';
    final folder = path.split(separator)..removeLast();
    final name = folder.isEmpty ? path : folder.last;
    // Behaviour is routed through a top-level function so a lane can test the derivation
    // without building the panel: a widget lane proves the panel calls it, and a unit lane
    // proves what it answers.
    final siblings = siblingsOf(path, separator);
    if (siblings == null) {
      widget.onNotice(
        'That file is not named like a frame. A sequence needs names such as '
        'frame-0000.png so the frames can be counted.',
      );
      return;
    }
    if (siblings.orphaned > 0) {
      widget.onNotice(
        'That folder holds ${siblings.count} frame'
        '${siblings.count == 1 ? '' : 's'} from ${siblings.first}, and '
        '${siblings.orphaned} more that are not next to them. A sequence has to be '
        'numbered without gaps.',
      );
      return;
    }
    final asset = await controller.importSequence(
      folder.join(separator),
      name: name,
      count: siblings.count,
      firstIndex: siblings.first,
      pattern: siblings.pattern,
    );
    if (!mounted) return;
    widget.onNotice(
      asset == null
          ? (controller.error ?? 'The sequence could not be imported.')
          : 'Imported ${asset.name} (${siblings.count} frames'
                '${siblings.first == 0 ? '' : ', numbered from ${siblings.first}'})',
    );
  }

  /// Opens an untrusted `.ormotion.json` file into the editable canvas.
  Future<void> _importScene() async {
    final pick = widget.pickScene;
    if (pick == null) {
      widget.onNotice('Opening a scene file is unavailable here.');
      return;
    }
    final path = await pick();
    if (path == null || path.isEmpty || !mounted) return;
    final view = await controller.importSceneFile(path);
    if (!mounted) return;
    widget.onNotice(
      view == null
          ? (controller.error ?? 'The scene file could not be opened.')
          : 'Imported ${view.name} — edit it on the canvas.',
    );
  }

  /// Reopens a scene saved to the library and puts it back on the canvas.
  Future<void> _editSavedScene(MotionAssetEntryView entry) async {
    final view = await controller.openSceneAsset(entry.assetId);
    if (!mounted) return;
    if (view == null) {
      widget.onNotice(
        controller.error ?? 'The saved scene could not be opened.',
      );
      return;
    }
    widget.onNotice('Editing ${view.name}');
    await showMotionSceneEditor(context, controller);
  }

  /// The sentence a refused render deserves.
  ///
  /// The bridge forwards four rasteriser and encoder refusals as
  /// `failure(error.code(), error.code().to_owned(), …)`
  /// (`crates/or_app_bridge/src/api/motion.rs`), so `view.message` IS the wire
  /// code for them: this panel used to print `MOTION_INVALID_JSON` where the
  /// materialise dialog already prints the table's sentence. When no view came
  /// back at all the controller's own error is the only thing there is.
  String _refusal(MotionMaterializationView? view) => motionRenderFailure(
    view?.code,
    view?.message,
    fallback: controller.error ?? motionRenderFallback,
  );

  /// The path one render goes to (the rule lives in `motionOutputPath`).
  String? _outputPath(String label) =>
      motionOutputPath(widget.outputDirectory, label);

  Future<void> _insert({required bool draft}) async {
    final output = _outputPath(draft ? 'scene' : 'asset');
    if (output == null) {
      widget.onNotice(motionNeedsProject);
      return;
    }
    setState(() => _working = true);
    try {
      final view = draft
          ? await controller.materializeDraft(output)
          : await controller.materializeSelected(output);
      if (!mounted) return;
      if (view == null || !view.succeeded) {
        widget.onNotice(_refusal(view));
        return;
      }
      final added = await widget.onInsertClip(view.outputPath);
      if (!mounted) return;
      if (added) {
        controller.recordInsert(
          view,
          draft ? MotionInsertSource.draft : MotionInsertSource.asset,
        );
      }
      widget.onNotice(motionInsertSentence(added: added));
    } finally {
      if (mounted) setState(() => _working = false);
    }
  }

  /// Renders the same draft or selection again after the timeline copy exists.
  Future<void> _renderAgain() async {
    final record = controller.insertLog?.last;
    if (record == null || !record.rerenderable) return;
    final output = _outputPath('again');
    if (output == null) {
      widget.onNotice(motionNeedsProject);
      return;
    }
    setState(() => _working = true);
    try {
      final view = record.source == MotionInsertSource.asset
          ? await controller.materializeSelected(output)
          : await controller.materializeDraft(output);
      if (!mounted) return;
      if (view == null || !view.succeeded) {
        widget.onNotice(_refusal(view));
        return;
      }
      final added = await widget.onInsertClip(view.outputPath);
      if (!mounted) return;
      if (added) controller.recordInsert(view, record.source);
      widget.onNotice(
        added
            ? 'Motion clip rendered again.'
            : 'The re-rendered clip could not be inserted.',
      );
    } finally {
      if (mounted) setState(() => _working = false);
    }
  }

  Future<void> _saveScene() async {
    final name = await _askSceneName();
    if (name == null) return;
    final saved = await controller.saveSceneToLibrary(name: name);
    if (!mounted) return;
    widget.onNotice(
      saved == null
          ? (controller.error ?? 'The scene could not be saved.')
          : 'Saved ${saved.name} to the motion library.',
    );
  }

  Future<String?> _askSceneName() async {
    final field = TextEditingController(text: 'Composition');
    // One place decides what "Save" means, so Enter in the name field and a
    // click on the button cannot drift apart.
    void save(BuildContext dialogContext) =>
        Navigator.of(dialogContext).pop(field.text.trim());
    final name = await showDialog<String>(
      context: context,
      builder: (context) => AlertDialog(
        backgroundColor: OrColors.surface,
        title: const Text('Save scene to library'),
        content: TextField(
          key: const ValueKey('motion-scene-name'),
          controller: field,
          autofocus: true,
          onSubmitted: (_) => save(context),
          decoration: const InputDecoration(labelText: 'Name'),
        ),
        actions: [
          TextButton(
            onPressed: () => Navigator.of(context).pop(),
            child: const Text('Cancel'),
          ),
          FilledButton(
            key: const ValueKey('motion-scene-save-confirm'),
            onPressed: () => save(context),
            child: const Text('Save'),
          ),
        ],
      ),
    );
    // The route is still animating out when this returns, and its field keeps
    // painting for the length of that animation: disposing the controller here
    // threw `A TextEditingController was used after being disposed` on EVERY
    // save, which no lane could see because nothing had ever opened this
    // dialog. `editor_timeline_actions.dart` waits for the same reason.
    await Future<void>.delayed(const Duration(milliseconds: 250));
    field.dispose();
    return name == null || name.isEmpty ? null : name;
  }

  @override
  Widget build(BuildContext context) {
    final entries = controller.visibleEntries;
    return ColoredBox(
      key: const ValueKey('motion-library-panel'),
      color: OrColors.backgroundRaised,
      child: LayoutBuilder(
        builder: (context, constraints) {
          // The scene editor sits between the list and the pinned actions. It
          // takes a share of the free height rather than a computed pixel size:
          // a fixed height assumed 60 px for the pinned rows and overflowed by
          // 16 px at the Windows test surface (320x418.8), where a message row
          // makes those rows taller. Shares cannot overflow; the editor scrolls
          // inside its share and the insert action never scrolls away.
          final editing = math.min(320.0, constraints.maxHeight * 0.55);
          // The header is a fixed 38 px row above an Expanded list and a pinned
          // action row, so a panel shorter than the fixed rows overflows before
          // the list is reached: measured 2026-12-07 at 1024x360 with a 200 %
          // text setting the rail gave this panel 114.6 px and the column
          // overflowed by 34 px. The tab strip above already names the panel, so
          // the header is the row that goes; the actions stay.
          final roomy = constraints.maxHeight >= 160;
          return Column(
            crossAxisAlignment: CrossAxisAlignment.stretch,
            children: [
              if (roomy) _header(),
              if (controller.busy || _working)
                const LinearProgressIndicator(minHeight: 2),
              // Messages live above the list, not inside it: an error that scrolls
              // away is an error the user never reads.
              if (controller.error != null || controller.notice != null)
                Padding(
                  padding: const EdgeInsets.fromLTRB(
                    OrSpacing.x3,
                    OrSpacing.x1,
                    OrSpacing.x3,
                    0,
                  ),
                  child: _messages(),
                ),
              Expanded(
                flex: 3,
                child: ListView(
                  // Keyed so a lane can scroll the library itself: at a large
                  // text setting the starters, the search field and the category
                  // chips are taller than the list viewport, and the assets a
                  // person came for are below them.
                  key: const ValueKey('motion-library-scroll'),
                  padding: const EdgeInsets.fromLTRB(
                    OrSpacing.x3,
                    OrSpacing.x2,
                    OrSpacing.x3,
                    OrSpacing.x2,
                  ),
                  children: [
                    if (!controller.hasDraft) ...[
                      _starterList(),
                      const SizedBox(height: OrSpacing.x2),
                    ],
                    _searchRow(),
                    const SizedBox(height: OrSpacing.x2),
                    _categoryFilters(),
                    if (controller.selected != null) ...[
                      const SizedBox(height: OrSpacing.x2),
                      _selectedDetail(controller.selected!),
                    ],
                    const SizedBox(height: OrSpacing.x2),
                    if (controller.selectedAssetIds.isNotEmpty) ...[
                      _bulkBar(),
                      const SizedBox(height: OrSpacing.x2),
                    ],
                    if (entries.isEmpty)
                      _emptyLibrary()
                    else
                      for (final entry in entries) _entryTile(entry),
                    const SizedBox(height: OrSpacing.x2),
                  ],
                ),
              ),
              if (controller.hasDraft)
                Flexible(
                  flex: 2,
                  child: ConstrainedBox(
                    constraints: BoxConstraints(maxHeight: editing),
                    child: SingleChildScrollView(
                      padding: const EdgeInsets.symmetric(
                        horizontal: OrSpacing.x3,
                      ),
                      child: _sceneEditor(),
                    ),
                  ),
                ),
              // The pinned bottom is two rows of labels and four tap targets, and
              // it cannot scroll: it holds the insert action, which is the way out
              // of the panel. So it takes a text scale it can honour instead of
              // one it cannot. Measured 2026-12-08 at `text_scale: 3.0` in a 320 px
              // rail, panel height 397.8: `A RenderFlex overflowed by 22 pixels on
              // the right` from this block's own Row (`motion_library_panel.dart:462`)
              // and `A RenderFlex overflowed by 18 pixels on the bottom` from the
              // panel's Column. The same trade, for the same reason, as the
              // timeline's track header (`_trackHeaderMaxTextScale` in
              // `apps/or_app/lib/screens/editor_timeline_panel.dart`): the 200 %
              // lanes are the widest setting this block is drawn at, and they pass.
              MediaQuery.withClampedTextScaling(
                maxScaleFactor: _pinnedRowMaxTextScale,
                child: Column(
                  crossAxisAlignment: CrossAxisAlignment.stretch,
                  mainAxisSize: MainAxisSize.min,
                  children: [
                    _renderRow(),
                    Padding(
                      padding: const EdgeInsets.fromLTRB(
                        OrSpacing.x3,
                        OrSpacing.x1,
                        OrSpacing.x3,
                        OrSpacing.x2,
                      ),
                      child: _sceneActions(),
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

  /// The facts of the clip this panel last put on the timeline, plus a way to
  /// render it again. A dialog-produced clip can be shown but not re-rendered
  /// here, because this panel cannot reproduce it.
  Widget _renderRow() {
    final record = controller.insertLog?.last;
    if (record == null) return const SizedBox.shrink();
    return Padding(
      key: const ValueKey('motion-scene-on-timeline'),
      padding: const EdgeInsets.fromLTRB(OrSpacing.x3, 0, OrSpacing.x1, 0),
      child: Row(
        children: [
          const Icon(Icons.movie_outlined, size: 14, color: OrColors.textMuted),
          const SizedBox(width: OrSpacing.x1),
          Expanded(
            child: Text(
              'On timeline · ${record.width}×${record.height} · '
              '${record.frameCount} frames',
              maxLines: 1,
              overflow: TextOverflow.ellipsis,
              style: const TextStyle(
                color: OrColors.textMuted,
                fontSize: OrType.tinySize,
              ),
            ),
          ),
          if (record.rerenderable)
            TextButton(
              key: const ValueKey('motion-scene-rerender'),
              onPressed: controller.busy || _working ? null : _renderAgain,
              child: const Text('Render again'),
            ),
        ],
      ),
    );
  }

  Widget _header() {
    return SizedBox(
      height: 38,
      child: Padding(
        padding: const EdgeInsets.symmetric(horizontal: OrSpacing.x2),
        child: Row(
          children: [
            const Expanded(
              child: Text(
                'Motion library',
                style: TextStyle(
                  color: OrColors.text,
                  fontSize: OrType.metadataSize,
                  fontWeight: FontWeight.w600,
                ),
              ),
            ),
            IconButton(
              key: const ValueKey('motion-library-import-scene'),
              iconSize: 18,
              tooltip: 'Open a scene, drawing or animation',
              onPressed: controller.busy ? null : _importScene,
              icon: const Icon(Icons.file_open_outlined),
            ),
            IconButton(
              key: const ValueKey('motion-library-import-image'),
              iconSize: 18,
              tooltip: 'Import PNG cutout',
              onPressed: controller.busy ? null : _importImage,
              icon: const Icon(Icons.add_photo_alternate_outlined),
            ),
            IconButton(
              key: const ValueKey('motion-library-import-sequence'),
              iconSize: 18,
              tooltip: 'Import a folder of frames as an animation',
              onPressed: controller.busy ? null : _importSequence,
              icon: const Icon(Icons.animation_outlined),
            ),
            IconButton(
              key: const ValueKey('motion-library-refresh'),
              iconSize: 18,
              tooltip: 'Refresh library',
              onPressed: controller.busy
                  ? null
                  : () => unawaited(controller.refresh()),
              icon: const Icon(Icons.refresh),
            ),
            IconButton(
              key: const ValueKey('motion-open-code'),
              iconSize: 18,
              tooltip: 'Create from code',
              onPressed: widget.onOpenCodeMotion,
              icon: const Icon(Icons.animation_outlined),
            ),
          ],
        ),
      ),
    );
  }

  Widget _searchRow() {
    return Row(
      children: [
        Expanded(
          child: TextField(
            key: const ValueKey('motion-library-search'),
            controller: _search,
            onChanged: controller.setSearch,
            style: const TextStyle(
              color: OrColors.text,
              fontSize: OrType.tinySize,
            ),
            decoration: const InputDecoration(
              isDense: true,
              hintText: 'Search assets',
              prefixIcon: Icon(Icons.search, size: 16),
            ),
          ),
        ),
        IconButton(
          key: const ValueKey('motion-library-select-all'),
          iconSize: 16,
          tooltip: 'Select every asset shown',
          onPressed: controller.visibleEntries.isEmpty
              ? null
              : controller.selectAllVisibleAssets,
          icon: const Icon(Icons.select_all),
        ),
      ],
    );
  }

  Widget _categoryFilters() {
    Widget chip(String? value, String label) {
      final selected = controller.categoryFilter == value;
      return Padding(
        padding: const EdgeInsets.only(
          right: OrSpacing.x1,
          bottom: OrSpacing.x1,
        ),
        child: InkWell(
          key: ValueKey('motion-category-${value ?? 'all'}'),
          borderRadius: BorderRadius.circular(OrRadii.small),
          onTap: () => controller.setCategoryFilter(value),
          child: Container(
            padding: const EdgeInsets.symmetric(
              horizontal: OrSpacing.x2,
              vertical: 3,
            ),
            decoration: BoxDecoration(
              color: selected ? OrColors.surfaceSelected : OrColors.surface,
              borderRadius: BorderRadius.circular(OrRadii.small),
              border: Border.all(
                color: selected ? OrColors.borderStrong : OrColors.border,
              ),
            ),
            child: Text(
              label,
              style: TextStyle(
                color: selected ? OrColors.text : OrColors.textSecondary,
                fontSize: OrType.tinySize,
              ),
            ),
          ),
        ),
      );
    }

    return Wrap(
      children: [
        chip(null, 'All'),
        for (final category in motionAssetCategories) chip(category, category),
      ],
    );
  }

  Widget _messages() {
    final message = controller.error ?? controller.notice;
    final isError = controller.error != null;
    return Container(
      padding: const EdgeInsets.all(OrSpacing.x2),
      decoration: BoxDecoration(
        color: isError
            ? OrColors.danger.withValues(alpha: 0.12)
            : OrColors.success.withValues(alpha: 0.12),
        borderRadius: BorderRadius.circular(OrRadii.small),
      ),
      child: Row(
        children: [
          Expanded(
            child: Text(
              message!,
              style: TextStyle(
                color: isError ? OrColors.danger : OrColors.success,
                fontSize: OrType.tinySize,
              ),
            ),
          ),
          // Named from the outside, because the glyph is the whole control: a
          // bare cross announces a button with no name to a screen reader.
          Tooltip(
            message: 'Dismiss the message',
            child: InkWell(
              onTap: controller.clearMessages,
              child: const Icon(
                Icons.close,
                size: 14,
                color: OrColors.textMuted,
              ),
            ),
          ),
        ],
      ),
    );
  }

  Widget _emptyLibrary() {
    return Padding(
      padding: const EdgeInsets.symmetric(vertical: OrSpacing.x6),
      child: Column(
        children: [
          const Icon(
            Icons.movie_filter_outlined,
            size: 28,
            color: OrColors.textMuted,
          ),
          const SizedBox(height: OrSpacing.x2),
          Text(
            'No motion assets yet.\nImport a PNG or save a composed scene.',
            textAlign: TextAlign.center,
            style: TextStyle(
              color: OrColors.textMuted,
              fontSize: OrType.tinySize,
              height: 1.4,
            ),
          ),
        ],
      ),
    );
  }

  Widget _entryTile(MotionAssetEntryView entry) {
    final selected = controller.selected?.assetId == entry.assetId;
    final marked = controller.isAssetSelected(entry.assetId);
    final valuesJson = selected ? jsonEncode(controller.values) : '{}';
    final tile = Material(
      color: selected ? OrColors.surfaceSelected : OrColors.surface,
      borderRadius: BorderRadius.circular(OrRadii.card),
      child: InkWell(
        key: ValueKey('motion-asset-${entry.assetId}'),
        borderRadius: BorderRadius.circular(OrRadii.card),
        onTap: () => unawaited(controller.select(entry)),
        child: Padding(
          padding: const EdgeInsets.all(OrSpacing.x2),
          child: Row(
            children: [
              Semantics(
                label: 'Select this scene for a group action',
                selected: marked,
                child: InkWell(
                  key: ValueKey('motion-asset-select-${entry.assetId}'),
                  onTap: () => controller.toggleAssetSelection(entry.assetId),
                  child: Icon(
                    marked
                        ? Icons.check_box_outlined
                        : Icons.check_box_outline_blank,
                    size: 16,
                    color: marked ? OrColors.selection : OrColors.textMuted,
                  ),
                ),
              ),
              const SizedBox(width: OrSpacing.x1),
              _thumbnail(entry.previewPath, 44, 44),
              const SizedBox(width: OrSpacing.x2),
              Expanded(
                child: Column(
                  crossAxisAlignment: CrossAxisAlignment.start,
                  children: [
                    Text(
                      entry.name,
                      maxLines: 1,
                      overflow: TextOverflow.ellipsis,
                      style: const TextStyle(
                        color: OrColors.text,
                        fontSize: OrType.metadataCompactSize,
                      ),
                    ),
                    Text(
                      '${entry.category} · ${entry.kind}',
                      style: const TextStyle(
                        color: OrColors.textMuted,
                        fontSize: OrType.tinySize,
                      ),
                    ),
                  ],
                ),
              ),
              if (entry.kind == 'scene')
                IconButton(
                  key: ValueKey('motion-edit-scene-${entry.assetId}'),
                  iconSize: 16,
                  padding: EdgeInsets.zero,
                  constraints: const BoxConstraints.tightFor(
                    width: 28,
                    height: 28,
                  ),
                  tooltip: 'Open this scene in the editor',
                  onPressed: controller.busy
                      ? null
                      : () => unawaited(_editSavedScene(entry)),
                  icon: const Icon(Icons.edit_outlined),
                ),
              if (entry.kind != 'motion')
                const Icon(
                  Icons.drag_indicator,
                  size: 14,
                  color: OrColors.textMuted,
                ),
            ],
          ),
        ),
      ),
    );
    if (entry.kind == 'motion') {
      return Padding(
        padding: const EdgeInsets.only(bottom: OrSpacing.x1),
        child: tile,
      );
    }
    return Padding(
      padding: const EdgeInsets.only(bottom: OrSpacing.x1),
      child: Draggable<MotionAssetDragData>(
        data: MotionAssetDragData(
          assetId: entry.assetId,
          name: entry.name,
          valuesJson: valuesJson,
          previewPath: entry.previewPath,
        ),
        feedback: Material(
          color: Colors.transparent,
          child: Container(
            width: 180,
            padding: const EdgeInsets.all(OrSpacing.x2),
            decoration: BoxDecoration(
              color: OrColors.surfaceSelected,
              borderRadius: BorderRadius.circular(OrRadii.card),
              border: Border.all(color: OrColors.borderStrong),
            ),
            child: Text(
              entry.name,
              maxLines: 1,
              overflow: TextOverflow.ellipsis,
              style: const TextStyle(
                color: OrColors.text,
                fontSize: OrType.tinySize,
              ),
            ),
          ),
        ),
        childWhenDragging: Opacity(opacity: 0.35, child: tile),
        child: tile,
      ),
    );
  }

  /// The actions a multi-selection of library assets offers: add them all to the
  /// composition, or remove them in one go.
  Widget _bulkBar() {
    final count = controller.selectedAssetIds.length;
    return Container(
      key: const ValueKey('motion-library-bulk'),
      padding: const EdgeInsets.all(OrSpacing.x2),
      decoration: BoxDecoration(
        color: OrColors.surfaceSelected,
        borderRadius: BorderRadius.circular(OrRadii.card),
        border: Border.all(color: OrColors.borderStrong),
      ),
      child: Column(
        crossAxisAlignment: CrossAxisAlignment.stretch,
        children: [
          Row(
            children: [
              const Icon(
                Icons.check_box_outlined,
                size: 14,
                color: OrColors.selection,
              ),
              const SizedBox(width: OrSpacing.x1),
              Text(
                '$count',
                key: const ValueKey('motion-library-bulk-count'),
                style: const TextStyle(
                  color: OrColors.text,
                  fontSize: OrType.metadataCompactSize,
                  fontWeight: FontWeight.w600,
                ),
              ),
              const SizedBox(width: OrSpacing.x1),
              // "selected" is its own text so a journey can wait for the bar by a
              // stable string instead of an unknown count.
              const Expanded(
                child: Text(
                  'selected',
                  style: TextStyle(
                    color: OrColors.text,
                    fontSize: OrType.metadataCompactSize,
                  ),
                ),
              ),
              IconButton(
                key: const ValueKey('motion-library-bulk-clear'),
                iconSize: 14,
                visualDensity: VisualDensity.compact,
                tooltip: 'Clear selection',
                onPressed: controller.clearAssetSelection,
                icon: const Icon(Icons.close),
              ),
            ],
          ),
          const SizedBox(height: OrSpacing.x1),
          Row(
            children: [
              Expanded(
                child: OutlinedButton.icon(
                  key: const ValueKey('motion-library-bulk-add'),
                  onPressed: controller.busy
                      ? null
                      : () => unawaited(controller.addSelectedAssetsToScene()),
                  icon: const Icon(Icons.add, size: 14),
                  label: const Text('To scene'),
                ),
              ),
              const SizedBox(width: OrSpacing.x2),
              Expanded(
                child: OutlinedButton.icon(
                  key: const ValueKey('motion-library-bulk-delete'),
                  onPressed: controller.busy
                      ? null
                      : () => unawaited(controller.deleteSelectedAssets()),
                  icon: const Icon(Icons.delete_outline, size: 14),
                  label: const Text('Delete'),
                ),
              ),
            ],
          ),
        ],
      ),
    );
  }

  Widget _thumbnail(String path, double width, double height) {
    if (path.isEmpty || kIsWeb || !File(path).existsSync()) {
      return Container(
        width: width,
        height: height,
        decoration: BoxDecoration(
          color: OrColors.backgroundRecessed,
          borderRadius: BorderRadius.circular(OrRadii.small),
        ),
        child: const Icon(
          Icons.image_outlined,
          size: 18,
          color: OrColors.textMuted,
        ),
      );
    }
    return ClipRRect(
      borderRadius: BorderRadius.circular(OrRadii.small),
      child: Image.file(
        File(path),
        width: width,
        height: height,
        fit: BoxFit.cover,
        cacheWidth: (width * 3).round(),
        gaplessPlayback: true,
        errorBuilder: (context, error, stack) => Container(
          width: width,
          height: height,
          color: OrColors.backgroundRecessed,
          child: const Icon(Icons.broken_image_outlined, size: 18),
        ),
      ),
    );
  }

  Widget _selectedDetail(MotionAssetView asset) {
    return OrPanel(
      title: asset.name,
      child: Column(
        crossAxisAlignment: CrossAxisAlignment.stretch,
        children: [
          Row(
            children: [
              Expanded(
                child: DropdownButtonFormField<String>(
                  key: const ValueKey('motion-asset-category'),
                  initialValue: motionAssetCategories.contains(asset.category)
                      ? asset.category
                      : null,
                  isExpanded: true,
                  dropdownColor: OrColors.surface,
                  decoration: const InputDecoration(
                    labelText: 'Category',
                    isDense: true,
                  ),
                  items: [
                    for (final category in motionAssetCategories)
                      DropdownMenuItem(value: category, child: Text(category)),
                  ],
                  onChanged: (value) {
                    if (value != null) {
                      unawaited(controller.updateSelectedCategory(value));
                    }
                  },
                ),
              ),
              const SizedBox(width: OrSpacing.x2),
              Text(
                asset.categorySource,
                style: const TextStyle(
                  color: OrColors.textMuted,
                  fontSize: OrType.tinySize,
                ),
              ),
            ],
          ),
          const SizedBox(height: OrSpacing.x2),
          if (asset.parameters.isEmpty)
            Text(
              'This asset has no adjustable parameters.',
              style: TextStyle(
                color: OrColors.textMuted,
                fontSize: OrType.tinySize,
              ),
            ),
          for (final parameter in asset.parameters)
            _parameterControl(asset, parameter),
          const SizedBox(height: OrSpacing.x2),
          if (asset.kind == 'motion')
            FilledButton(
              key: const ValueKey('motion-apply-preset'),
              onPressed: controller.busy
                  ? null
                  : () => unawaited(controller.applySelectedPresetToNode()),
              child: const Text('Apply to selected object'),
            )
          else
            Row(
              children: [
                Expanded(
                  child: FilledButton(
                    key: const ValueKey('motion-insert-selected'),
                    onPressed: controller.busy
                        ? null
                        : () => _insert(draft: false),
                    child: const Text('Add to timeline'),
                  ),
                ),
                const SizedBox(width: OrSpacing.x2),
                Expanded(
                  child: OutlinedButton(
                    key: const ValueKey('motion-add-to-scene'),
                    onPressed: controller.busy
                        ? null
                        : () => unawaited(controller.addSelectedToScene()),
                    child: const Text('Add to scene'),
                  ),
                ),
              ],
            ),
          Align(
            alignment: Alignment.centerRight,
            child: TextButton.icon(
              key: const ValueKey('motion-delete-asset'),
              onPressed: controller.busy
                  ? null
                  : () => unawaited(controller.removeSelected()),
              icon: const Icon(Icons.delete_outline, size: 16),
              label: const Text('Delete asset'),
            ),
          ),
        ],
      ),
    );
  }

  Widget _parameterControl(
    MotionAssetView asset,
    MotionAssetParameterView parameter,
  ) {
    final keySuffix = '${asset.assetId}-${parameter.id}';
    final value = controller.values[parameter.id];
    switch (parameter.kind) {
      case 'text':
      case 'choice':
        if (parameter.kind == 'choice') {
          final current = value is String ? value : null;
          return Padding(
            padding: const EdgeInsets.only(top: OrSpacing.x2),
            child: DropdownButtonFormField<String>(
              key: ValueKey('motion-param-$keySuffix'),
              initialValue: parameter.choices.contains(current)
                  ? current
                  : null,
              isExpanded: true,
              dropdownColor: OrColors.surface,
              decoration: InputDecoration(
                labelText: parameter.label,
                isDense: true,
              ),
              items: [
                for (final choice in parameter.choices)
                  DropdownMenuItem(value: choice, child: Text(choice)),
              ],
              onChanged: (value) {
                if (value != null) controller.setValue(parameter.id, value);
              },
            ),
          );
        }
        return Padding(
          padding: const EdgeInsets.only(top: OrSpacing.x2),
          child: TextFormField(
            key: ValueKey('motion-param-$keySuffix'),
            initialValue: value is String ? value : '',
            style: const TextStyle(
              color: OrColors.text,
              fontSize: OrType.tinySize,
            ),
            decoration: InputDecoration(
              labelText: parameter.label,
              isDense: true,
            ),
            onChanged: (text) => controller.setValue(parameter.id, text),
          ),
        );
      case 'color':
        final color = _colorFrom(value);
        return Padding(
          padding: const EdgeInsets.only(top: OrSpacing.x2),
          child: Column(
            crossAxisAlignment: CrossAxisAlignment.start,
            children: [
              Text(
                parameter.label,
                style: const TextStyle(
                  color: OrColors.textMuted,
                  fontSize: OrType.tinySize,
                ),
              ),
              const SizedBox(height: OrSpacing.x1),
              Wrap(
                spacing: OrSpacing.x1,
                runSpacing: OrSpacing.x1,
                children: [
                  for (final swatch in _swatches)
                    InkWell(
                      key: ValueKey(
                        'motion-param-${parameter.id}-${swatch.toARGB32()}',
                      ),
                      onTap: () => controller.setValue(parameter.id, {
                        'red': (swatch.r * 255).round(),
                        'green': (swatch.g * 255).round(),
                        'blue': (swatch.b * 255).round(),
                        'alpha': 255,
                      }),
                      child: Container(
                        width: 20,
                        height: 20,
                        decoration: BoxDecoration(
                          color: swatch,
                          borderRadius: BorderRadius.circular(4),
                          border: Border.all(
                            color: swatch.toARGB32() == color.toARGB32()
                                ? OrColors.focus
                                : OrColors.border,
                            width: swatch.toARGB32() == color.toARGB32()
                                ? 2
                                : 1,
                          ),
                        ),
                      ),
                    ),
                ],
              ),
            ],
          ),
        );
      default:
        final number = value is num ? value.toDouble() : 0.0;
        final min = parameter.min ?? 0.0;
        final max = parameter.max ?? (number > 100 ? number * 2 : 100.0);
        final boundedMax = max <= min ? min + 1 : max;
        return Padding(
          padding: const EdgeInsets.only(top: OrSpacing.x2),
          child: Column(
            crossAxisAlignment: CrossAxisAlignment.start,
            children: [
              Row(
                children: [
                  Expanded(
                    child: Text(
                      parameter.label,
                      style: const TextStyle(
                        color: OrColors.textMuted,
                        fontSize: OrType.tinySize,
                      ),
                    ),
                  ),
                  Text(
                    number.toStringAsFixed(1),
                    style: const TextStyle(
                      color: OrColors.textSecondary,
                      fontSize: OrType.tinySize,
                    ),
                  ),
                ],
              ),
              SliderTheme(
                data: SliderThemeData(
                  trackHeight: 2,
                  thumbShape: const RoundSliderThumbShape(
                    enabledThumbRadius: 6,
                  ),
                  overlayShape: const RoundSliderOverlayShape(
                    overlayRadius: 12,
                  ),
                  activeTrackColor: OrColors.textSecondary,
                  inactiveTrackColor: OrColors.border,
                  thumbColor: OrColors.text,
                ),
                child: Slider(
                  key: ValueKey('motion-param-$keySuffix'),
                  value: number.clamp(min, boundedMax),
                  min: min,
                  max: boundedMax,
                  onChanged: (value) =>
                      controller.setValue(parameter.id, value),
                ),
              ),
            ],
          ),
        );
    }
  }

  /// The composition editor: only while a draft exists, so browsing the library
  /// keeps the full height of the rail until the user starts composing.
  Widget _sceneEditor() {
    final canvas = controller.canvasSize;
    return Column(
      crossAxisAlignment: CrossAxisAlignment.stretch,
      children: [
        Row(
          children: [
            Expanded(
              child: Text(
                controller.sceneNodes.length == 1
                    ? '1 object'
                    : '${controller.sceneNodes.length} objects',
                maxLines: 1,
                overflow: TextOverflow.ellipsis,
                style: const TextStyle(
                  color: OrColors.textMuted,
                  fontSize: OrType.tinySize,
                ),
              ),
            ),
            IconButton(
              key: const ValueKey('motion-undo'),
              iconSize: 16,
              tooltip: 'Undo scene edit',
              onPressed: controller.canUndo ? controller.undoScene : null,
              icon: const Icon(Icons.undo),
            ),
            IconButton(
              key: const ValueKey('motion-redo'),
              iconSize: 16,
              tooltip: 'Redo scene edit',
              onPressed: controller.canRedo ? controller.redoScene : null,
              icon: const Icon(Icons.redo),
            ),
            IconButton(
              key: const ValueKey('motion-scene-expand'),
              iconSize: 16,
              tooltip: 'Open the scene editor',
              onPressed: () =>
                  unawaited(showMotionSceneEditor(context, controller)),
              icon: const Icon(Icons.open_in_full),
            ),
            IconButton(
              key: const ValueKey('motion-scene-curves'),
              iconSize: 16,
              tooltip: 'Edit animation and camera curves',
              onPressed: () =>
                  unawaited(showMotionSceneEditor(context, controller)),
              icon: const Icon(Icons.show_chart),
            ),
            IconButton(
              key: const ValueKey('motion-scene-clear'),
              iconSize: 16,
              tooltip: 'Clear scene',
              onPressed: controller.clearScene,
              icon: const Icon(Icons.close),
            ),
          ],
        ),
        const SizedBox(height: OrSpacing.x1),
        DragTarget<MotionAssetDragData>(
          key: const ValueKey('motion-scene-drop'),
          onAcceptWithDetails: (details) {
            final box =
                _sceneKey.currentContext?.findRenderObject() as RenderBox?;
            var offsetX = 0.0;
            var offsetY = 0.0;
            if (box != null && box.hasSize && box.size.width > 0) {
              final local = box.globalToLocal(details.offset);
              offsetX = (local.dx / box.size.width * canvas.width).clamp(
                0,
                canvas.width,
              );
              offsetY = (local.dy / box.size.height * canvas.height).clamp(
                0,
                canvas.height,
              );
            }
            unawaited(
              controller.addDragToScene(
                details.data,
                offsetX: offsetX,
                offsetY: offsetY,
              ),
            );
          },
          builder: (context, candidates, rejected) {
            final highlighted = candidates.isNotEmpty;
            return Container(
              key: _sceneKey,
              foregroundDecoration: BoxDecoration(
                borderRadius: BorderRadius.circular(OrRadii.card),
                border: highlighted
                    ? Border.all(color: OrColors.focus, width: 1.5)
                    : null,
              ),
              child: MotionSceneCanvas(
                controller: controller,
                emptyLabel: highlighted
                    ? 'Drop to add'
                    : 'Preview appears here',
              ),
            );
          },
        ),
        const SizedBox(height: OrSpacing.x2),
        _buttonPair(
          OutlinedButton.icon(
            key: const ValueKey('motion-add-text'),
            onPressed: controller.busy
                ? null
                : () => unawaited(controller.addTextNode()),
            icon: const Icon(Icons.title, size: 16),
            label: const Text('Add text', textAlign: TextAlign.center),
          ),
          OutlinedButton.icon(
            key: const ValueKey('motion-add-asset'),
            onPressed: controller.busy
                ? null
                : () => unawaited(showAddAssetSheet(context, controller)),
            icon: const Icon(Icons.add_photo_alternate_outlined, size: 16),
            label: const Text('Add asset', textAlign: TextAlign.center),
          ),
        ),
        const SizedBox(height: OrSpacing.x2),
        MotionSceneInspector(controller: controller, compact: true),
      ],
    );
  }

  /// The bundled compositions, offered while the canvas is empty.
  ///
  /// A row per starter rather than a menu: the summary is the only thing that
  /// tells four title-shaped compositions apart, so hiding it behind a click
  /// would make the choice blind.
  Widget _starterList() {
    // A strip, not four stacked cards. Stacked, the starters were taller than a
    // short rail on Linux (their summaries wrap to two lines) and pushed the
    // library's own rows out of the viewport; as chips they stay visible without
    // competing with the assets a user came for. The summary hangs off the
    // tooltip so the names alone stay scannable.
    //
    // A `Wrap` only stays a strip while the text fits the width. Measured
    // 2026-12-07 with a 200 % text setting on 1440x900: the four chips wrapped to
    // one per row and the strip took 306 px of the panel's 323 px list viewport,
    // so the library the person had just opened showed four starters and not one
    // asset — `scripts/ui_scenarios/motion-library.json` could not reach its
    // first asset at that scale at all (`text "mountain" never appeared
    // within 30000ms`). At a large scale the same chips are laid out in ONE row
    // that scrolls sideways: the starters stay reachable, and the assets below
    // them stay on screen.
    final largeText = MediaQuery.textScalerOf(context).scale(1) >= 1.6;
    return Container(
      padding: const EdgeInsets.all(OrSpacing.x2),
      decoration: BoxDecoration(
        color: OrColors.surface,
        borderRadius: BorderRadius.circular(OrRadii.card),
        border: Border.all(color: OrColors.border),
      ),
      child: Column(
        crossAxisAlignment: CrossAxisAlignment.start,
        children: [
          Text(
            'Start from a starter',
            style: TextStyle(
              color: OrColors.text,
              fontSize: OrType.metadataSize,
              fontWeight: FontWeight.w600,
            ),
          ),
          const SizedBox(height: OrSpacing.x1),
          largeText
              ? SingleChildScrollView(
                  key: const ValueKey('motion-starter-strip'),
                  scrollDirection: Axis.horizontal,
                  child: Row(
                    mainAxisSize: MainAxisSize.min,
                    children: [
                      for (final starter in motionStarters) ...[
                        _starterChip(starter),
                        if (starter != motionStarters.last)
                          const SizedBox(width: OrSpacing.x1),
                      ],
                    ],
                  ),
                )
              : Wrap(
                  spacing: OrSpacing.x1,
                  runSpacing: OrSpacing.x1,
                  children: [
                    for (final starter in motionStarters) _starterChip(starter),
                  ],
                ),
        ],
      ),
    );
  }

  /// One starter, as the chip both layouts above draw.
  Widget _starterChip(MotionStarter starter) {
    return Tooltip(
      message: starter.summary,
      child: InkWell(
        key: ValueKey('motion-starter-${starter.id}'),
        borderRadius: BorderRadius.circular(OrRadii.control),
        onTap: controller.busy ? null : () => unawaited(_loadStarter(starter)),
        child: Padding(
          padding: const EdgeInsets.symmetric(
            horizontal: OrSpacing.x2,
            vertical: OrSpacing.x1,
          ),
          child: Row(
            mainAxisSize: MainAxisSize.min,
            children: [
              const Icon(
                Icons.movie_creation_outlined,
                size: 14,
                color: OrColors.textSecondary,
              ),
              const SizedBox(width: OrSpacing.x1),
              Text(
                starter.name,
                style: TextStyle(
                  color: OrColors.text,
                  fontSize: OrType.bodySize,
                ),
              ),
            ],
          ),
        ),
      ),
    );
  }

  Future<void> _loadStarter(MotionStarter starter) async {
    final view = await controller.loadStarter(starter);
    if (!mounted) return;
    if (view == null) {
      widget.onNotice(
        controller.error ?? 'The starter scene could not be opened.',
      );
      return;
    }
    widget.onNotice('${starter.name} is ready to add to the timeline.');
  }

  /// Two half-width buttons, or two full-width ones when the text no longer fits
  /// in a half.
  ///
  /// An `OutlinedButton.icon`'s label cannot shrink below its own glyphs, so at a
  /// large text setting the two labels paint over each other and the tap lands on
  /// the neighbour. Measured 2026-12-08 at `text_scale: 3.0` in a 320 px rail: a
  /// tap on `motion-add-text` was refused with `not_hittable … covered by
  /// TextSpan -> RenderParagraph -> RenderPositionedBox`, i.e. the other button's
  /// label. Centring the labels was not enough; the row has to become a column.
  Widget _buttonPair(Widget first, Widget second) {
    final stacked = MediaQuery.textScalerOf(context).scale(1) >= 2.0;
    if (stacked) {
      return Column(
        crossAxisAlignment: CrossAxisAlignment.stretch,
        mainAxisSize: MainAxisSize.min,
        children: [
          first,
          const SizedBox(height: OrSpacing.x1),
          second,
        ],
      );
    }
    return Row(
      children: [
        Expanded(child: first),
        const SizedBox(width: OrSpacing.x2),
        Expanded(child: second),
      ],
    );
  }

  Widget _sceneActions() {
    if (!controller.hasDraft) {
      // No composition yet: the first gesture starts one. The starters are
      // content, so they scroll with the library above this pinned row: stacked
      // here they made the panel taller than a 320x418.8 rail on Linux, where
      // the starter descriptions wrap to two lines, and the column overflowed.
      return _buttonPair(
        OutlinedButton.icon(
          key: const ValueKey('motion-add-text'),
          onPressed: controller.busy
              ? null
              : () => unawaited(controller.addTextNode()),
          icon: const Icon(Icons.title, size: 16),
          label: const Text('Add text', textAlign: TextAlign.center),
        ),
        OutlinedButton.icon(
          key: const ValueKey('motion-add-asset'),
          onPressed: controller.busy
              ? null
              : () => unawaited(showAddAssetSheet(context, controller)),
          icon: const Icon(Icons.add_photo_alternate_outlined, size: 16),
          label: const Text('Add asset', textAlign: TextAlign.center),
        ),
      );
    }
    return Row(
      children: [
        Expanded(
          child: FilledButton(
            key: const ValueKey('motion-insert-draft'),
            onPressed: !controller.busy ? () => _insert(draft: true) : null,
            child: const Text('Add to timeline'),
          ),
        ),
        const SizedBox(width: OrSpacing.x2),
        Expanded(
          child: OutlinedButton(
            key: const ValueKey('motion-save-scene'),
            onPressed: !controller.busy ? _saveScene : null,
            child: const Text('Save to library'),
          ),
        ),
      ],
    );
  }
}

const List<Color> _swatches = motionSceneSwatches;

Color _colorFrom(Object? value) {
  if (value is Map) {
    final red = (value['red'] as num?)?.round().clamp(0, 255) ?? 255;
    final green = (value['green'] as num?)?.round().clamp(0, 255) ?? 255;
    final blue = (value['blue'] as num?)?.round().clamp(0, 255) ?? 255;
    final alpha = (value['alpha'] as num?)?.round().clamp(0, 255) ?? 255;
    return Color.fromARGB(alpha, red, green, blue);
  }
  return const Color(0xFFF5F5F5);
}

/// The pattern and count implied by a chosen frame, or null when the name carries no
/// digits to count with.
///
/// The digits are found rather than assumed: `frame-0007.png` is the seventh frame of
/// `frame-%04d.png`, and a camera that wrote `shot_7.png` names the same kind of thing
/// with a different width.
///
/// Top-level rather than a method so a lane can call it: what this answers is the
/// question the import asks, and it has nothing to do with the widget it lives near.
({String pattern, int count, int first, int orphaned})? siblingsOf(
  String path,
  String separator,
) {
  final parts = path.split(separator);
  final file = parts.isEmpty ? path : parts.last;
  final match = RegExp(r'^(\D*?)(\d+)(\D*)$').firstMatch(file);
  if (match == null) return null;
  final head = match.group(1) ?? '';
  final digits = match.group(2) ?? '';
  final tail = match.group(3) ?? '';
  // The width comes from the frame at the FIRST index of the contiguous run, not from the
  // file the person happened to click. `first` and `count` are computed over the whole
  // folder, so a width taken from the clicked name can name files that are not there:
  // clicking `f10.png` in a folder of f0..f2, f10, f11 derives `first: 0` and then
  // `f%02d.png`, which asks for `f00.png`. The frame AT `first` is the one whose digits
  // describe the run, and with a zero-padded folder every frame at that width agrees.
  var width = digits.length;
  final directory = parts.sublist(0, parts.length - 1).join(separator);
  // ONE directory read, not one `existsSync` per frame. The counting form asked the file
  // system up to 600 times on the UI isolate for an animation of a few seconds — a stall
  // proportional to the length of the thing being imported, which is the wrong shape for
  // a tap handler. A listing answers the same question in one call, and it also counts
  // the frames correctly when they are NOT numbered from zero: a folder that starts at
  // `frame-0001.png` has ten frames, and the counting form answered nine.
  final framed = RegExp(
    '^${RegExp.escape(head)}(\\d+)${RegExp.escape(tail)}\$',
  );
  Map<int, String> byIndex;
  try {
    byIndex = {
      for (final entry
          in Directory(directory.isEmpty ? '.' : directory)
              .listSync()
              .whereType<File>()
              .map((file) => file.uri.pathSegments.last)
              .map(framed.firstMatch)
              .whereType<RegExpMatch>())
        if (int.tryParse(entry.group(1) ?? '') case final int index)
          index: entry.group(1) ?? '',
    };
  } on FileSystemException {
    return null;
  }
  final indices = byIndex.keys.toSet();
  if (indices.isEmpty) return null;
  final first = indices.reduce((a, b) => a < b ? a : b);
  // The count is the length of the CONTIGUOUS run that starts at the first index, not the
  // size of the set. An asset is `count` frames from `first` with no gaps, because that is
  // what the reader asks for one number at a time — so a folder holding 0, 1, 2 and 5 has
  // three frames and one orphan, and the import would fail on frame 3 either way. Counting
  // the set instead of the run is how a gap turns into a `MissingImage` that says a file
  // the person can see is missing.
  var count = 0;
  while (indices.contains(first + count)) {
    count += 1;
  }
  width = byIndex[first]?.length ?? width;
  return (
    pattern: '$head%0${width}d$tail',
    count: count,
    first: first,
    orphaned: indices.length - count,
  );
}
