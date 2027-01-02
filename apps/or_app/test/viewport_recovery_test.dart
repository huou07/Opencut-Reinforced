import 'dart:io';

import 'package:flutter_test/flutter_test.dart';
import 'package:or_app/support/web_keyboard_inset.dart';

void main() {
  test('the web shell uses exact visualViewport geometry without 80px filter', () {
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
    // None of the old estimated thresholds or IME-breaking focus calls remain.
    expect(html, isNot(contains('delta > 80')));
    expect(html, contains('baselineHeight'));
    expect(html, isNot(contains('keyboardMode')));
    expect(html, isNot(contains('blurStaleEditingElement')));
    expect(html, isNot(contains('active.blur()')));
    expect(html, isNot(contains('or-keyboard-closed')));
    for (final signal in [
      "vv.addEventListener('resize'",
      "vv.addEventListener('scroll'",
      "window.addEventListener('resize'",
      "window.addEventListener('scroll'",
      "window.addEventListener('focusout'",
      "new MutationObserver(ensureInteractiveWidget)",
      'document.documentElement',
      'docElement.clientHeight',
      'computeHiddenBottom',
      'vvScale > 1.05',
      'visibleBottom = vvTop + vvHeight',
      'layoutHeight - visibleBottom',
      'hiddenBottom < 4',
      'publishInset',
      "CustomEvent('or-keyboard-inset'",
      'window.scrollTo(0, 0)',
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
      'flutter-view,',
      'flt-glass-pane,',
      'flt-scene-host {',
      'touch-action: none;',
      'overscroll-behavior: contain;',
    ]) {
      expect(html, contains(signal), reason: signal);
    }
  });

  test('the page script reconciles the geometry after a composer submit', () {
    final html = File('web/index.html').readAsStringSync();
    for (final signal in [
      "window.addEventListener('focusout', onViewportEvent",
      'function keyboardIsOpen()',
      'keyboardWasOpen',
      'wasOpen',
      'function reconcileKeyboardGeometry()',
      'window.__orReconcileKeyboard = reconcileKeyboardGeometry;',
      // The synthetic resize must be dispatched when the keyboard just went
      // away, not only when the overlay inset was previously non-zero.
      'if (previous > 0 || moved || wasOpen) notifyViewportOnce();',
      // Reconcile: reset the scroll offset and nudge the viewport whenever no
      // keyboard covers the page.
      'if (inset <= 0 && !isOpen) {',
    ]) {
      expect(html, contains(signal), reason: signal);
    }
  });

  test('the web inset service exposes the reconcile hook', () {
    final source = File('lib/support/web_keyboard_inset.dart')
        .readAsStringSync();
    expect(source, contains('void reconcileWebKeyboardGeometry()'));
    final web = File('lib/support/web_keyboard_inset_web.dart')
        .readAsStringSync();
    expect(web, contains("@JS('__orReconcileKeyboard')"));
    expect(web, contains('void reconcileWebKeyboardGeometry()'));
  });

  test('sending a prompt dismisses the keyboard and reconciles on web', () {
    final source = File('lib/assistant/assistant_panel.dart')
        .readAsStringSync();
    expect(source, contains('void _dismissKeyboardAfterSend()'));
    expect(source, contains('unfocus()'));
    expect(source, contains('reconcileWebKeyboardGeometry()'));
    expect(source, contains('ComposerTextEditingController'));
    expect(source, contains('clearSubmitted(text)'));
    expect(source, contains('restoreRefused(text)'));
  });

  group('computeWebHiddenBottom', () {
    test('filters only sub-4px noise, keeps 48px and 320px', () {
      expect(
        computeWebHiddenBottom(
          layoutHeight: 800,
          visualViewportOffsetTop: 0,
          visualViewportHeight: 800,
          visualViewportScale: 1,
        ),
        0,
      );
      expect(
        computeWebHiddenBottom(
          layoutHeight: 800,
          visualViewportOffsetTop: 0,
          visualViewportHeight: 798,
          visualViewportScale: 1,
        ),
        0,
        reason: '2px is the noise floor',
      );
      expect(
        computeWebHiddenBottom(
          layoutHeight: 800,
          visualViewportOffsetTop: 0,
          visualViewportHeight: 752,
          visualViewportScale: 1,
        ),
        48,
        reason: 'Gboard suggestion row height must not be discarded',
      );
      expect(
        computeWebHiddenBottom(
          layoutHeight: 800,
          visualViewportOffsetTop: 0,
          visualViewportHeight: 480,
          visualViewportScale: 1,
        ),
        320,
      );
    });

    test('uses visualViewport.offsetTop when the page is offset', () {
      expect(
        computeWebHiddenBottom(
          layoutHeight: 800,
          visualViewportOffsetTop: 20,
          visualViewportHeight: 730,
          visualViewportScale: 1,
        ),
        50,
      );
      expect(
        computeWebHiddenBottom(
          layoutHeight: 800,
          visualViewportOffsetTop: 20,
          visualViewportHeight: 780,
          visualViewportScale: 1,
        ),
        0,
      );
    });

    test('returns zero when the keyboard closes or pinch-zoom is active', () {
      expect(
        computeWebHiddenBottom(
          layoutHeight: 800,
          visualViewportOffsetTop: 0,
          visualViewportHeight: 800,
          visualViewportScale: 1,
        ),
        0,
      );
      expect(
        computeWebHiddenBottom(
          layoutHeight: 800,
          visualViewportOffsetTop: 0,
          visualViewportHeight: 480,
          visualViewportScale: 1.2,
        ),
        0,
      );
    });
  });

  test('web takes the max of Flutter viewInsets and page geometry', () {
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
        viewInsetsBottom: 280,
        webOverlayInset: 310,
        isWeb: true,
      ),
      310,
      reason: 'max, never sum or double-count',
    );
    expect(
      effectiveKeyboardBottomInset(
        viewInsetsBottom: 320,
        webOverlayInset: 48,
        isWeb: true,
      ),
      320,
      reason: 'resizes-content can report the keyboard through viewInsets',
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
        isWeb: false,
      ),
      280,
    );
    expect(
      effectiveKeyboardBottomInset(
        viewInsetsBottom: -5,
        webOverlayInset: -10,
        isWeb: false,
      ),
      0,
    );
    expect(
      effectiveKeyboardBottomInset(
        viewInsetsBottom: -5,
        webOverlayInset: -10,
        isWeb: true,
      ),
      0,
    );
  });

  test('the mobile sheet uses one viewport source on web and native', () {
    final source = File('lib/screens/editor_shell_preview_screen.dart')
        .readAsStringSync();
    expect(source, contains('webKeyboardOverlayInset'));
    expect(source, contains('ValueListenableBuilder<double>'));
    expect(source, contains('effectiveKeyboardBottomInset'));
    expect(source, contains('padding: EdgeInsets.only(bottom: bottomInset)'));
    expect(source, contains('(media.size.height - bottomInset)'));
    expect(
      source,
      isNot(
        contains('padding: EdgeInsets.only(bottom: media.viewInsets.bottom)'),
      ),
    );
    expect(source, isNot(contains('final keyboardInset = kIsWeb ? 0.0')));
  });
}
