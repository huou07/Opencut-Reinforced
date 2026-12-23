import 'dart:math' as math;

import 'package:flutter/material.dart';

import '../project/project_gateway.dart';
import 'viewer_transform_overlay.dart';

/// Direct manipulation of the selected caption or title inside the viewer.
///
/// A text clip draws through the same layer transform a video or image clip
/// uses: the rasterizer places the text block on the canvas and the layer
/// transform scales, rotates and translates it around the stored anchor. The
/// box follows that text block and writes the clip's visual settings, so moving,
/// scaling and rotating a caption stays consistent with the exported picture.
/// One gesture commits one settings value, never one command per pointer sample.
class ViewerCaptionOverlay extends StatelessWidget {
  const ViewerCaptionOverlay({
    super.key,
    required this.canvasSize,
    required this.clip,
    required this.settings,
    required this.onCommit,
    this.onEditText,
    this.enabled = true,
  });

  /// Sequence resolution, so stored milli-points map to the drawn frame.
  final Size canvasSize;
  final ProjectTimelineClip clip;
  final ProjectTimelineVisualSettings settings;
  final ValueChanged<ProjectTimelineVisualSettings> onCommit;

  /// Called on a double click over the text block.
  final VoidCallback? onEditText;
  final bool enabled;

  @override
  Widget build(BuildContext context) {
    return ViewerTransformOverlay(
      canvasSize: canvasSize,
      settings: settings,
      baseRectCanvas: textClipBoxInCanvas(canvasSize, clip),
      cornerHandleKeys: const [
        'viewer-caption-handle-tl',
        'viewer-caption-handle-tr',
        'viewer-caption-resize',
        'viewer-caption-handle-bl',
      ],
      rotateHandleKey: 'viewer-caption-handle-rotate',
      interiorKey: 'viewer-caption-move',
      onCommit: onCommit,
      onDoubleTap: onEditText,
      enabled: enabled,
    );
  }
}

/// The text block's rectangle on the canvas.
///
/// Mirrors the rasterizer's own placement: 5 % margins, the configured vertical
/// anchor, and offsets in basis points of the canvas. Deliberately not clamped to
/// the canvas, so an object moved partly out of frame shows where it really is.
Rect textClipBoxInCanvas(Size canvasSize, ProjectTimelineClip clip) {
  final canvasWidth = math.max(canvasSize.width, 1);
  final canvasHeight = math.max(canvasSize.height, 1);
  final formatting =
      clip.formatting ??
      (clip.contentKind == ProjectTimelineClipContentKind.caption
          ? ProjectTextFormatting.captionDefaults
          : ProjectTextFormatting.defaults);
  final fontPx = formatting.sizeMilliPoints / 1000 * (4 / 3);
  final painter = TextPainter(
    text: TextSpan(
      text: clip.text ?? '',
      style: TextStyle(
        color: Colors.white,
        fontSize: fontPx,
        fontFamily: _family(formatting.font),
        fontWeight: _weight(formatting.weight),
      ),
    ),
    textAlign: _align(formatting.alignment),
    textDirection: TextDirection.ltr,
    maxLines: null,
  )..layout(maxWidth: math.max(canvasWidth * 0.9, 1));
  final textSize = painter.size;
  final textWidth = math.max(textSize.width, fontPx);
  final textHeight = math.max(textSize.height, fontPx * 1.2);
  final marginY = canvasHeight * 0.05;
  final top = switch (formatting.anchor) {
    ProjectTextVerticalAnchor.top => marginY,
    ProjectTextVerticalAnchor.center => (canvasHeight - textHeight) / 2,
    ProjectTextVerticalAnchor.bottom => canvasHeight - marginY - textHeight,
  };
  final left = (canvasWidth - textWidth) / 2;
  final shiftX = canvasWidth * formatting.offsetXBasisPoints / 10000;
  final shiftY = canvasHeight * formatting.offsetYBasisPoints / 10000;
  return Rect.fromLTWH(left + shiftX, top + shiftY, textWidth, textHeight);
}

String _family(ProjectFontIdentity font) => switch (font) {
  ProjectFontIdentity.bundledInter => 'Inter',
  ProjectFontIdentity.beVietnamPro => 'Be Vietnam Pro',
};

FontWeight _weight(ProjectTextWeight weight) => switch (weight) {
  ProjectTextWeight.regular => FontWeight.w400,
  ProjectTextWeight.medium => FontWeight.w500,
  ProjectTextWeight.semibold => FontWeight.w600,
  ProjectTextWeight.bold => FontWeight.w700,
};

TextAlign _align(ProjectTextAlignment alignment) => switch (alignment) {
  ProjectTextAlignment.start => TextAlign.left,
  ProjectTextAlignment.center => TextAlign.center,
  ProjectTextAlignment.end => TextAlign.right,
};

/// Kept as a helper for callers that only have the canvas-space box and a
/// displayed frame size.
Rect textClipBoxInDisplay(
  Size canvasSize,
  Size display,
  ProjectTimelineClip clip,
) {
  final box = textClipBoxInCanvas(canvasSize, clip);
  final scaleX = display.width / math.max(canvasSize.width, 1);
  final scaleY = display.height / math.max(canvasSize.height, 1);
  return Rect.fromLTRB(
    box.left * scaleX,
    box.top * scaleY,
    box.right * scaleX,
    box.bottom * scaleY,
  );
}
