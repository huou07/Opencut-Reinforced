import 'package:flutter/foundation.dart';
import 'package:flutter/widgets.dart';

Widget buildPreviewStillImage({
  Key? key,
  required ValueListenable<Uint8List?> bytes,
  required Widget placeholder,
  required Widget Function(Uint8List bytes) imageBuilder,
}) => ValueListenableBuilder<Uint8List?>(
  key: key,
  valueListenable: bytes,
  builder: (context, still, _) =>
      still == null ? placeholder : imageBuilder(still),
);
