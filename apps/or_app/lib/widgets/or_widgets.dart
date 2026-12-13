import 'dart:math' as math;

import 'package:flutter/material.dart';

import '../design/or_colors.dart';
import '../design/or_spacing.dart';
import '../design/or_typography.dart';

/// The one transient message surface.
///
/// Previously the shell raised a styled floating snackbar while the editor
/// raised a bare default one, so the same confirmation looked different
/// depending on which screen you were on.
class OrSnackBar {
  const OrSnackBar._();

  /// How long a message stays up without interaction.
  static const displayDuration = Duration(seconds: 4);

  /// Shows one message above whatever occupies the bottom of the screen.
  ///
  /// [bottomInset] is the height of a bottom-anchored control the message must
  /// not cover. The compact editor's mobile tool dock spans the bottom edge, and
  /// a floating SnackBar without this inset sits on top of it, so a tap meant for
  /// the dock lands on the message instead. Reproduced 2026-10-18 with
  /// `scripts/or_ui.py`: the compact journey's Media-library tap never reached the
  /// dock until the message had expired, and the same frame showed the message's
  /// semantics covering the dock's.
  static void show(
    BuildContext context,
    String message, {
    double bottomInset = 0,
    String? actionLabel,
    VoidCallback? onAction,
    Duration duration = displayDuration,
  }) {
    final margin = bottomInset <= 0
        ? null
        : EdgeInsets.fromLTRB(
            OrSpacing.x2,
            0,
            OrSpacing.x2,
            bottomInset + OrSpacing.x2,
          );
    ScaffoldMessenger.of(context)
      ..hideCurrentSnackBar()
      ..showSnackBar(
        SnackBar(
          // At most two lines: a long message on a 320x440 compact viewport with
          // the dock clearance applied overflowed the window by 17 px
          // (measured 2026-10-18 through scripts/or_ui.py's compact journey), and
          // a message that cannot be read because it is clipped is worse than
          // one that ellipsizes.
          behavior: SnackBarBehavior.floating,
          margin: margin,
          backgroundColor: OrColors.surface,
          showCloseIcon: true,
          duration: duration,
          // The action is drawn INSIDE the content instead of through
          // `SnackBar.action`. The framework puts a snackbar action on the
          // message's own row and only moves it to a row of its own when
          // `actionAndIconWidth / snackBarWidth > actionOverflowThreshold`, and
          // in this theme the close button's 48 px tap target is counted as
          // 24 px, so the estimate passes while the layout does not. Measured
          // 2026-12-07 at 320 wide with a 200 % text setting: the export
          // completion message with `Show in Explorer` (the Windows label)
          // overflowed by 306 px, `Show in Finder` by 195, `Show in Files` by
          // 165 and even `Reveal` by 5.3 with the close icon on. `content` is
          // handed to an `Expanded`, so a column there can be as tall as the
          // message needs and as narrow as the window is.
          content: Column(
            mainAxisSize: MainAxisSize.min,
            crossAxisAlignment: CrossAxisAlignment.start,
            children: [
              Text(message, maxLines: 2, overflow: TextOverflow.ellipsis),
              if (actionLabel != null && onAction != null)
                // The visible text alone did not reach the semantics tree inside
                // a snackbar: a page probe found the action as a 68x18 button
                // with a null label (2026-12-14), so a screen reader would
                // announce a button with nothing to say. The label is stated
                // here instead of left to the child's text.
                Semantics(
                  button: true,
                  label: actionLabel,
                  excludeSemantics: true,
                  child: TextButton(
                    key: const ValueKey('or-snackbar-action'),
                    onPressed: onAction,
                    style: TextButton.styleFrom(
                      padding: EdgeInsets.zero,
                      minimumSize: Size.zero,
                      tapTargetSize: MaterialTapTargetSize.shrinkWrap,
                      foregroundColor: OrColors.selection,
                    ),
                    child: Text(actionLabel),
                  ),
                ),
            ],
          ),
        ),
      );
  }
}

class OrPageLayout extends StatelessWidget {
  const OrPageLayout({
    super.key,
    required this.title,
    required this.subtitle,
    required this.child,
    this.action,
    this.scrollKey,
  });

  final String title;
  final String subtitle;
  final Widget child;
  final Widget? action;

