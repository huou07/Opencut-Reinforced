import 'dart:async';
import 'dart:convert';
import 'dart:io';

import 'package:or_app_bridge/or_app_bridge.dart' as rust;
import 'package:path_provider/path_provider.dart';

import '../project/project_gateway.dart';
import '../support/rust_i64.dart';
import 'project_tabs.dart';

/// One tab as the window remembers it between launches.
///
/// Deliberately not [ProjectTab]: a remembered tab has no live session, and the
/// difference is the whole point. A restore has to open each file again, which can
/// fail — a project moved, a drive unmounted — and a type that conflated "known on
/// disk" with "open in the window" would have no way to say so.
class RememberedTab {
  const RememberedTab({
    required this.projectId,
    required this.path,
    this.projectInstanceId,
    this.name,
    this.playhead,
    this.selectedClipId,
    this.selectedTrackId,
    this.scrollPixels = 0,
    this.zoomPerMille = 0,
    this.groupId,
  });

  final String projectId;

  /// The host's run identity for this tab, when the host supplied one.
  ///
  /// A browser restores the tabs the host already has open; keeping the run id
  /// lets the gateway adopt each tab without moving the host's active pointer.
  final String? projectInstanceId;

  final String path;

  /// The project's display name at the time it was remembered.
  final String? name;

  /// The playhead as `numerator/denominator`, or null when none was stored.
  final String? playhead;
  final String? selectedClipId;
  final String? selectedTrackId;
  final int scrollPixels;
  final int zoomPerMille;

  /// The group this tab was put in, when it was in one.
  final String? groupId;

  /// The playhead as a rational time, or null when it is absent or unreadable.
  ProjectRationalTime? get playheadTime {
    final text = playhead;
    if (text == null || text.isEmpty) return null;
    return ProjectRationalTime.tryParse(text);
  }

  static String encodePlayhead(ProjectRationalTime? time) =>
      time == null ? '' : '${time.numerator}/${time.denominator}';

  /// What this tab remembered about where the person was.
  RememberedView get view => RememberedView(
    playhead: playheadTime,
    selectedClipId: selectedClipId,
    selectedTrackId: selectedTrackId,
    scrollPixels: scrollPixels,
    zoomPerMille: zoomPerMille,
  );

  /// The tab a live session becomes once the window remembers it.
  ///
  /// The project id comes from the shell's own read model rather than from the tab
  /// id: a tab is keyed by its path until a summary names the project, and the file
  /// records a project id because a path can be moved.
  factory RememberedTab.fromProject({
    required String projectId,
    required String path,
    ProjectRationalTime? playhead,
    String? selectedClipId,
    String? selectedTrackId,
  }) => RememberedTab(
    projectId: projectId,
    path: path,
    playhead: encodePlayhead(playhead),
    selectedClipId: selectedClipId,
    selectedTrackId: selectedTrackId,
  );
}

/// One remembered tab group.
///
/// A group is a label on a tab, not a container, so this carries no list of members:
/// the members are the tabs whose [RememberedTab.groupId] names it. That is what makes
/// deleting a group unable to lose a tab.
class RememberedGroup {
  const RememberedGroup({
    required this.id,
    required this.name,
    this.collapsed = false,
  });

  final String id;
  final String name;
  final bool collapsed;
}

/// What the window remembered: its tabs in order, and which one was in front.
class RememberedSession {
  const RememberedSession({
    this.tabs = const [],
    this.activeProjectId,
    this.groups = const [],
  });

  final List<RememberedTab> tabs;
  final String? activeProjectId;
  final List<RememberedGroup> groups;

  static const RememberedSession empty = RememberedSession();

  bool get isEmpty => tabs.isEmpty;
}

/// Where the tab list is kept between launches.
///
/// An interface rather than a class so a test can restore a workspace without a
/// plugin and a file system: the rules that decide whether a restore loses work are
/// worth testing on their own, and every rule here is one of those.
abstract interface class SessionStore {
  Future<RememberedSession> load();

