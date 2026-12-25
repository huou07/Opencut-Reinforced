import 'package:flutter/material.dart';

abstract final class OrColors {
  static const background = Color(0xFF090909);
  static const backgroundRaised = Color(0xFF0F0F10);

  /// Recessed one step below backgroundRaised, for backing content that owns
  /// the whole region (the viewer behind the frame).
  static const backgroundRecessed = Color(0xFF0C0C0D);
  static const surface = Color(0xFF151516);
  static const surfaceHover = Color(0xFF1C1C1E);

  /// Selected row or region fill, distinct from hover so the two states do not
  /// collapse into one look.
  static const surfaceSelected = Color(0xFF202022);
  static const border = Color(0xFF2A2A2D);
  static const borderStrong = Color(0xFF3A3A3E);
  static const text = Color(0xFFF5F5F5);
  static const textSecondary = Color(0xFFA6A6AB);
  // 4.5:1 or better on every fill a row can have — background,
  // backgroundRaised, backgroundRecessed, surface AND the two state fills
  // `surfaceHover` and `surfaceSelected`. The old value (0xFF828288) cleared the
  // three resting fills and failed on the state ones: 4.45:1 on hover and 4.26:1
  // on selected, which is exactly when a pointer is over the row and the person
  // is reading it. Measured 2026-12-08 by `test/color_contrast_test.dart`.
  static const textMuted = Color(0xFF8A8A90);
  static const primary = Color(0xFFF5F5F5);
  static const primaryText = Color(0xFF090909);
  static const selection = Color(0xFF3FC7FF);
  // Always-visible keyboard focus. Opaque so it never composites down to an
  // unreadable tint over the dark surfaces.
  static const focus = Color(0xFF3FC7FF);
  static const ai = Color(0xFF9B7CFF);
  static const success = Color(0xFF47B881);

  /// Bright, high-contrast progress green on the dark top bar.
  static const exportProgress = Color(0xFF4ADE80);
  static const warning = Color(0xFFD8A542);
  // 4.5:1 on the state fills as well: 0xFFE05A5A read 4.48:1 on
  // `surfaceSelected`, an error sentence drawn on the row it is about.
  static const danger = Color(0xFFE66060);
}
