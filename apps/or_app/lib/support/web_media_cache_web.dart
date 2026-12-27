import 'dart:async';
import 'dart:convert';
import 'dart:js_interop';
import 'dart:typed_data';

import 'package:web/web.dart' as web;

import 'web_cache_limit.dart';
import 'web_media_cache_base.dart';

const String _databaseName = 'or-web-cache-v1';
const String _storeName = 'entries';
const String _indexKey = 'or.web.cache.index.v1';

class _BrowserWebMediaCache implements WebMediaCache {
  Future<web.IDBDatabase>? _opening;
  Set<String>? _keySet;
  Future<Set<String>>? _loadingKeys;

  /// The full key set from IndexedDB itself.
  ///
  /// The localStorage index is a bounded eviction hint whose async disk flush
  /// can lag or lose a burst of writes; lookup must never depend on it or a
  /// cached range would silently issue network ticks again.
  Future<Set<String>> _allKeys() async {
    final known = _keySet;
    if (known != null) return known;
    final loading = _loadingKeys;
    if (loading != null) return loading;
    final future = () async {
      try {
        final database = await _open();
        final transaction = database.transaction(_storeName.toJS, 'readonly');
        final request = transaction.objectStore(_storeName).getAllKeys();
        final completer = Completer<Set<String>>();
        request.onsuccess = ((web.Event _) {
          final raw = request.result?.dartify();
          final keys = <String>{};
          if (raw is List) {
            for (final value in raw) {
              if (value is String) keys.add(value);
            }
          }
          _keySet = keys;
          if (!completer.isCompleted) completer.complete(keys);
        }).toJS;
        request.onerror = ((web.Event _) {
          _keySet = <String>{};
          if (!completer.isCompleted) completer.complete(_keySet!);
        }).toJS;
        return await completer.future;
      } catch (_) {
        _keySet = <String>{};
        return _keySet!;
      }
    }();
    _loadingKeys = future;
    try {
      return await future;
    } finally {
      if (identical(_loadingKeys, future)) _loadingKeys = null;
    }
  }

  Future<web.IDBDatabase> _open() {
    return _opening ??= _openDatabase().catchError((Object error) {
      _opening = null;
      throw error;
    });
  }

  Future<web.IDBDatabase> _openDatabase() {
    final completer = Completer<web.IDBDatabase>();
    final request = web.window.indexedDB.open(_databaseName, 1);
    request.onupgradeneeded = ((web.Event _) {
      final database = request.result as web.IDBDatabase;
      if (!database.objectStoreNames.contains(_storeName)) {
        database.createObjectStore(_storeName);
      }
    }).toJS;
    request.onsuccess = ((web.Event _) {
      if (!completer.isCompleted) {
        completer.complete(request.result as web.IDBDatabase);
      }
    }).toJS;
    request.onerror = ((web.Event _) {
      if (!completer.isCompleted) {
        completer.completeError(StateError('IndexedDB could not be opened'));
      }
    }).toJS;
    return completer.future;
  }

  List<({String key, int size})> _index() {
    try {
      final raw = web.window.localStorage.getItem(_indexKey);
      if (raw == null || raw.isEmpty) return const [];
      final decoded = jsonDecode(raw);
      if (decoded is! List) return const [];
      return [
        for (final entry in decoded)
          if (entry is Map && entry['key'] is String)
            (
              key: entry['key'] as String,
              size: (entry['size'] is num) ? (entry['size'] as num).toInt() : 0,
            ),
      ];
    } catch (_) {
      return const [];
    }
  }

  void _saveIndex(List<({String key, int size})> entries) {
    try {
      web.window.localStorage.setItem(
        _indexKey,
        jsonEncode([
          for (final entry in entries) {'key': entry.key, 'size': entry.size},
        ]),
      );
    } catch (_) {
      // A disabled localStorage only costs eviction bookkeeping.
    }
  }

