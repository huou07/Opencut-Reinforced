import 'dart:async';
import 'dart:typed_data';
import 'dart:ui' as ui;

import 'web_low_data.dart';
import 'web_media_cache.dart';

/// A decoded frame image plus the hook tests can observe when it is disposed.
///
/// Production wraps a real [ui.Image]; unit lanes can hand in a small fake so
/// eviction and invalidation can be asserted without a GPU or a JPEG decoder.
abstract class PreviewImageHandle {
  int get width;
  int get height;

  /// The image a Flutter painter may draw, or null for a test double.
  ui.Image? get uiImage;

  /// Adds an owner. Cache eviction releases its own reference; a displayed
  /// frame that retained the handle keeps the underlying image alive until its
  /// deferred release runs.
  void retain();

  /// Drops an owner; the final release disposes the underlying image.
  void release();

  /// Releases one owner (same as [release], kept for older callers).
  void dispose();
}

class UiPreviewImageHandle implements PreviewImageHandle {
  UiPreviewImageHandle(this.uiImage)
    : width = uiImage.width,
      height = uiImage.height;

  @override
  final ui.Image uiImage;
  @override
  final int width;
  @override
  final int height;
  int _refs = 1;
  bool _disposed = false;

  @override
  void retain() {
    if (_disposed) return;
    _refs++;
  }

  @override
  void release() {
    if (_disposed) return;
    _refs--;
    if (_refs > 0) return;
    _disposed = true;
    uiImage.dispose();
  }

  @override
  void dispose() => release();
}

/// Decodes one JPEG/PNG into a [ui.Image] off the viewer's paint path.
Future<PreviewImageHandle?> decodePreviewImage(Uint8List bytes) async {
  if (bytes.isEmpty) return null;
  try {
    final codec = await ui.instantiateImageCodec(bytes);
    try {
      final frame = await codec.getNextFrame();
      return UiPreviewImageHandle(frame.image);
    } finally {
      codec.dispose();
    }
  } catch (_) {
    return null;
  }
}

/// One cache hit carrying the compressed bytes and, when tier 1 is warm, the
/// already-decoded frame.
class PreviewFramePayload {
  const PreviewFramePayload({
    required this.key,
    required this.bytes,
    required this.mimeType,
    required this.width,
    required this.height,
    this.image,
    this.source = PreviewCacheSource.ramBytes,
  });

  final String key;
  final Uint8List bytes;
  final String mimeType;
  final int width;
  final int height;
  final PreviewImageHandle? image;
  final PreviewCacheSource source;
}

enum PreviewCacheSource { ramImage, ramBytes, indexedDb }

const int kPreviewCacheImageFrames = 60;
const int kPreviewCacheImageBytes = 64 * 1024 * 1024;
const int kPreviewCacheRamBytes = 96 * 1024 * 1024;
const int kPreviewCacheLowDataRamBytes = 64 * 1024 * 1024;
const int kPreviewAudioRamBytes = 16 * 1024 * 1024;
const int kPreviewAudioLowDataRamBytes = 8 * 1024 * 1024;
const int kPreviewAudioBufferEntries = 6;

/// Snapped cache key on the target frame grid.
///
/// Version of the persisted frame-key layout and renderer contract.
///
/// Bumped when a renderer defect could have stored wrong pixels under the old
/// keys (the Web 1x-MSAA all-black 3D frames), so cached bad frames can never be
/// mistaken for current ones.
const int kPreviewFrameCacheVersion = 2;

/// Snapped key for one cached frame on [projectKey]/[revision]/[preset].
///
/// Millisecond jitter inside one frame lands on the same key, so scrubbing a
/// few milliseconds off a cached frame still hits tier 1/2/3 and never asks
/// the host to encode it again.

String previewFrameCacheKey({
  required String projectKey,
  required int revision,
  required String preset,
  required int frameIndex,
}) =>
    'frame:v$kPreviewFrameCacheVersion:$projectKey:$revision:$preset:$frameIndex';

