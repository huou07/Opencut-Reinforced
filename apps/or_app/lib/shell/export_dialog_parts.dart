import 'package:flutter/material.dart';

import '../design/or_colors.dart';
import '../design/or_spacing.dart';
import '../design/or_typography.dart';

/// Export heights offered in the dialog, as the short side in pixels.
///
/// A short side keeps the canvas shape: a 9:16 canvas exported at 1080p is
/// 1080 × 1920, not letterboxed 1920 × 1080. `null` keeps the project canvas
/// size exactly.
const exportResolutions = <(int?, String)>[
  (null, 'Match project'),
  (480, '480p'),
  (720, '720p'),
  (1080, '1080p'),
  (1440, '1440p'),
  (2160, '2160p (4K)'),
  (2880, '2880p (5K)'),
  (3240, '3240p (6K)'),
  (4320, '4320p (8K)'),
];

/// Export FPS presets. `(-1, -1)` is the Custom sentinel.
const exportFpsPresets = <(String, int?, int?)>[
  ('Match project', null, null),
  ('23.976 (24000/1001)', 24000, 1001),
  ('24', 24, 1),
  ('25', 25, 1),
  ('29.97 (30000/1001)', 30000, 1001),
  ('30', 30, 1),
  ('50', 50, 1),
  ('59.94 (60000/1001)', 60000, 1001),
  ('60', 60, 1),
  ('90', 90, 1),
  ('120', 120, 1),
  ('240', 240, 1),
  ('Custom', -1, -1),
];

/// ProRes profiles offered by the QuickTime export.
const exportProresProfiles = <(String, String)>[
  ('proxy', '422 Proxy'),
  ('lt', '422 LT'),
  ('422', '422'),
  ('hq', '422 HQ'),
  ('4444', '4444 (alpha)'),
];

class ExportDialogSection extends StatelessWidget {
  const ExportDialogSection(this.label, {super.key});

  final String label;

  @override
  Widget build(BuildContext context) {
    return Padding(
      padding: const EdgeInsets.only(top: OrSpacing.x2, bottom: OrSpacing.x1),
      child: Text(
        label.toUpperCase(),
        style: const TextStyle(
          color: OrColors.textMuted,
          fontSize: OrType.tinySize,
          fontWeight: FontWeight.w600,
          letterSpacing: 0.6,
        ),
      ),
    );
  }
}

class ExportChoiceTile extends StatelessWidget {
  const ExportChoiceTile({
    super.key,
    required this.title,
    required this.subtitle,
    required this.selected,
    required this.onTap,
  });

  final String title;
  final String subtitle;
  final bool selected;
  final VoidCallback onTap;

  @override
  Widget build(BuildContext context) {
    return Semantics(
      selected: selected,
      button: true,
      child: InkWell(
        onTap: onTap,
        borderRadius: BorderRadius.circular(OrRadii.small),
        child: Padding(
          padding: const EdgeInsets.symmetric(
            vertical: OrSpacing.x1,
            horizontal: OrSpacing.x1,
          ),
          child: Row(
            children: [
              SizedBox(
                width: 20,
                child: selected
                    ? const Icon(
                        Icons.check,
                        size: 16,
                        color: OrColors.selection,
                      )
                    : null,
              ),
              Expanded(
                child: Column(
                  crossAxisAlignment: CrossAxisAlignment.start,
                  children: [
                    Text(
                      title,
                      style: const TextStyle(fontSize: OrType.bodySize),
                    ),
                    Text(
                      subtitle,
                      style: const TextStyle(
                        color: OrColors.textMuted,
                        fontSize: OrType.tinySize,
                      ),
                    ),
                  ],
                ),
              ),
            ],
          ),
        ),
      ),
    );
  }
}
