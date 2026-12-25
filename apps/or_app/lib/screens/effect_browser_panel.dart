import 'dart:async';

import 'package:flutter/material.dart';
import 'package:flutter/services.dart';

import 'package:or_app_bridge/or_app_bridge.dart' as rust;

import '../project/project_error_message.dart';
import '../project/project_gateway.dart';

import '../design/or_colors.dart';
import '../design/or_spacing.dart';
import '../widgets/or_widgets.dart';
import '../design/or_typography.dart';

/// The effect and transition library: what can be applied, grouped and searchable,
/// each with a swatch drawn by the renderer.
///
/// This panel exists because twelve effects and ten transitions in the order an
/// enum declares them is a list, not a library. Three things make it one:
///
/// * **Search by what it does.** A person looking for "warm" finds temperature,
///   and one looking for "bokeh" finds the blur, because the catalogue carries the
///   words people use rather than only the label.
/// * **A swatch that cannot lie.** Every preview is drawn by the same effect path
///   an exported frame uses, so nothing here can promise something the renderer
///   will not do.
/// * **Groups that match the work.** Colour, detail, stylize and transform, with
///   transitions as their own set, because a transition is not a stack entry.
class EffectBrowserPanel extends StatefulWidget {
  const EffectBrowserPanel({
    super.key,
    required this.onApply,
    required this.onApplyTransition,
    this.enabled = true,
    this.compact = false,
    this.scrollable = false,
    this.loadEntries,
    this.loadSwatch,
    this.loadPresets,
    this.savePreset,
    this.deletePreset,
    this.canSavePreset = false,
    this.onApplyPreset,
    this.loadUsage,
    this.toggleFavourite,
    this.recordUse,
  });

  /// Applies one catalogue id to the selected clip.
  final Future<void> Function(String id) onApply;

  /// Applies one transition id to the selected clip's head.
  final Future<void> Function(String id) onApplyTransition;

  final bool enabled;

  /// A narrower layout for the docked panel.
  final bool compact;

  /// Whether the panel owns its scrolling.
  ///
  /// False when it sits inside a list that already scrolls — the inspector. A
  /// nested scroll view is two scrollbars, two wheel targets and two things a
  /// test has to disambiguate, and the outer one is the one the person is
  /// already using.
  final bool scrollable;

  /// Where the catalogue comes from. Defaults to the bridge.
  ///
  /// Injecting it is what makes this panel testable against a catalogue a test
  /// controls — the same reason the inspector takes its gateway: a widget test
  /// cannot start the Rust bridge, and a panel that needs it would only be
  /// verifiable by hand.
  final Future<List<rust.EffectCatalogEntryView>> Function({
    required String query,
    String? category,
  })?
  loadEntries;

  /// Where one swatch comes from. Defaults to the bridge.
  final Future<rust.EffectPreviewView> Function({
    required String id,
    required int width,
    required int height,
  })?
  loadSwatch;

  /// Where the saved looks come from. Defaults to the bridge.
  final Future<List<rust.EffectPresetView>> Function()? loadPresets;

  /// Saves the selected clip's current look under a name.
  final Future<rust.EffectPresetSaveView> Function(
    String name,
    ProjectPresetLicence licence,
  )?
  savePreset;

  /// Removes a saved look by name.
  final Future<bool> Function(String name)? deletePreset;

  /// Whether there is a clip to capture from. Saving without one would store a
  /// look nobody chose.
  final bool canSavePreset;

  /// Applies a saved look by name.
  final Future<void> Function(String name)? onApplyPreset;

  /// Where the favourites and recents come from. Defaults to the bridge.
  final Future<rust.EffectUsageView> Function()? loadUsage;

  /// Stars or unstars one catalogue id.
  final Future<rust.EffectUsageView> Function(String id)? toggleFavourite;

  /// Records that an effect was applied. Defaults to the bridge.
  final Future<rust.EffectUsageView> Function(String id)? recordUse;

  @override
  State<EffectBrowserPanel> createState() => EffectBrowserPanelState();
}

class EffectBrowserPanelState extends State<EffectBrowserPanel> {
  final TextEditingController _query = TextEditingController();
  List<rust.EffectCatalogEntryView> _entries = const [];

