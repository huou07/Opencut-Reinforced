import 'dart:math' as math;

import 'package:flutter/material.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:or_app/design/or_colors.dart';
import 'package:or_app/motion/motion_scene_editor.dart';

/// WCAG relative luminance, computed from the channel values Flutter stores.
double _luminance(Color color) {
  double channel(double value) => value <= 0.03928
      ? value / 12.92
      : math.pow((value + 0.055) / 1.055, 2.4).toDouble();
  return 0.2126 * channel(color.r) +
      0.7152 * channel(color.g) +
      0.0722 * channel(color.b);
}

/// The WCAG contrast ratio of two opaque colours.
double contrastOf(Color a, Color b) {
  final first = _luminance(a);
  final second = _luminance(b);
  final high = math.max(first, second);
  final low = math.min(first, second);
  return (high + 0.05) / (low + 0.05);
}

/// Every fill a row of text can sit on.
///
/// The design claim was written for `background`, `backgroundRaised` and
/// `surface`; `surfaceHover` and `surfaceSelected` are the same rows in a state
/// the app draws on purpose (the theme sets `hoverColor` to `surfaceHover`, and
/// twelve surfaces paint `surfaceSelected`), so a token that only passes on the
/// three resting fills is unreadable exactly while a pointer is over it.
const Map<String, Color> textFills = {
  'background': OrColors.background,
  'backgroundRaised': OrColors.backgroundRaised,
  'backgroundRecessed': OrColors.backgroundRecessed,
  'surface': OrColors.surface,
  'surfaceHover': OrColors.surfaceHover,
  'surfaceSelected': OrColors.surfaceSelected,
};

const Map<String, Color> textTokens = {
  'text': OrColors.text,
  'textSecondary': OrColors.textSecondary,
  'textMuted': OrColors.textMuted,
  'selection': OrColors.selection,
  'ai': OrColors.ai,
  'success': OrColors.success,
  'warning': OrColors.warning,
  'danger': OrColors.danger,
};

void main() {
  test('every text token clears 4.5:1 on every fill a row can have', () {
    final failures = <String>[];
    for (final token in textTokens.entries) {
      for (final fill in textFills.entries) {
        final ratio = contrastOf(token.value, fill.value);
        if (ratio < 4.5) {
          failures.add(
            '${token.key} on ${fill.key} is ${ratio.toStringAsFixed(2)}:1',
          );
        }
      }
    }
    expect(failures, isEmpty, reason: 'WCAG AA wants 4.5:1 for body text');
  });

  test('the ratio this lane computes is the one WCAG defines', () {
    // Two constants that make a wrong implementation obvious: white on black is
    // 21:1 and a colour against itself is 1:1. A lane that trusted its own
    // arithmetic would pass whatever it computed.
    expect(
      contrastOf(const Color(0xFFFFFFFF), const Color(0xFF000000)),
      closeTo(21.0, 0.01),
    );
    expect(contrastOf(OrColors.text, OrColors.text), closeTo(1.0, 0.001));
    // And the documented pair the palette was built around.
    expect(contrastOf(OrColors.text, OrColors.background), greaterThan(15.0));
  });

  test('the motion swatch list is not a text palette', () {
    // `motionSceneSwatches` holds colours a person paints a SCENE with, so the
    // 4.5:1 text rule does not apply to them and a lane that "fixed" them would
    // change artwork rather than contrast. What must hold is that the list is a
    // separate answer: it is allowed to carry a red the text tokens no longer do.
    final reds = motionSceneSwatches
        .where((colour) => contrastOf(colour, OrColors.background) < 6.0)
        .toList();
    expect(
      reds,
      isNotEmpty,
      reason: 'the swatch list is a palette, not a copy of the text tokens',
    );
    expect(
      motionSceneSwatches,
      isNot(contains(OrColors.danger)),
      reason: 'a swatch that equals a text token would tie artwork to type',
    );
  });
}