  Future<void> save(RememberedSession session);

  /// A stream of external changes to the stored session, or `null` when the
  /// store cannot observe its backing storage (in-memory and host-backed
  /// stores have no file to watch).
  ///
  /// The shell used to poll `tabs.json` every 1.5 s on a timer; a file watch
  /// answers the same question when the browser (or another process) has
  /// replaced the file, without reading and decoding it on every tick. The
  /// stream emits once per observed change (coalescing write+rename pairs);
  /// the listener then reads the canonical row exactly as before.
  Stream<void>? watch();
}

/// Keeps the tab list in the app's support directory, through the Rust session model.
///
/// The format, the schema number and the validation all live in Rust
/// (`or_core::workspace_session`); this is the path and the mapping, not a second
/// description of what a session is. That matters because the model already refuses
/// a project twice in one window and already refuses a playhead with a zero
/// denominator — a Dart re-implementation would be a second place to get those wrong.
class PersistentSessionStore implements SessionStore {
  PersistentSessionStore({Future<Directory> Function()? supportDirectory})
    : _supportDirectory = supportDirectory ?? getApplicationSupportDirectory;

  final Future<Directory> Function() _supportDirectory;

  static const String fileName = 'tabs.json';
  static const String namesFileName = 'tabs.names.json';

  Future<String> _path() async =>
      '${(await _supportDirectory()).path}${Platform.pathSeparator}$fileName';

  Future<String> _namesPath() async =>
      '${(await _supportDirectory()).path}${Platform.pathSeparator}$namesFileName';

  Future<Map<String, String>> _loadNames() async {
    try {
      final file = File(await _namesPath());
      if (!file.existsSync()) return const {};
      final decoded = jsonDecode(await file.readAsString());
      if (decoded is! Map) return const {};
      return {
        for (final entry in decoded.entries)
          if (entry.key is String &&
              entry.value is String &&
              (entry.value as String).isNotEmpty)
            entry.key as String: entry.value as String,
      };
    } catch (_) {
      return const {};
    }
  }

  Future<void> _saveNames(RememberedSession session) async {
    try {
      final names = <String, String>{};
      for (final tab in session.tabs) {
        final name = tab.name;
        if (name != null && name.isNotEmpty) {
          names[tab.projectId] = name;
        }
      }
      final file = File(await _namesPath());
      final temp = File('${file.path}.tmp');
      await temp.writeAsString(jsonEncode(names), flush: true);
      await temp.rename(file.path);
    } catch (_) {
      // The names file is a convenience; a read-only support folder must not
      // stop the tab list itself from being saved.
    }
  }

  /// Watches the support directory for `tabs.json` changes.
  ///
  /// The canonical session is written atomically (temp file + rename), so
  /// watching the file itself loses the event on the rename and has to re-arm.
  /// Watching the parent directory instead sees the rename as a `MOVED_TO` /
  /// `moved` event naming `tabs.json` (and the temp file's events are ignored),
  /// so the stream survives any number of atomic writes.
  @override
  Stream<void>? watch() {
    try {
      return _watchDirectory();
    } catch (_) {
      return null;
    }
  }