  /// Which read is allowed to write the list. See [_load].
  int _loadGeneration = 0;
  String? _category;
  bool _loading = true;
  String? _error;
  String? _applying;
  final Map<String, Uint8List> _swatches = {};
  List<rust.EffectPresetView> _presets = const [];
  String? _presetError;
  bool _savingPreset = false;
  Timer? _debounce;
  Set<String> _favourites = const {};
  List<String> _recent = const [];

  @override
  void initState() {
    super.initState();
    unawaited(_load());
    unawaited(_loadPresets());
    unawaited(_loadUsage());
  }

  Future<void> _loadPresets() async {
    final load = widget.loadPresets;
    try {
      final presets = load == null
          ? await rust.listEffectPresets()
          : await load();
      if (!mounted) return;
      setState(() {
        _presets = presets;
        _presetError = null;
      });
    } catch (error) {
      if (!mounted) return;
      setState(() => _presetError = 'Saved looks could not be read: $error');
    }
  }

  Future<void> _loadUsage() async {
    final load = widget.loadUsage;
    try {
      final usage = load == null ? await rust.effectUsage() : await load();
      if (!mounted) return;
      setState(() {
        _favourites = usage.favourites.toSet();
        _recent = usage.recent;
      });
    } catch (_) {
      // A history that cannot be read is an empty history, never a failed
      // panel: the library still works without it.
    }
  }

  /// Stars or unstars an effect, and keeps the panel in step with the store.
  Future<void> _star(rust.EffectCatalogEntryView entry) async {
    final toggle = widget.toggleFavourite;
    try {
      final usage = toggle == null
          ? await rust.toggleEffectFavourite(id: entry.id)
          : await toggle(entry.id);
      if (!mounted) return;
      setState(() {
        _favourites = usage.favourites.toSet();
        _recent = usage.recent;
      });
    } catch (error) {
      if (mounted) {
        setState(() => _error = 'That star could not be saved: $error');
      }
    }
  }

  /// Saves the selected clip's look.
  ///
  /// The name is asked for with a dialog rather than defaulted, because a store
  /// full of "Preset 1" is a store nobody can choose from.
  Future<void> _saveCurrentLook() async {
    final save = widget.savePreset;
    if (save == null || !widget.canSavePreset || _savingPreset) return;
    final draft = await showDialog<_PresetDraft>(
      context: context,
      builder: (context) => _PresetNameDialog(),
    );
    if (draft == null || !mounted) return;
    setState(() => _savingPreset = true);
    try {
      final result = await save(draft.name, draft.licence);
      if (!mounted) return;
      if (!result.ok) {
        setState(
          () => _presetError = projectErrorMessage(
            ProjectGatewayException(result.code, result.message),
          ),
        );
        return;
      }
      await _loadPresets();
      if (mounted) {
        setState(() => _presetError = null);
      }
    } finally {
      if (mounted) setState(() => _savingPreset = false);
    }
  }

  Future<void> _deletePreset(String name) async {
    final remove = widget.deletePreset;
    if (remove == null) return;
    try {
      final gone = await remove(name);
      await _loadPresets();
      if (!mounted) return;
      // A store answers `false` both for a look that was already gone and for one
      // it refused to remove, so the answer alone cannot be reported: the reload
      // is what tells them apart. A look still in the list was not removed, and
      // the row has to say so rather than keeping the chip as if the click had
      // landed. Measured before this: a refused removal answered `false` and the
      // panel said nothing at all, which reads exactly like a dead button.
      if (!gone &&
          _presetError == null &&
          _presets.any((preset) => preset.name == name)) {
        setState(
          () => _presetError = 'That look could not be removed from the store.',
        );
      }
    } catch (error) {
      if (mounted) {
        setState(() => _presetError = 'That look could not be removed: $error');
      }
    }
  }

  @override
  void dispose() {
    // A read in flight must not setState after the panel is gone, and a read
    // that lands now belongs to no query this panel is showing.
    _loadGeneration++;
    _debounce?.cancel();
    _query.dispose();
    super.dispose();
  }

