import 'package:flutter/material.dart';
import 'package:flutter/services.dart';

import '../design/or_colors.dart';
import '../design/or_typography.dart';
import '../design/or_spacing.dart';
import 'app_navigation.dart';

Future<void> showOrCommandPalette(
  BuildContext context,
  ValueChanged<AppDestination> onSelected, {
  List<CommandPaletteAction> actions = const [],
}) async {
  final selection = await showDialog<_PaletteSelection>(
    context: context,
    builder: (_) => _CommandPaletteDialog(actions: actions),
  );
  if (selection == null) return;
  final destination = selection.destination;
  if (destination != null) {
    onSelected(destination);
  } else {
    selection.action?.onSelected();
  }
}

class CommandPaletteAction {
  const CommandPaletteAction({required this.label, required this.onSelected});

  final String label;
  final VoidCallback onSelected;
}

class _PaletteSelection {
  const _PaletteSelection.destination(this.destination) : action = null;
  const _PaletteSelection.action(this.action) : destination = null;

  final AppDestination? destination;
  final CommandPaletteAction? action;
}

class _PaletteItem {
  const _PaletteItem({
    required this.label,
    required this.icon,
    this.destination,
    this.action,
  });

  final String label;
  final IconData icon;
  final AppDestination? destination;
  final CommandPaletteAction? action;

  _PaletteSelection get selection => destination != null
      ? _PaletteSelection.destination(destination!)
      : _PaletteSelection.action(action!);
}

class _CommandPaletteDialog extends StatefulWidget {
  const _CommandPaletteDialog({required this.actions});

  final List<CommandPaletteAction> actions;

  @override
  State<_CommandPaletteDialog> createState() => _CommandPaletteDialogState();
}

class _CommandPaletteDialogState extends State<_CommandPaletteDialog> {
  final _query = TextEditingController();
  final _rows = ScrollController();

  /// Which row Enter would run. Kept as an index into the MATCHES rather than a
  /// label, because the list is rebuilt on every keystroke and a highlighted row
  /// has to keep meaning the row a person is looking at.
  int _highlighted = 0;

  static List<AppDestination> get _destinations => [
    ...AppDestinationPresentation.primary,
    AppDestination.editorPreview,
  ];

  @override
  void dispose() {
    _query.dispose();
    _rows.dispose();
    super.dispose();
  }

  /// Arrow keys and Enter, seen by an ancestor of the text field.
  ///
  /// Without this, typing `save` and pressing Enter did nothing at all: the
  /// field has no `onSubmitted`, and the only way to run a command was Tab and
  /// then Enter, which is not what a palette is for. Measured before the fix:
  /// `afterDownEnter open=1 ran=[]`.
  KeyEventResult _onKey(
    FocusNode node,
    KeyEvent event,
    List<_PaletteItem> matches,
  ) {
    if (event is! KeyDownEvent && event is! KeyRepeatEvent) {
      return KeyEventResult.ignored;
    }
    final key = event.logicalKey;
    // Never consume IME composition keys; they belong to the search field.
    if (key == LogicalKeyboardKey.process || _query.value.composing.isValid) {
      return KeyEventResult.ignored;
    }
    if (key == LogicalKeyboardKey.arrowDown ||
        key == LogicalKeyboardKey.arrowUp) {
      if (matches.isEmpty) return KeyEventResult.ignored;
      setState(() {
        final step = key == LogicalKeyboardKey.arrowDown ? 1 : -1;
        _highlighted = (_highlighted + step) % matches.length;
        if (_highlighted < 0) _highlighted += matches.length;
      });
      _revealHighlighted();
      return KeyEventResult.handled;
    }
    if (key == LogicalKeyboardKey.enter ||
        key == LogicalKeyboardKey.numpadEnter) {
      if (matches.isEmpty) return KeyEventResult.ignored;
      final index = _highlighted.clamp(0, matches.length - 1);
      Navigator.of(context).pop(matches[index].selection);
      return KeyEventResult.handled;
    }
    return KeyEventResult.ignored;
  }

  void _revealHighlighted() {
    if (!_rows.hasClients) return;
    const rowHeight = 40.0;
    final target = (_highlighted * rowHeight).clamp(
      0.0,
      _rows.position.maxScrollExtent,
    );
    _rows.animateTo(
      target,
      duration: const Duration(milliseconds: 80),
      curve: Curves.easeOut,
    );
  }