/// Prefix shared by one project/revision/preset's snapped frame keys.
String previewFrameKeyPrefix({
  required String projectKey,
  required int revision,
  required String preset,
}) => 'frame:v$kPreviewFrameCacheVersion:$projectKey:$revision:$preset:';

/// Parses the lattice frame index back out of a snapped cache key.
int? previewFrameIndexFromKey(String key, String prefix) {
  if (!key.startsWith(prefix)) return null;
  return int.tryParse(key.substring(prefix.length));
}

int previewFrameIndexForSeconds(double seconds, int fps) {
  if (!seconds.isFinite || seconds <= 0) return 0;
  final rate = fps.clamp(1, 120);
  final index = (seconds * rate + 1e-6).floor();
  return index < 0 ? 0 : index;
}

/// The Web Audio decoded buffer type is hidden behind Object? so cache unit
/// tests stay on the Dart VM while the browser stores real AudioBuffer objects.
class PreviewAudioPayload {
  const PreviewAudioPayload({
    required this.key,
    required this.bytes,
    required this.format,
    required this.mimeType,
    required this.buffer,
    required this.source,
  });

  final String key;
  final Uint8List bytes;
  final String format;
  final String mimeType;
  final Object? buffer;
  final PreviewAudioCacheSource source;
}

enum PreviewAudioCacheSource { ramBuffer, ramBytes, indexedDb, network }

class PreviewAudioWindowRequest {
  const PreviewAudioWindowRequest({
    required this.projectKey,
    required this.revision,
    required this.quality,
    required this.format,
    required this.startMs,
    required this.durationMs,
  });

  final String projectKey;
  final int revision;
  final String quality;
  final String format;
  final int startMs;
  final int durationMs;
}

String previewAudioCacheKey({
  required String projectKey,
  required int revision,
  required String audioQuality,
  required String format,
  required int startMs,
  required int durationMs,
}) => 'audio:$projectKey:$revision:$audioQuality:$format:$startMs:$durationMs';

String previewAudioKeyPrefix(String projectKey) => 'audio:$projectKey:';

String _audioFormatFromKey(String key) {
  final parts = key.split(':');
  return parts.length >= 6 && (parts[4] == 'opus' || parts[4] == 'wav')
      ? parts[4]
      : 'opus';
}

class PreviewCacheUsage {
  const PreviewCacheUsage({
    required this.ramBytes,
    required this.persistentBytes,
  });

  final int ramBytes;
  final int persistentBytes;

  int get totalBytes => ramBytes + persistentBytes;
}

class _AudioBytesEntry {
  _AudioBytesEntry({
    required this.bytes,
    required this.format,
    required this.mimeType,
  });

  final Uint8List bytes;
  final String format;
  final String mimeType;
}

class _ImageEntry {
  _ImageEntry({
    required this.handle,
    required this.bytes,
    required this.mimeType,
    required this.width,
    required this.height,
  });

  final PreviewImageHandle handle;
  final Uint8List bytes;
  final String mimeType;
  final int width;
  final int height;
  int get size => handle.width * handle.height * 4;
}

class _BytesEntry {
  _BytesEntry({
    required this.bytes,
    required this.mimeType,
    required this.width,
    required this.height,
  });

  final Uint8List bytes;
  final String mimeType;
  final int width;
  final int height;
}

/// Three-tier browser preview cache: decoded images, raw JPEG bytes in RAM,
/// and IndexedDB for cold replays.
///
/// All tiers are bounded by actual bytes and LRU order. Every evicted or
/// invalidated decoded image is disposed; the byte tiers hold only compressed
/// frames and can keep hundreds of `p360` frames inside the budget.
class WebPreviewCache {
  WebPreviewCache({
    WebMediaCache? persistent,
    bool Function()? lowData,
    Future<PreviewImageHandle?> Function(Uint8List bytes)? decode,
    this.imageMaxFrames = kPreviewCacheImageFrames,
    this.imageMaxBytes = kPreviewCacheImageBytes,
    int? maxBytes,
    int? lowDataMaxBytes,
    int? audioMaxBytes,
    int? audioLowDataMaxBytes,
    this.audioBufferMaxEntries = kPreviewAudioBufferEntries,
  }) : _persistent = persistent ?? webMediaCache(),
       _lowData = lowData ?? (() => webLowDataMode().enabled),
       _decode = decode ?? decodePreviewImage,
       _maxBytes = maxBytes ?? kPreviewCacheRamBytes,
       _lowDataMaxBytes = lowDataMaxBytes ?? kPreviewCacheLowDataRamBytes,
       _audioMaxBytes = audioMaxBytes ?? kPreviewAudioRamBytes,
       _audioLowDataMaxBytes =
           audioLowDataMaxBytes ?? kPreviewAudioLowDataRamBytes;

