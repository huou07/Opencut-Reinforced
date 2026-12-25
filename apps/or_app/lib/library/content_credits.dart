import 'package:flutter/material.dart';

import '../design/or_colors.dart';
import '../design/or_spacing.dart';
import '../design/or_typography.dart';
import '../project/project_gateway.dart';
import '../widgets/or_widgets.dart';
import 'asset_kinds.dart';

/// Where one piece of bundled content came from and what its licence allows.
///
/// Every library entry in this app is either generated on the device or is
/// covered by a licence compatible with this product's GPLv3-or-later terms. The
/// credits below are the source of that claim: they are shown in the app, not
/// only in a repository file, because a person choosing a font or a sound is
/// entitled to know what they may do with it.
class ContentCredit {
  const ContentCredit({
    required this.id,
    required this.name,
    required this.kind,
    required this.licence,
    required this.source,
    required this.allows,
  });

  final String id;
  final String name;
  final String kind;

  /// The licence as a person reads it, not as a SPDX token.
  final String licence;

  /// Where the file came from, or how it is produced.
  final String source;

  /// What the licence permits, in one sentence, without hedging.
  final String allows;
}

/// Fonts shipped inside the app bundle.
///
/// The catalogue does not hold fonts: a font is a file the renderer embeds, not an
/// entry a project records, so the four facts a shipping decision reads come from
/// the licence file each font ships with (`crates/or_render/assets/fonts/`). That
/// is why these stay written here rather than read from the catalogue — the panel
/// says which of the two it is looking at.
const List<ContentCredit> fontCredits = [
  ContentCredit(
    id: 'inter',
    name: 'Inter',
    kind: 'Font · 4 weights',
    licence: 'SIL Open Font License 1.1',
    source:
        'bundled at crates/or_render/assets/fonts/inter, from rsms.me/inter',
    allows:
        'Use, modify and redistribute inside this app, including commercial '
        'video. The font files themselves may not be sold on their own.',
  ),
  ContentCredit(
    id: 'be-vietnam-pro',
    name: 'Be Vietnam Pro',
    kind: 'Font · 4 weights',
    licence: 'SIL Open Font License 1.1',
    source:
        'bundled at crates/or_render/assets/fonts/bevietnampro, from '
        'bevietnampro.be',
    allows:
        'Use, modify and redistribute inside this app, including commercial '
        'video. The font files themselves may not be sold on their own.',
  ),
];

/// Content the app produces that the catalogue does not hold an entry for.
///
/// A catalogue entry is something a project can RECORD — a sound it pulled in, a
/// template it applied. A music bed is written into the project as an ordinary
/// audio file and a motion scene is authored by the editor, so neither is an
/// entry: what a person may do with them is a property of the app's own licence,
/// which is what these rows say.
///
/// The sound effects and templates used to be listed here too, with a hand-
/// written licence claim beside them. They are catalogue entries, so they are now
/// read from the catalogue: the claim on this page is the same claim
/// `or assets list` answers, and the two cannot disagree.
const List<ContentCredit> offCatalogueCredits = [
  ContentCredit(
    id: 'music',
    name: 'Music beds',
    kind: 'Audio · generated per project',
    licence: 'Generated on this device',
    source: 'the offline music generator in the editor',
    allows:
        'Anything, including commercial video. The bed is written into the '
        'project as an ordinary audio file you own.',
  ),
  ContentCredit(
    id: 'motion',
    name: 'Motion scenes and assets',
    kind: 'Project content',
    licence: 'Same as the app (GPLv3-or-later)',
    source: 'authored for Opencut Reinforced',
    allows: 'Anything, including reuse in another project.',
  ),
];

/// Every bundled credit, in the order the library shows the content.
///
/// The catalogue rows come first because they are the ones a release has to
/// follow; the hand-written rows are what the catalogue does not describe.
List<ContentCredit> get contentCredits => [
  ...fontCredits,
  ...offCatalogueCredits,
];