  @override
  Widget build(BuildContext context) {
    final query = _query.text.trim().toLowerCase();
    final items = [
      for (final destination in _destinations)
        _PaletteItem(
          label: destination.label,
          icon: destination.icon,
          destination: destination,
        ),
      for (final action in widget.actions)
        _PaletteItem(
          label: action.label,
          icon: Icons.bolt_outlined,
          action: action,
        ),
    ];
    final matches = items
        .where((item) => item.label.toLowerCase().contains(query))
        .toList();

    // The field keeps focus while a person types, so the arrows and Enter are
    // read here rather than by a FocusableActionDetector per row.
    if (_highlighted >= matches.length) {
      _highlighted = matches.isEmpty ? 0 : matches.length - 1;
    }

    return Focus(
      canRequestFocus: false,
      onKeyEvent: (node, event) => _onKey(node, event, matches),
      child: Dialog(
        backgroundColor: OrColors.backgroundRaised,
        shape: RoundedRectangleBorder(
          side: const BorderSide(color: OrColors.borderStrong),
          borderRadius: BorderRadius.circular(OrRadii.sheet),
        ),
        child: ConstrainedBox(
          constraints: const BoxConstraints(maxWidth: 520, maxHeight: 520),
          child: Padding(
            padding: const EdgeInsets.all(OrSpacing.x4),
            child: Column(
              mainAxisSize: MainAxisSize.min,
              crossAxisAlignment: CrossAxisAlignment.stretch,
              children: [
                // The title, the field and the gaps above the list are what the
                // list has to be measured against, and at the largest text setting
                // they can leave less than ONE row. Measured 2026-12-08 on a
                // 320-wide, 440-tall window at `text_scale: 3.0`: the title's own
                // line took most of the height, the list was given 35 px while one
                // row needs 116, so no row could be tapped at all — the harness
                // answered `not_hittable … covered by _ReusableRenderView`, because
                // the row's centre lay outside the dialog's clip. The title is one
                // line here, and the gaps tighten with the text so the list keeps
                // the room a row needs.
                Text(
                  'Search commands',
                  maxLines: 1,
                  overflow: TextOverflow.ellipsis,
                  style: const TextStyle(
                    fontSize: OrType.sectionTitleSize,
                    fontWeight: FontWeight.w600,
                  ),
                ),
                SizedBox(
                  height: MediaQuery.textScalerOf(context).scale(1) >= 2.0
                      ? OrSpacing.x1
                      : OrSpacing.x3,
                ),
                TextField(
                  key: const ValueKey('command-palette-query'),
                  controller: _query,
                  autofocus: true,
                  onChanged: (_) => setState(() => _highlighted = 0),
                  decoration: const InputDecoration(
                    prefixIcon: Icon(Icons.search_outlined, size: 18),
                    hintText: 'Go to a screen',
                  ),
                ),
                SizedBox(
                  height: MediaQuery.textScalerOf(context).scale(1) >= 2.0
                      ? OrSpacing.x1
                      : OrSpacing.x2,
                ),
                Flexible(
                  child: matches.isEmpty
                      ? const Padding(
                          padding: EdgeInsets.all(OrSpacing.x4),
                          child: Text(
                            'No matching commands',
                            textAlign: TextAlign.center,
                            style: TextStyle(color: OrColors.textSecondary),
                          ),
                        )
                      : ListView.separated(
                          key: const ValueKey('command-palette-rows'),
                          controller: _rows,
                          shrinkWrap: true,
                          itemCount: matches.length,
                          separatorBuilder: (_, _) => const SizedBox(height: 2),
                          itemBuilder: (context, index) {
                            final item = matches[index];
                            final chosen = index == _highlighted;
                            return InkWell(
                              key: ValueKey(
                                'command-${item.destination?.name ?? item.label.toLowerCase().replaceAll(' ', '-')}',
                              ),
                              onTap: () =>
                                  Navigator.of(context).pop(item.selection),
                              borderRadius: BorderRadius.circular(
                                OrRadii.small,
                              ),
                              child: Container(
                                decoration: BoxDecoration(
                                  color: chosen
                                      ? OrColors.surfaceSelected
                                      : Colors.transparent,
                                  borderRadius: BorderRadius.circular(
                                    OrRadii.small,
                                  ),
                                ),
                                child: Padding(
                                  padding: const EdgeInsets.symmetric(
                                    horizontal: OrSpacing.x3,
                                    vertical: OrSpacing.x3,
                                  ),
                                  child: Row(
                                    children: [
                                      Icon(
                                        item.icon,
                                        size: 18,
                                        color: chosen
                                            ? OrColors.selection
                                            : OrColors.textSecondary,
                                      ),
                                      const SizedBox(width: OrSpacing.x3),
                                      Expanded(
                                        // The label and the trailing `Developer
                                        // Preview` caption are both facts, so
                                        // neither is dropped — and they are stacked
                                        // rather than sharing a line, because at the
                                        // largest text setting the caption is wider
                                        // than the rest of the row. Measured
                                        // 2026-12-08 on a 320-wide window at
                                        // `text_scale: 3.0`: `A RenderFlex
                                        // overflowed by 37 pixels on the right.`
                                        // from this row, with the caption's own
                                        // label cut off at the dialog's edge.
                                        child: Column(
                                          mainAxisSize: MainAxisSize.min,
                                          crossAxisAlignment:
                                              CrossAxisAlignment.start,
                                          children: [
                                            Text(item.label),
                                            if (item.destination ==
                                                AppDestination.editorPreview)
                                              const OrPreviewCaption(),
                                          ],
                                        ),
                                      ),
                                    ],
                                  ),
                                ),
                              ),
                            );
                          },
                        ),
                ),
              ],
            ),
          ),
        ),
      ),
    );
  }
}

class OrPreviewCaption extends StatelessWidget {
  const OrPreviewCaption({super.key});

  @override
  Widget build(BuildContext context) {
    return const Text(
      'Developer Preview',
      style: TextStyle(color: OrColors.textMuted, fontSize: OrType.tinySize),
    );
  }
}
