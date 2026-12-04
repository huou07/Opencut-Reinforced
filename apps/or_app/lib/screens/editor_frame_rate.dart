import '../project/project_gateway.dart';

/// One choice in the sequence frame-rate menu.
class EditorFrameRateChoice {
  const EditorFrameRateChoice({required this.rate, required this.label});
  const EditorFrameRateChoice.unset()
    : rate = null,
      label = 'Remove frame rate';

  final ProjectRationalRate? rate;
  final String label;
}

/// Frame rates the sequence can carry. One list, because the viewer transport
/// and the inspector both offer the same choice and a second copy would drift.
const editorSequenceRateChoices = [
  EditorFrameRateChoice(
    rate: ProjectRationalRate(24000, 1001),
    label: '23.976 (24000/1001) fps',
  ),
  EditorFrameRateChoice(rate: ProjectRationalRate(24, 1), label: '24 fps'),
  EditorFrameRateChoice(rate: ProjectRationalRate(25, 1), label: '25 fps'),
  EditorFrameRateChoice(rate: ProjectRationalRate(30, 1), label: '30 fps'),
  EditorFrameRateChoice(rate: ProjectRationalRate(50, 1), label: '50 fps'),
  EditorFrameRateChoice(rate: ProjectRationalRate(60, 1), label: '60 fps'),
  EditorFrameRateChoice.unset(),
];

/// Human frame-rate label: `30 fps`, `23.976 fps`, never `30/1 fps`.
String frameRateLabel(ProjectRationalRate rate) {
  final value = rate.numerator / rate.denominator;
  final text = value == value.roundToDouble()
      ? value.toStringAsFixed(0)
      : value.toStringAsFixed(3);
  return '$text fps';
}

/// One choice in the sequence shutter menu.
///
/// The width is in ten-thousandths of one frame interval, which is the unit the
/// engine stores; the label names the angle a camera person says instead, because
/// "5000 basis points" means nothing to the person choosing.
class EditorShutterChoice {
  const EditorShutterChoice({required this.basisPoints, required this.label});

  final int basisPoints;
  final String label;
}

/// Shutters the sequence can carry.
///
/// The angle and the basis points are the same fact written twice here, and that
/// is deliberate: the engine validates the number, and the menu has to show a
/// person the angle. What is NOT duplicated is the sample count — the engine
/// decides how many instants a frame is integrated from, and a second copy of
/// that arithmetic in the app would be a second answer to one question.
const editorSequenceShutterChoices = [
  EditorShutterChoice(basisPoints: 0, label: 'Shutter closed'),
  EditorShutterChoice(basisPoints: 2500, label: '90° shutter'),
  EditorShutterChoice(basisPoints: 5000, label: '180° shutter'),
  EditorShutterChoice(basisPoints: 10000, label: '360° shutter'),
];

/// Human shutter label, mirroring the engine's own wording for the two ends.
String shutterLabel(int basisPoints) {
  if (basisPoints <= 0) return 'Closed';
  // Degrees of a 360-degree circle, rounded up like the engine does: a width that
  // is not a whole number of degrees still names the angle it is closest to from
  // above rather than claiming a narrower shutter than was chosen.
  final degrees = (basisPoints * 360 + 9999) ~/ 10000;
  return '$degrees°';
}