  Future<void> _load() async {
    // Every keystroke starts a read after a short debounce, and the reads are
    // not ordered: a slower earlier query that lands after a later one puts the
    // WRONG library on screen with the query box naming something else.
    // Reproduced 2026-12-08 by answering `glow` first and `blur` second while the
    // box read `glow` — the list drew Blur. The same guard the inspector
    // (`editor_inspector_panel.dart` `_loadGeneration`) and the animation panel
    // (`clip_animation_panel.dart` `_generation`) already use.
    final generation = ++_loadGeneration;
    setState(() {
      _loading = true;
      _error = null;
    });
    try {
      final load = widget.loadEntries;
      final entries = load == null
          ? await rust.listEffects(query: _query.text, category: _category)
          : await load(query: _query.text, category: _category);
      if (!mounted || generation != _loadGeneration) return;
      setState(() {
        _entries = entries;
        _loading = false;
      });
      unawaited(_loadSwatches(entries));
    } catch (error) {
      if (!mounted || generation != _loadGeneration) return;
      setState(() {
        _error = 'The library could not be read: $error';
        _loading = false;
      });
    }
  }

  /// Swatches are fetched once per id and kept: they are pure functions of the
  /// entry and the size, so refetching one on every keystroke would be work with
  /// no new information.
  Future<void> _loadSwatches(List<rust.EffectCatalogEntryView> entries) async {
    for (final entry in entries) {
      if (_swatches.containsKey(entry.id)) continue;
      final load = widget.loadSwatch;
      final view = load == null
          ? await rust.previewEffect(id: entry.id, width: 96, height: 54)
          : await load(id: entry.id, width: 96, height: 54);
      if (!mounted) return;
      if (!view.ok) continue;
      setState(() {
        _swatches[entry.id] = Uint8List.fromList(view.png);
      });
    }
  }

  void _onQueryChanged(String _) {
    _debounce?.cancel();
    _debounce = Timer(
      const Duration(milliseconds: 180),
      () => unawaited(_load()),
    );
  }

  /// Applies a saved look.
  ///
  /// The panel does not know how to write a clip, so it reports the preset's
  /// name through the same channel as a catalogue pick and the inspector resolves
  /// it. One apply path, again.
  Future<void> _applyPreset(rust.EffectPresetView preset) async {
    if (!widget.enabled) return;
    setState(() => _presetError = null);
    try {
      await widget.onApplyPreset?.call(preset.name);
    } catch (error) {
      if (mounted) {
        setState(() => _presetError = 'Applying ${preset.name} failed: $error');
      }
    }
  }

  Future<void> _apply(rust.EffectCatalogEntryView entry) async {
    if (!widget.enabled || _applying != null) return;
    setState(() => _applying = entry.id);
    try {
      if (entry.target == 'transition') {
        await widget.onApplyTransition(entry.id);
      } else {
        await widget.onApply(entry.id);
      }
      // Only after the apply succeeded: a recent that names something the clip
      // refused would be a shortcut to a failure.
      if (mounted && entry.target != 'transition') {
        unawaited(_recordUse(entry.id));
      }
    } catch (error) {
      if (mounted) {
        setState(() => _error = 'Applying ${entry.label} failed: $error');
      }
    } finally {
      if (mounted) setState(() => _applying = null);
    }
  }

  Future<void> _recordUse(String id) async {
    try {
      final record = widget.recordUse;
      final usage = record == null
          ? await rust.recordEffectUse(id: id)
          : await record(id);
      if (!mounted) return;
      setState(() => _recent = usage.recent);
    } catch (_) {
      // The apply already happened; a history that cannot be written must not
      // turn a successful edit into an error.
    }
  }

  /// The two shortcut groups that sit above the categories.
  ///
  /// Favourites first, then recents, both resolved against the catalogue so an
  /// id that no longer names an effect is simply absent rather than a dead tile.
  List<Widget> _shortcutGroups(List<rust.EffectCatalogEntryView> all) {
    final byId = {for (final entry in all) entry.id: entry};
    final favourites = _favourites
        .map((id) => byId[id])
        .whereType<rust.EffectCatalogEntryView>()
        .toList();
    final recent = _recent
        .map((id) => byId[id])
        .whereType<rust.EffectCatalogEntryView>()
        .where((entry) => !_favourites.contains(entry.id))
        .toList();
    return [
      if (favourites.isNotEmpty) _group('FAVOURITES', favourites),
      if (recent.isNotEmpty) _group('RECENT', recent),
    ];
  }

