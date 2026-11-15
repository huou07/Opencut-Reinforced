import 'dart:async';

import 'package:flutter/material.dart';
import 'package:flutter/services.dart';

import 'package:or_app_bridge/or_app_bridge.dart' as rust;

import '../design/or_colors.dart';
import '../design/or_spacing.dart';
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

  @override
  State<EffectBrowserPanel> createState() => EffectBrowserPanelState();
}

class EffectBrowserPanelState extends State<EffectBrowserPanel> {
  final TextEditingController _query = TextEditingController();
  List<rust.EffectCatalogEntryView> _entries = const [];
  String? _category;
  bool _loading = true;
  String? _error;
  String? _applying;
  final Map<String, Uint8List> _swatches = {};
  Timer? _debounce;

  @override
  void initState() {
    super.initState();
    unawaited(_load());
  }

  @override
  void dispose() {
    _debounce?.cancel();
    _query.dispose();
    super.dispose();
  }

  Future<void> _load() async {
    setState(() {
      _loading = true;
      _error = null;
    });
    try {
      final load = widget.loadEntries;
      final entries = load == null
          ? await rust.listEffects(query: _query.text, category: _category)
          : await load(query: _query.text, category: _category);
      if (!mounted) return;
      setState(() {
        _entries = entries;
        _loading = false;
      });
      unawaited(_loadSwatches(entries));
    } catch (error) {
      if (!mounted) return;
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
    _debounce = Timer(const Duration(milliseconds: 180), () => unawaited(_load()));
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
    } catch (error) {
      if (mounted) setState(() => _error = 'Applying ${entry.label} failed: $error');
    } finally {
      if (mounted) setState(() => _applying = null);
    }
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
                    icon: const Icon(Icons.close, size: 16),
                    onPressed: () {
                      _query.clear();
                      unawaited(_load());
                    },
                  ),
          ),
        ),
        const SizedBox(height: OrSpacing.x2),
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
              style: TextStyle(color: OrColors.textMuted, fontSize: OrType.tinySize),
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
    required this.width,
    required this.onApply,
  });

  final rust.EffectCatalogEntryView entry;
  final Uint8List? swatch;
  final bool busy;
  final bool enabled;
  final double width;
  final VoidCallback onApply;

  @override
  Widget build(BuildContext context) {
    return SizedBox(
      width: width,
      child: Material(
        color: OrColors.surface,
        borderRadius: BorderRadius.circular(OrSpacing.x1),
        child: InkWell(
          key: ValueKey('effect-browser-entry-${entry.id}'),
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
                  Text(
                    entry.label,
                    maxLines: 1,
                    overflow: TextOverflow.ellipsis,
                    style: TextStyle(color: OrColors.text, fontSize: OrType.tinySize),
                  ),
                  Text(
                    busy ? 'Applying…' : entry.target == 'transition' ? 'Transition' : entry.categoryLabel,
                    maxLines: 1,
                    overflow: TextOverflow.ellipsis,
                    style: TextStyle(color: OrColors.textMuted, fontSize: OrType.tinySize),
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