  /// Key on the page's scroll view, so a UI scenario can scroll a long page
  /// without guessing at the first Scrollable.
  final Key? scrollKey;

  @override
  Widget build(BuildContext context) {
    return LayoutBuilder(
      builder: (context, constraints) {
        final compact = OrBreakpoints.isCompact(constraints.maxWidth);
        return SingleChildScrollView(
          key: scrollKey,
          padding: EdgeInsets.fromLTRB(
            compact ? OrSpacing.x4 : OrSpacing.x8,
            OrSpacing.x6,
            compact ? OrSpacing.x4 : OrSpacing.x8,
            OrSpacing.x8,
          ),
          child: Center(
            child: ConstrainedBox(
              constraints: const BoxConstraints(
                maxWidth: OrSpacing.contentMaxWidth,
              ),
              child: Column(
                crossAxisAlignment: CrossAxisAlignment.stretch,
                children: [
                  OrPageHeader(
                    title: title,
                    subtitle: subtitle,
                    action: action,
                    compact: compact,
                  ),
                  const SizedBox(height: OrSpacing.x6),
                  child,
                ],
              ),
            ),
          ),
        );
      },
    );
  }
}

class OrPageHeader extends StatelessWidget {
  const OrPageHeader({
    super.key,
    required this.title,
    required this.subtitle,
    this.action,
    this.compact = false,
  });

  final String title;
  final String subtitle;
  final Widget? action;
  final bool compact;

  @override
  Widget build(BuildContext context) {
    return LayoutBuilder(
      builder: (context, constraints) {
        final titleWidth = compact || constraints.maxWidth < 560
            ? constraints.maxWidth
            : 560.0;
        return Wrap(
          alignment: WrapAlignment.spaceBetween,
          crossAxisAlignment: WrapCrossAlignment.end,
          runSpacing: OrSpacing.x3,
          children: [
            SizedBox(
              width: titleWidth,
              child: Column(
                crossAxisAlignment: CrossAxisAlignment.start,
                children: [
                  Text(
                    title,
                    style: const TextStyle(
                      color: OrColors.text,
                      fontSize: OrType.pageTitleSize,
                      fontWeight: FontWeight.w600,
                      height: 1.15,
                      letterSpacing: -0.6,
                    ),
                  ),
                  const SizedBox(height: OrSpacing.x2),
                  Text(
                    subtitle,
                    style: const TextStyle(
                      color: OrColors.textSecondary,
                      fontSize: OrType.metadataSize,
                    ),
                  ),
                ],
              ),
            ),
            ?action,
          ],
        );
      },
    );
  }
}

class OrPanel extends StatelessWidget {
  const OrPanel({
    super.key,
    this.title,
    this.trailing,
    required this.child,
    this.padding = const EdgeInsets.all(OrSpacing.x4),
  });

  final String? title;
  final Widget? trailing;
  final Widget child;
  final EdgeInsetsGeometry padding;

  @override
  Widget build(BuildContext context) {
    return Container(
      decoration: BoxDecoration(
        color: OrColors.backgroundRaised,
        border: Border.all(color: OrColors.border),
        borderRadius: BorderRadius.circular(OrRadii.panel),
      ),
      child: Column(
        crossAxisAlignment: CrossAxisAlignment.stretch,
        children: [
          if (title != null)
            Padding(
              padding: const EdgeInsets.fromLTRB(
                OrSpacing.x4,
                OrSpacing.x3,
                OrSpacing.x3,
                OrSpacing.x3,
              ),
              // The header is a title and, when a panel has one, a badge
              // that states something about the whole panel. The badge is a
              // sentence rather than a word — `Large centred headline for an
              // opening frame.` — so at a phone-sized window the two cannot
              // share a row: measured `A RenderFlex overflowed by 22 pixels on
              // the right` twice on the Library's Text tab at 320x440, once per
              // preset card, with the sentence clipped behind the panel's own
              // border. Below the shell breakpoint the badge gets its own line,
              // which keeps every word; above it nothing changes.
              child: LayoutBuilder(
                builder: (context, constraints) {
                  final header = Text(
                    title!,
                    style: const TextStyle(
                      fontSize: OrType.bodySize,
                      fontWeight: FontWeight.w600,
                    ),
                  );
                  if (trailing == null) return header;
                  if (OrBreakpoints.isCompact(constraints.maxWidth)) {
                    return Column(
                      crossAxisAlignment: CrossAxisAlignment.start,
                      children: [
                        header,
                        const SizedBox(height: OrSpacing.x2),
                        trailing!,
                      ],
                    );
                  }
                  return Row(
                    children: [
                      Expanded(child: header),
                      ?trailing,
                    ],
                  );
                },
              ),
            ),
          if (title != null) const Divider(height: 1),
          Padding(padding: padding, child: child),
        ],
      ),
    );
  }
}