  Widget _group(String title, List<rust.EffectCatalogEntryView> entries) {
    final prefix = switch (title) {
      'FAVOURITES' => 'effect-browser-favourite',
      _ => 'effect-browser-recent',
    };
    return Column(
      key: ValueKey('effect-browser-group-${title.toLowerCase()}'),
      crossAxisAlignment: CrossAxisAlignment.stretch,
      children: [
        Padding(
          padding: const EdgeInsets.only(bottom: OrSpacing.x1),
          child: Text(
            title,
            style: TextStyle(
              color: OrColors.textMuted,
              fontSize: OrType.tinySize,
              fontWeight: FontWeight.w600,
            ),
          ),
        ),
        Wrap(
          spacing: OrSpacing.x2,
          runSpacing: OrSpacing.x2,
          children: [
            for (final entry in entries)
              _EntryTile(
                entry: entry,
                swatch: _swatches[entry.id],
                busy: _applying == entry.id,
                enabled: widget.enabled && _applying == null,
                starred: _favourites.contains(entry.id),
                onToggleStar: () => unawaited(_star(entry)),
                width: widget.compact ? 132 : 168,
                onApply: () => unawaited(_apply(entry)),
                keyPrefix: prefix,
              ),
          ],
        ),
        const SizedBox(height: OrSpacing.x3),
      ],
    );
  }

