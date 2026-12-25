import 'dart:io';

import 'package:flutter_test/flutter_test.dart';
import 'package:or_app/support/web_keyboard_inset.dart';

void main() {
  test('the web shell uses resizes-content and a visualViewport fallback', () {
    final html = File('web/index.html').readAsStringSync();
    expect(
      html,
      contains(
        'width=device-width, initial-scale=1.0, maximum-scale=1.0, '
        'user-scalable=no, interactive-widget=resizes-content',
      ),
    );
    expect(html, contains('margin: 0;'));
    expect(html, contains('padding: 0;'));
    expect(html, contains('width: 100%;'));
    expect(html, contains('height: 100%;'));
    expect(html, contains('overflow: hidden;'));
    expect(html, contains('overscroll-behavior: none;'));
    expect(html, isNot(contains('100vh')));
    expect(html, isNot(contains('style.height')));
    expect(html, isNot(contains('--vv-height')));
    expect(html, isNot(contains('--keyboard-offset')));
    expect(html, isNot(contains('translateY(')));
    for (final signal in [
      "vv.addEventListener('resize'",
      "vv.addEventListener('scroll'",
      "window.addEventListener('resize'",
      "window.addEventListener('focusout'",
      "new MutationObserver(ensureInteractiveWidget)",
      'window.innerHeight - vv.height - vv.offsetTop',
      'vv.scale > 1.05',
      'delta > 80',
      'publishInset',
      "CustomEvent('or-keyboard-inset'",
      'window.scrollTo(0, 0)',
      'closeTimer = setTimeout',
      '}, 120);',
      'notifyViewportOnce',
      "window.addEventListener('pointerdown', onPointerInteraction",
      "window.addEventListener('touchstart', onPointerInteraction",
      "window.addEventListener('keydown', onGlobalKey",
      'isEditableTarget',
      'isInteractiveTarget',
      'isImeEvent',
      "event.keyCode === 229",
      "event.key === 'Process'",
      'activeElementIsEditable',
      'input, textarea, select',
      '[contenteditable="true"]',
      'user-select: text !important',
      '-webkit-user-select: text !important',
      'touch-action: manipulation !important',
      'pointer-events: auto !important',
    ]) {
      expect(html, contains(signal), reason: signal);
    }
  });

  test('keyboard inset is one max on web and viewInsets on native', () {
    expect(
      effectiveKeyboardBottomInset(
        viewInsetsBottom: 0,
        webOverlayInset: 310,
        isWeb: true,
      ),
      310,
    );
    expect(
      effectiveKeyboardBottomInset(
        viewInsetsBottom: 0,
        webOverlayInset: 0,
        isWeb: true,
      ),
      0,
    );
    expect(
      effectiveKeyboardBottomInset(
        viewInsetsBottom: 280,
        webOverlayInset: 310,
        isWeb: true,
      ),
      310,
    );
    expect(
      effectiveKeyboardBottomInset(
        viewInsetsBottom: 280,
        webOverlayInset: 310,
        isWeb: false,
      ),
      280,
    );
  });

  test('the mobile sheet uses one viewport source on web and native', () {
    final source = File('lib/screens/editor_shell_preview_screen.dart')
        .readAsStringSync();
    expect(source, contains('webKeyboardOverlayInset'));
    expect(source, contains('ValueListenableBuilder<double>'));
    expect(source, contains('liveMedia.viewInsets.bottom'));
    expect(source, contains('padding: EdgeInsets.only(bottom: bottomInset)'));
    expect(source, contains('(liveMedia.size.height - bottomInset)'));
    expect(
      source,
      isNot(
        contains('padding: EdgeInsets.only(bottom: media.viewInsets.bottom)'),
      ),
    );
  });
}
