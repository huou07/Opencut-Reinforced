import 'package:flutter/material.dart';

import '../design/or_colors.dart';
import '../design/or_spacing.dart';
import '../design/or_typography.dart';
import '../project/project_gateway.dart';

/// The three scopes, drawn from the frame the viewer is showing.
///
/// A histogram answers "how are the levels distributed"; a waveform answers
/// "where on the picture does each level sit"; a vectorscope answers "which hues
/// are present and how saturated". They are three different questions, so the
/// panel shows all three and does not pretend one of them is a summary of the
/// others.
///
/// Everything here is drawn from counts the renderer measured on the finished
/// frame — the same pixels the viewer displays and an export would encode — so a
/// scope cannot disagree with the picture beside it.
class ScopesPanel extends StatelessWidget {
  const ScopesPanel({super.key, required this.scopes, this.compact = false});

  final ProjectPreviewScopes? scopes;

  /// A narrow layout: the three scopes stack instead of sitting side by side.
  final bool compact;

  @override
  Widget build(BuildContext context) {
    final scopes = this.scopes;
    return Column(
      crossAxisAlignment: CrossAxisAlignment.stretch,
      mainAxisSize: MainAxisSize.min,
      children: [
        Row(
          children: [
            Text(
              'SCOPES',
              style: TextStyle(
                color: OrColors.textMuted,
                fontSize: OrType.tinySize,
                fontWeight: FontWeight.w600,
              ),
            ),
            const Spacer(),
            if (scopes != null && !scopes.isEmpty)
              Text(
                scopes.peakLevel.toString().padLeft(3),
                key: const ValueKey('scopes-peak'),
                style: TextStyle(
                  color: OrColors.textSecondary,
                  fontSize: OrType.tinySize,
                  fontFeatures: const [FontFeature.tabularFigures()],
                ),
              ),
          ],
        ),
        const SizedBox(height: OrSpacing.x1),
        if (scopes == null || scopes.isEmpty)
          Text(
            'No frame yet',
            key: const ValueKey('scopes-empty'),
            style: TextStyle(
              color: OrColors.textMuted,
              fontSize: OrType.tinySize,
            ),
          )
        else ...[
          _labelled('HISTOGRAM', _histogram(scopes)),
          const SizedBox(height: OrSpacing.x2),
          _labelled('WAVEFORM', _waveform(scopes)),
          const SizedBox(height: OrSpacing.x2),
          _labelled('VECTORSCOPE', _vectorscope(scopes)),
          const SizedBox(height: OrSpacing.x1),
          _clipping(scopes),
        ],
      ],
    );
  }

  Widget _labelled(String label, Widget child) {
    return Column(
      crossAxisAlignment: CrossAxisAlignment.start,
      children: [
        Text(
          label,
          style: TextStyle(
            color: OrColors.textMuted,
            fontSize: OrType.tinySize,
          ),
        ),
        const SizedBox(height: OrSpacing.x1),
        child,
      ],
    );
  }

  Widget _histogram(ProjectPreviewScopes scopes) {
    return SizedBox(
      height: 64,
      child: CustomPaint(
        key: const ValueKey('scopes-histogram'),
        size: const Size(double.infinity, 64),
        painter: _HistogramPainter(scopes),
      ),
    );
  }

  Widget _waveform(ProjectPreviewScopes scopes) {
    return SizedBox(
      height: 96,
      child: CustomPaint(
        key: const ValueKey('scopes-waveform'),
        size: const Size(double.infinity, 96),
        painter: _WaveformPainter(scopes),
      ),
    );
  }

