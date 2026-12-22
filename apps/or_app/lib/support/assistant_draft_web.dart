import 'package:web/web.dart' as web;

import 'assistant_draft_base.dart';

/// Browser-local draft store: a refresh (or a closing tab) keeps what the
/// person was typing in the composer.
AssistantDraftStore assistantDraftStore() => _BrowserDrafts();

class _BrowserDrafts implements AssistantDraftStore {
  static const String _prefix = 'or.assistant.draft.';

  String _key(String sessionId) => '$_prefix$sessionId';

  @override
  String? read(String sessionId) {
    try {
      return web.window.localStorage.getItem(_key(sessionId));
    } catch (_) {
      return null;
    }
  }

  @override
  void write(String sessionId, String text) {
    try {
      web.window.localStorage.setItem(_key(sessionId), text);
    } catch (_) {
      // Storage can be disabled; the session still works without a draft.
    }
  }

  @override
  void clear(String sessionId) {
    try {
      web.window.localStorage.removeItem(_key(sessionId));
    } catch (_) {
      // Nothing to clear.
    }
  }
}