  final WebMediaCache _persistent;
  final bool Function() _lowData;
  final Future<PreviewImageHandle?> Function(Uint8List bytes) _decode;
  final int imageMaxFrames;
  final int imageMaxBytes;
  final int _maxBytes;
  final int _lowDataMaxBytes;
  final int _audioMaxBytes;
  final int _audioLowDataMaxBytes;
  final int audioBufferMaxEntries;

  final Map<String, _ImageEntry> _images = <String, _ImageEntry>{};
  final Map<String, _BytesEntry> _bytes = <String, _BytesEntry>{};
  final Map<String, _AudioBytesEntry> _audioBytes =
      <String, _AudioBytesEntry>{};
  final Map<String, Object?> _audioBuffers = <String, Object?>{};
  int _imageBytes = 0;
  int _ramBytes = 0;
  int _audioRamBytes = 0;
  int _imageHits = 0;
  int _byteHits = 0;
  int _persistentHits = 0;
  int _misses = 0;
  int _savedBytes = 0;
  int _audioBufferHits = 0;
  int _audioByteHits = 0;
  int _audioPersistentHits = 0;
  int _audioMisses = 0;
  int _audioSavedBytes = 0;

  int get cacheHits => _imageHits + _byteHits + _persistentHits;
  int get imageCacheHits => _imageHits;
  int get byteCacheHits => _byteHits;
  int get persistentCacheHits => _persistentHits;
  int get cacheMisses => _misses;
  int get savedBytes => _savedBytes;
  int get imageBytes => _imageBytes;
  int get ramBytes => _ramBytes;
  int get imageEntries => _images.length;
  int get byteEntries => _bytes.length;
  int get maxRamBytes => _lowData() ? _lowDataMaxBytes : _maxBytes;
  int get audioRamBytes => _audioRamBytes;
  int get audioBytesEntries => _audioBytes.length;
  int get audioBufferEntries => _audioBuffers.length;
  int get maxAudioRamBytes =>
      _lowData() ? _audioLowDataMaxBytes : _audioMaxBytes;
  int get audioCacheHits =>
      _audioBufferHits + _audioByteHits + _audioPersistentHits;
  int get audioBufferCacheHits => _audioBufferHits;
  int get audioByteCacheHits => _audioByteHits;
  int get audioPersistentCacheHits => _audioPersistentHits;
  int get audioCacheMisses => _audioMisses;
  int get audioSavedBytes => _audioSavedBytes;

  void _touchImage(String key, _ImageEntry entry) {
    _images.remove(key);
    _images[key] = entry;
  }

  void _touchBytes(String key, _BytesEntry entry) {
    _bytes.remove(key);
    _bytes[key] = entry;
  }

  void _putBytes(
    String key,
    Uint8List bytes, {
    required String mimeType,
    required int width,
    required int height,
  }) {
    if (bytes.isEmpty) return;
    final previous = _bytes.remove(key);
    if (previous != null) _ramBytes -= previous.bytes.length;
    final entry = _BytesEntry(
      bytes: bytes,
      mimeType: mimeType,
      width: width,
      height: height,
    );
    _bytes[key] = entry;
    _ramBytes += bytes.length;
    final budget = maxRamBytes;
    while (_bytes.length > 1 && _ramBytes > budget) {
      final oldestKey = _bytes.keys.first;
      final oldest = _bytes.remove(oldestKey);
      if (oldest != null) _ramBytes -= oldest.bytes.length;
    }
  }