class OrSectionHeader extends StatelessWidget {
  const OrSectionHeader(this.title, {super.key, this.trailing});

  final String title;
  final Widget? trailing;

  @override
  Widget build(BuildContext context) {
    return Padding(
      padding: const EdgeInsets.only(bottom: OrSpacing.x3),
      child: Row(
        children: [
          Expanded(
            child: Text(
              title,
              style: const TextStyle(
                fontSize: OrType.sectionTitleSize,
                fontWeight: FontWeight.w600,
              ),
            ),
          ),
          ?trailing,
        ],
      ),
    );
  }
}

class OrEmptyState extends StatelessWidget {
  const OrEmptyState({
    super.key,
    required this.title,
    required this.message,
    this.icon = Icons.folder_open_outlined,
  });

  final String title;
  final String message;
  final IconData icon;

  @override
  Widget build(BuildContext context) {
    // The same empty state lives in full pages and in short side panels (the
    // Inspector at 800x600 measured a 134 px box against 96 px of fixed vertical
    // padding and overflowed by 49 px on 2026-10-25). Scale the padding to the
    // space it actually has and keep the content scrollable so a short panel
    // never clips it.
    return LayoutBuilder(
      builder: (context, constraints) {
        final available = constraints.maxHeight;
        final vertical = available.isFinite
            ? math.min(OrSpacing.x12, math.max(OrSpacing.x2, available * 0.08))
            : OrSpacing.x12;
        return SingleChildScrollView(
          child: Padding(
            padding: EdgeInsets.symmetric(
              horizontal: OrSpacing.x4,
              vertical: vertical,
            ),
            child: Column(
              mainAxisSize: MainAxisSize.min,
              children: [
                Icon(icon, color: OrColors.textMuted, size: 24),
                const SizedBox(height: OrSpacing.x3),
                Text(
                  title,
                  textAlign: TextAlign.center,
                  style: const TextStyle(
                    fontSize: OrType.controlSize,
                    fontWeight: FontWeight.w600,
                  ),
                ),
                const SizedBox(height: OrSpacing.x2),
                ConstrainedBox(
                  constraints: const BoxConstraints(maxWidth: 380),
                  child: Text(
                    message,
                    textAlign: TextAlign.center,
                    style: const TextStyle(
                      color: OrColors.textSecondary,
                      fontSize: OrType.metadataSize,
                      height: 1.45,
                    ),
                  ),
                ),
              ],
            ),
          ),
        );
      },
    );
  }
}

class OrBadge extends StatelessWidget {
  const OrBadge(this.label, {super.key, this.color = OrColors.textSecondary});

  final String label;
  final Color color;

  @override
  Widget build(BuildContext context) {
    return Container(
      padding: const EdgeInsets.symmetric(
        horizontal: OrSpacing.x2,
        vertical: 5,
      ),
      decoration: BoxDecoration(
        border: Border.all(color: OrColors.border),
        borderRadius: BorderRadius.circular(OrRadii.small),
        color: OrColors.surface,
      ),
      child: Text(
        label,
        style: TextStyle(
          color: color,
          fontSize: OrType.tinySize,
          fontWeight: FontWeight.w500,
        ),
      ),
    );
  }
}

/// A control for work the product does not perform yet. It is not disabled:
/// pressing it explains the boundary, so a dead control never looks like a bug.
class OrUnavailableButton extends StatelessWidget {
  const OrUnavailableButton({
    super.key,
    required this.label,
    required this.reason,
    required this.onPressed,
    this.icon,
    this.primary = false,
  });

  final String label;
  final String reason;
  final VoidCallback onPressed;
  final IconData? icon;

  /// Matches the filled weight of the action it stands in for.
  final bool primary;

