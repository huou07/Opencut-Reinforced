import 'assistant_draft_base.dart';

/// Native platforms keep the draft with the composer widget, not in a store.
AssistantDraftStore assistantDraftStore() => _NoopDrafts();

class _NoopDrafts implements AssistantDraftStore {
  @override
  String? read(String sessionId) => null;

  @override
  void write(String sessionId, String text) {}

  @override
  void clear(String sessionId) {}
}
