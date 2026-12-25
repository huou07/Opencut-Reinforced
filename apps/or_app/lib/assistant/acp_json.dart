/// Reading an agent protocol message without trusting its shape.
///
/// The assistant speaks ACP over a JSON-RPC channel, so every field it reads
/// arrives as `Object?` from `jsonDecode` and might be a map, a list, a number, a
/// string, or absent. Two files walk that shape — the client that speaks the
/// protocol (`apps/or_app/lib/assistant/acp_client.dart`) and the controller that
/// interprets what came back
/// (`apps/or_app/lib/assistant/assistant_controller.dart`) — and each carried its
/// own copy of the same conversion, identical to the character.
///
/// A harness that sends `{"used": 42.0}` instead of `{"used": 42}` is the ordinary
/// case, not an error, which is why these return an empty map or zero instead of
/// throwing: a missing field must degrade one panel, never the session.
library;

/// [value] as a string-keyed map, or an empty map.
///
/// A JSON object decoded from Dart is already `Map<String, Object?>`, so the fast
/// path is the identity. A map built by a harness with non-string keys is
/// re-keyed by `toString` rather than refused — that is what the protocol text
/// says a key is.
Map<String, Object?> asObjectMap(Object? value) {
  if (value is Map<String, Object?>) return value;
  if (value is Map) {
    return value.map((key, value) => MapEntry(key.toString(), value));
  }
  return const {};
}

/// [value] as a list of maps, dropping the entries that are not maps.
///
/// Dropping rather than refusing: one malformed `configOptions` entry must not
/// hide the other five, which is what a strict parse would do to the settings
/// panel.
List<Map<String, Object?>> asObjectMapList(Object? value) {
  if (value is! List) return const [];
  return [
    for (final item in value)
      if (item is Map) asObjectMap(item),
  ];
}

/// [value] as an `int`, rounding a `num` the way the protocol's byte counts and
/// token counts expect, and answering 0 for anything else.
int asInt(Object? value) {
  if (value is int) return value;
  if (value is num) return value.toInt();
  return 0;
}

/// [value] as a `String`, or an empty string.
String asText(Object? value) => value is String ? value : '';
