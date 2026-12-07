import 'package:flutter/material.dart';

import '../design/or_colors.dart';
import '../design/or_spacing.dart';
import '../design/or_typography.dart';
import '../project/project_gateway.dart';
import '../widgets/or_widgets.dart';

/// The files a person added to their own library, and what is wrong with any of
/// them.
///
/// The panel beside this one draws the BUNDLED catalogue: what this build carries
/// and can produce byte for byte. This one draws what the person brought. The two
/// are different promises — a bundled sound can always be regenerated, while one
/// they added exists only as the copy the library keeps — so a row that did not say
/// which it was would leave them guessing what a missing file means.
///
/// The state is on every row rather than only the broken ones. A list that spoke
/// only when something was wrong would make silence ambiguous between "all good"
/// and "nothing was checked", and the whole value of storing a digest is that the
/// check can be said out loud.
class UserAssetPanel extends StatefulWidget {
  const UserAssetPanel({
    super.key,
    required this.list,
    this.pickFile,
    this.addFile,
    this.onRemove,
    this.onToggleCredit,
  });

  /// Reads the library. Injected for the same reason the catalogue panel's search
  /// is: the panel must not know where the folder is, and a lane has to drive it
  /// without a Rust runtime.
  final Future<List<UserAssetEntry>> Function() list;

  /// Asks the person for a file. Null when this build has no picker.
  final Future<String?> Function()? pickFile;

  /// Adds the chosen file under the facts the person stated, answering with what
  /// to tell them.
  final Future<String> Function(String path, UserAssetDraft draft)? addFile;

  /// Removes one entry, answering with what to tell them.
  final Future<String> Function(UserAssetEntry entry)? onRemove;

  /// Shows the credit lines the library owes.
  final Future<List<String>> Function()? onToggleCredit;

  @override
  State<UserAssetPanel> createState() => _UserAssetPanelState();
}

class _UserAssetPanelState extends State<UserAssetPanel> {
  List<UserAssetEntry>? _entries;
  String? _failure;
  String? _notice;

  /// The entry being removed, so a row can say so and a second press cannot start a
  /// second removal of the same file.
  String? _busy;

  /// Whether the credit block is open, and what it said when it was asked.
  bool _creditsOpen = false;
  List<String>? _credits;

  @override
  void initState() {
    super.initState();
    _load();
  }

  Future<void> _load() async {
    setState(() {
      _entries = null;
      _failure = null;
    });
    try {
      final entries = await widget.list();
      if (!mounted) return;
      setState(() => _entries = entries);
    } catch (error) {
      if (!mounted) return;
      // A failed read says so rather than drawing an empty library, which would
      // claim the person never added anything.
      setState(() => _failure = 'The library could not be read: $error');
    }
  }

  Future<void> _add() async {
    final pick = widget.pickFile;
    final add = widget.addFile;
    if (pick == null || add == null || _busy != null) return;
    final path = await pick();
    if (path == null || !mounted) return;
    // The name defaults to the file's own name without its extension, because that
    // is what the person called it; the licence defaults to reserved, because a
    // library that assumed a permissive licence would be granting rights nobody
    // granted.
    final draft = await _askForFacts(_stemOf(path));
    if (draft == null || !mounted) return;
    setState(() {
      _busy = 'add';
      _notice = null;
    });
    String notice;
    try {
      notice = await add(path, draft);
    } catch (error) {
      notice = 'That file could not be added: $error';
    }
    if (!mounted) return;
    setState(() => _busy = null);
    await _load();
    if (!mounted) return;
    setState(() => _notice = notice);
  }

  Future<void> _remove(UserAssetEntry entry) async {
    final remove = widget.onRemove;
    if (remove == null || _busy != null) return;
    setState(() {
      _busy = entry.id;
      _notice = null;
    });
    String notice;
    try {
      notice = await remove(entry);
    } catch (error) {
      notice = 'That entry could not be removed: $error';
    }
    if (!mounted) return;
    setState(() => _busy = null);
    await _load();
    if (!mounted) return;
    setState(() => _notice = notice);
  }

  /// Asks for the facts a library entry records. Null when the person cancels.
  Future<UserAssetDraft?> _askForFacts(String suggestedName) {
    return showDialog<UserAssetDraft>(
      context: context,
      builder: (context) => _UserAssetFactsDialog(suggestedName: suggestedName),
    );
  }

  Future<void> _toggleCredits() async {
    final ask = widget.onToggleCredit;
    if (ask == null) return;
    if (_creditsOpen) {
      setState(() {
        _creditsOpen = false;
        _credits = null;
      });
      return;
    }
    setState(() => _creditsOpen = true);
    try {
      final lines = await ask();
      if (!mounted) return;
      setState(() => _credits = lines);
    } catch (error) {
      if (!mounted) return;
      setState(() => _credits = ['The credit lines could not be read: $error']);
    }
  }

