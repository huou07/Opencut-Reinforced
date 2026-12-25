import 'package:flutter/foundation.dart';
import 'package:flutter/widgets.dart';

import 'preview_still_image.dart';

Widget buildPreviewStillImage({
  Key? key,
  required ValueListenable<PreviewStillFrame?> bytes,
  required Widget placeholder,
  required Widget Function(Uint8List bytes) imageBuilder,
  ValueChanged<String>? onFrameDisplayed,
}) => ValueListenableBuilder<PreviewStillFrame?>(
  key: key,
  valueListenable: bytes,
  builder: (context, still, _) =>
      still == null ? placeholder : imageBuilder(still.bytes),
);
