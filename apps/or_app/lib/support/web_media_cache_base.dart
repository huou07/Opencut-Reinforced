import 'dart:typed_data';

/// A bounded browser-side cache for preview frames and media artefacts.
abstract interface class WebMediaCache {
  Future<Uint8List?> get(String key);

  Future<void> put(
    String key,
    Uint8List bytes, {
    String mimeType = 'image/png',
  });

  Future<void> remove(String key);

  /// Removes every entry whose key starts with [prefix], used to invalidate a
  /// project/revision's frame cache without touching thumbnails or other tabs.
  Future<void> removePrefix(String prefix);

  Future<void> clear();
}

class NoWebMediaCache implements WebMediaCache {
  const NoWebMediaCache();

  @override
  Future<Uint8List?> get(String key) async => null;

  @override
  Future<void> put(
    String key,
    Uint8List bytes, {
    String mimeType = 'image/png',
  }) async {}

  @override
  Future<void> remove(String key) async {}

  @override
  Future<void> removePrefix(String prefix) async {}

  @override
  Future<void> clear() async {}
}