  @override
  Widget build(BuildContext context) {
    final entries = _entries;
    return OrPanel(
      key: const ValueKey('user-asset-library'),
      title: 'My assets',
      // A `Wrap` and not a `Row`: the badge and "Add a file" together are 34 px
      // wider than a 290 px panel at a 200 % text setting (measured 2026-12-07),
      // and the panel header already moves a trailing group under the title, so
      // this one only has to be allowed to wrap within itself.
      trailing: Wrap(
        spacing: OrSpacing.x2,
        runSpacing: OrSpacing.x1,
        crossAxisAlignment: WrapCrossAlignment.center,
        children: [
          if (entries != null) OrBadge('${entries.length}'),
          if (widget.pickFile != null && widget.addFile != null)
            TextButton(
              key: const ValueKey('user-asset-add'),
              onPressed: _busy == null ? _add : null,
              child: Text(_busy == 'add' ? 'Adding…' : 'Add a file'),
            ),
        ],
      ),
      child: Column(
        crossAxisAlignment: CrossAxisAlignment.stretch,
        children: [
          Text(
            'Files you added stay in this library: the bytes are copied beside '
            'the library record, so moving or tidying the original does not lose '
            'them. Nothing here is downloaded.',
            style: OrType.metadata.copyWith(color: OrColors.textSecondary),
          ),
          const SizedBox(height: OrSpacing.x3),
          if (_failure != null)
            Text(
              _failure!,
              key: const ValueKey('user-asset-failure'),
              style: OrType.metadata.copyWith(color: OrColors.warning),
            )
          else if (entries == null)
            const LinearProgressIndicator(
              key: ValueKey('user-asset-loading'),
              minHeight: 2,
            )
          else if (entries.isEmpty)
            Text(
              'No files of your own yet. "Add a file" puts a sound, a logo, a font '
              'or a look here, and the licence you state travels with it.',
              key: const ValueKey('user-asset-empty'),
              style: OrType.metadata.copyWith(color: OrColors.textSecondary),
            )
          else
            Column(
              crossAxisAlignment: CrossAxisAlignment.stretch,
              children: [
                for (final entry in entries)
                  _UserAssetRow(
                    entry: entry,
                    onRemove: widget.onRemove == null || _busy != null
                        ? null
                        : () => _remove(entry),
                    removing: _busy == entry.id,
                  ),
              ],
            ),
          if (_notice != null)
            Padding(
              padding: const EdgeInsets.only(top: OrSpacing.x2),
              child: Text(
                _notice!,
                key: const ValueKey('user-asset-notice'),
                style: OrType.metadata.copyWith(color: OrColors.textSecondary),
              ),
            ),
          if (widget.onToggleCredit != null) ...[
            const SizedBox(height: OrSpacing.x2),
            Align(
              alignment: Alignment.centerLeft,
              child: TextButton(
                key: const ValueKey('user-asset-credits-toggle'),
                onPressed: _toggleCredits,
                child: Text(
                  _creditsOpen ? 'Hide credits' : 'Show credits owed',
                ),
              ),
            ),
            if (_creditsOpen)
              Text(
                (_credits ?? const <String>[]).isEmpty
                    ? 'No entry in the library requires a credit.'
                    : (_credits ?? const <String>[]).join('\n'),
                key: const ValueKey('user-asset-credits'),
                style: OrType.metadata.copyWith(color: OrColors.textSecondary),
              ),
          ],
        ],
      ),
    );
  }
}

class _UserAssetRow extends StatelessWidget {
  const _UserAssetRow({
    required this.entry,
    this.onRemove,
    this.removing = false,
  });

  final UserAssetEntry entry;
  final VoidCallback? onRemove;
  final bool removing;

