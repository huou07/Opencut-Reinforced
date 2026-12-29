import 'dart:convert';
import 'dart:io';

import 'package:path_provider/path_provider.dart';

import '../support/atomic_file.dart';

/// A change to the editor preferences, applied to the value the file holds.
///
/// Surfaces pass a change rather than a whole value: Settings, the Performance
/// panel and the editor's own switches all write one file, so a surface that
/// sent the copy it read when it opened would erase whatever another surface
/// wrote in between. See [EditorSettingsStore.update].
typedef EditorSettingsChange = EditorSettings Function(EditorSettings current);

/// Presentation preferences for the editor shell.
///
/// These are not project state: hiding a control never changes an edit, and the
/// same project opens identically on a machine with a different preference.
class EditorSettings {
  const EditorSettings({
    this.showInspector = false,
    this.simpleMode = true,
    this.showGuides = false,
    this.tipsDismissed = false,
    this.performanceProfile = 'automatic',
    this.preferredH264Encoder,
    this.graphicsBackend = 'auto',
    this.hardwareFingerprint,
    this.hardwareCheckedAt,
    this.remoteWebAutoStart = true,
    this.remoteWebPort = 8737,
  });

  /// The inspector is an advanced surface. The toolbar and clip dialogs carry
  /// the frequent controls, so the rail tab starts hidden.
  final bool showInspector;

  /// Guided mode, the product's "Simple mode": the editor keeps one extra row
  /// that names the next useful action, and the export dialog leads with what
  /// the file is for instead of codec choices. It is a visibility preference —
  /// every command stays reachable and the project format does not change.
  final bool simpleMode;

  /// Title/action safe areas, thirds and centre drawn over the viewer. They are
  /// a preview overlay only and never reach the exported frame.
  final bool showGuides;

  /// The next-step row can be hidden on its own, without turning off the rest
  /// of guided mode. Settings owns the switch that brings it back.
  final bool tipsDismissed;

  /// How exports should use this machine. There is one mode, `automatic`: the
  /// plan is resolved from what opened on this boot. The field survives so an
  /// older file, script or agent that names a retired tier still parses.
  final String performanceProfile;

  /// An H.264 encoder the person chose by name, or null to let the profile
  /// decide. A name this build does not carry falls back and says why.
  final String? preferredH264Encoder;

  /// The graphics backend the renderer opens on the next start: `auto` or one
  /// of `metal`, `vulkan`, `dx12`, `gles`. The device is opened once per
  /// process, so a change is stored and applied next launch.
  final String graphicsBackend;

  /// What this machine looked like when the plan was last decided: processor,
  /// graphics device, driver, compiled backends, decoders. A machine that no
  /// longer matches it is reported in Settings and decided again.
  final String? hardwareFingerprint;

  /// When that comparison last ran, in UTC.
  final DateTime? hardwareCheckedAt;

  /// Whether opening a project also serves it to a browser.
  ///
  /// On by default since 2026-12-09, because the surface is how a person uses
  /// this app from another machine and a switch nobody knew to look for made it
  /// look absent. It is a *preference* and not a one-way decision: turning the
  /// row off stores `false` here and the next launch leaves the port alone.
  /// Only the host can serve -- the browser is a second view of the project this
  /// window already has open -- so a build without the surface refuses at start
  /// and says so in the row rather than at some later click.
  final bool remoteWebAutoStart;

  /// The port that preference asks for. Stored so the chosen port survives a
  /// restart; the core applies the same default when the field is untouched.
  final int remoteWebPort;

  EditorSettings copyWith({
    bool? showInspector,
    bool? simpleMode,
    bool? showGuides,
    bool? tipsDismissed,
    String? performanceProfile,
    String? preferredH264Encoder,
    bool clearPreferredH264Encoder = false,
    String? graphicsBackend,
    String? hardwareFingerprint,
    DateTime? hardwareCheckedAt,
    bool? remoteWebAutoStart,
    int? remoteWebPort,
  }) => EditorSettings(
    showInspector: showInspector ?? this.showInspector,
    simpleMode: simpleMode ?? this.simpleMode,
    showGuides: showGuides ?? this.showGuides,
    tipsDismissed: tipsDismissed ?? this.tipsDismissed,
    performanceProfile: performanceProfile ?? this.performanceProfile,
    // Carried rather than reset: only the Performance panel has an opinion
    // about the encoder, and a screen that toggles a guide must not clear it.
    preferredH264Encoder: clearPreferredH264Encoder
        ? null
        : (preferredH264Encoder ?? this.preferredH264Encoder),
    graphicsBackend: graphicsBackend ?? this.graphicsBackend,
    hardwareFingerprint: hardwareFingerprint ?? this.hardwareFingerprint,
    hardwareCheckedAt: hardwareCheckedAt ?? this.hardwareCheckedAt,
    remoteWebAutoStart: remoteWebAutoStart ?? this.remoteWebAutoStart,
    remoteWebPort: remoteWebPort ?? this.remoteWebPort,
  );

  /// Sets or clears the encoder override without touching the other fields.
  EditorSettings withPreferredH264Encoder(String? encoder) => copyWith(
    preferredH264Encoder: encoder,
    clearPreferredH264Encoder: encoder == null,
  );

  Map<String, Object?> toJson() => {
    'version': 6,
    'show_inspector': showInspector,
    'simple_mode': simpleMode,
    'show_guides': showGuides,
    'tips_dismissed': tipsDismissed,
    'performance_profile': performanceProfile,
    'preferred_h264_encoder': preferredH264Encoder,
    'graphics_backend': graphicsBackend,
    'hardware_fingerprint': hardwareFingerprint,
    'hardware_checked_at': hardwareCheckedAt?.toIso8601String(),
    'remote_web_auto_start': remoteWebAutoStart,
    'remote_web_port': remoteWebPort,
  };