  Future<void> _trim(web.IDBDatabase database) async {
    // The shared video + audio budget is one setting (default 128 MiB low-data,
    // 256 MiB normal, overridable in Settings) and byte budgets are the real LRU
    // bound rather than a tiny entry count.
    final maxBytes = webCacheLimit().limitMb * 1024 * 1024;
    var entries = _index().toList();
    final total = entries.fold<int>(0, (sum, entry) => sum + entry.size);
    if (total <= maxBytes) return;
    final kept = <({String key, int size})>[];
    var keptBytes = 0;
    for (final entry in entries.reversed) {
      if (keptBytes + entry.size > maxBytes && kept.isNotEmpty) break;
      kept.add(entry);
      keptBytes += entry.size;
    }
    final keptKeys = kept.map((entry) => entry.key).toSet();
    final removed = entries
        .where((entry) => !keptKeys.contains(entry.key))
        .toList(growable: false);
    entries = kept.reversed.toList(growable: false);
    _saveIndex(entries);
    if (removed.isEmpty) return;
    final transaction = database.transaction(_storeName.toJS, 'readwrite');
    final store = transaction.objectStore(_storeName);
    for (final entry in removed) {
      store.delete(entry.key.toJS);
    }
  }

  @override
  Future<Uint8List?> get(String key) async {
    try {
      final database = await _open();
      final transaction = database.transaction(_storeName.toJS, 'readonly');
      final store = transaction.objectStore(_storeName);
      final request = store.get(key.toJS);
      final completer = Completer<Uint8List?>();
      request.onsuccess = ((web.Event _) {
        if (completer.isCompleted) return;
        final value = request.result?.dartify();
        if (value is Uint8List) {
          // Reading refreshes LRU order so a replayed range stays warm.
          final entries = _index().where((entry) => entry.key != key).toList();
          entries.add((key: key, size: value.length));
          _saveIndex(entries);
          completer.complete(value);
        } else {
          completer.complete(null);
        }
      }).toJS;
      request.onerror = ((web.Event _) {
        if (!completer.isCompleted) completer.complete(null);
      }).toJS;
      return await completer.future;
    } catch (_) {
      return null;
    }
  }

  @override
  Future<void> put(
    String key,
    Uint8List bytes, {
    String mimeType = 'image/png',
  }) async {
    try {
      final database = await _open();
      final transaction = database.transaction(_storeName.toJS, 'readwrite');
      final store = transaction.objectStore(_storeName);
      final request = store.put(bytes.toJS, key.toJS);
      final completer = Completer<void>();
      request.onsuccess = ((web.Event _) {
        _keySet?.add(key);
        if (!completer.isCompleted) completer.complete();
      }).toJS;
      request.onerror = ((web.Event _) {
        if (!completer.isCompleted) completer.complete();
      }).toJS;
      await completer.future;
      final entries = _index().where((entry) => entry.key != key).toList();
      entries.add((key: key, size: bytes.length));
      _saveIndex(entries);
      await _trim(database);
    } catch (_) {
      // The cache is an optimisation; a browser with storage disabled still
      // draws every frame and thumbnail from the host.
    }
  }

  @override
  Future<void> remove(String key) async {
    try {
      final database = await _open();
      final transaction = database.transaction(_storeName.toJS, 'readwrite');
      transaction.objectStore(_storeName).delete(key.toJS);
      _keySet?.remove(key);
      _saveIndex(_index().where((entry) => entry.key != key).toList());
    } catch (_) {}
  }

  @override
  Future<void> removePrefix(String prefix) async {
    try {
      final entries = _index().toList();
      final removed = entries
          .where((entry) => entry.key.startsWith(prefix))
          .toList(growable: false);
      if (removed.isEmpty) return;
      final database = await _open();
      final transaction = database.transaction(_storeName.toJS, 'readwrite');
      final store = transaction.objectStore(_storeName);
      for (final entry in removed) {
        store.delete(entry.key.toJS);
        _keySet?.remove(entry.key);
      }
      _saveIndex(
        entries
            .where((entry) => !entry.key.startsWith(prefix))
            .toList(growable: false),
      );
    } catch (_) {}
  }

  @override
  Future<List<String>> keysWithPrefix(String prefix) async {
    final keys = await _allKeys();
    return [
      for (final key in keys)
        if (key.startsWith(prefix)) key,
    ];
  }

  @override
  Future<int> totalBytes() async =>
      _index().fold<int>(0, (sum, entry) => sum + entry.size);

  @override
  Future<void> clear() async {
    try {
      final database = await _open();
      final transaction = database.transaction(_storeName.toJS, 'readwrite');
      transaction.objectStore(_storeName).clear();
      _keySet = <String>{};
      _saveIndex(const []);
    } catch (_) {}
  }
}

final WebMediaCache _cache = _BrowserWebMediaCache();

WebMediaCache webMediaCache() => _cache;