  void _putImage(
    String key,
    PreviewImageHandle handle,
    Uint8List bytes,
    String mimeType,
    int width,
    int height,
  ) {
    final previous = _images.remove(key);
    if (previous != null) {
      _imageBytes -= previous.size;
      if (!identical(previous.handle, handle)) previous.handle.release();
    }
    final entry = _ImageEntry(
      handle: handle,
      bytes: bytes,
      mimeType: mimeType,
      width: width > 0 ? width : handle.width,
      height: height > 0 ? height : handle.height,
    );
    _images[key] = entry;
    _imageBytes += entry.size;
    while (_images.length > 1 &&
        (_images.length > imageMaxFrames || _imageBytes > imageMaxBytes)) {
      final oldestKey = _images.keys.first;
      final oldest = _images.remove(oldestKey);
      if (oldest != null) {
        _imageBytes -= oldest.size;
        oldest.handle.release();
      }
    }
  }

  /// Stores one frame in all three tiers. Bytes become available synchronously
  /// before the first await, so the very next seek/play already hits tier 2.
  Future<void> store(
    String key,
    Uint8List bytes, {
    String mimeType = 'image/jpeg',
    int width = 0,
    int height = 0,
    bool warmImage = true,
  }) async {
    _putBytes(key, bytes, mimeType: mimeType, width: width, height: height);
    if (warmImage && (!_lowData() || _images.length < imageMaxFrames)) {
      unawaited(_decodeAndPutImage(key, bytes, mimeType, width, height));
    }
    try {
      await _persistent.put(key, bytes, mimeType: mimeType);
    } catch (_) {
      // IndexedDB is an optimisation; failure leaves the RAM tiers intact.
    }
  }

  Future<void> _decodeAndPutImage(
    String key,
    Uint8List bytes,
    String mimeType,
    int width,
    int height,
  ) async {
    try {
      final handle = await _decode(bytes);
      if (handle == null) return;
      _putImage(key, handle, bytes, mimeType, width, height);
    } catch (_) {
      // A malformed frame simply is not cached as a decoded image.
    }
  }

  /// Finds the nearest cached frame at or after [fromIndex] (up to
  /// [maxAdvance] lattice indices ahead) for [prefix].
  ///
  /// Playback stores frames at the host's wall-clock positions on the project
  /// lattice. A 24 fps client tick therefore skips some slots of a 30 fps
  /// lattice, and a replay must present the same sparse sequence instead of
  /// demanding every integer index (which missed ~21-29% of cached 3D frames
  /// and re-rendered them over the network).
  Future<PreviewFramePayload?> getNext(
    String prefix,
    int fromIndex, {
    int maxAdvance = 15,
  }) async {
    final maxIndex = fromIndex + maxAdvance;
    int? bestIndex;
    void considerKeys(Iterable<String> keys) {
      for (final key in keys) {
        final index = previewFrameIndexFromKey(key, prefix);
        if (index == null || index < fromIndex || index > maxIndex) continue;
        if (bestIndex == null || index < bestIndex!) bestIndex = index;
      }
    }

    considerKeys(_images.keys);
    considerKeys(_bytes.keys);
    if (bestIndex == null) {
      try {
        considerKeys(await _persistent.keysWithPrefix(prefix));
      } catch (_) {
        // Persistent storage is optional; RAM lookup still runs.
      }
    }
    if (bestIndex == null) {
      _misses++;
      return null;
    }
    return get('$prefix$bestIndex');
  }

