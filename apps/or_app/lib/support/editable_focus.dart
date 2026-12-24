import 'package:flutter/material.dart';

/// True when a text field or selectable text currently owns keyboard focus.
///
/// Local shortcut scopes call this before handling keys so typing and IME
/// composition always stay with the focused field.
bool orEditableHasFocus() {
  final node = FocusManager.instance.primaryFocus;
  if (node == null || !node.hasFocus) return false;
  final context = node.context;
  if (context == null) return false;
  final widget = context.widget;
  return widget is EditableText ||
      widget is SelectableText ||
      context.findAncestorWidgetOfExactType<EditableText>() != null ||
      context.findAncestorWidgetOfExactType<SelectableText>() != null;
}
