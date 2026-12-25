import 'dart:ui' as ui;

import 'package:flutter/foundation.dart';
import 'package:flutter/widgets.dart';

import 'preview_still_image_stub.dart'
    if (dart.library.js_interop) 'preview_still_image_web.dart'
    as implementation;

/// One remote preview frame with the identity the host gave it.
///
/// The bytes are what the browser draws; the key is what lets the web layer
/// report a frame as displayed only after the image element has loaded and
/// reached a presentation frame, instead of counting a fetch as a shown frame.
class PreviewStillFrame {
  const PreviewStillFrame({required this.bytes, required this.key, this.image});

  final Uint8List bytes;
  final String key;

  /// Pre-decoded image from the play ring/cache. When present the Web layer
  /// paints it directly instead of constructing an object URL and waiting for
  /// an `<img>` load.
  final ui.Image? image;
}

/// Draws one remote preview still.
///
/// On native platforms this is a normal Flutter [Image.memory]. On the web it
/// is a native `<img>` DOM layer fed straight from the decoded response bytes,
/// so a 24 fps remote preview does not make CanvasKit repaint the editor for
/// every picture.
Widget buildPreviewStillImage({
  Key? key,
  required ValueListenable<PreviewStillFrame?> bytes,
  required Widget placeholder,
  required Widget Function(Uint8List bytes) imageBuilder,
  ValueChanged<String>? onFrameDisplayed,
}) => implementation.buildPreviewStillImage(
  key: key,
  bytes: bytes,
  placeholder: placeholder,
  imageBuilder: imageBuilder,
  onFrameDisplayed: onFrameDisplayed,
);