  @override
  Widget build(BuildContext context) {
    final visible = _category == null
        ? _entries
        : _entries.where((entry) => entry.category == _category).toList();
    final groups = <String, List<rust.EffectCatalogEntryView>>{};
    for (final entry in visible) {
      groups.putIfAbsent(entry.categoryLabel, () => []).add(entry);
    }
    final content = <Widget>[
      TextField(
        key: const ValueKey('effect-browser-search'),
        controller: _query,
        enabled: widget.enabled,
        onChanged: _onQueryChanged,
        decoration: InputDecoration(
          isDense: true,
          hintText: 'Search: warm, blur, glitch…',
          prefixIcon: const Icon(Icons.search, size: 16),
          suffixIcon: _query.text.isEmpty
              ? null
              : IconButton(
                  key: const ValueKey('effect-browser-clear'),
                  // The only icon-only control in the app without a name: a
                  // bare glyph announces nothing, and a tooltip is what turns
                  // one into "Clear the search" for a screen reader and for a
                  // pointer. Measured: a Tooltip puts its message on the
                  // button's semantics node as the tooltip, and an IconButton
                  // with neither a tooltip nor a Semantics wrapper has an empty
                  // label — `tester.getSemantics(...).tooltip` was `[]` before
                  // this line and `Clear the search` after.
                  tooltip: 'Clear the search',
                  icon: const Icon(Icons.close, size: 16),
                  onPressed: () {
                    _query.clear();
                    unawaited(_load());
                  },
                ),
        ),
      ),
      const SizedBox(height: OrSpacing.x2),
      ..._shortcutGroups(_entries),
      Wrap(
        spacing: OrSpacing.x1,
        runSpacing: OrSpacing.x1,
        children: [
          _categoryChip(null, 'All'),
          for (final category in const [
            ('colour', 'Colour'),
            ('detail', 'Detail'),
            ('stylize', 'Stylize'),
            ('transform', 'Transform'),
          ])
            _categoryChip(category.$1, category.$2),
        ],
      ),
      if (_error != null) ...[
        const SizedBox(height: OrSpacing.x2),
        Text(
          _error!,
          key: const ValueKey('effect-browser-error'),
          style: TextStyle(color: OrColors.warning, fontSize: OrType.tinySize),
        ),
      ],
      if (_presets.isNotEmpty || widget.canSavePreset) ...[
        const SizedBox(height: OrSpacing.x2),
        // The heading and its button in the shared words-with-action shape: an
        // `Expanded` heading beside a fixed button still overflows, because the
        // button keeps its natural width and the row has nothing left to give.
        // Measured 2026-12-07 in the inspector at 304 px wide with a 200 % text
        // setting: `A RenderFlex overflowed by 47 pixels on the right.`
        OrWordsWithAction(
          words: Text(
            'SAVED LOOKS',
            style: TextStyle(
              color: OrColors.textMuted,
              fontSize: OrType.tinySize,
              fontWeight: FontWeight.w600,
            ),
          ),
          gap: OrSpacing.x2,
          action: TextButton.icon(
            key: const ValueKey('effect-preset-save'),
            onPressed: widget.canSavePreset && !_savingPreset
                ? () => unawaited(_saveCurrentLook())
                : null,
            icon: const Icon(Icons.bookmark_add_outlined, size: 14),
            label: Text(
              _savingPreset ? 'Saving…' : 'Save this look',
              style: TextStyle(fontSize: OrType.tinySize),
            ),
          ),
        ),
        if (_presets.isEmpty)
          Padding(
            padding: const EdgeInsets.only(bottom: OrSpacing.x1),
            child: Text(
              'No saved looks yet. A saved look carries the grade and the mode, never the clip\'s place on the timeline.',
              key: const ValueKey('effect-preset-empty'),
              style: TextStyle(
                color: OrColors.textMuted,
                fontSize: OrType.tinySize,
              ),
            ),
          )
        else
          Wrap(
            spacing: OrSpacing.x1,
            runSpacing: OrSpacing.x1,
            children: [
              for (final preset in _presets)
                InputChip(
                  key: ValueKey('effect-preset-${preset.slug}'),
                  label: Text(
                    preset.name,
                    style: TextStyle(fontSize: OrType.tinySize),
                  ),
                  // The tooltip says what the look does AND what using it owes:
                  // a licence that is only visible after opening something is a
                  // licence nobody reads before they pick.
                  tooltip: preset.needsCredit
                      ? '${preset.summary}\nCredit: ${preset.attribution}'
                      : preset.summary,
                  avatar: preset.needsCredit
                      ? Icon(
                          Icons.copyright_outlined,
                          size: 12,
                          color: OrColors.warning,
                        )
                      : null,
                  onPressed: widget.enabled
                      ? () => unawaited(_applyPreset(preset))
                      : null,
                  onDeleted: () => unawaited(_deletePreset(preset.name)),
                  deleteButtonTooltipMessage: 'Forget this look',
                ),
            ],
          ),
        if (_presetError != null)
          Padding(
            padding: const EdgeInsets.only(top: OrSpacing.x1),
            child: Text(
              _presetError!,
              key: const ValueKey('effect-preset-error'),
              style: TextStyle(
                color: OrColors.warning,
                fontSize: OrType.tinySize,
              ),
            ),
          ),
      ],
      const SizedBox(height: OrSpacing.x2),
      if (_loading)
        const Padding(
          padding: EdgeInsets.symmetric(vertical: OrSpacing.x4),
          child: Center(child: CircularProgressIndicator()),
        )
      else if (visible.isEmpty)
        Padding(
          key: const ValueKey('effect-browser-empty'),
          padding: const EdgeInsets.symmetric(vertical: OrSpacing.x4),
          child: Text(
            _query.text.isEmpty
                ? 'No effects are available.'
                : 'Nothing matches "${_query.text}". Try a word for what it does: warm, soft, steps.',
            textAlign: TextAlign.center,
            style: TextStyle(
              color: OrColors.textMuted,
              fontSize: OrType.tinySize,
            ),
          ),
        )
      else
        for (final group in groups.entries) ...[
          Padding(
            padding: const EdgeInsets.only(bottom: OrSpacing.x1),
            child: Text(
              group.key.toUpperCase(),
              style: TextStyle(
                color: OrColors.textMuted,
                fontSize: OrType.tinySize,
                fontWeight: FontWeight.w600,
              ),
            ),
          ),
          Wrap(
            spacing: OrSpacing.x2,
            runSpacing: OrSpacing.x2,
            children: [
              for (final entry in group.value)
                _EntryTile(
                  entry: entry,
                  swatch: _swatches[entry.id],
                  busy: _applying == entry.id,
                  enabled: widget.enabled && _applying == null,
                  starred: _favourites.contains(entry.id),
                  onToggleStar: () => unawaited(_star(entry)),
                  width: widget.compact ? 132 : 168,
                  onApply: () => unawaited(_apply(entry)),
                ),
            ],
          ),
          const SizedBox(height: OrSpacing.x3),
        ],
    ];
    if (widget.scrollable) {
      return ListView(
        key: const ValueKey('effect-browser'),
        padding: const EdgeInsets.all(OrSpacing.x3),
        children: content,
      );
    }
    return Column(
      key: const ValueKey('effect-browser'),
      crossAxisAlignment: CrossAxisAlignment.stretch,
      children: content,
    );
  }