  @override
  Widget build(BuildContext context) {
    final words = Column(
      crossAxisAlignment: CrossAxisAlignment.start,
      children: [
        Text(entry.label, style: OrType.body),
        if (entry.summary.isNotEmpty) ...[
          const SizedBox(height: 2),
          Text(
            entry.summary,
            style: OrType.metadata.copyWith(color: OrColors.textSecondary),
          ),
        ],
        const SizedBox(height: 2),
        Text(
          '${_sizeLabel(entry.bytes)} · sha256 '
          '${entry.sha256.substring(0, 12)}…',
          key: ValueKey<String>('user-asset-file-${entry.id}'),
          style: OrType.metadata.copyWith(color: OrColors.textSecondary),
        ),
        if (!entry.isIntact) ...[
          const SizedBox(height: 2),
          Text(
            entry.stateMessage,
            key: ValueKey<String>('user-asset-state-${entry.id}'),
            style: OrType.metadata.copyWith(color: OrColors.warning),
          ),
        ],
      ],
    );
    final facts = Wrap(
      spacing: OrSpacing.x2,
      runSpacing: OrSpacing.x1,
      crossAxisAlignment: WrapCrossAlignment.center,
      children: [
        OrBadge(entry.isIntact ? 'In the library' : _stateLabel(entry.state)),
        OrBadge(entry.commercialUse ? 'Paid videos OK' : 'Not for paid videos'),
        if (entry.needsCredit) const OrBadge('Credit owed'),
        if (onRemove != null)
          TextButton(
            key: ValueKey<String>('user-asset-remove-${entry.id}'),
            onPressed: removing ? null : onRemove,
            child: Text(removing ? 'Removing…' : 'Remove'),
          ),
      ],
    );
    // Three badges and a Remove button beside a name, a summary and a digest do
    // not fit a panel narrower than about 520 px: measured 2026-12-07 at 320 wide
    // with a 200 % text setting this row drew `A RenderFlex overflowed by 863
    // pixels on the right.` in a 286 px box. The facts are a `Wrap` and they move
    // UNDER the words rather than off the edge; every badge keeps its words,
    // because "Not for paid videos" shortened is a licence claim lost.
    return Padding(
      key: ValueKey<String>('user-asset-row-${entry.id}'),
      padding: const EdgeInsets.symmetric(vertical: OrSpacing.x2),
      child: OrWordsWithAction(
        words: words,
        action: facts,
        gap: OrSpacing.x2,
        stackBelow: 520,
      ),
    );
  }
}

/// Why an entry is not intact, in the words a row has room for.
String _stateLabel(String state) => switch (state) {
  'missing' => 'File missing',
  'changed' => 'File changed',
  'unreadable' => 'File unreadable',
  _ => 'Not checked',
};

/// A file size in the unit a person reads it in.
String _sizeLabel(int bytes) {
  if (bytes >= 1024 * 1024) {
    return '${(bytes / (1024 * 1024)).toStringAsFixed(1)} MB';
  }
  if (bytes >= 1024) return '${(bytes / 1024).toStringAsFixed(0)} kB';
  return '$bytes bytes';
}

/// The kinds a person can file a file under, with the label a dialog shows.
///
/// The wire names come from the engine's own list, and this const only supplies the
/// words: two spellings of `sound_effect` is the bug this avoids.
const userAssetKinds = <(String, String)>[
  ('sound_effect', 'Sound effect'),
  ('music', 'Music'),
  ('image', 'Image'),
  ('font', 'Font'),
  ('lut', 'Look'),
  ('model', '3D model'),
  ('animation', 'Animation'),
  ('template', 'Template'),
];

/// The dialog that collects an entry's facts before it is stored.
class _UserAssetFactsDialog extends StatefulWidget {
  const _UserAssetFactsDialog({required this.suggestedName});

  final String suggestedName;

  @override
  State<_UserAssetFactsDialog> createState() => _UserAssetFactsDialogState();
}

class _UserAssetFactsDialogState extends State<_UserAssetFactsDialog> {
  late final TextEditingController _name = TextEditingController(
    text: widget.suggestedName,
  );
  late final TextEditingController _summary = TextEditingController();
  late final TextEditingController _licence = TextEditingController(
    text: 'All rights reserved',
  );
  late final TextEditingController _attribution = TextEditingController();
  late final TextEditingController _author = TextEditingController();

  String _kind = 'sound_effect';
  bool _requiresAttribution = false;
  bool _allowsCommercialUse = false;
  bool _allowsDerivatives = false;
  bool _shareAlike = false;

  @override
  void dispose() {
    _name.dispose();
    _summary.dispose();
    _licence.dispose();
    _attribution.dispose();
    _author.dispose();
    super.dispose();
  }