  Widget _vectorscope(ProjectPreviewScopes scopes) {
    // A square, but never taller than the panel can hold and never a fraction of
    // the width: an `AspectRatio` alone asks for an unbounded height inside a
    // scrolling column and overflows it. The cap is what keeps the scope a scope
    // rather than a wall.
    return LayoutBuilder(
      builder: (context, constraints) {
        final side = constraints.maxWidth.clamp(0.0, 220.0);
        return SizedBox(
          width: side,
          height: side,
          child: CustomPaint(
            key: const ValueKey('scopes-vectorscope'),
            painter: _VectorscopePainter(scopes),
          ),
        );
      },
    );
  }

  /// Clipping is reported as a count of visible pixels, because a flag would be
  /// wrong: one specular highlight at 255 is not a clipped picture and ten
  /// thousand pixels are. The words say which end and how many.
  Widget _clipping(ProjectPreviewScopes scopes) {
    final low = scopes.clippedLow;
    final high = scopes.clippedHigh;
    final total = scopes.pixels;
    String percent(int count) =>
        total == 0 ? '0%' : '${(count * 100 / total).toStringAsFixed(1)}%';
    return Text(
      'Clipped at 0: ${percent(low)}   Clipped at 255: ${percent(high)}',
      key: const ValueKey('scopes-clipping'),
      style: TextStyle(
        color: high > total ~/ 50 || low > total ~/ 50
            ? OrColors.warning
            : OrColors.textMuted,
        fontSize: OrType.tinySize,
        fontFeatures: const [FontFeature.tabularFigures()],
      ),
    );
  }
}

/// The histogram: three channel curves over 256 levels.
///
/// The luma distribution is drawn behind the three channels because luma is what
/// the eye reads first; the per-channel curves are what say which channel is
/// clipping.
class _HistogramPainter extends CustomPainter {
  const _HistogramPainter(this.scopes);

  final ProjectPreviewScopes scopes;

  @override
  void paint(Canvas canvas, Size size) {
    if (size.width <= 0 || size.height <= 0) return;
    canvas.drawRect(
      Offset.zero & size,
      Paint()..color = OrColors.backgroundRecessed,
    );
    canvas.drawRect(
      Offset.zero & size,
      Paint()
        ..style = PaintingStyle.stroke
        ..strokeWidth = 1
        ..color = OrColors.border,
    );
    final peak = <int>[
      ...scopes.luma,
      ...scopes.red,
      ...scopes.green,
      ...scopes.blue,
    ].fold<int>(1, (best, count) => count > best ? count : best);
    final scale = peak.toDouble();
    void curve(List<int> counts, Color colour, double width) {
      final path = Path();
      for (var level = 0; level < counts.length; level++) {
        final x = level / (counts.length - 1) * size.width;
        final y = size.height - counts[level] / scale * size.height;
        if (level == 0) {
          path.moveTo(x, y);
        } else {
          path.lineTo(x, y);
        }
      }
      canvas.drawPath(
        path,
        Paint()
          ..style = PaintingStyle.stroke
          ..strokeWidth = width
          ..color = colour,
      );
    }

    // The luma curve is the filled shape; the channels are thin lines over it.
    curve(scopes.luma, OrColors.textSecondary.withValues(alpha: 0.35), 2);
    curve(scopes.red, const Color(0xFFE05555), 1);
    curve(scopes.green, const Color(0xFF4FC96B), 1);
    curve(scopes.blue, const Color(0xFF4F8BE0), 1);
  }

  @override
  bool shouldRepaint(_HistogramPainter oldDelegate) =>
      oldDelegate.scopes != scopes;
}

/// The waveform: one bar per frame column, bright where pixels of that luma sit.
///
/// This is what a histogram cannot say. A bright object on the left and a bright
/// object on the right produce the same histogram and different waveforms, and
/// the waveform is what tells a colourist which one is clipping.
class _WaveformPainter extends CustomPainter {
  const _WaveformPainter(this.scopes);

  final ProjectPreviewScopes scopes;