  Widget _categoryChip(String? category, String label) => ChoiceChip(
    key: ValueKey('effect-browser-category-${category ?? 'all'}'),
    label: Text(label),
    selected: _category == category,
    selectedColor: OrColors.surfaceSelected,
    onSelected: (_) {
      setState(() => _category = category);
    },
  );
}

class _EntryTile extends StatelessWidget {
  const _EntryTile({
    required this.entry,
    required this.swatch,
    required this.busy,
    required this.enabled,
    required this.starred,
    required this.onToggleStar,
    required this.width,
    required this.onApply,
    this.keyPrefix = 'effect-browser',
  });

  final rust.EffectCatalogEntryView entry;
  final Uint8List? swatch;
  final bool busy;
  final bool enabled;
  final bool starred;
  final VoidCallback? onToggleStar;
  final double width;
  final VoidCallback onApply;

  /// The prefix for this tile's keys.
  ///
  /// A shortcut tile and the same effect's tile in the catalogue are two
  /// widgets showing one effect, and two widgets cannot share a key: the
  /// framework would confuse them and a finder would match both. The prefix is
  /// what makes "the tile in Favourites" addressable separately from "the tile
  /// in Colour".
  final String keyPrefix;

  @override
  Widget build(BuildContext context) {
    return SizedBox(
      width: width,
      child: Material(
        color: OrColors.surface,
        borderRadius: BorderRadius.circular(OrSpacing.x1),
        child: InkWell(
          key: ValueKey('$keyPrefix-entry-${entry.id}'),
          borderRadius: BorderRadius.circular(OrSpacing.x1),
          onTap: enabled ? onApply : null,
          child: Tooltip(
            message: entry.summary,
            child: Padding(
              padding: const EdgeInsets.all(OrSpacing.x1),
              child: Column(
                crossAxisAlignment: CrossAxisAlignment.stretch,
                children: [
                  AspectRatio(
                    aspectRatio: 16 / 9,
                    child: ClipRRect(
                      borderRadius: BorderRadius.circular(2),
                      child: swatch == null
                          ? Container(color: OrColors.backgroundRecessed)
                          : Image.memory(
                              swatch!,
                              fit: BoxFit.cover,
                              gaplessPlayback: true,
                              filterQuality: FilterQuality.low,
                            ),
                    ),
                  ),
                  const SizedBox(height: 4),
                  Row(
                    children: [
                      Expanded(
                        child: Text(
                          entry.label,
                          maxLines: 1,
                          overflow: TextOverflow.ellipsis,
                          style: TextStyle(
                            color: OrColors.text,
                            fontSize: OrType.tinySize,
                          ),
                        ),
                      ),
                      // A star is a target a person hits repeatedly, so it is a
                      // tap area of its own rather than part of the tile — the
                      // tile applies, the star remembers.
                      InkResponse(
                        key: ValueKey('$keyPrefix-star-${entry.id}'),
                        onTap: onToggleStar,
                        radius: 14,
                        child: Icon(
                          starred ? Icons.star : Icons.star_border,
                          size: 14,
                          color: starred
                              ? OrColors.selection
                              : OrColors.textMuted,
                        ),
                      ),
                    ],
                  ),
                  Text(
                    busy
                        ? 'Applying…'
                        : entry.target == 'transition'
                        ? 'Transition'
                        : entry.categoryLabel,
                    maxLines: 1,
                    overflow: TextOverflow.ellipsis,
                    style: TextStyle(
                      color: OrColors.textMuted,
                      fontSize: OrType.tinySize,
                    ),
                  ),
                ],
              ),
            ),
          ),
        ),
      ),
    );
  }
}