/// The licence panel shown at the end of the library guide.
///
/// It is deliberately a plain list: a licence is a fact, not a decoration, and
/// the reader should be able to copy a sentence out of it.
///
/// The bundled catalogue half is READ, not written: [searchAssets] is the same
/// query the assets tab runs, so a sound the catalogue gains appears here without
/// anybody editing this file, and a licence corrected in the core reaches this
/// page on the next build. Before this, the panel stated "Generated on this
/// device … no attribution is required" about seven sounds the catalogue records
/// as MIT with a credit line — two answers to one question, and the app printed
/// the wrong one.
class ContentCreditsPanel extends StatefulWidget {
  const ContentCreditsPanel({super.key, this.searchAssets});

  /// Reads the bundled asset catalogue. Null in a build without the Rust bridge,
  /// which then says so instead of stating a licence it cannot check.
  final Future<List<AssetEntry>> Function(String text, String kind)?
  searchAssets;

  @override
  State<ContentCreditsPanel> createState() => _ContentCreditsPanelState();
}

class _ContentCreditsPanelState extends State<ContentCreditsPanel> {
  List<AssetEntry>? _entries;
  String? _failure;

  @override
  void initState() {
    super.initState();
    _load();
  }

  Future<void> _load() async {
    final search = widget.searchAssets;
    if (search == null) return;
    try {
      final entries = await search('', '');
      if (!mounted) return;
      setState(() => _entries = entries);
    } catch (error) {
      if (!mounted) return;
      setState(() => _failure = 'The catalogue could not be read: $error');
    }
  }

  @override
  Widget build(BuildContext context) {
    return OrPanel(
      key: const ValueKey('library-credits'),
      title: 'Bundled content and licences',
      trailing: const OrBadge('Nothing downloaded'),
      child: Column(
        crossAxisAlignment: CrossAxisAlignment.stretch,
        children: [
          Text(
            'Everything in this library ships with the app or is generated on '
            'this machine. Nothing here was taken from an unclear source, and '
            'none of it needs a network call to use.',
            style: OrType.body.copyWith(color: OrColors.textSecondary),
          ),
          const SizedBox(height: OrSpacing.x4),
          ..._catalogueRows(context),
          for (final credit in fontCredits)
            Padding(
              padding: const EdgeInsets.only(bottom: OrSpacing.x3),
              child: _CreditRow(credit: credit),
            ),
          for (final credit in offCatalogueCredits)
            Padding(
              padding: const EdgeInsets.only(bottom: OrSpacing.x3),
              child: _CreditRow(credit: credit),
            ),
        ],
      ),
    );
  }

  /// One row per kind the catalogue actually holds, built from its entries.
  List<Widget> _catalogueRows(BuildContext context) {
    if (widget.searchAssets == null) {
      return [
        Padding(
          padding: const EdgeInsets.only(bottom: OrSpacing.x3),
          child: Text(
            'This build cannot read the asset catalogue, so the bundled sounds '
            'and templates are not listed here: their licences are read from '
            'the catalogue rather than written down a second time. The fonts '
            'and the generated content below are unaffected.',
            key: const ValueKey('library-credit-catalogue-unavailable'),
            style: OrType.metadata.copyWith(color: OrColors.warning),
          ),
        ),
      ];
    }
    if (_failure != null) {
      return [
        Padding(
          padding: const EdgeInsets.only(bottom: OrSpacing.x3),
          child: Text(
            _failure!,
            key: const ValueKey('library-credit-catalogue-failure'),
            style: OrType.metadata.copyWith(color: OrColors.warning),
          ),
        ),
      ];
    }
    final entries = _entries;
    if (entries == null) {
      return const [
        Padding(
          padding: EdgeInsets.only(bottom: OrSpacing.x3),
          child: LinearProgressIndicator(
            key: ValueKey('library-credit-catalogue-loading'),
            minHeight: 2,
          ),
        ),
      ];
    }
    final byKind = <String, List<AssetEntry>>{};
    for (final entry in entries) {
      byKind.putIfAbsent(entry.kind, () => []).add(entry);
    }
    final rows = <Widget>[];
    for (final (wire, label) in assetKindSections) {
      final held = byKind[wire];
      if (held == null || held.isEmpty) continue;
      rows.add(
        Padding(
          padding: const EdgeInsets.only(bottom: OrSpacing.x3),
          child: _CreditRow(credit: _creditFromCatalogue(wire, label, held)),
        ),
      );
    }
    return rows;
  }
}