  Stream<void> _watchDirectory() {
    final controller = StreamController<void>();
    Timer? debounce;
    StreamSubscription<FileSystemEvent>? subscription;
    Future<void> arm() async {
      final Directory directory;
      try {
        directory = await _supportDirectory();
        if (!await directory.exists()) await directory.create(recursive: true);
      } catch (_) {
        // No support directory: nothing to watch. The stream stays open so a
        // caller can listen without a null check; the shell's safety timer is
        // the fallback in that case.
        return;
      }
      if (controller.isClosed) return;
      final tabsSuffix = '${Platform.pathSeparator}$fileName';
      subscription = directory.watch().listen(
        (event) {
          // Only the canonical tab row matters here; the names file and the
          // temp file writes are part of a save the shell itself just made.
          // An atomic save is a rename: on Linux the watch reports the move
          // with `path` = temp name and `destination` = tabs.json, so the
          // destination is what decides.
          final movedOntoTabs =
              event is FileSystemMoveEvent &&
              (event.destination?.endsWith(tabsSuffix) ?? false);
          if (movedOntoTabs ||
              event.path.endsWith(tabsSuffix) ||
              event.path.endsWith('$tabsSuffix.tmp')) {
            debounce?.cancel();
            debounce = Timer(const Duration(milliseconds: 120), () {
              if (!controller.isClosed) controller.add(null);
            });
          }
        },
        onError: (Object error) {
          if (!controller.isClosed) controller.addError(error);
        },
        cancelOnError: false,
      );
    }

    controller.onListen = () {
      unawaited(arm());
    };
    controller.onCancel = () async {
      debounce?.cancel();
      debounce = null;
      await subscription?.cancel();
      subscription = null;
    };
    return controller.stream;
  }

  @override
  Future<RememberedSession> load() async {
    try {
      final remembered = await rust.loadWorkspaceSession(path: await _path());
      final names = await _loadNames();
      return RememberedSession(
        tabs: [
          for (final tab in remembered.tabs)
            RememberedTab(
              projectId: tab.projectId,
              path: tab.path,
              name: names[tab.projectId],
              playhead: tab.playhead.isEmpty ? null : tab.playhead,
              selectedClipId: tab.selectedClipId,
              selectedTrackId: tab.selectedTrackId,
              scrollPixels: tab.scrollPixels.toInt(),
              zoomPerMille: tab.zoomPerMille.toInt(),
              groupId: tab.groupId.isEmpty ? null : tab.groupId,
            ),
        ],
        activeProjectId: remembered.activeProjectId.isEmpty
            ? null
            : remembered.activeProjectId,
        groups: [
          for (final group in remembered.groups)
            RememberedGroup(
              id: group.id,
              name: group.name,
              collapsed: group.collapsed,
            ),
        ],
      );
    } catch (_) {
      // A tab list is a convenience, never a source of truth: a broken one costs a
      // person their tab row, and pretending the window failed to start would cost
      // them the application.
      return RememberedSession.empty;
    }
  }

  @override
  Future<void> save(RememberedSession session) async {
    try {
      await rust.saveWorkspaceSession(
        path: await _path(),
        tabs: [
          for (final tab in session.tabs)
            rust.RememberedTab(
              projectId: tab.projectId,
              path: tab.path,
              playhead: RememberedTab.encodePlayhead(tab.playheadTime),
              selectedClipId: tab.selectedClipId,
              selectedTrackId: tab.selectedTrackId,
              scrollPixels: rustI64(tab.scrollPixels),
              zoomPerMille: rustI64(tab.zoomPerMille),
              groupId: tab.groupId ?? '',
            ),
        ],
        activeProjectId: session.activeProjectId ?? '',
        groups: [
          for (final group in session.groups)
            rust.RememberedGroup(
              id: group.id,
              name: group.name,
              collapsed: group.collapsed,
            ),
        ],
      );
      await _saveNames(session);
    } catch (_) {
      // A window that cannot write its tab list must still close cleanly, and a
      // project that cannot be saved says so through its own path.
    }
  }
}

/// In-memory store for tests and for a build with no writable directory.
class MemorySessionStore implements SessionStore {
  MemorySessionStore([this.session = RememberedSession.empty]);

  RememberedSession session;
  int saves = 0;

  /// Held open to make a restore slow, which is how a lane reproduces the window
  /// between "the launch started restoring" and "the restore finished".
  Completer<void>? loadGate;

  @override
  Future<RememberedSession> load() async {
    final gate = loadGate;
    if (gate != null) await gate.future;
    return session;
  }

  @override
  Future<void> save(RememberedSession session) async {
    this.session = session;
    saves++;
  }

