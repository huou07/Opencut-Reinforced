import 'package:flutter/foundation.dart' show kIsWeb;
import 'package:flutter/material.dart';

import '../design/or_colors.dart';
import '../design/or_typography.dart';
import '../design/or_spacing.dart';
import '../widgets/or_widgets.dart';

enum AppDestination { home, projects, files, library, settings, editorPreview }

extension AppDestinationPresentation on AppDestination {
  String get label => switch (this) {
    AppDestination.home => 'Home',
    AppDestination.projects => 'Projects',
    AppDestination.files => 'Host & device',
    AppDestination.library => 'Library',
    AppDestination.settings => 'Settings',
    AppDestination.editorPreview => 'Editor Shell Preview',
  };

  /// The compact bottom bar gives each destination an equal share; the label
  /// is already short enough for 64 px.
  String get shortLabel => switch (this) {
    AppDestination.files => 'Files',
    _ => label,
  };

  IconData get icon => switch (this) {
    AppDestination.home => Icons.home_outlined,
    AppDestination.projects => Icons.folder_outlined,
    AppDestination.files => Icons.folder_copy_outlined,
    AppDestination.library => Icons.dashboard_customize_outlined,
    AppDestination.settings => Icons.settings_outlined,
    AppDestination.editorPreview => Icons.view_quilt_outlined,
  };

  bool get isPrimary => this != AppDestination.editorPreview;

  static List<AppDestination> get primary => [
    AppDestination.home,
    AppDestination.projects,
    if (kIsWeb) AppDestination.files,
    AppDestination.library,
    AppDestination.settings,
  ];

  /// Rail entries that belong to the workspace, in the order they are shown.
  static List<AppDestination> get workspace => [
    AppDestination.home,
    AppDestination.projects,
    if (kIsWeb) AppDestination.files,
    AppDestination.library,
  ];
}

class DesktopNavigation extends StatelessWidget {
  const DesktopNavigation({
    super.key,
    required this.selected,
    required this.onSelected,
  });

  final AppDestination selected;
  final ValueChanged<AppDestination> onSelected;

  @override
  Widget build(BuildContext context) {
    final current = selected == AppDestination.editorPreview
        ? AppDestination.settings
        : selected;

    // The rail scrolls when the window is short. Its rows are fixed-height
    // controls, so a Column that also had to hold the divider and the developer
    // note overflowed the moment the workspace lost 8 px to them — measured on
    // 2026-12-07 at 1024 px wide: `A RenderFlex overflowed by 8.0 pixels on the
    // bottom.` at 420 px tall, 68 px at 360, 128 px at 300. A window that short
    // is ordinary on a laptop in landscape with a browser snapped above it, and
    // an overflow stripe is drawn over the LAST destination, which is Settings.
    //
    // The destinations scroll; the developer note stays pinned, because it is a
    // statement about the build rather than a row a person travels to.
    return SizedBox(
      width: OrSpacing.sidebarWidth,
      child: Material(
        color: OrColors.backgroundRaised,
        child: Column(
          crossAxisAlignment: CrossAxisAlignment.stretch,
          children: [
            Expanded(
              child: SingleChildScrollView(
                key: const ValueKey('desktop-navigation-scroll'),
                child: Column(
                  crossAxisAlignment: CrossAxisAlignment.stretch,
                  children: [
                    const Padding(
                      padding: EdgeInsets.fromLTRB(
                        OrSpacing.x3,
                        OrSpacing.x4,
                        OrSpacing.x3,
                        OrSpacing.x2,
                      ),
                      child: _NavigationHeading('WORKSPACE'),
                    ),
                    for (final destination
                        in AppDestinationPresentation.workspace)
                      _DesktopDestination(
                        destination: destination,
                        selected: current == destination,
                        onTap: () => onSelected(destination),
                      ),
                    const Padding(
                      padding: EdgeInsets.fromLTRB(
                        OrSpacing.x3,
                        OrSpacing.x6,
                        OrSpacing.x3,
                        OrSpacing.x2,
                      ),
                      child: _NavigationHeading('APPLICATION'),
                    ),
                    _DesktopDestination(
                      destination: AppDestination.settings,
                      selected: current == AppDestination.settings,
                      onTap: () => onSelected(AppDestination.settings),
                    ),
                  ],
                ),
              ),
            ),
            const Divider(height: 1),
            const Padding(
              padding: EdgeInsets.all(OrSpacing.x4),
              child: Row(
                children: [
                  Icon(
                    Icons.circle_outlined,
                    size: 7,
                    color: OrColors.textMuted,
                  ),
                  SizedBox(width: OrSpacing.x2),
                  Expanded(
                    child: Text(
                      'Developer Preview',
                      maxLines: 1,
                      overflow: TextOverflow.ellipsis,
                      style: TextStyle(
                        color: OrColors.textSecondary,
                        fontSize: OrType.metadataCompactSize,
                      ),
                    ),
                  ),
                ],
              ),
            ),
          ],
        ),
      ),
    );
  }
}