  @override
  Widget build(BuildContext context) {
    final iconWidget = Icon(icon ?? Icons.info_outline, size: 16);
    return Tooltip(
      message: reason,
      child: primary
          ? FilledButton.icon(
              onPressed: onPressed,
              icon: iconWidget,
              label: Text(label),
            )
          : OutlinedButton.icon(
              onPressed: onPressed,
              icon: iconWidget,
              label: Text(label),
            ),
    );
  }
}

/// A paragraph and the control that acts on it, side by side or stacked.
///
/// A `Row` is the shape every panel in the product reached for, and a `Row` is
/// wrong the moment the control's own label is wider than the space beside the
/// words: neither a `Text` nor an `OutlinedButton.icon` shrinks to fit, so the
/// overflow stripe appears and the button is drawn past the panel's edge.
/// Measured 2026-12-07 at 320 wide with a 200 % text setting on FOUR rows of the
/// Settings destination — `A RenderFlex overflowed by 116 to 891 pixels on the
/// right.` — where two words inside `OutlinedButton.icon` are 300+ px at that
/// scale.
///
/// Below [stackBelow] the action goes UNDER the words, start-aligned so it does
/// not read as the panel's primary action. Nothing is dropped and no label is
/// shortened: the words are the reason the row exists and the control is the
/// reason it is a row.
class OrWordsWithAction extends StatelessWidget {
  const OrWordsWithAction({
    super.key,
    required this.words,
    this.action,
    this.gap = OrSpacing.x3,
    this.stackBelow = 460,
  });

  final Widget words;
  final Widget? action;
  final double gap;

  /// The row width under which the action moves below the words.
  final double stackBelow;

  /// The share of the row the action may take before its own content wraps.
  static const double _actionShare = 0.55;

  @override
  Widget build(BuildContext context) {
    final control = action;
    if (control == null) return words;
    return LayoutBuilder(
      builder: (context, constraints) {
        if (constraints.maxWidth < stackBelow) {
          return Column(
            crossAxisAlignment: CrossAxisAlignment.start,
            children: [
              words,
              SizedBox(height: gap),
              control,
            ],
          );
        }
        // The action is capped at a little over half the row. Without the cap
        // it gets the REMAINING width unbounded — a `Row` lays its non-flex
        // children out with infinite maxWidth — so a `Wrap` of buttons inside it
        // never wraps and a `Column` of a progress bar plus a rate sentence sizes
        // to its widest child. Measured 2026-12-07: the speech runtime row at
        // 1024x360 with a 200 % text setting drew its numbers 60 px past the
        // panel, past the very bar they describe.
        return Row(
          crossAxisAlignment: CrossAxisAlignment.start,
          children: [
            Expanded(child: words),
            SizedBox(width: gap),
            ConstrainedBox(
              constraints: BoxConstraints(
                maxWidth: constraints.maxWidth * _actionShare,
              ),
              child: control,
            ),
          ],
        );
      },
    );
  }
}

/// A visible keyboard-focus ring for controls that carry their own decoration.
///
/// `ThemeData.focusColor` only tints Material's own overlays, so a control
/// built from plain containers or icon buttons can receive focus with nothing
/// distinct on screen. The border space is reserved whether or not the
/// control is focused, so showing the ring never reflows the layout it
/// annotates.
class OrFocusRing extends StatefulWidget {
  const OrFocusRing({
    super.key,
    required this.child,
    this.radius = OrRadii.small,
  });

  final Widget child;
  final double radius;

  @override
  State<OrFocusRing> createState() => _OrFocusRingState();
}

class _OrFocusRingState extends State<OrFocusRing> {
  bool _focused = false;

  @override
  Widget build(BuildContext context) {
    return Focus(
      // This node only observes: the wrapped control keeps its own focus and
      // traversal behaviour, and the ring simply follows it.
      canRequestFocus: false,
      skipTraversal: true,
      onFocusChange: (focused) {
        if (focused != _focused) setState(() => _focused = focused);
      },
      // Motion here is functional feedback for an accessible indicator, and
      // it collapses to no motion when the platform asks for reduced motion.
      child: AnimatedContainer(
        duration: OrMotion.resolve(context, OrMotion.panel),
        decoration: BoxDecoration(
          borderRadius: BorderRadius.circular(widget.radius),
          border: Border.all(
            color: _focused ? OrColors.focus : Colors.transparent,
            width: 2,
          ),
        ),
        child: widget.child,
      ),
    );
  }
}