  @override
  Stream<void>? watch() => null;
}

/// The view a remembered tab carried, for a shell that wants to re-apply it.
///
/// Kept separate from [RememberedTab.playheadTime] because a restore has two
/// independent promises: the tab row comes back, and the place inside each tab comes
/// back. A shell that can do only the first still owes the person the second, and
/// keeping them apart is what makes that visible rather than implied.
class RememberedView {
  const RememberedView({
    this.playhead,
    this.selectedClipId,
    this.selectedTrackId,
    this.scrollPixels = 0,
    this.zoomPerMille = 0,
  });

  final ProjectRationalTime? playhead;
  final String? selectedClipId;
  final String? selectedTrackId;
  final int scrollPixels;
  final int zoomPerMille;

  /// True when the tab remembered nothing worth re-applying.
  bool get isEmpty =>
      playhead == null &&
      (selectedClipId == null || selectedClipId!.isEmpty) &&
      (selectedTrackId == null || selectedTrackId!.isEmpty) &&
      scrollPixels == 0 &&
      zoomPerMille == 0;
}

/// The tab list to remember, given the project id each path is known by.
///
/// The ids come from a callback rather than from the tabs themselves because a tab
/// is keyed by its PATH until a summary arrives, and a file records a project id
/// because a project can be moved or copied. A path with no known id is skipped
/// rather than guessed: restoring a tab whose id is a path would fail on the next
/// launch, and a restore that half-works is worse than one that opens fewer tabs.
RememberedSession rememberedFrom(
  ProjectTabs tabs, {
  required String? Function(String path) projectIdFor,
  ProjectRationalTime? Function(String path)? playheadFor,

  /// How the tab's timeline was zoomed and scrolled, in the model's own units.
  ///
  /// Per-mille for the zoom and pixels for the offset, which is what `TabViewState`
  /// stores. A callback rather than a field on a tab for the same reason the other
  /// two are: only the tab in front has a live panel to ask.
  ({double zoom, double scrollPixels})? Function(String path)? viewFor,
  String? Function(String path)? selectedClipIdFor,
}) {
  final remembered = <RememberedTab>[];
  String? activeProjectId;
  for (final tab in tabs.tabs) {
    final id = projectIdFor(tab.path);
    if (id == null || id.isEmpty) continue;
    // The playhead is recorded HERE because this is the only place the row is
    // built: `RememberedTab.fromProject` could carry one and had no caller, so a
    // remembered tab came back at the start of the project however far the person
    // had watched. `playheadFor` is a callback rather than a field on a tab for the
    // same reason `projectIdFor` is: a tab knows its session, not its view, and
    // asking the session at save time is what makes the value the CURRENT one.
    final view = viewFor?.call(tab.path);
    remembered.add(
      RememberedTab(
        projectId: id,
        path: tab.path,
        name: tab.name,
        playhead: RememberedTab.encodePlayhead(playheadFor?.call(tab.path)),
        selectedClipId: selectedClipIdFor?.call(tab.path),
        // Rounded to the nearest thousandth of a fit and stored as a whole
        // per-mille, because that is the unit the session model validates: a
        // fractional value would be a second way to say the same thing.
        scrollPixels: view == null ? 0 : view.scrollPixels.round(),
        zoomPerMille: view == null ? 0 : (view.zoom * 1000).round(),
        groupId: tab.groupId,
      ),
    );
    if (tab.id == tabs.activeId) activeProjectId = id;
  }
  return RememberedSession(
    tabs: remembered,
    activeProjectId: activeProjectId,
    // Only the groups some remembered tab still names: a group whose tabs were all
    // skipped (a project moved away) would come back as an empty heading.
    groups: [
      for (final group in tabs.groups)
        if (remembered.any((tab) => tab.groupId == group.id))
          RememberedGroup(
            id: group.id,
            name: group.name,
            collapsed: group.collapsed,
          ),
    ],
  );
}