/// Asks for a name for a new saved look.
/// What a save asks for: the name, and the terms the look came under.
///
/// The licence is asked for at SAVE time rather than added afterwards, because a
/// person knows where the look came from while they are saving it and not on the
/// day somebody asks whether the video may be sold. An empty licence stays empty:
/// the dialog does not prefill "All rights reserved", which would turn every look
/// a person made into one that forbids use.
class _PresetDraft {
  const _PresetDraft({required this.name, required this.licence});

  final String name;
  final ProjectPresetLicence licence;
}

class _PresetNameDialog extends StatefulWidget {
  const _PresetNameDialog();

  @override
  State<_PresetNameDialog> createState() => _PresetNameDialogState();
}

class _PresetNameDialogState extends State<_PresetNameDialog> {
  final TextEditingController _controller = TextEditingController();
  final TextEditingController _licence = TextEditingController();
  final TextEditingController _author = TextEditingController();
  final TextEditingController _source = TextEditingController();
  bool _showTerms = false;

  @override
  void dispose() {
    _controller.dispose();
    _licence.dispose();
    _author.dispose();
    _source.dispose();
    super.dispose();
  }

  _PresetDraft _draft() => _PresetDraft(
    name: _controller.text.trim(),
    licence: ProjectPresetLicence(
      licence: _licence.text.trim(),
      author: _author.text.trim(),
      source: _source.text.trim(),
    ),
  );

  @override
  Widget build(BuildContext context) {
    final value = _controller.text.trim();
    return AlertDialog(
      key: const ValueKey('effect-preset-name'),
      title: const Text('Save this look'),
      content: SingleChildScrollView(
        child: Column(
          mainAxisSize: MainAxisSize.min,
          crossAxisAlignment: CrossAxisAlignment.start,
          children: [
            const Text(
              'A saved look keeps the effects, their bypasses and the compositing mode. It does not keep the clip\'s position, scale, mask or keys, so applying it elsewhere leaves that clip where it is.',
            ),
            const SizedBox(height: 12),
            TextField(
              key: const ValueKey('effect-preset-name-field'),
              controller: _controller,
              autofocus: true,
              onChanged: (_) => setState(() {}),
              onSubmitted: (text) {
                if (text.trim().isNotEmpty) {
                  Navigator.of(context).pop(_draft());
                }
              },
              decoration: const InputDecoration(
                labelText: 'Name',
                hintText: 'Warm film',
              ),
            ),
            const SizedBox(height: 8),
            // Folded away by default: most looks are the person's own work, and
            // asking four questions every time would train them to dismiss it.
            TextButton.icon(
              key: const ValueKey('effect-preset-terms-toggle'),
              onPressed: () => setState(() => _showTerms = !_showTerms),
              icon: Icon(
                _showTerms ? Icons.expand_less : Icons.expand_more,
                size: 14,
              ),
              label: Text(
                _showTerms
                    ? 'Hide where it came from'
                    : 'Where did it come from?',
                style: const TextStyle(fontSize: 12),
              ),
            ),
            if (_showTerms) ...[
              TextField(
                key: const ValueKey('effect-preset-licence-field'),
                controller: _licence,
                onChanged: (_) => setState(() {}),
                decoration: const InputDecoration(
                  labelText: 'Licence',
                  hintText: 'CC BY 4.0',
                  helperText: 'Leave empty when it is your own look. A licence you type here is what a shipped video honours.',
                ),
              ),
              TextField(
                key: const ValueKey('effect-preset-author-field'),
                controller: _author,
                decoration: const InputDecoration(
                  labelText: 'Author',
                  hintText: 'Sam Rivera',
                ),
              ),
              TextField(
                key: const ValueKey('effect-preset-source-field'),
                controller: _source,
                decoration: const InputDecoration(
                  labelText: 'Built from',
                  hintText: 'Teal Orange LUT',
                ),
              ),
            ],
          ],
        ),
      ),
      actions: [
        TextButton(
          key: const ValueKey('effect-preset-name-cancel'),
          onPressed: () => Navigator.of(context).pop(),
          child: const Text('Cancel'),
        ),
        FilledButton(
          key: const ValueKey('effect-preset-name-save'),
          onPressed: value.isEmpty
              ? null
              : () => Navigator.of(context).pop(_draft()),
          child: const Text('Save'),
        ),
      ],
    );
  }
}
