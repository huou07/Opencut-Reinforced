import 'package:flutter/material.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:or_app/project/project_gateway.dart';
import 'package:or_app/screens/scopes_panel.dart';

/// The scopes are drawn from counts the renderer measured on the frame the
/// viewer is showing, so these tests hold the panel to the shape of that data:
/// what it draws when there is a frame, and what it says when there is not.
ProjectPreviewScopes _scopes({
  List<int>? luma,
  int pixels = 100,
  int peakLevel = 128,
  int clippedLow = 0,
  int clippedHigh = 0,
}) {
  final levels = List<int>.filled(256, 0);
  if (luma != null) {
    for (var index = 0; index < luma.length && index < 256; index++) {
      levels[index] = luma[index];
    }
  } else {
    levels[128] = 100;
  }
  return ProjectPreviewScopes(
    luma: levels,
    red: levels,
    green: levels,
    blue: levels,
    waveform: List<int>.filled(256 * 128, 0)..[128 * 128 + 64] = 100,
    waveformColumns: 256,
    waveformBands: 128,
    vectorscope: List<int>.filled(64 * 64, 0)..[32 * 64 + 32] = 100,
    vectorscopeSize: 64,
    pixels: pixels,
    peakLevel: peakLevel,
    peakCount: 100,
    clippedLow: clippedLow,
    clippedHigh: clippedHigh,
  );
}

void main() {
  testWidgets('no frame yet says so instead of drawing a flat line', (
    tester,
  ) async {
    await tester.pumpWidget(
      const MaterialApp(home: Scaffold(body: ScopesPanel(scopes: null))),
    );
    expect(find.byKey(const ValueKey('scopes-empty')), findsOneWidget);
    expect(find.byKey(const ValueKey('scopes-histogram')), findsNothing);
  });

  testWidgets('a frame with no visible pixels says so too', (tester) async {
    await tester.pumpWidget(
      MaterialApp(
        home: Scaffold(body: ScopesPanel(scopes: _scopes(pixels: 0))),
      ),
    );
    expect(find.byKey(const ValueKey('scopes-empty')), findsOneWidget);
    // An all-zero reading drawn as three flat lines would look like a
    // measurement of a black frame, which is a different fact.
    expect(find.byKey(const ValueKey('scopes-histogram')), findsNothing);
  });

  testWidgets('a measured frame draws all three scopes', (tester) async {
    await tester.pumpWidget(
      MaterialApp(
        home: Scaffold(body: ScopesPanel(scopes: _scopes())),
      ),
    );
    expect(find.byKey(const ValueKey('scopes-histogram')), findsOneWidget);
    expect(find.byKey(const ValueKey('scopes-waveform')), findsOneWidget);
    expect(find.byKey(const ValueKey('scopes-vectorscope')), findsOneWidget);
    expect(find.byKey(const ValueKey('scopes-peak')), findsOneWidget);
    expect(find.text('128'), findsOneWidget);
  });

  testWidgets('clipping is a percentage rather than a warning light', (
    tester,
  ) async {
    await tester.pumpWidget(
      MaterialApp(
        home: Scaffold(
          body: ScopesPanel(
            scopes: _scopes(pixels: 100, clippedLow: 0, clippedHigh: 10),
          ),
        ),
      ),
    );
    final text = tester.widget<Text>(
      find.byKey(const ValueKey('scopes-clipping')),
    );
    expect(text.data, contains('10.0%'));
  });

  testWidgets('a small clip does not turn the warning colour on', (
    tester,
  ) async {
    // One pixel in a hundred at 255 is a highlight, not a clipped picture; the
    // panel must not cry wolf for it.
    final calm = _scopes(pixels: 10000, clippedHigh: 1);
    await tester.pumpWidget(
      MaterialApp(
        home: Scaffold(body: ScopesPanel(scopes: calm)),
      ),
    );
    final text = tester.widget<Text>(
      find.byKey(const ValueKey('scopes-clipping')),
    );
    expect(text.style!.color, isNot(const Color(0xFFD8A542)));
  });
}