  /// Finds the oldest cached frame in `[minIndex, maxIndex]` for [prefix].
  ///
  /// Cached replay is paced by the wall clock but consumes stored keys in
  /// order: a frame is never shown before its timestamp, and a janky vsync
  /// that skips a deadline cannot make the replay silently drop cached frames.
  Future<PreviewFramePayload?> getEarliestInRange(
    String prefix,
    int minIndex,
    int maxIndex,
  ) async {
    int? bestIndex;
    void considerKeys(Iterable<String> keys) {
      for (final key in keys) {
        final index = previewFrameIndexFromKey(key, prefix);
        if (index == null || index < minIndex || index > maxIndex) continue;
        if (bestIndex == null || index < bestIndex!) bestIndex = index;
      }
    }

    considerKeys(_images.keys);
    considerKeys(_bytes.keys);
    if (bestIndex == null) {
      try {
        considerKeys(await _persistent.keysWithPrefix(prefix));
      } catch (_) {
        // Persistent storage is optional; RAM lookup still runs.
      }
    }
    if (bestIndex == null) return null;
    return get('$prefix$bestIndex');
  }

  Future<PreviewFramePayload?> get(String key) async {
    final image = _images[key];
    if (image != null) {
      _touchImage(key, image);
      _imageHits++;
      _savedBytes += image.bytes.length;
      return PreviewFramePayload(
        key: key,
        bytes: image.bytes,
        mimeType: image.mimeType,
        width: image.width,
        height: image.height,
        image: image.handle,
        source: PreviewCacheSource.ramImage,
      );
    }
    final bytes = _bytes[key];
    if (bytes != null) {
      _touchBytes(key, bytes);
      _byteHits++;
      _savedBytes += bytes.bytes.length;
      return PreviewFramePayload(
        key: key,
        bytes: bytes.bytes,
        mimeType: bytes.mimeType,
        width: bytes.width,
        height: bytes.height,
        source: PreviewCacheSource.ramBytes,
      );
    }
    final persisted = await _persistent.get(key);
    if (persisted != null && persisted.isNotEmpty) {
      _putBytes(key, persisted, mimeType: 'image/jpeg', width: 0, height: 0);
      _persistentHits++;
      _savedBytes += persisted.length;
      return PreviewFramePayload(
        key: key,
        bytes: persisted,
        mimeType: 'image/jpeg',
        width: 0,
        height: 0,
        source: PreviewCacheSource.indexedDb,
      );
    }
    _misses++;
    return null;
  }

  void _putAudioBytes(
    String key,
    Uint8List bytes, {
    required String format,
    required String mimeType,
  }) {
    if (bytes.isEmpty) return;
    final previous = _audioBytes.remove(key);
    if (previous != null) _audioRamBytes -= previous.bytes.length;
    _audioBytes[key] = _AudioBytesEntry(
      bytes: bytes,
      format: format,
      mimeType: mimeType,
    );
    _audioRamBytes += bytes.length;
    final budget = maxAudioRamBytes;
    while (_audioBytes.length > 1 && _audioRamBytes > budget) {
      final oldestKey = _audioBytes.keys.first;
      final oldest = _audioBytes.remove(oldestKey);
      if (oldest != null) _audioRamBytes -= oldest.bytes.length;
    }
  }

  void putAudioBuffer(String key, Object? buffer) {
    if (buffer == null) return;
    _audioBuffers.remove(key);
    _audioBuffers[key] = buffer;
    while (_audioBuffers.length > audioBufferMaxEntries) {
      _audioBuffers.remove(_audioBuffers.keys.first);
    }
  }

  Future<void> storeAudio(
    String key,
    Uint8List bytes, {
    required String format,
    String mimeType = 'audio/webm',
    Object? decodedBuffer,
  }) async {
    _putAudioBytes(key, bytes, format: format, mimeType: mimeType);
    if (decodedBuffer != null) putAudioBuffer(key, decodedBuffer);
    try {
      await _persistent.put(key, bytes, mimeType: mimeType);
    } catch (_) {
      // IndexedDB is an optimisation; the RAM tiers stay intact.
    }
  }

