import 'package:flutter/rendering.dart';
import 'package:flutter/widgets.dart';

/// Whether [event] lands on a Flutter text-editing or selectable-text render
/// object.
///
/// Pan handlers call this before capturing a pointer so a drag or tap meant
/// for an input keeps its selection, caret and IME focus.
bool pointerHitsEditable(PointerEvent event) {
  final result = HitTestResult();
  WidgetsBinding.instance.hitTestInView(result, event.position, event.viewId);
  for (final entry in result.path) {
    final target = entry.target;
    if (target is RenderEditable || target is RenderParagraph) {
      return true;
    }
  }
  return false;
}
