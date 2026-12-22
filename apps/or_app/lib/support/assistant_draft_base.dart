/// Per-session prompt draft that survives a page refresh.
abstract class AssistantDraftStore {
  /// The saved draft for [sessionId], or null when there is none.
  String? read(String sessionId);

  void write(String sessionId, String text);

  void clear(String sessionId);
}
