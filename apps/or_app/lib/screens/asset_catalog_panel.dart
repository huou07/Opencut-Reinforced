import 'package:flutter/material.dart';

import '../design/or_colors.dart';
import '../design/or_spacing.dart';
import '../design/or_typography.dart';
import '../project/project_gateway.dart';
import '../widgets/or_widgets.dart';

/// What ships in the bundled asset catalogue, drawn from the catalogue itself.
///
/// The app already listed its bundled content — as a hand-written `const` list in
/// `content_credits.dart`. That is a SECOND answer to a question the core answers
/// (`or_core::asset_catalog`), and the two could disagree without anything
/// noticing: an asset added to the catalogue would never appear here, and a
/// licence changed in one place would be described by the other.
///
/// This panel asks the catalogue. It needs no project and no file: the catalogue
/// is a `const` table, so the library can draw before anything is open.
class AssetCatalogPanel extends StatefulWidget {
  const AssetCatalogPanel({
    super.key,
    required this.search,
    this.onShowLicence,
  });

  /// The catalogue query, injected so a lane can drive the panel without a Rust
  /// runtime — and so the search rule lives in one place rather than a second
  /// filtering pass in a widget.
  final Future<List<AssetEntry>> Function(String text, String kind) search;

  /// Asks for the one-sentence licence answer for an entry.
  final Future<String> Function(String id)? onShowLicence;

  @override
  State<AssetCatalogPanel> createState() => _AssetCatalogPanelState();
}

class _AssetCatalogPanelState extends State<AssetCatalogPanel> {
  final TextEditingController _query = TextEditingController();
  List<AssetEntry>? _entries;
  String? _failure;
  String _kind = '';

  /// The kinds the catalogue holds, in the order the sections are offered.
  ///
  /// A `const` here rather than read from the engine: the panel needs the LABEL
  /// for a chip before it has a result to read a kind from, and eight static
  /// strings are not a second source of truth about behaviour.
  static const _kinds = <(String, String)>[
    ('', 'Everything'),
    ('template', 'Templates'),
    ('sound_effect', 'Sound effects'),
    ('music', 'Music'),
    ('animation', 'Animations'),
    ('image', 'Images'),
    ('font', 'Fonts'),
    ('lut', 'Looks'),
    ('model', '3D models'),
  ];

  @override
  void initState() {
    super.initState();
    _load();
  }

  @override
  void dispose() {
    _query.dispose();
    super.dispose();
  }

  Future<void> _load() async {
    setState(() {
      _entries = null;
      _failure = null;
    });
    try {
      final entries = await widget.search(_query.text, _kind);
      if (!mounted) return;
      setState(() => _entries = entries);
    } catch (error) {
      if (!mounted) return;
      // A failed read says so rather than drawing an empty catalogue, which would
      // claim the app ships nothing.
      setState(() => _failure = 'The catalogue could not be read: $error');
    }
  }

  Future<void> _showLicence(AssetEntry entry) async {
    final ask = widget.onShowLicence;
    if (ask == null) return;
    final answer = await ask(entry.id);
    if (!mounted) return;
    await showDialog<void>(
      context: context,
      builder: (context) => AlertDialog(
        title: Text(entry.label),
        content: Text(
          answer.isEmpty ? entry.licence : answer,
          key: const ValueKey('asset-licence-answer'),
        ),
        actions: [
          TextButton(
            key: const ValueKey('asset-licence-close'),
            onPressed: () => Navigator.of(context).pop(),
            child: const Text('Close'),
          ),
        ],
      ),
    );
  }

  @override
  Widget build(BuildContext context) {
    final entries = _entries;
    return OrPanel(
      key: const ValueKey('asset-catalog'),
      title: 'Bundled assets',
      trailing: entries == null ? null : OrBadge('${entries.length}'),
      child: Column(
        crossAxisAlignment: CrossAxisAlignment.stretch,
        children: [
          TextField(
            key: const ValueKey('asset-catalog-query'),
            controller: _query,
            decoration: const InputDecoration(
              isDense: true,
              hintText: 'Search by name, description or tag',
              prefixIcon: Icon(Icons.search, size: 16),
            ),
            onChanged: (_) => _load(),
          ),
          const SizedBox(height: OrSpacing.x2),
          Wrap(
            spacing: OrSpacing.x1,
            runSpacing: OrSpacing.x1,
            children: [
              for (final (wire, label) in _kinds)
                ChoiceChip(
                  key: ValueKey<String>('asset-catalog-kind-$wire'),
                  label: Text(label),
                  selected: _kind == wire,
                  onSelected: (_) {
                    setState(() => _kind = wire);
                    _load();
                  },
                ),
            ],
          ),
          const SizedBox(height: OrSpacing.x3),
          if (_failure != null)
            Text(
              _failure!,
              key: const ValueKey('asset-catalog-failure'),
              style: OrType.metadata.copyWith(color: OrColors.warning),
            )
          else if (entries == null)
            const LinearProgressIndicator(
              key: ValueKey('asset-catalog-loading'),
              minHeight: 2,
            )
          else if (entries.isEmpty)
            Text(
              'Nothing in the catalogue matches that. Clear the search to see '
              'everything this build ships with.',
              key: const ValueKey('asset-catalog-empty'),
              style: OrType.metadata.copyWith(color: OrColors.textSecondary),
            )
          else
            Column(
              crossAxisAlignment: CrossAxisAlignment.stretch,
              children: [
                for (final entry in entries)
                  _AssetRow(entry: entry, onTap: _showLicence),
              ],
            ),
          const SizedBox(height: OrSpacing.x2),
          Text(
            'Every entry is generated by OR on this machine: nothing here is '
            'downloaded, and nothing needs a network call to use. The licence '
            'line beside each one is the answer a release has to follow.',
            style: OrType.metadata.copyWith(color: OrColors.textSecondary),
          ),
        ],
      ),
    );
  }
}

class _AssetRow extends StatelessWidget {
  const _AssetRow({required this.entry, required this.onTap});

  final AssetEntry entry;
  final void Function(AssetEntry entry) onTap;

  @override
  Widget build(BuildContext context) {
    return InkWell(
      key: ValueKey<String>('asset-catalog-row-${entry.id}'),
      onTap: () => onTap(entry),
      child: Padding(
        padding: const EdgeInsets.symmetric(vertical: OrSpacing.x2),
        child: Row(
          crossAxisAlignment: CrossAxisAlignment.start,
          children: [
            Expanded(
              child: Column(
                crossAxisAlignment: CrossAxisAlignment.start,
                children: [
                  Text(entry.label, style: OrType.body),
                  const SizedBox(height: 2),
                  Text(
                    entry.summary,
                    style: OrType.metadata.copyWith(
                      color: OrColors.textSecondary,
                    ),
                  ),
                ],
              ),
            ),
            const SizedBox(width: OrSpacing.x2),
            // The licence question in the words a shipping decision uses, not
            // the label: "CC BY-NC 4.0" cannot be acted on.
            OrBadge(
              entry.commercialUse ? 'Paid videos OK' : 'Not for paid videos',
            ),
          ],
        ),
      ),
    );
  }
}