  /// Reads one audio window from the decoded-buffer LRU, compressed RAM bytes,
  /// or persistent IndexedDB — in that order.
  Future<PreviewAudioPayload?> getAudio(String key) async {
    if (_audioBuffers.containsKey(key)) {
      final buffer = _audioBuffers.remove(key);
      _audioBuffers[key] = buffer;
      var entry = _audioBytes[key];
      if (entry == null) {
        final persisted = await _persistent.get(key);
        if (persisted != null && persisted.isNotEmpty) {
          final format = _audioFormatFromKey(key);
          _putAudioBytes(
            key,
            persisted,
            format: format,
            mimeType: format == 'opus' ? 'audio/webm' : 'audio/wav',
          );
          entry = _audioBytes[key];
        }
      }
      if (entry != null) {
        _audioBytes.remove(key);
        _audioBytes[key] = entry;
      }
      _audioBufferHits++;
      if (entry != null) _audioSavedBytes += entry.bytes.length;
      final format = entry?.format ?? _audioFormatFromKey(key);
      return PreviewAudioPayload(
        key: key,
        bytes: entry?.bytes ?? Uint8List(0),
        format: format,
        mimeType:
            entry?.mimeType ?? (format == 'opus' ? 'audio/webm' : 'audio/wav'),
        buffer: buffer,
        source: PreviewAudioCacheSource.ramBuffer,
      );
    }
    final bytes = _audioBytes[key];
    if (bytes != null) {
      _audioBytes.remove(key);
      _audioBytes[key] = bytes;
      _audioByteHits++;
      _audioSavedBytes += bytes.bytes.length;
      return PreviewAudioPayload(
        key: key,
        bytes: bytes.bytes,
        format: bytes.format,
        mimeType: bytes.mimeType,
        buffer: null,
        source: PreviewAudioCacheSource.ramBytes,
      );
    }
    final persisted = await _persistent.get(key);
    if (persisted != null && persisted.isNotEmpty) {
      final format = _audioFormatFromKey(key);
      final mimeType = format == 'opus' ? 'audio/webm' : 'audio/wav';
      _putAudioBytes(key, persisted, format: format, mimeType: mimeType);
      _audioPersistentHits++;
      _audioSavedBytes += persisted.length;
      return PreviewAudioPayload(
        key: key,
        bytes: persisted,
        format: format,
        mimeType: mimeType,
        buffer: null,
        source: PreviewAudioCacheSource.indexedDb,
      );
    }
    _audioMisses++;
    return null;
  }

  void clearAudioBuffers() {
    _audioBuffers.clear();
  }

  void clearAudioBytes() {
    _audioBytes.clear();
    _audioRamBytes = 0;
  }

  Future<PreviewCacheUsage> usage() async {
    var persistent = 0;
    try {
      persistent = await _persistent.totalBytes();
    } catch (_) {
      persistent = 0;
    }
    return PreviewCacheUsage(
      ramBytes: _imageBytes + _ramBytes + _audioRamBytes,
      persistentBytes: persistent,
    );
  }

  void clearImages() {
    for (final entry in _images.values) {
      entry.handle.release();
    }
    _images.clear();
    _imageBytes = 0;
  }

  void clearBytes() {
    _bytes.clear();
    _ramBytes = 0;
  }

  /// Invalidates one project's frame and audio entries on revision/project change.
  void invalidateProject(String projectKey) {
    clearImages();
    clearBytes();
    final audioPrefix = previewAudioKeyPrefix(projectKey);
    _audioBytes.removeWhere((key, _) {
      final remove = key.startsWith(audioPrefix);
      return remove;
    });
    _audioRamBytes = _audioBytes.values.fold<int>(
      0,
      (sum, entry) => sum + entry.bytes.length,
    );
    _audioBuffers.removeWhere((key, _) => key.startsWith(audioPrefix));
    // Remove the current version prefix and the legacy unversioned layout.
    unawaited(
      _persistent.removePrefix(
        'frame:v$kPreviewFrameCacheVersion:$projectKey:',
      ),
    );
    unawaited(_persistent.removePrefix('frame:$projectKey:'));
    unawaited(_persistent.removePrefix(audioPrefix));
  }

  Future<void> clear() async {
    clearImages();
    clearBytes();
    clearAudioBuffers();
    clearAudioBytes();
    try {
      await _persistent.clear();
    } catch (_) {}
  }
}
