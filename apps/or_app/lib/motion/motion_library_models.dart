import 'package:flutter/foundation.dart';

/// The data a motion asset card carries while it is dragged onto the timeline or
/// into the composition preview.
@immutable
class MotionAssetDragData {
  const MotionAssetDragData({
    required this.assetId,
    required this.name,
    required this.valuesJson,
    this.previewPath = '',
    this.dropSeconds,
  });

  final String assetId;
  final String name;
  final String valuesJson;
  final String previewPath;

  /// Where on the timeline the card was released, in seconds from the start.
  ///
  /// Null when the drop did not land on a lane — a card dropped on the toolbar is
  /// still an insert, and the timeline appends it rather than pretending it knows
  /// where. Filled by the timeline panel from the pixel the gesture ended on, and
  /// carried on this value object so the handler that renders the clip and the
  /// handler that inserts it agree about the moment.
  final double? dropSeconds;

  /// The same payload with a landing position.
  MotionAssetDragData atSeconds(double seconds) => MotionAssetDragData(
    assetId: assetId,
    name: name,
    valuesJson: valuesJson,
    previewPath: previewPath,
    dropSeconds: seconds,
  );
}
