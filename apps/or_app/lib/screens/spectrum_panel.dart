import 'dart:math' as math;

import 'package:flutter/material.dart';

import '../design/or_colors.dart';
import '../design/or_spacing.dart';
import '../design/or_typography.dart';

/// Where a moment of programme's energy sits, band by band.
///
/// The meters answer "how loud"; this answers "loud where", which is the question
/// behind every decision a meter cannot inform: a voice fighting a rumble, a hiss
/// under the dialogue, a bus that is bright because nothing tames it.
///
/// Three decisions shape it:
///
/// * **Bands, not bins.** The analyser's transform has 1024 bins and a panel a few
///   hundred pixels wide cannot draw them; the bands are log-spaced because that is
///   how hearing works and how a mixing decision gets made.
/// * **A floor, not a range.** Every bar scales against the same −120 dBFS floor
///   the meters use, so a quiet mix and a loud one are comparable by eye instead of
///   each being normalised to its own maximum — which would draw silence as a shape.
/// * **Nothing until a full window.** A spectrum of a half-filled analysis window is
///   a spectrum of a step, so an empty reading draws a statement rather than bars.
class SpectrumPanel extends StatelessWidget {
  const SpectrumPanel({
    super.key,
    required this.bandsDb,
    this.edgesHz = const [],
    this.compact = false,
  });

  /// One level in dB per band, lowest frequency first. Empty until measured.
  final List<double> bandsDb;

  /// Band edges in hertz, two per band (low then high).
  final List<double> edgesHz;

  final bool compact;

  /// How tall one band is drawn, from the same floor the meters use.
  ///
  /// A static rather than a private method so a lane can assert the mapping
  /// without pumping a widget: the arithmetic is the contract, and the paint is
  /// only its picture.
  static double fraction(double db) {
    const floor = -120.0;
    if (!db.isFinite) return 0;
    return ((db - floor) / -floor).clamp(0.0, 1.0);
  }

  /// The centre frequency of each band, for a label or a tooltip.
  static List<double> centresHz(List<double> edgesHz) => [
    for (var index = 0; index + 1 < edgesHz.length; index += 2)
      math.sqrt(edgesHz[index] * edgesHz[index + 1]),
  ];

  /// A frequency stated the way a person reads one.
  static String frequencyWords(double hz) =>
      hz >= 1000 ? '${(hz / 1000).toStringAsFixed(1)} kHz' : '${hz.round()} Hz';

  /// The band a person is most likely asking about: the loudest one.
  static int? loudestBand(List<double> bandsDb) {
    if (bandsDb.isEmpty) return null;
    var loudest = 0;
    for (var index = 1; index < bandsDb.length; index++) {
      if (bandsDb[index] > bandsDb[loudest]) loudest = index;
    }
    return loudest;
  }

  @override
  Widget build(BuildContext context) {
    if (bandsDb.isEmpty) {
      return Padding(
        key: const ValueKey('spectrum-empty'),
        padding: const EdgeInsets.only(bottom: OrSpacing.x1),
        child: Text(
          'Spectrum: waiting for a full window',
          style: TextStyle(
            color: OrColors.textMuted,
            fontSize: OrType.tinySize,
          ),
        ),
      );
    }
    final centres = centresHz(edgesHz);
    final loudest = loudestBand(bandsDb);
    return Padding(
      key: const ValueKey('spectrum'),
      padding: const EdgeInsets.only(bottom: OrSpacing.x1),
      child: Column(
        crossAxisAlignment: CrossAxisAlignment.stretch,
        children: [
          if (!compact && loudest != null && loudest < centres.length)
            Text(
              'Spectrum: loudest band ${frequencyWords(centres[loudest])} '
              'at ${bandsDb[loudest].toStringAsFixed(1)} dB',
              key: const ValueKey('spectrum-peak'),
              style: TextStyle(
                color: OrColors.textMuted,
                fontSize: OrType.tinySize,
              ),
            ),
          SizedBox(
            height: compact ? 28 : 48,
            child: CustomPaint(
              painter: _SpectrumPainter(bandsDb: bandsDb),
              size: Size.infinite,
            ),
          ),
          if (!compact && centres.isNotEmpty)
            Padding(
              padding: const EdgeInsets.only(top: 2),
              // A Wrap rather than a Row with spaceBetween: the two ends are
              // facts, so neither may be elided, and at 200 % text a narrow
              // panel cannot hold both on one line — it measured 49 pixels past
              // its own edge at 240 px before this.
              child: Wrap(
                alignment: WrapAlignment.spaceBetween,
                spacing: OrSpacing.x1,
                runSpacing: 0,
                children: [
                  Text(
                    frequencyWords(centres.first),
                    key: const ValueKey('spectrum-low'),
                    style: TextStyle(
                      color: OrColors.textMuted,
                      fontSize: OrType.tinySize,
                    ),
                  ),
                  Text(
                    frequencyWords(centres.last),
                    key: const ValueKey('spectrum-high'),
                    style: TextStyle(
                      color: OrColors.textMuted,
                      fontSize: OrType.tinySize,
                    ),
                  ),
                ],
              ),
            ),
        ],
      ),
    );
  }
}

/// Draws one bar per band, scaled against the shared floor.
class _SpectrumPainter extends CustomPainter {
  const _SpectrumPainter({required this.bandsDb});

  final List<double> bandsDb;

  @override
  void paint(Canvas canvas, Size size) {
    if (bandsDb.isEmpty || size.width <= 0 || size.height <= 0) return;
    final slot = size.width / bandsDb.length;
    final gap = slot > 4 ? 1.5 : 0.0;
    final paint = Paint()..color = OrColors.selection;
    for (var index = 0; index < bandsDb.length; index++) {
      final height = size.height * SpectrumPanel.fraction(bandsDb[index]);
      if (height <= 0) continue;
      final left = index * slot;
      canvas.drawRect(
        Rect.fromLTWH(
          left,
          size.height - height,
          math.max(slot - gap, 0.5),
          height,
        ),
        paint,
      );
    }
  }

  @override
  bool shouldRepaint(_SpectrumPainter oldDelegate) =>
      !identical(oldDelegate.bandsDb, bandsDb);
}