  @override
  Widget build(BuildContext context) {
    return AlertDialog(
      title: const Text('Add a file to your library'),
      content: SizedBox(
        width: 420,
        child: SingleChildScrollView(
          child: Column(
            crossAxisAlignment: CrossAxisAlignment.start,
            mainAxisSize: MainAxisSize.min,
            children: [
              TextField(
                key: const ValueKey('user-asset-facts-name'),
                controller: _name,
                decoration: const InputDecoration(
                  isDense: true,
                  labelText: 'Name',
                ),
              ),
              const SizedBox(height: OrSpacing.x2),
              DropdownButtonFormField<String>(
                key: const ValueKey('user-asset-facts-kind'),
                isExpanded: true,
                initialValue: _kind,
                decoration: const InputDecoration(
                  isDense: true,
                  labelText: 'Kind',
                ),
                items: [
                  for (final (wire, label) in userAssetKinds)
                    DropdownMenuItem(value: wire, child: Text(label)),
                ],
                onChanged: (value) {
                  if (value != null) setState(() => _kind = value);
                },
              ),
              const SizedBox(height: OrSpacing.x2),
              TextField(
                key: const ValueKey('user-asset-facts-licence'),
                controller: _licence,
                decoration: const InputDecoration(
                  isDense: true,
                  labelText: 'Licence',
                  helperText: 'The licence as its author names it',
                ),
              ),
              const SizedBox(height: OrSpacing.x2),
              // Four facts rather than one label, because this is what a release
              // decision can act on: "CC BY-NC 4.0" cannot be checked by a program
              // and "may not be used in a paid video" can.
              CheckboxListTile(
                key: const ValueKey('user-asset-facts-credit'),
                value: _requiresAttribution,
                dense: true,
                contentPadding: EdgeInsets.zero,
                controlAffinity: ListTileControlAffinity.leading,
                title: const Text('A released video must credit this'),
                onChanged: (value) =>
                    setState(() => _requiresAttribution = value ?? false),
              ),
              CheckboxListTile(
                key: const ValueKey('user-asset-facts-commercial'),
                value: _allowsCommercialUse,
                dense: true,
                contentPadding: EdgeInsets.zero,
                controlAffinity: ListTileControlAffinity.leading,
                title: const Text('A paid video may use it'),
                onChanged: (value) =>
                    setState(() => _allowsCommercialUse = value ?? false),
              ),
              CheckboxListTile(
                key: const ValueKey('user-asset-facts-derivatives'),
                value: _allowsDerivatives,
                dense: true,
                contentPadding: EdgeInsets.zero,
                controlAffinity: ListTileControlAffinity.leading,
                title: const Text('A modified version may be shared'),
                onChanged: (value) =>
                    setState(() => _allowsDerivatives = value ?? false),
              ),
              CheckboxListTile(
                key: const ValueKey('user-asset-facts-share-alike'),
                value: _shareAlike,
                dense: true,
                contentPadding: EdgeInsets.zero,
                controlAffinity: ListTileControlAffinity.leading,
                title: const Text('A derivative must carry the same licence'),
                onChanged: (value) =>
                    setState(() => _shareAlike = value ?? false),
              ),
              if (_requiresAttribution) ...[
                const SizedBox(height: OrSpacing.x2),
                TextField(
                  key: const ValueKey('user-asset-facts-attribution'),
                  controller: _attribution,
                  decoration: const InputDecoration(
                    isDense: true,
                    labelText: 'Credit line',
                    helperText:
                        'Printed in the credits of anything that uses it',
                  ),
                ),
              ],
              const SizedBox(height: OrSpacing.x2),
              TextField(
                key: const ValueKey('user-asset-facts-author'),
                controller: _author,
                decoration: const InputDecoration(
                  isDense: true,
                  labelText: 'Author',
                ),
              ),
              const SizedBox(height: OrSpacing.x2),
              TextField(
                key: const ValueKey('user-asset-facts-summary'),
                controller: _summary,
                decoration: const InputDecoration(
                  isDense: true,
                  labelText: 'One line about it',
                ),
              ),
            ],
          ),
        ),
      ),
      actions: [
        TextButton(
          key: const ValueKey('user-asset-facts-cancel'),
          onPressed: () => Navigator.of(context).pop(),
          child: const Text('Cancel'),
        ),
        TextButton(
          key: const ValueKey('user-asset-facts-save'),
          onPressed: () => Navigator.of(context).pop(
            UserAssetDraft(
              name: _name.text,
              kind: _kind,
              summary: _summary.text,
              licence: _licence.text,
              requiresAttribution: _requiresAttribution,
              allowsCommercialUse: _allowsCommercialUse,
              allowsDerivatives: _allowsDerivatives,
              shareAlike: _shareAlike,
              attribution: _attribution.text,
              author: _author.text,
            ),
          ),
          child: const Text('Add'),
        ),
      ],
    );
  }
}

/// A file's name without its extension, as the default for a person to edit.
/// The last segment of a path, without its extension.
///
/// Split on BOTH separators rather than on the running platform's own, because a path
/// this build is handed did not necessarily come from this platform: a project file
/// written on a Mac names its media with forward slashes, a Windows share names it
/// with backslashes, and a picker on either platform may return the other. Splitting
/// on the running platform's separator alone leaves the whole path in the name, so a
/// person on Windows adding `/tmp/knock.wav` gets a library entry called `/tmp/knock`
/// — and the name is what the store keys on.
String _stemOf(String path) {
  final name = path.split(RegExp(r'[\\/]')).last;
  final dot = name.lastIndexOf('.');
  return dot > 0 ? name.substring(0, dot) : name;
}