class _NavigationHeading extends StatelessWidget {
  const _NavigationHeading(this.label);

  final String label;

  @override
  Widget build(BuildContext context) {
    return Text(
      label,
      style: const TextStyle(
        color: OrColors.textMuted,
        fontSize: OrType.tinySize,
        fontWeight: FontWeight.w600,
        letterSpacing: 0.7,
      ),
    );
  }
}

class _DesktopDestination extends StatelessWidget {
  const _DesktopDestination({
    required this.destination,
    required this.selected,
    required this.onTap,
  });

  final AppDestination destination;
  final bool selected;
  final VoidCallback onTap;

  @override
  Widget build(BuildContext context) {
    return Padding(
      padding: const EdgeInsets.symmetric(
        horizontal: OrSpacing.x2,
        vertical: 2,
      ),
      child: Semantics(
        selected: selected,
        button: true,
        child: OrFocusRing(
          radius: 7,
          child: InkWell(
            key: ValueKey('nav-${destination.name}'),
            onTap: onTap,
            borderRadius: BorderRadius.circular(7),
            child: Container(
              constraints: const BoxConstraints(
                minHeight: OrControlSizes.button,
              ),
              padding: const EdgeInsets.symmetric(horizontal: OrSpacing.x3),
              decoration: BoxDecoration(
                color: selected ? OrColors.surfaceSelected : Colors.transparent,
                borderRadius: BorderRadius.circular(7),
              ),
              child: Row(
                children: [
                  Icon(
                    destination.icon,
                    size: 19,
                    color: selected ? OrColors.text : OrColors.textSecondary,
                  ),
                  const SizedBox(width: OrSpacing.x3),
                  Expanded(
                    child: Text(
                      destination.label,
                      maxLines: 1,
                      overflow: TextOverflow.ellipsis,
                      style: TextStyle(
                        color: selected
                            ? OrColors.text
                            : OrColors.textSecondary,
                        fontSize: OrType.metadataSize,
                        fontWeight: selected
                            ? FontWeight.w500
                            : FontWeight.w400,
                      ),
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

class CompactNavigation extends StatelessWidget {
  const CompactNavigation({
    super.key,
    required this.selected,
    required this.onSelected,
  });

  final AppDestination selected;
  final ValueChanged<AppDestination> onSelected;

  @override
  Widget build(BuildContext context) {
    final current = selected == AppDestination.editorPreview
        ? AppDestination.settings
        : selected;

    return Container(
      key: const ValueKey('compact-navigation'),
      decoration: const BoxDecoration(
        color: OrColors.backgroundRaised,
        border: Border(top: BorderSide(color: OrColors.border)),
      ),
      child: SafeArea(
        top: false,
        // The bar is 60 px FLOOR, not a fixed height. A label at the system's
        // largest text size is taller than the row the bar used to insist on, and
        // a fixed 60 drew `A RenderFlex overflowed by 11 pixels on the bottom` on
        // all four destinations once the scale passed 2.6 (measured 2026-12-08 on
        // a 320x440 window at 3.0). Growing the bar keeps every label readable and
        // keeps each destination at least 60 px tall, which is what the 44 px
        // touch floor wants anyway.
        child: ConstrainedBox(
          constraints: const BoxConstraints(minHeight: 60),
          child: Row(
            children: [
              for (final destination in AppDestinationPresentation.primary)
                Expanded(
                  child: _CompactDestination(
                    destination: destination,
                    selected: current == destination,
                    onTap: () => onSelected(destination),
                  ),
                ),
            ],
          ),
        ),
      ),
    );
  }
}

class _CompactDestination extends StatelessWidget {
  const _CompactDestination({
    required this.destination,
    required this.selected,
    required this.onTap,
  });

  final AppDestination destination;
  final bool selected;
  final VoidCallback onTap;

  @override
  Widget build(BuildContext context) {
    return Semantics(
      selected: selected,
      button: true,
      child: InkWell(
        key: ValueKey('nav-${destination.name}'),
        onTap: onTap,
        child: ConstrainedBox(
          constraints: const BoxConstraints(minHeight: 60),
          child: Padding(
            padding: const EdgeInsets.symmetric(vertical: OrSpacing.x1),
            child: Column(
              mainAxisSize: MainAxisSize.min,
              mainAxisAlignment: MainAxisAlignment.center,
              children: [
                Icon(
                  destination.icon,
                  size: 20,
                  color: selected ? OrColors.text : OrColors.textMuted,
                ),
                const SizedBox(height: 3),
                Padding(
                  padding: const EdgeInsets.symmetric(horizontal: 1),
                  child: Text(
                    destination.shortLabel,
                    maxLines: 1,
                    overflow: TextOverflow.ellipsis,
                    style: TextStyle(
                      color: selected ? OrColors.text : OrColors.textMuted,
                      fontSize: OrType.tinySize,
                    ),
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