/// The catalogue's own answer to one kind's licence question.
///
/// Every word is read from the entries: the licence names, whether a credit is
/// owed and the line to print, whether a paid video may use them, and whether this
/// build produces the file rather than shipping it. Entries within a kind can
/// disagree — one sound under CC0 beside six under CC BY — so each distinct
/// answer is stated rather than averaged, and no sentence here is written by hand.
ContentCredit _creditFromCatalogue(
  String wire,
  String label,
  List<AssetEntry> entries,
) {
  String joined(Iterable<String> values) {
    final distinct = <String>[];
    for (final value in values) {
      if (value.isEmpty || distinct.contains(value)) continue;
      distinct.add(value);
    }
    return distinct.join(' · ');
  }

  final licences = joined(entries.map((entry) => entry.licence));
  final permits = <String>[];
  final credited = entries.where((entry) => entry.needsCredit).toList();
  if (credited.isEmpty) {
    permits.add('no credit needed');
  } else {
    permits.add(
      'credit it: ${joined(credited.map((entry) => entry.attribution))}',
    );
  }
  if (entries.any((entry) => entry.commercialUse)) {
    permits.add('paid videos allowed');
  }
  if (entries.any((entry) => !entry.commercialUse)) {
    permits.add('paid videos not allowed');
  }
  final generated = entries.where((entry) => entry.generated).length;
  final withFile = entries.where((entry) => entry.sha256.isNotEmpty).length;
  final sources = <String>[];
  if (generated > 0) {
    sources.add(
      generated == 1
          ? 'one entry produced by this build'
          : '$generated entries produced by this build',
    );
  }
  if (generated < entries.length) {
    sources.add('${entries.length - generated} shipped with the app');
  }
  if (withFile > 0 && withFile < generated) {
    sources.add('$withFile with a file and a recorded digest');
  }
  return ContentCredit(
    id: assetKindCreditId(wire),
    name: label,
    kind: '${entries.length} ${entries.length == 1 ? 'entry' : 'entries'}',
    licence: licences,
    source: sources.join(', '),
    allows: permits.join(' · '),
  );
}

class _CreditRow extends StatelessWidget {
  const _CreditRow({required this.credit});

  final ContentCredit credit;

  @override
  Widget build(BuildContext context) {
    return Row(
      // A row a lane can name, so "this row states this licence" is assertable in
      // the running app and not only in a widget test.
      key: ValueKey('library-credit-row-${credit.id}'),
      crossAxisAlignment: CrossAxisAlignment.start,
      children: [
        SizedBox(
          width: 168,
          child: Column(
            crossAxisAlignment: CrossAxisAlignment.start,
            children: [
              Text(
                credit.name,
                style: OrType.metadata.copyWith(
                  color: OrColors.text,
                  fontWeight: FontWeight.w600,
                ),
              ),
              const SizedBox(height: OrSpacing.x1),
              Text(
                credit.kind,
                style: OrType.metadataCompact.copyWith(
                  color: OrColors.textMuted,
                ),
              ),
            ],
          ),
        ),
        Expanded(
          child: Column(
            crossAxisAlignment: CrossAxisAlignment.start,
            children: [
              Text(
                credit.licence,
                key: ValueKey('library-credit-licence-${credit.id}'),
                style: OrType.metadata.copyWith(
                  color: OrColors.success,
                  fontWeight: FontWeight.w600,
                ),
              ),
              const SizedBox(height: OrSpacing.x1),
              Text(
                credit.allows,
                key: ValueKey('library-credit-allows-${credit.id}'),
                style: OrType.metadata.copyWith(color: OrColors.textSecondary),
              ),
              const SizedBox(height: OrSpacing.x1),
              Text(
                credit.source,
                key: ValueKey('library-credit-source-${credit.id}'),
                style: OrType.metadataCompact.copyWith(
                  color: OrColors.textMuted,
                ),
              ),
            ],
          ),
        ),
      ],
    );
  }
}