  @override
  void paint(Canvas canvas, Size size) {
    if (size.width <= 0 || size.height <= 0) return;
    canvas.drawRect(
      Offset.zero & size,
      Paint()..color = OrColors.backgroundRecessed,
    );
    final columns = scopes.waveformColumns;
    final bands = scopes.waveformBands;
    if (columns == 0 || bands == 0) return;
    final peak = scopes.waveform.fold<int>(1, (best, count) {
      return count > best ? count : best;
    }).toDouble();
    final cellWidth = size.width / columns;
    final cellHeight = size.height / bands;
    for (var column = 0; column < columns; column++) {
      for (var band = 0; band < bands; band++) {
        final count = scopes.bandAt(column, band);
        if (count == 0) continue;
        // A square root rather than a linear ramp: a waveform is read for where
        // its energy sits, and a linear ramp lets one solid area swamp the dim
        // detail a person is looking for.
        final intensity = (count / peak).clamp(0.0, 1.0);
        final alpha = (intensity <= 0 ? 0.0 : (0.18 + 0.82 * intensity))
            .clamp(0.0, 1.0);
        canvas.drawRect(
          Rect.fromLTWH(
            column * cellWidth,
            size.height - (band + 1) * cellHeight,
            cellWidth,
            cellHeight,
          ),
          Paint()..color = OrColors.selection.withValues(alpha: alpha),
        );
      }
    }
    canvas.drawRect(
      Offset.zero & size,
      Paint()
        ..style = PaintingStyle.stroke
        ..strokeWidth = 1
        ..color = OrColors.border,
    );
  }

  @override
  bool shouldRepaint(_WaveformPainter oldDelegate) =>
      oldDelegate.scopes != scopes;
}

/// The vectorscope: a plan of the CbCr square, with the neutral point marked.
///
/// The centre is neutral and distance from it is saturation, so the shape a
/// person reads is "which hues are in this picture and how far out they reach".
/// The cross is the two axes, which is the only reference the grid needs.
class _VectorscopePainter extends CustomPainter {
  const _VectorscopePainter(this.scopes);

  final ProjectPreviewScopes scopes;

  @override
  void paint(Canvas canvas, Size size) {
    final side = size.shortestSide;
    if (side <= 0) return;
    final origin = Offset(
      (size.width - side) / 2,
      (size.height - side) / 2,
    );
    final box = Rect.fromLTWH(origin.dx, origin.dy, side, side);
    canvas.drawRect(box, Paint()..color = OrColors.backgroundRecessed);
    final axis = Paint()
      ..style = PaintingStyle.stroke
      ..strokeWidth = 1
      ..color = OrColors.border;
    canvas.drawLine(
      Offset(box.left, box.center.dy),
      Offset(box.right, box.center.dy),
      axis,
    );
    canvas.drawLine(
      Offset(box.center.dx, box.top),
      Offset(box.center.dx, box.bottom),
      axis,
    );
    canvas.drawRect(box, axis);
    final grid = scopes.vectorscopeSize;
    if (grid == 0) return;
    final peak = scopes.vectorscope.fold<int>(1, (best, count) {
      return count > best ? count : best;
    }).toDouble();
    final cell = side / grid;
    for (var row = 0; row < grid; row++) {
      for (var column = 0; column < grid; column++) {
        final count = scopes.cellAt(column, row);
        if (count == 0) continue;
        final intensity = (count / peak).clamp(0.0, 1.0);
        canvas.drawRect(
          Rect.fromLTWH(
            box.left + column * cell,
            box.bottom - (row + 1) * cell,
            cell,
            cell,
          ),
          Paint()
            ..color = OrColors.selection.withValues(
              alpha: (0.2 + 0.8 * intensity).clamp(0.0, 1.0),
            ),
        );
      }
    }
    canvas.drawCircle(
      box.center,
      2,
      Paint()..color = OrColors.text.withValues(alpha: 0.7),
    );
  }

  @override
  bool shouldRepaint(_VectorscopePainter oldDelegate) =>
      oldDelegate.scopes != scopes;
}
