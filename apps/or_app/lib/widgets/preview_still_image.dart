import 'package:flutter/foundation.dart';
import 'package:flutter/widgets.dart';

import 'preview_still_image_stub.dart'
    if (dart.library.js_interop) 'preview_still_image_web.dart'
    as implementation;

/// Draws one remote preview still.
///
/// On native platforms this is a normal Flutter [Image.memory]. On the web it
/// is a native `<img>` DOM layer fed straight from the decoded response bytes,
/// so a 24 fps remote preview does not make CanvasKit repaint the editor for
/// every picture.
Widget buildPreviewStillImage({
  Key? key,
  required ValueListenable<Uint8List?> bytes,
  required Widget placeholder,
  required Widget Function(Uint8List bytes) imageBuilder,
}) => implementation.buildPreviewStillImage(
  key: key,
  bytes: bytes,
  placeholder: placeholder,
  imageBuilder: imageBuilder,
);