  /// A version-1 file predates guided mode and guides. Guided mode is on by
  /// default, so an upgrade opens in the beginner surface rather than silently
  /// keeping the dense one.
  static EditorSettings fromJson(Object? value) {
    if (value is! Map<String, Object?>) return const EditorSettings();
    return EditorSettings(
      showInspector: value['show_inspector'] == true,
      simpleMode: value['simple_mode'] != false,
      showGuides: value['show_guides'] == true,
      tipsDismissed: value['tips_dismissed'] == true,
      // Every retired tier meant the same probe, so any stored value is the
      // one mode now.
      performanceProfile: 'automatic',
      preferredH264Encoder: value['preferred_h264_encoder'] is String
          ? value['preferred_h264_encoder'] as String
          : null,
      graphicsBackend: switch (value['graphics_backend']) {
        'metal' ||
        'vulkan' ||
        'dx12' ||
        'gles' => value['graphics_backend'] as String,
        _ => 'auto',
      },
      hardwareFingerprint: value['hardware_fingerprint'] is String
          ? value['hardware_fingerprint'] as String
          : null,
      hardwareCheckedAt: DateTime.tryParse(
        (value['hardware_checked_at'] as String?) ?? '',
      )?.toUtc(),
      // Default ON: a file written before this key existed gets the surface,
      // which is the state a person who never opened Settings should be in.
      remoteWebAutoStart: value['remote_web_auto_start'] != false,
      // A port outside the range a bind accepts is the core's to refuse, so a
      // stored number is passed through rather than trusted here; only a value
      // that is not a number at all falls back.
      remoteWebPort: value['remote_web_port'] is int
          ? value['remote_web_port'] as int
          : 8737,
    );
  }
}

class EditorSettingsStore {
  /// [loader] and [saver] replace the file with an in-memory value. Widget tests
  /// need that: a `testWidgets` body runs inside fake async, where a real file
  /// read never completes, so the store must resolve on a microtask instead.
  EditorSettingsStore({
    Future<Directory> Function()? supportDirectory,
    this.loader,
    this.saver,
  }) : _supportDirectory = supportDirectory ?? getApplicationSupportDirectory;

  final Future<Directory> Function() _supportDirectory;
  final Future<EditorSettings> Function()? loader;
  final Future<void> Function(EditorSettings settings)? saver;
  Future<void> _pending = Future<void>.value();

  /// The value this store last read or wrote.
  ///
  /// One window owns one store, and three surfaces write it: Settings, the
  /// Performance panel and the editor's own guide switches. A surface that
  /// cached the file in `initState` and merged its change into that copy would
  /// write back a value another surface had already replaced — so the store,
  /// not the screen, is the authority. Null until the first read.
  EditorSettings? get lastKnown => _lastKnown;
  EditorSettings? _lastKnown;

  /// Identity of the file the cached [_lastKnown] was read from: length and
  /// modification time. A `load()` whose file has not changed answers the
  /// cached value without reading and decoding the JSON again — the shell
  /// reads this file at launch, when a project opens and on several surfaces,
  /// and every read used to re-parse it (measured 2026-12-28: the duplicate
  /// read was invisible in `strace -e read` only because the parse was cheap,
  /// but it is still needless I/O and JSON work at startup).
  String? _cachedStamp;

  Future<File> settingsFile() async {
    final support = await _supportDirectory();
    return File('${support.path}${Platform.pathSeparator}editor-settings.json');
  }

  Future<EditorSettings> load() async {
    final read = loader;
    if (read != null) {
      try {
        return _lastKnown = await read();
      } catch (_) {
        return const EditorSettings();
      }
    }
    try {
      final file = await settingsFile();
      final stat = await file.stat();
      // A missing file has a stat with type notFound; treat it like an empty
      // preference file and remember that answer too so repeated calls at
      // Home do not poll the filesystem.
      final stamp =
          '${stat.modified.microsecondsSinceEpoch}:${stat.size}:${stat.type}';
      if (_cachedStamp == stamp && _lastKnown != null) {
        return _lastKnown!;
      }
      if (stat.type == FileSystemEntityType.notFound) {
        _cachedStamp = stamp;
        return _lastKnown = const EditorSettings();
      }
      final parsed = EditorSettings.fromJson(
        jsonDecode(await file.readAsString()),
      );
      _cachedStamp = stamp;
      return _lastKnown = parsed;
    } catch (_) {
      return const EditorSettings();
    }
  }

  /// Applies [change] to the value the file currently holds and saves it.
  ///
  /// This is the only safe way for a surface to change one preference: several
  /// surfaces write this file, so a caller that merged into a copy it read
  /// earlier would overwrite whatever another surface wrote in between. The
  /// change sees the freshest value this store knows and never a partial one.
  Future<EditorSettings> update(EditorSettingsChange change) async {
    final current = _lastKnown ?? await load();
    final next = change(current);
    await save(next);
    return next;
  }

  Future<void> save(EditorSettings settings) {
    // Stated before the write, so a surface that saves and then rebuilds reads
    // its own change rather than waiting for the next load.
    _lastKnown = settings;
    final write0 = saver;
    if (write0 != null) {
      return _pending = write0(settings);
    }
    final write = _pending.then((_) async {
      final file = await settingsFile();
      await writeJsonAtomically(file, settings.toJson());
      // The next load must see the stamp the write produced, not the stale
      // cached stamp of the pre-write file.
      try {
        final stat = await file.stat();
        _cachedStamp =
            '${stat.modified.microsecondsSinceEpoch}:${stat.size}:${stat.type}';
      } catch (_) {
        _cachedStamp = null;
      }
    });
    _pending = write.catchError((_) {});
    return write;
  }
}
