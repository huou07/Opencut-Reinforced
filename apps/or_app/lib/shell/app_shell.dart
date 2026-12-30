import 'dart:async';
import 'dart:convert';
import 'dart:io';
import 'dart:ui';

import 'package:flutter/foundation.dart';
import 'package:flutter/material.dart';

import '../design/or_colors.dart';
import '../design/or_typography.dart';

import 'package:flutter/services.dart';
import 'package:path_provider/path_provider.dart';
import 'package:or_viewer_texture/or_viewer_texture.dart';
import 'package:or_app_bridge/or_app_bridge.dart' as rust;

import '../core_gateway.dart';
import '../library/creative_direction_store.dart';
import '../library/creative_directions.dart';
import '../library/agent_edit_plan.dart';
import '../library/edit_styles.dart';
import '../library/project_templates.dart';
import '../library/sound_library.dart';
import '../library/asset_bytes_write.dart';
import '../library/catalogue_bytes.dart';
import '../production/speech_model_choice.dart';
import '../library/text_presets.dart';
import '../design/or_spacing.dart';
import '../production/editor_settings.dart';
import '../production/editor_settings_factory.dart';
import '../updates/machine_profile.dart';
import '../updates/github_release.dart';
import '../updates/resource_center.dart';
import '../updates/system_check.dart';
import '../project/export_capability.dart';
import '../project/export_profile.dart';
import '../support/byte_size.dart';
import '../support/file_name.dart';
import '../support/timeline_labels.dart';
import '../support/browser_download_stub.dart'
    if (dart.library.js_interop) '../support/browser_download_web.dart';
import '../support/browser_file_picker_stub.dart'
    if (dart.library.js_interop) '../support/browser_file_picker_web.dart';
import '../support/page_follow_stub.dart'
    if (dart.library.js_interop) '../support/page_follow_web.dart';
import '../support/host_platform.dart';
import '../support/uuid_v4.dart';
import '../project/project_file_picker.dart';
import '../project/recent_projects.dart';
import '../project/duplicate_route.dart';
import '../project/project_gateway.dart';
import '../project/remote_project_gateway.dart';
import 'host_project_dialog.dart';
import 'host_project_path_dialog.dart';
import '../project/web_files.dart';
import '../project/web_media_import.dart';
import '../project/audio_bus_level.dart';
import '../project/gif_conversion.dart';
import '../screens/gif_convert_dialog.dart';
import '../project/web_upload.dart';
import '../project/source_path.dart';
import '../project/timeline_clip_clipboard.dart';
import '../screens/sequence_contents_panel.dart';
import '../screens/sequence_name_dialog.dart';
import '../screens/sequence_output_dialog.dart';
import '../screens/title_text_dialog.dart';
import '../production/audio_tool_flows.dart';
import '../production/media_import_flow.dart';
import '../production/media_artifact_mailbox.dart';
import '../production/media_preview_publisher.dart';
import '../production/media_preview_plan.dart';
import '../production/media_preview_queue.dart';
import '../production/media_preview_reader.dart';
import '../production/media_preview_kinds.dart';
import '../production/delivery_memory.dart';
import '../production/welcome_store.dart';
import '../screens/creative_direction_editor_dialog.dart';
import '../screens/edit_style_plan_dialog.dart';
import '../screens/editor_shell_preview_screen.dart';
import '../screens/editor_timeline_dialogs.dart';
import '../library/template_previews.dart';
import '../screens/library_screen.dart';
import '../screens/home_screen.dart';
import '../screens/projects_screen.dart';
import '../screens/workspace_panel.dart';
import '../screens/settings_screen.dart';
import '../screens/web_download_dialog.dart';
import '../screens/web_files_screen.dart';
import '../assistant/assistant_controller.dart';
import '../widgets/or_widgets.dart';
import 'app_navigation.dart';
import 'job_center.dart';
import 'project_tab_strip.dart';
import 'project_tabs.dart';
import 'session_restore.dart';
import 'session_store_factory.dart';
import 'platform_menus.dart';
import 'or_shortcuts.dart';
import 'app_top_bar.dart';
import '../screens/agent_plan_dialog.dart';
import 'command_palette.dart';
import 'shortcut_sheet.dart';
import 'autosave_controller.dart';
import '../project/project_diagnostics.dart';
import '../project/project_error_message.dart';
import '../project/timeline_drop.dart';
import 'project_recovery.dart';
import 'project_recovery_dialogs.dart';
import 'export_dialog_parts.dart';
import 'export_flow.dart';
import 'export_queue.dart';
import 'export_status_queue.dart';
import 'batch_export_dialog.dart';
import 'caption_import_dialog.dart';
import 'speech_model_messages.dart';
import 'motion_materialize_dialog.dart';
import '../motion/motion_insert_log.dart';

const _mediaPageSize = 50;
const _timelineClipPageSize = 100;
const _timelineMarkerPageSize = 100;
const _maxActiveMediaPreviewRequests = 8;
const _autosaveInterval = Duration(seconds: 30);

/// Registers one Android media source for import, retrying a request that lost a race.
///
/// Registration is additive and idempotent, so a request that lost a race is worth one
/// retry. The plugin bumps a binding epoch on every preview and registration request,
/// and any *newer* request invalidates an in-flight one with `STALE_PREVIEW_REQUEST`:
/// importing several documents in a row refreshes previews between them, so the next
/// document's registration could be invalidated by that refresh and the document was
/// then skipped. The Android SAF journey saw exactly that -- three selected documents,
/// two imports, and no error the user could act on. The epoch guard itself is
/// untouched; only the client's reaction to a stale refusal changes.
///
/// Returns `null` on success, or the message to report.
Future<String?> registerAndroidMediaSource(
  String source, {
  required Future<bool> Function(String source) register,
  int staleRetries = 2,
}) async {
  var staleAttempts = 0;
  while (true) {
    try {
      if (await register(source)) return null;
      return 'Android media access could not be opened.';
    } on PlatformException catch (error) {
      if (error.code == 'STALE_PREVIEW_REQUEST' &&
          staleAttempts < staleRetries) {
        staleAttempts++;
        continue;
      }
      return error.message ?? 'Android media access is unavailable.';
    } on MissingPluginException {
      return 'Android media access is unavailable.';
    }
  }
}

class AppShell extends StatefulWidget {
  const AppShell({
    super.key,
    required this.gateway,
    required this.projectGateway,
    required this.projectFilePicker,
    required this.recentProjectStore,
    this.audioCleanupDirectory,
    this.soundLibraryDirectory,
    this.welcomeStore,
    this.assistantController,
    this.initialProjectPath,
    this.editorSettingsStore,
    this.exportCapabilityCache,
    this.templatePreviews,
    this.sessionStore,
    this.deliveryMemoryStore,
    this.deliveryProbe = deliveryLooksReusable,
    this.workspaceRoot = workspaceForProjectPath,
    this.workspaceReader = readWorkspaceFromBridge,
    this.catalogueLookup = catalogueEntryForFile,
    this.resourceCenterService = const ResourceCenterService(),
  });

  /// Installs the speech runtime from the caption dialog when the packaged
  /// runtime is missing; injectable so a widget lane does not download.
  final ResourceCenterService resourceCenterService;

  /// Asks which catalogue entry a file's own bytes are.
  ///
  /// Injected for the same reason as [workspaceReader]: a widget lane describes a
  /// replacement without writing the bytes of a bundled sound to disk, and a build
  /// whose catalogue cannot be read answers null from here rather than at every
  /// caller. Production passes the real lookup, which hashes the file.
  final Future<CatalogueMatch?> Function(String path) catalogueLookup;

  /// Reads a workspace folder. Injected so a widget lane can describe a series
  /// without a real bridge, and so the shell keeps one place that knows the bridge.
  final Future<WorkspaceReadResult> Function(String root) workspaceReader;

  /// Finds the workspace folder a project belongs to, or null when it has none.
  ///
  /// Injected so a widget lane can describe a series without writing folders to a
  /// temporary directory, and so a build that has no filesystem (a web preview) can
  /// pass a function that always answers null instead of throwing on every open.
  final String? Function(String projectPath) workspaceRoot;

  final CoreGateway gateway;
  final ProjectGateway projectGateway;
  final ProjectFilePicker projectFilePicker;
  final RecentProjectStore recentProjectStore;

  /// Where the window remembers its open tabs between launches.
  ///
  /// Injected so a test can restore a workspace without a plugin, and so a build
  /// with no writable directory can say so by passing nothing.
  final SessionStore? sessionStore;

  /// Where cleaned audio is written. Injectable so a test does not need a plugin.
  final Future<Directory> Function()? audioCleanupDirectory;

  /// Where generated library sounds are written before import. Injectable for
  /// the same reason as [audioCleanupDirectory].
  final Future<Directory> Function()? soundLibraryDirectory;

  /// Remembers that the first-run panel was dismissed.
  final WelcomeStore? welcomeStore;

  /// Injectable so widget tests never spawn a harness process.
  final AssistantController? assistantController;

  /// A project to open when this window starts, named by the launcher.
  ///
  /// The remembered session is not consulted when this is set: an explicit path
  /// is a statement about what this launch is for (a host someone starts by
  /// hand, an agent run, a test harness), and honouring it must not depend on
  /// what the window last had open.
  final String? initialProjectPath;

  /// Editor preferences, shared by the export dialog and the editor. Injectable
  /// so a test decides the mode instead of reading the user's real file.
  final EditorSettingsStore? editorSettingsStore;

  /// Injected in tests so a build with no H.264 encoder can be described
  /// without a real engine.
  final ExportCapabilityCache? exportCapabilityCache;

  /// Injected in tests so opening the library never calls the renderer.
  final TemplatePreviews? templatePreviews;

  /// Where a project's last delivered sequence folder is remembered between
  /// launches.
  ///
  /// Injectable for the same reason as [sessionStore]: a widget lane must not read
  /// the person's real file, and a build with no writable directory can pass
  /// nothing and still export.
  final DeliveryMemoryStore? deliveryMemoryStore;

  /// Whether a remembered delivery folder still looks like one.
  ///
  /// Injected so a widget lane can describe a delivery without creating the folder
  /// and its plan sidecar, and so the shell has one place that asks.
  final Future<bool> Function(String path) deliveryProbe;

  @override
  State<AppShell> createState() => _AppShellState();
}

/// Shortcuts that are safe while a text field owns the keyboard.
///
/// Anything that types a character, moves the caret, deletes text or is a
/// standard text-editing command (undo, copy, paste) must stay out of this map:
/// a [Shortcuts] layer consumes a matched key before the focused field sees it,
/// so an action that merely no-ops is not enough.
const Map<ShortcutActivator, Intent> _alwaysShortcuts = {
  OrCommandActivator(LogicalKeyboardKey.keyK): OpenCommandPaletteIntent(),
  // The menu bar has printed ⌘N, ⌘O and ⌘, since it existed, and a menu
  // shortcut label is a picture rather than a binding (Flutter says so in
  // `MenuAnchor`: shortcuts are not handled automatically), so none of the
  // three chords did anything and the sheet's "Ctrl/⌘ N" was a promise the
  // app did not keep. They belong here, beside K, S and E: a command chord a
  // text field would never receive.
  OrCommandActivator(LogicalKeyboardKey.keyN): NewProjectIntent(),
  OrCommandActivator(LogicalKeyboardKey.keyO): OpenProjectIntent(),
  OrCommandActivator(LogicalKeyboardKey.comma): OpenSettingsIntent(),
  OrCommandActivator(LogicalKeyboardKey.keyS): SaveProjectIntent(),
  OrCommandActivator(LogicalKeyboardKey.keyS, shift: true):
      SaveProjectAsIntent(),
  OrCommandActivator(LogicalKeyboardKey.keyE): ExportProjectIntent(),
  OrCommandActivator(LogicalKeyboardKey.keyA, shift: true):
      ShowAssistantIntent(),
  OrCommandActivator(LogicalKeyboardKey.keyI): ImportMediaIntent(),
};

/// Editing verbs. They are installed only while no text field has focus.
const Map<ShortcutActivator, Intent> _editingShortcuts = {
  OrCommandActivator(LogicalKeyboardKey.keyZ): UndoProjectIntent(),
  OrCommandActivator(LogicalKeyboardKey.keyZ, shift: true): RedoProjectIntent(),
  SingleActivator(LogicalKeyboardKey.space): PlayPausePreviewIntent(),
  SingleActivator(LogicalKeyboardKey.arrowLeft): SeekPreviewIntent(-1),
  SingleActivator(LogicalKeyboardKey.arrowRight): SeekPreviewIntent(1),
  SingleActivator(LogicalKeyboardKey.arrowLeft, shift: true):
      StepPreviewFrameIntent(true),
  SingleActivator(LogicalKeyboardKey.arrowRight, shift: true):
      StepPreviewFrameIntent(false),
  SingleActivator(LogicalKeyboardKey.bracketLeft): SeekPreviewIntent(-5),
  SingleActivator(LogicalKeyboardKey.bracketRight): SeekPreviewIntent(5),
  SingleActivator(LogicalKeyboardKey.comma): StepPreviewFrameIntent(true),
  SingleActivator(LogicalKeyboardKey.period): StepPreviewFrameIntent(false),
  SingleActivator(LogicalKeyboardKey.equal): ZoomTimelineIntent(1.25),
  SingleActivator(LogicalKeyboardKey.numpadAdd): ZoomTimelineIntent(1.25),
  SingleActivator(LogicalKeyboardKey.minus): ZoomTimelineIntent(0.8),
  SingleActivator(LogicalKeyboardKey.numpadSubtract): ZoomTimelineIntent(0.8),
  SingleActivator(LogicalKeyboardKey.f5): FitTimelineIntent(),
  // Both forms, because the sheet prints "Ctrl/⌘ ⇧ I" and the guide prints
  // "Shift+I": the bare form is the one that always worked, and a command form
  // a person is told to press must also work rather than leave the chord dead.
  SingleActivator(LogicalKeyboardKey.keyI, shift: true): ImportFolderIntent(),
  OrCommandActivator(LogicalKeyboardKey.keyI, shift: true):
      ImportFolderIntent(),
  OrCommandActivator(LogicalKeyboardKey.keyD): DuplicateTimelineClipIntent(),
  SingleActivator(LogicalKeyboardKey.delete): DeleteTimelineClipIntent(),
  SingleActivator(LogicalKeyboardKey.backspace): DeleteTimelineClipIntent(),
  SingleActivator(LogicalKeyboardKey.escape): ClearTimelineSelectionIntent(),
  // Editing verbs. `S` and the command form of `B` both split, so a
  // CapCut-style single key and the broadcast-editor shortcut agree.
  SingleActivator(LogicalKeyboardKey.keyS): SplitClipIntent(),
  OrCommandActivator(LogicalKeyboardKey.keyB): SplitClipIntent(),
  // Blade mode is a mode, not a one-shot command: `C` arms the pointer and
  // `V` puts it back. Both are plain letters, so they stop at a focused text
  // field like the rest of the editing verbs.
  OrCommandActivator(LogicalKeyboardKey.keyC): CopyClipIntent(),
  OrCommandActivator(LogicalKeyboardKey.keyV): PasteClipIntent(),
  SingleActivator(LogicalKeyboardKey.keyC): SetBladeModeIntent(true),
  SingleActivator(LogicalKeyboardKey.keyV): SetBladeModeIntent(false),
  SingleActivator(LogicalKeyboardKey.delete, shift: true):
      RippleDeleteClipIntent(),
  SingleActivator(LogicalKeyboardKey.keyM): AddMarkerIntent(),
  SingleActivator(LogicalKeyboardKey.keyA): StaggerTimelineSelectionIntent(),
  // Guides are a viewing aid, so the shortcut sits with the other editing
  // verbs and stays out of text fields: `G` types a letter in a title field.
  SingleActivator(LogicalKeyboardKey.keyG): ToggleGuidesIntent(),
  // `M` already adds a marker, so placing the mask takes the modified form.
  SingleActivator(LogicalKeyboardKey.keyM, shift: true): MaskEditingIntent(),
  // `P` is unclaimed, and the pin is the one overlay whose letter is its own
  // name. It stays an editing verb, so typing a title still types a `P`.
  SingleActivator(LogicalKeyboardKey.keyP): CornerPinEditingIntent(),
  // `?` is Shift+/ on every desktop layout: the logical key stays slash and
  // the character is what turns into `?`, so the binding is slash plus shift —
  // binding `question` would never fire on a real keyboard. The command form is
  // what a menu would offer. Both stay out of text fields.
  SingleActivator(LogicalKeyboardKey.slash, shift: true):
      ShowShortcutSheetIntent(),
  OrCommandActivator(LogicalKeyboardKey.slash): ShowShortcutSheetIntent(),
  SingleActivator(LogicalKeyboardKey.digit1): SelectToolIntent('Media'),
  SingleActivator(LogicalKeyboardKey.digit2): SelectToolIntent('Text'),
  SingleActivator(LogicalKeyboardKey.digit3): SelectToolIntent('Audio'),
  SingleActivator(LogicalKeyboardKey.digit4): SelectToolIntent('Motion'),
  // Alt + arrows nudge the selected clip inside the frame. Plain arrows stay
  // on the playhead, which is the more frequent verb.
  SingleActivator(LogicalKeyboardKey.arrowLeft, alt: true):
      NudgeSelectedClipIntent(-10, 0),
  SingleActivator(LogicalKeyboardKey.arrowRight, alt: true):
      NudgeSelectedClipIntent(10, 0),
  SingleActivator(LogicalKeyboardKey.arrowUp, alt: true):
      NudgeSelectedClipIntent(0, 10),
  SingleActivator(LogicalKeyboardKey.arrowDown, alt: true):
      NudgeSelectedClipIntent(0, -10),
};

/// The shell's key map for the current focus owner.
///
/// The split exists because [Shortcuts] resolves before the focused text field:
/// an editor verb that merely checks focus inside its action still swallows the
/// keystroke, which broke typing, Backspace, Space and copy/paste.
///
/// [shellRouteIsCurrent] is the same class of defect one layer up. Key dispatch
/// walks up the focus tree, so a [Shortcuts] map below a pushed route's modal
/// scope matches a key before that route's own bindings do. Flutter installs
/// `escape` -> [DismissIntent] at the app root and the dismiss action for a
/// modal route inside that route's `_ModalScope`; while the shell is not the
/// current route, its `escape` -> [ClearTimelineSelectionIntent] won the key
/// first, so a dialog could not be dismissed with Escape at all. The shell must
/// only claim the key while its own route owns the keyboard: when a dialog is
/// pushed the binding is absent, the shell's clear-selection action no-ops, and
/// the key falls through to the modal route that actually wants it.
@visibleForTesting
Map<ShortcutActivator, Intent> orShellShortcuts({
  required bool textInputFocused,
  bool shellRouteIsCurrent = true,
}) {
  final shortcuts = <ShortcutActivator, Intent>{..._alwaysShortcuts};
  if (!textInputFocused) shortcuts.addAll(_editingShortcuts);
  if (!shellRouteIsCurrent) {
    shortcuts.removeWhere(
      (activator, _) =>
          activator is SingleActivator &&
          activator.trigger == LogicalKeyboardKey.escape,
    );
  }
  return shortcuts;
}

/// Keeps the shell's global shortcuts away from focused text fields and IME
/// composition even if the focus-change rebuild has not landed yet.
class _GuardedShellShortcutManager extends ShortcutManager {
  @override
  KeyEventResult handleKeypress(BuildContext context, KeyEvent event) {
    if (event.logicalKey == LogicalKeyboardKey.process) {
      return KeyEventResult.ignored;
    }
    if (orTextFieldHasFocus()) return KeyEventResult.ignored;
    return super.handleKeypress(context, event);
  }
}

class _AppShellState extends State<AppShell> {
  late final AssistantController _assistant =
      widget.assistantController ?? AssistantController();
  bool _ownsAssistant = false;
  bool _assistantSyncScheduled = false;
  AppDestination _destination = AppDestination.home;
  SettingsSection _settingsInitialSection = SettingsSection.appearance;
  LibraryTab _libraryInitialTab = LibraryTab.templates;
  CreativeDirectionStore? _directionStore;
  List<CreativeDirection> _myDirections = const [];
  bool _welcomeLoaded = false;
  bool _welcomeDismissed = false;
  Timer? _welcomeDeadline;
  late final WelcomeStore _welcomeStore = widget.welcomeStore ?? WelcomeStore();
  HostFacts? _hostFacts;
  ExportCapability? _capability;
  late final EditorSettingsStore _editorSettingsStore =
      widget.editorSettingsStore ?? defaultEditorSettingsStore();
  late final ExportCapabilityCache _exportCapability =
      widget.exportCapabilityCache ?? ExportCapabilityCache();
  late final TemplatePreviews _templatePreviews =
      widget.templatePreviews ?? MotionTemplatePreviews();
  ProjectSessionHandle? _activeSession;
  ProjectReadModel? _activeProject;

  /// The last code-to-video request the dialog submitted, so the imported media
  /// item can record which source produced it.
  MotionMaterializeRequest? _lastMotionRequest;

  /// The open projects, in the order the person arranged them.
  ///
  /// The shell used to hold exactly one session, so opening a second project
  /// replaced the first and nothing could answer "is *this* one unsaved". The tab
  /// list is the model that answers it; `_activeSession` remains the editor's own
  /// handle and always mirrors the active tab, so the 100-odd places that read it
  /// keep working without each of them learning about tabs.
  ProjectTabs _tabs = ProjectTabs.empty;

  /// The project each open path is known by, so a remembered row can name projects
  /// rather than files. A tab is keyed by its path until a summary arrives, and the
  /// session file records an id because a path can be moved.
  final Map<String, String> _projectIdsByPath = {};

  /// The workspace the open project belongs to, if any.
  ///
  /// Kept beside the project rather than inside it: the workspace is what several
  /// projects share, and a series lead looking at one episode should still see the
  /// series. Discovered by walking up from the project's own path
  /// ([workspaceRootFor]) because nothing in the project file says where its series
  /// root is, and asking the person to pick the folder again would be a step the
  /// layout already answers.
  WorkspaceTree? _workspaceTree;
  List<String> _workspaceFindings = const [];
  String? _workspaceError;
  bool _workspaceLoading = false;

  /// Where each open tab's playhead is, so closing and reopening the window returns
  /// the person to the same place.
  ///
  /// Held here rather than read from the preview at save time because a save can
  /// happen while no preview is running: a tab that was never played in this session
  /// still has a place, and it is the one the file said.
  final Map<String, ProjectRationalTime?> _rememberedPlayheads = {};

  /// Each tab's own timeline zoom and scroll.
  ///
  /// The live panel only exists for the tab in front, so a switch has to read
  /// the outgoing view and put the incoming one back or two tabs trade a
  /// timeline position neither person chose.
  final Map<String, ({double zoom, double scrollPixels})> _timelineViews = {};

  /// Each tab's selected clip, kept across switches so one project never shows
  /// another project's selection.
  final Map<String, String> _selectedClipsByPath = {};

  /// Where the tab row is kept between launches.
  ///
  /// The injected store when a test supplies one, else the real one. A restore that
  /// cannot read its file simply finds nothing, which is the first launch and not a
  /// failure: a window must open even when its convenience index is unreadable.
  SessionStore get _sessionStore =>
      widget.sessionStore ?? defaultSessionStore();

  /// Set once a restore has STARTED, so it is attempted once.
  bool _sessionRestoreAttempted = false;

  /// Set once a restore has FINISHED, so a save never runs while one is in flight.
  ///
  /// The two flags cannot be one. Attempting and completing are different moments: a
  /// restore that is still reading the file leaves the tab row empty, and a save in
  /// that window would write the empty row over the one being read. The distinction
  /// is the whole guard, and a lane holds it down by holding the store's load open.
  bool _sessionRestored = false;

  /// Set while a desktop write of the workspace tab row is in flight, so the
  /// shared-workspace watcher never reads the pre-write canonical row and moves
  /// the window backwards.
  bool _sessionWriteInFlight = false;
  DateTime? _lastSessionWriteAt;
  Timer? _workspaceSyncTimer;
  StreamSubscription<void>? _workspaceWatchSubscription;
  bool _workspaceSyncing = false;
  String _recentProjectsSignature = '';
  HostFilesClient? _webFilesClient;
  WebUploadController? _webUploads;
  StreamSubscription<Map<String, Object?>>? _webWorkspaceSubscription;
  Timer? _webWorkspaceDebounce;
  bool _webWorkspaceSyncing = false;

  /// Reopens the row the window had when it last closed.
  ///
  /// Restoring is automatic because the tab strip promised it: a row of tabs that
  /// exists only in memory is a row of tabs a person cannot rely on. Reopening is
  /// also the safest thing to do, because a file is re-read from disk rather than
  /// reconstructed from a remembered copy — a project that changed while the window
  /// was closed comes back as it is now, not as it was.
  ///
  /// A tab whose file no longer opens is skipped rather than aborting the restore:
  /// one moved project must not cost the other tabs.
  /// Finds and reads the workspace the active project belongs to.
  ///
  /// Called when a project opens, not when the Projects screen is first drawn: the
  /// only thing that can tell us where the series root is is the project's own path.
  /// A project that belongs to no workspace leaves the tree null, which is how the
  /// panel knows to draw nothing.
  Future<void> _loadWorkspaceFor(String path) async {
    final root = widget.workspaceRoot(path);
    if (root == null) {
      if (!mounted) return;
      if (_workspaceTree == null && _workspaceError == null) return;
      setState(() {
        _workspaceTree = null;
        _workspaceFindings = const [];
        _workspaceError = null;
        _workspaceLoading = false;
      });
      return;
    }
    if (!mounted) return;
    setState(() {
      _workspaceLoading = true;
      _workspaceError = null;
    });
    try {
      final read = await widget.workspaceReader(root);
      if (!mounted || _activeProjectPath != path) return;
      setState(() {
        _workspaceTree = read.tree;
        _workspaceFindings = read.findings;
        _workspaceLoading = false;
      });
    } catch (error) {
      if (!mounted || _activeProjectPath != path) return;
      setState(() {
        _workspaceTree = null;
        _workspaceFindings = const [];
        _workspaceLoading = false;
        // Reading a workspace is a convenience beside the editor, so a broken one
        // reports itself without costing the project that opened it. It goes through
        // the translator because the reader answers `Result<_, ProjectBridgeError>`:
        // interpolating the thrown error printed `Instance of 'ProjectBridgeError'`
        // and nothing else, losing the code and the message together.
        _workspaceError = 'Series: ${failureSentence(error)}';
      });
    }
  }

  /// Opens one project of the workspace the active project belongs to.
  ///
  /// Paths come from the manifest and are relative to it, so they are joined to the
  /// workspace root here rather than stored absolute: that is what makes a workspace
  /// movable, and it means the panel can never claim a path the manifest does not.
  Future<void> _openWorkspaceProject(WorkspaceProjectItem item) async {
    final tree = _workspaceTree;
    if (tree == null) return;
    final separator = tree.root.contains('\\') && !tree.root.contains('/')
        ? '\\'
        : '/';
    final path =
        '${tree.root}$separator${item.path.replaceAll('/', separator)}';
    if (path == _activeProjectPath) {
      _select(AppDestination.editorPreview);
      return;
    }
    await _openProjectPath(path);
  }

  /// Settles a pending recovery checkpoint the way the launcher asked.
  ///
  /// A host someone starts by hand — a headless test host, an agent run — has
  /// nobody to answer the recovery dialog, and that dialog used to be able to
  /// hold the launch (and therefore the browser surface) shut indefinitely.
  /// `OR_RECOVERY=apply` takes the checkpoint, `OR_RECOVERY=discard` throws it
  /// away; unset or any other value leaves the question to the person, which is
  /// the only right answer when someone is there to answer it.
  Future<void> _settleLaunchRecovery(String path) async {
    if (kIsWeb) return;
    final policy = Platform.environment['OR_RECOVERY']?.toLowerCase();
    if (policy != 'apply' && policy != 'discard') return;
    final ProjectRecoveryInspection inspection = await widget.projectGateway
        .inspectRecovery(path);
    if (inspection.kind != ProjectRecoveryKind.candidate) return;
    if (policy == 'apply') {
      await widget.projectGateway.applyRecovery(path);
    } else {
      await widget.projectGateway.discardRecovery(path);
    }
  }

  /// Opens the project the launcher named, if the window was started with one.
  Future<void> _openInitialProject() async {
    final path = widget.initialProjectPath;
    if (path == null || path.isEmpty) return;
    try {
      await _settleLaunchRecovery(path);
      await _openProjectPath(path);
    } on ProjectGatewayException catch (error) {
      // A launch path that cannot open must not take the window down with it:
      // the workspace is still a usable place to start from, and the reason
      // belongs where the person looks next, not in a silent crash.
      if (mounted) {
        _projectNoticeTimer?.cancel();
        setState(() {
          _projectNotice = projectErrorMessage(error);
        });
        _projectNoticeTimer?.cancel();
        _projectNoticeTimer = Timer(const Duration(seconds: 8), () {
          if (mounted) setState(() => _projectNotice = null);
        });
      }
    }
  }

  Future<void> _restoreSession() async {
    if (_sessionRestoreAttempted) return;
    _sessionRestoreAttempted = true;
    RememberedSession remembered;
    try {
      remembered = await _sessionStore.load();
    } catch (_) {
      _sessionRestored = true;
      return;
    }
    if (!mounted || remembered.isEmpty) {
      _sessionRestored = true;
      return;
    }
    // `_sessionRestored` stays false until every tab has been tried: a
    // save while this loop is partway through would overwrite the remembered
    // row with only the tabs restored so far.
    // The groups come back FIRST, before the tabs that name them: a tab is drawn as
    // grouped only when its group exists, so restoring them the other way round would
    // draw a flat strip that becomes grouped on the next mutation.
    if (remembered.groups.isNotEmpty) {
      setState(() {
        _tabs = ProjectTabs(
          tabs: _tabs.tabs,
          activeId: _tabs.activeId,
          groups: [
            for (final group in remembered.groups)
              ProjectTabGroup(
                id: group.id,
                name: group.name,
                collapsed: group.collapsed,
              ),
          ],
        );
      });
    }
    for (final tab in remembered.tabs) {
      // A path that no longer opens is skipped with a notice rather than aborting
      // the restore: one moved project must not cost the other tabs.
      try {
        final hostProject = tab.path.startsWith('host://');
        if (!hostProject) {
          // A recovery checkpoint makes openProject refuse, and the old restore
          // treated that as a moved file and silently dropped the tab. Ask the
          // same question an interactive open asks so Recover keeps the tab.
          RecoveryPreparation recovery;
          try {
            recovery = await _prepareRecovery(tab.path);
          } catch (_) {
            recovery = const RecoveryPreparation(proceed: true);
          }
          if (!recovery.proceed || !mounted) continue;
          final resolved = await _resolveRecovery(tab.path, recovery);
          if (!resolved.proceed || !mounted) continue;
          if (resolved.notice != null) {
            setState(() => _projectNotice = resolved.notice);
          }
        }
        // A host project opened from bytes has no file path on disk; attaching
        // with the empty path asks the host for whatever project it has open.
        final gateway = widget.projectGateway;
        final session =
            kIsWeb &&
                gateway is RemoteProjectGateway &&
                tab.projectInstanceId != null &&
                tab.projectInstanceId!.isNotEmpty
            ? gateway.adoptOpenProject(
                projectId: tab.projectId,
                projectInstanceId: tab.projectInstanceId!,
                path: tab.path,
                name: tab.name ?? '',
              )
            : await gateway.openProject(hostProject ? '' : tab.path);
        if (!mounted) return;
        _projectIdsByPath[tab.path] = tab.projectId;
        if (tab.selectedClipId != null && tab.selectedClipId!.isNotEmpty) {
          _selectedClipsByPath[tab.path] = tab.selectedClipId!;
        }
        final view = tab.view;
        if (view.zoomPerMille > 0) {
          _timelineViews[tab.path] = (
            zoom: view.zoomPerMille / 1000.0,
            scrollPixels: view.scrollPixels.toDouble(),
          );
        }
        if (view.playhead != null &&
            view.playhead!.compareTo(ProjectRationalTime(BigInt.zero, 1)) > 0) {
          _rememberedPlayheads[tab.path] = view.playhead;
        }
        setState(() {
          _tabs = _tabs.open(
            ProjectTab(
              id: tab.path,
              path: tab.path,
              name: tab.name,
              session: session,
              groupId: tab.groupId,
            ),
          );
        });
      } catch (_) {
        continue;
      }
    }
    // The tab that was in front is brought forward if it survived; otherwise the
    // first restored tab is activated instead of leaving the strip with an active
    // id and no live editor behind it.
    var activePath = remembered.tabs
        .where((tab) => tab.projectId == remembered.activeProjectId)
        .map((tab) => tab.path)
        .firstOrNull;
    if (activePath == null || _tabs.tabForPath(activePath) == null) {
      activePath = _tabs.tabs.firstOrNull?.path;
    }
    if (activePath != null && mounted && _tabs.tabForPath(activePath) != null) {
      await _activateTab(activePath);
      // The place inside the tab comes back through the same channel an
      // illustration insert uses: a seek the editor applies once its project is in
      // front. Rebuilding that mechanism for a restore would be a second path for
      // one request, and the two would drift.
      await _applyRememberedView(activePath, remembered);
    }
    _sessionRestored = true;
  }

  /// Moves the playhead to where a remembered tab left it.
  ///
  /// The selection is restored separately by `_applyRememberedSelection`, after
  /// the tab's clip pages load; keeping the two apart lets a short project still
  /// restore its playhead when the remembered clip was deleted.
  Future<void> _applyRememberedView(
    String path,
    RememberedSession remembered,
  ) async {
    final tab = remembered.tabs.where((tab) => tab.path == path).firstOrNull;
    // The view is restored BEFORE the playhead is considered, and separately from
    // it: a tab whose row carries a zoom and no playhead still left the timeline
    // somewhere, and nesting this under the playhead's early return threw that away.
    _applyRememberedTimelineView(tab?.view);
    await _restoreTabPlayhead(tab?.view.playhead);
  }

  Future<void> _restoreTabPlayhead(ProjectRationalTime? playhead) async {
    if (playhead == null) return;
    final session = _activeSession;
    final project = _activeProject;
    if (session == null || project == null) return;
    if (playhead.compareTo(ProjectRationalTime(BigInt.zero, 1)) <= 0) {
      return;
    }
    // Past the end is not where anybody was looking: a project that got shorter
    // while the window was closed would otherwise ask the viewer to seek outside
    // itself.
    final end = await _previewContentEnd(session);
    if (end != null && playhead.compareTo(end) > 0) return;
    if (!mounted || !identical(session, _activeSession)) return;
    setState(() {
      _pendingPreviewSeek = playhead;
      _pendingPreviewSeekInstance = project.projectInstanceId;
    });
  }

  /// Puts the timeline back at the zoom and scroll a tab's row recorded.
  ///
  /// A post-frame callback because a scroll offset means nothing until the timeline
  /// has laid out, and [zoomPerMille] zero means the row predates this field being
  /// written — a tab remembered before then must open at the default rather than
  /// being restored to a zoom nobody chose.
  void _applyRememberedTimelineView(RememberedView? view, {int attempt = 0}) {
    if (view == null || view.zoomPerMille <= 0) return;
    WidgetsBinding.instance.addPostFrameCallback((_) {
      if (!mounted) return;
      final editor = _editorKey.currentState;
      if (editor == null) {
        // The restore is asked for the moment the file opens, and the editor pane
        // is built a frame or two later, so the first attempts have nothing to
        // speak to. Retried on frames rather than on a timer: the wait is a layout
        // the next frame is already going to do, and a timer would add latency to
        // every restore that did not need it.
        if (attempt < _rememberedViewAttempts) {
          _applyRememberedTimelineView(view, attempt: attempt + 1);
        }
        return;
      }
      editor.restoreTimelineView(
        zoom: view.zoomPerMille / 1000.0,
        scrollPixels: view.scrollPixels.toDouble(),
      );
    });
  }

  /// How many frames a remembered view waits for its editor pane to exist.
  ///
  /// Two seconds of frames at 60 Hz: long enough for a project that opens from a
  /// cold media probe, short enough that a pane which never appears costs nothing
  /// visible.
  static const int _rememberedViewAttempts = 120;

  /// Where a session's playhead is, or null when it cannot say.
  ///
  /// A project that cannot answer costs the remembered row its playhead and
  /// nothing else, for the same reason [_previewContentEnd] does: a tab list is a
  /// convenience, and a save that failed because a preview was busy would lose the
  /// whole row rather than one number in it.
  Future<ProjectRationalTime?> _previewPosition(
    ProjectSessionHandle session,
  ) async {
    try {
      final state = await widget.projectGateway.previewState(session);
      return state.position;
    } catch (_) {
      return null;
    }
  }

  /// Whether the last preview read found any sound in the programme.
  ///
  /// A field rather than a return value because [_previewContentEnd] already returns the one thing
  /// every caller wants; the dialog asks the same read for a second fact rather than making a
  /// second round trip for it.
  bool _previewCarriesSound = true;

  /// The project's content end, or null when the preview could not say.
  ///
  /// A preview that cannot answer costs the restore its playhead and nothing else:
  /// a project that opens without moving the playhead is still the project the person
  /// was working on.
  Future<ProjectRationalTime?> _previewContentEnd(
    ProjectSessionHandle session,
  ) async {
    try {
      final state = await widget.projectGateway.previewState(session);
      _previewCarriesSound = state.carriesSound;
      return state.contentEnd;
    } catch (_) {
      return null;
    }
  }

  /// Applies a change to the tab row and remembers it.
  ///
  /// Four strip gestures — a drag, a collapse, a group delete and a group assign
  /// — changed `_tabs` in place and never wrote the row, so the strip came back in
  /// its previous shape on the next launch while every other tab change persisted.
  /// A row that survives some edits and not others is worse than one that never
  /// claimed to: it teaches a person the arrangement is saved and then forgets it.
  ///
  /// The write is fire-and-forget for the same reason the others are: a strip
  /// gesture must not wait on a disk round trip to redraw.
  void _rememberTabRow(ProjectTabs Function() change) {
    setState(() => _tabs = change());
    unawaited(_rememberSession());
  }

  /// Writes the row, skipping any tab whose project id is not known.
  ///
  /// Only attempted after a restore has been tried, so a save during launch cannot
  /// overwrite a remembered row with the empty one the window starts with. That is
  /// the failure mode this guard exists for: remembering a launch that has not
  /// finished restoring forgets everything.
  /// Writes the session row when the timeline's zoom or scroll moves.
  ///
  /// Debounced through a short timer because a drag notifies on every frame and a
  /// save per frame would rewrite the file dozens of times for one gesture. The
  /// timer is cancelled on dispose: a window closed mid-drag must not leave a save
  /// armed against a store whose shell is gone.
  Timer? _viewRemembered;
  static const Duration _viewRememberDelay = Duration(milliseconds: 400);

  /// A checkpoint after an edit reaches the shell, including an external CLI
  /// command that arrives through the project event stream. The 30 s periodic
  /// autosave stays as a failsafe, but a crash inside that window used to lose
  /// the newest revision (a just-inserted clip disappeared from recovery).
  Timer? _recoveryCheckpoint;
  static const Duration _recoveryCheckpointDelay = Duration(milliseconds: 350);

  void _scheduleRecoveryCheckpoint() {
    _recoveryCheckpoint?.cancel();
    _recoveryCheckpoint = Timer(_recoveryCheckpointDelay, () {
      _recoveryCheckpoint = null;
      if (mounted) unawaited(_autosave.request());
    });
  }

  void _onTimelineViewChanged(double zoom, double scrollPixels) {
    final path = _activeProjectPath;
    if (path != null) {
      _timelineViews[path] = (zoom: zoom, scrollPixels: scrollPixels);
    }
    _viewRemembered?.cancel();
    _viewRemembered = Timer(_viewRememberDelay, () {
      if (!mounted) return;
      unawaited(_rememberSession());
    });
  }

  Future<void> _rememberSession() async {
    if (!_sessionRestored) return;
    _sessionWriteInFlight = true;
    try {
      // Every open tab's playhead is asked for HERE rather than kept warm by a
      // stream: the map this replaces was documented as "so closing and reopening
      // the window returns the person to the same place" and nothing ever filled
      // it but the moment a summary arrived, so a remembered tab always came back
      // at the start of its project. A save is rare and a state read is cheap, and
      // asking at save time is what makes the recorded position the CURRENT one
      // instead of the one some earlier event happened to leave behind.
      final playheads = <String, ProjectRationalTime?>{};
      for (final tab in _tabs.tabs) {
        final cached = _rememberedPlayheads[tab.path];
        // Only the tab in front has a live preview to ask. Asking the host for a
        // background tab moves the host's own active pointer on a browser, which
        // would leave the page showing a different project after the save.
        playheads[tab.path] = tab.path == _activeProjectPath
            ? (await _previewPosition(tab.session) ?? cached)
            : cached;
      }
      // The timeline's own view is read from the LIVE panel, which only exists for
      // the tab in front: the others keep whatever they recorded before, because
      // asking an unmounted panel would be inventing a number. Its two fields have
      // been in the session model since it was written and nothing ever produced
      // them, so a restored tab always opened at the default zoom on the left edge.
      final view = _editorKey.currentState?.timelineView;
      final liveSelection = _editorKey.currentState?.selectedClipId;
      await _sessionStore.save(
        rememberedFrom(
          _tabs,
          projectIdFor: (path) => _projectIdsByPath[path],
          playheadFor: (path) => playheads[path],
          viewFor: (path) {
            final recorded = _timelineViews[path];
            if (recorded != null) return recorded;
            if (path == _activeProjectPath && view != null) {
              return (zoom: view.zoom, scrollPixels: view.scrollPixels);
            }
            return null;
          },
          selectedClipIdFor: (path) {
            if (path == _activeProjectPath) return liveSelection;
            return _selectedClipsByPath[path];
          },
        ),
      );
    } catch (_) {
      // A tab list that cannot be written costs the next launch its row, not this
      // one its work.
    } finally {
      _lastSessionWriteAt = DateTime.now();
      _sessionWriteInFlight = false;
    }
  }

  /// Subscribes to the session store's change stream; returns false when the
  /// store has no watch (so the caller installs the fallback timer).
  bool _watchSharedWorkspace() {
    final Stream<void>? changes;
    try {
      changes = _sessionStore.watch();
    } catch (_) {
      return false;
    }
    if (changes == null) return false;
    _workspaceWatchSubscription?.cancel();
    _workspaceWatchSubscription = changes.listen(
      (_) {
        if (mounted) unawaited(_syncSharedWorkspace());
      },
      onError: (Object _) {
        // A watch that errors (inotify limit, directory removed) must not lose
        // the sync: re-arm after a moment and keep the slow safety timer as the
        // backstop, so a browser change still reaches the window.
        if (!mounted) return;
        _ensureWorkspaceSafetyTimer();
        Future<void>.delayed(const Duration(seconds: 2), () {
          if (!mounted) return;
          if (!_watchSharedWorkspace()) _ensureWorkspaceSafetyTimer();
        });
      },
      onDone: () {
        // The stream ends if the directory is removed/replaced; re-arm once.
        if (!mounted) return;
        Future<void>.delayed(const Duration(seconds: 2), () {
          if (!mounted) return;
          if (!_watchSharedWorkspace()) _ensureWorkspaceSafetyTimer();
        });
      },
      cancelOnError: false,
    );
    // The watch answers the common case; a low-frequency timer is the safe
    // backstop for an event the platform's watch might drop.
    _ensureWorkspaceSafetyTimer();
    return true;
  }

  void _ensureWorkspaceSafetyTimer() {
    _workspaceSyncTimer ??= Timer.periodic(
      const Duration(seconds: 10),
      (_) => unawaited(_syncSharedWorkspace()),
    );
  }

  /// Brings the desktop tab row and recent list into step with the canonical
  /// workspace the browser also writes.
  ///
  /// Only a tab the shared row has and the window lacks, a clean background tab
  /// the shared row dropped, and the shared row's active project are applied.
  /// Unsaved tabs are never closed from here and the window's own in-flight write
  /// is never read back as a change.
  Future<void> _syncSharedWorkspace() async {
    if (!mounted ||
        kIsWeb ||
        _workspaceSyncing ||
        _busy ||
        _sessionWriteInFlight ||
        !_sessionRestored) {
      return;
    }
    final lastWrite = _lastSessionWriteAt;
    if (lastWrite != null &&
        DateTime.now().difference(lastWrite) <
            const Duration(milliseconds: 600)) {
      return;
    }
    _workspaceSyncing = true;
    try {
      await _syncSharedRecentProjects();
      RememberedSession remembered;
      try {
        remembered = await _sessionStore.load();
      } catch (_) {
        return;
      }
      if (!mounted || !_sessionRestored || _sessionWriteInFlight) return;
      final canonical = remembered.tabs;
      final canonicalPaths = {for (final tab in canonical) tab.path};
      var changed = false;
      for (final tab in canonical) {
        if (!mounted || _busy) break;
        if (_tabs.tabForPath(tab.path) != null) continue;
        try {
          await _openProjectPath(tab.path);
          changed = true;
        } catch (_) {
          continue;
        }
      }
      for (final tab in List<ProjectTab>.from(_tabs.tabs)) {
        if (!mounted || _busy) break;
        if (canonicalPaths.contains(tab.path)) continue;
        if (identical(tab.session, _activeSession)) continue;
        var dirty = tab.dirty;
        try {
          dirty = (await widget.projectGateway.summary(tab.session)).dirty;
        } catch (_) {}
        if (dirty) continue;
        _exports.remove(tab.session)?.dispose();
        _timelineViews.remove(tab.path);
        _rememberedPlayheads.remove(tab.path);
        _selectedClipsByPath.remove(tab.path);
        if (!mounted) return;
        setState(() {
          _tabs = _tabs.close(tab.id);
          _projectIdsByPath.remove(tab.path);
        });
        changed = true;
      }
      final activeTab = canonical
          .where((tab) => tab.projectId == remembered.activeProjectId)
          .firstOrNull;
      if (activeTab != null && mounted && !_busy) {
        final existing = _tabs.tabForPath(activeTab.path);
        if (existing != null && _activeProjectPath != activeTab.path) {
          await _activateTab(existing.id);
          changed = true;
        }
      }
      if (changed) unawaited(_rememberSession());
    } finally {
      _workspaceSyncing = false;
    }
  }

  void _onWebWorkspaceChanged() {
    if (!_sessionRestored) return;
    _webWorkspaceDebounce?.cancel();
    _webWorkspaceDebounce = Timer(const Duration(milliseconds: 150), () {
      if (mounted) unawaited(_reloadWebWorkspace());
    });
  }

  Future<void> _handleWebUploadCompleted(WebUploadJob job) async {
    if (!mounted) return;
    if (job.kind == WebUploadKind.project) {
      _showUnavailable('Project uploaded to host storage and opened.');
      await _reloadWebWorkspace();
      final active = _activeSession;
      if (mounted && active != null) {
        setState(() => _destination = AppDestination.editorPreview);
      }
    } else {
      final session = _activeSession;
      if (session != null) {
        await _refreshProjectState(session);
      }
      if (mounted) {
        _showUnavailable('Uploaded ${job.name} to host media.');
      }
    }
  }

  Future<void> _reloadWebWorkspace() async {
    if (!kIsWeb || _webWorkspaceSyncing || !mounted || !_sessionRestored) {
      return;
    }
    _webWorkspaceSyncing = true;
    try {
      RememberedSession remembered;
      try {
        remembered = await _sessionStore.load();
      } catch (_) {
        return;
      }
      if (!mounted || remembered.isEmpty) return;
      for (final tab in remembered.tabs) {
        if (!mounted) return;
        if (_tabs.tabForPath(tab.path) != null) continue;
        try {
          final gateway = widget.projectGateway;
          final session =
              gateway is RemoteProjectGateway &&
                  tab.projectInstanceId != null &&
                  tab.projectInstanceId!.isNotEmpty
              ? gateway.adoptOpenProject(
                  projectId: tab.projectId,
                  projectInstanceId: tab.projectInstanceId!,
                  path: tab.path,
                  name: tab.name ?? '',
                )
              : await gateway.openProject(
                  tab.path.startsWith('host://') ? '' : tab.path,
                );
          if (!mounted) return;
          _projectIdsByPath[tab.path] = tab.projectId;
          setState(() {
            _tabs = _tabs.open(
              ProjectTab(
                id: tab.path,
                path: tab.path,
                name: tab.name,
                session: session,
                groupId: tab.groupId,
              ),
            );
          });
        } catch (_) {
          continue;
        }
      }
      final canonicalPaths = {for (final tab in remembered.tabs) tab.path};
      for (final tab in List<ProjectTab>.from(_tabs.tabs)) {
        if (!mounted) return;
        if (canonicalPaths.contains(tab.path)) continue;
        if (identical(tab.session, _activeSession)) continue;
        var dirty = tab.dirty;
        try {
          dirty = (await widget.projectGateway.summary(tab.session)).dirty;
        } catch (_) {}
        if (dirty) continue;
        _exports.remove(tab.session)?.dispose();
        _timelineViews.remove(tab.path);
        _rememberedPlayheads.remove(tab.path);
        _selectedClipsByPath.remove(tab.path);
        if (!mounted) return;
        setState(() {
          _tabs = _tabs.close(tab.id);
          _projectIdsByPath.remove(tab.path);
        });
      }
      final active = remembered.tabs
          .where((tab) => tab.projectId == remembered.activeProjectId)
          .firstOrNull;
      if (active != null && mounted) {
        final existing = _tabs.tabForPath(active.path);
        if (existing != null) {
          if (!identical(existing.session, _activeSession)) {
            await _activateTab(existing.id);
          }
        } else if (_activeSession == null) {
          await _openProjectPath(active.path);
        }
      } else if (mounted &&
          _activeSession == null &&
          remembered.tabs.isNotEmpty) {
        final first = _tabs.tabForPath(remembered.tabs.first.path);
        if (first != null) await _activateTab(first.id);
      }
      unawaited(_loadRecentProjects());
    } finally {
      _webWorkspaceSyncing = false;
    }
  }

  Future<void> _openHostProjectFromFiles(String path) async {
    await _openProjectPath(path);
    if (mounted) {
      setState(() => _destination = AppDestination.editorPreview);
    }
  }

  Future<void> _syncSharedRecentProjects() async {
    try {
      final projects = await widget.recentProjectStore.load();
      final signature = projects
          .map(
            (project) =>
                '${project.identity}|${project.name}|${project.lastOpened.microsecondsSinceEpoch}',
          )
          .join('\n');
      if (signature == _recentProjectsSignature) return;
      _recentProjectsSignature = signature;
      if (!mounted) return;
      setState(() {
        _recentProjects = projects;
        _recentProjectsLoaded = true;
        _recentProjectsUnavailable = false;
      });
    } catch (_) {}
  }

  String? _activeProjectPath;
  List<RecentProject> _recentProjects = const [];
  bool _recentProjectsLoaded = false;
  bool _recentProjectsUnavailable = false;
  String? _projectNotice;

  /// A stale-checkpoint notice is the only one that offers a discard action.
  ///
  /// The kind comes from the recovery outcome, not from parsing the sentence.
  bool get _projectNoticeIsStale =>
      _projectNotice?.startsWith('A stale recovery checkpoint') ?? false;
  StreamSubscription<ProjectHostEvent>? _eventSubscription;
  StreamSubscription<ProjectMediaArtifactEvent>? _mediaArtifactSubscription;
  late final AutosaveController _autosave;
  Future<void> _eventQueue = Future<void>.value();
  BigInt _lastEventSequence = BigInt.zero;
  Timer? _projectEventRefreshTimer;
  ProjectSessionHandle? _pendingProjectEventSession;
  BigInt? _pendingProjectEventRevision;

  /// Set while an event-driven refresh is running, so a burst of edits cannot
  /// start overlapping refreshes.
  ///
  /// Each refresh reads the summary, the media page, every track's clip page
  /// and the markers and maps them into Dart objects. A burst of ten edits
  /// arriving while the first refresh is still in flight used to start ten
  /// overlapping refreshes, each mapping the whole timeline again: the Dart
  /// isolate stayed busy, the delayed replies read as 600 ms–5 s per call,
  /// `/api/command` waited behind them, and the process kept several copies of
  /// the timeline alive (measured 2026-12-29, `Minh hoạ về AI`: RSS +20 MB per
  /// edit; headless host flat at 10 ms).
  bool _projectEventRefreshInFlight = false;

  /// Set when an edit arrives during an in-flight event refresh: the refresh
  /// that is running is stale, so one more runs when it finishes, against the
  /// newest revision only.
  bool _projectEventRefreshPending = false;

  /// The session this shell is closing on purpose, if any.
  ///
  /// Closing a project emits the runtime's own `session_closing` event, so the
  /// handler below cannot tell "the runtime ended this session" from "a person
  /// asked to close it" by the event alone — and it read both as the former,
  /// which put `The attached local project session was closed.` over the screen
  /// after an ordinary Close/Open/Close. Measured 2026-12-08 through
  /// `scripts/ui_scenarios/save-reopen.json` at `text_scale: 3.0`: the band sat
  /// over the Recent Projects row the lane then had to tap, and the tap was
  /// refused with `not_hittable … covered by RenderAnimatedOpacity`. Set just
  /// before the close and read once, in the handler, where a message about a
  /// session nobody ended but the runtime is the only honest one to show.
  Object? _sessionBeingClosed;

  /// Closes [session] the way the shell means to, so the event it raises is not
  /// reported back as something that happened TO the project.
  Future<void> _closeSessionOnPurpose(
    ProjectSessionHandle session, {
    required bool discardUnsaved,
    bool discardRecoveryCheckpoint = false,
  }) async {
    _sessionBeingClosed = session;
    try {
      await widget.projectGateway.close(
        session,
        discardUnsaved: discardUnsaved,
        discardRecoveryCheckpoint: discardRecoveryCheckpoint,
      );
    } finally {
      if (identical(_sessionBeingClosed, session)) _sessionBeingClosed = null;
    }
  }

  bool _busy = false;

  /// Set while a freshly created project still has to open its template's
  /// composition, then cleared once the editor has taken it.
  String? _pendingMotionStarterId;
  String? get _autosaveStatus => _autosave.status.label;
  bool get _autosaveFailed => _autosave.status.failed;

  /// Set while a save is taking long enough to be worth a word.
  ///
  /// A save that lands at once must not flash "Saving..." — that reads as a
  /// stutter rather than as news. One that outlasts [_saveNoticeDelay] must say
  /// so, because the same call can now spend seconds outlasting a destination
  /// file another program holds (`SAVE_OUTLAST` in `or_core`), and silence for
  /// seconds reads as a hang.
  String? _saveStatus;
  Timer? _saveNotice;

  /// Clears the editor's notice row after the time a transient message lasts.
  ///
  /// The row is where an import's closing statement goes when the editor is open
  /// (evidence §156), because a bottom band there covers the timeline. A row that
  /// never cleared would make that statement permanent: the next import would
  /// find the previous one still on screen, and a lane that waits for
  /// `Imported .*selected files` to DISAPPEAR -- `compact-editor-journey` step 10
  /// does, and it is the lane that proves a refused picker leaves no news --
  /// would wait for ever. So the row keeps the band's own lifetime,
  /// `OrSnackBar.displayDuration`.
  Timer? _projectNoticeTimer;

  /// How long a save may take before the bar mentions it.
  ///
  /// Short enough that a person who noticed the pause gets an explanation,
  /// long enough that the ordinary local save never draws it.
  static const Duration _saveNoticeDelay = Duration(milliseconds: 200);

  /// What the application bar says about work in progress.
  ///
  /// One statement at a time, in the order of how much the person needs it: an
  /// import they can cancel, the save they just asked for, then an export or a
  /// recovery line. A save outranks an export because it is what the button
  /// under the cursor is doing.
  String? get _statusLabel {
    if (_importStatus != null) return _importStatus;
    if (!_editorOpen) return null;
    final export = _export;
    if (_saveStatus == null &&
        export != null &&
        export.progress.value.showsFrameBadge &&
        export.isActive) {
      // The isolated progress badge draws the frame count; the status line
      // would be a stale copy of the same fact and rebuild the shell per tick.
      return null;
    }
    return _saveStatus ?? export?.status ?? _autosaveStatus;
  }

  bool get _statusIsError {
    if (_importStatus != null) return false;
    if (!_editorOpen) return false;
    if (_saveStatus != null) return false;
    final export = _export;
    if (export?.status != null) return export?.failed ?? false;
    return _autosaveFailed;
  }

  /// Whether the workspace in front is the editor.
  ///
  /// The bar keeps its transient line to the editor for the same reason the
  /// project extras do: a save or an export belongs to a project, and the home
  /// screen has no project whose state it could describe.
  bool get _editorOpen => _destination == AppDestination.editorPreview;

  /// One export flow per open project.
  ///
  /// A single flow meant the shell could describe exactly one export, so a
  /// project exporting in the background disabled the export button of whichever
  /// project was in front, and the top bar's cancel button cancelled a job
  /// belonging to a project the person could not see. Keyed by SESSION, not by
  /// tab id: a tab's id becomes the project id once a summary arrives, and
  /// re-keying a flow mid-export would lose the job it is tracking.
  final Map<ProjectSessionHandle, ExportFlow> _exports = {};

  /// Host-owned global export queue, mirrored for the top bar and panel.
  ExportQueueController? _exportQueueController;
  ExportQueueController get _exportQueue =>
      _exportQueueController ??= _createExportQueueController();

  ExportQueueController _createExportQueueController() {
    final controller = ExportQueueController(
      gateway: widget.projectGateway,
      sessionProvider: _queueSession,
    )..addListener(_handleExportQueueChanged);
    controller.start();
    return controller;
  }

  ProjectSessionHandle? _queueSession() {
    final active = _activeSession;
    if (active != null) return active;
    for (final tab in _tabs.tabs) {
      return tab.session;
    }
    return null;
  }

  /// The export flow of the project in front, if it has one.
  ExportFlow? get _export {
    final session = _activeSession;
    return session == null ? null : _exports[session];
  }

  /// The flow of [session], made on first use.
  ExportFlow _exportFor(ProjectSessionHandle session) {
    final existing = _exports[session];
    if (existing != null) return existing;
    final flow = ExportFlow(
      gateway: widget.projectGateway,
      picker: widget.projectFilePicker,
      chooseOptions: _chooseExportOptions,
      chooseFrameRate: _chooseExportFrameRate,
      onProjectSummary: (current) {
        // A background project's summary must not replace the editor's view of
        // the project in front.
        if (!mounted || !identical(session, _activeSession)) return;
        setState(() => _activeProject = current);
      },
      onEnqueued: (session, job) {
        _exportQueue.trackSession(session, job.jobId);
        unawaited(_exportQueue.refresh());
      },
      onExported: (path, detail, profile) {
        if (mounted) {
          setState(() {
            if (identical(session, _activeSession)) {
              _exportedProjectInstance = _activeProject?.projectInstanceId;
            }
            // Remembered per PROJECT, not per window: two projects open at once
            // each have their own last delivery, and reusing one project's frames
            // for another would be a file made of two different edits.
            final id = _activeProject?.projectId;
            // Only a sequence is a delivery a later export can copy frames from.
            // Recording an MP4 over the sequence's folder would point the reuse at
            // a file, and the person's next sequence export would quietly lose the
            // frames it was about to reuse.
            if (id != null && id.isNotEmpty) {
              // Every delivery remembers where its receipt sits, because the dialog
              // promises one for every profile. Only a sequence remembers a FOLDER
              // a later export can copy frames from: an MP4 is one inter-frame
              // stream, and recording it over the sequence folder would lose the
              // frames the next sequence export was about to reuse.
              //
              // A browser keeps no delivery memory: that store writes in the APP's
              // support directory through `path_provider`, which a page does not
              // have, and its failure would surface as an unhandled error during a
              // finished export. The memory is a host fact, and the host already has
              // the delivery beside its project.
              if (!kIsWeb) {
                unawaited(
                  profile == ExportProfile.pngSequence
                      ? _deliveryMemory.record(id, path)
                      : _deliveryMemory.recordFile(id, path),
                );
              }
              _lastReceipts[id] = path;
              if (profile == ExportProfile.pngSequence) {
                _lastDeliveries[id] = path;
              }
            }
          });
        }
        unawaited(_showExportReceipt(path, detail, profile: profile));
      },
    )..addListener(() => _handleExportChanged(session));
    _exports[session] = flow;
    return flow;
  }

  /// Non-null only while a batch import is running. It owns the top bar's
  /// transient slot so a slow import reports its own progress instead of an
  /// unrelated autosave line or nothing at all.
  /// The last sequence each project delivered, so a later export can copy the
  /// frames the project has not changed.
  ///
  /// A PNG sequence only: an MP4 is one inter-frame stream, and copying part of
  /// it would mean re-encoding source frames, which is a different mechanism with
  /// its own correctness story. Keyed by project id so two open projects cannot
  /// reuse each other's frames.
  ///
  /// The receipts sit elsewhere (`_lastReceipts`), which is the same delivery for a
  /// sequence and the encoded FILE for anything else — see [_receiptFor].
  ///
  /// Loaded from disk at startup, because a ten-minute project re-rendered after
  /// a restart is the same ten minutes. Only the ADDRESS is remembered: the plan
  /// beside the delivery is what says which frames still match, and the host
  /// checks it and falls back to a full render when it cannot.
  Map<String, String> _lastDeliveries = {};

  /// The path of each project's last delivery of ANY profile, which is where its
  /// receipt sits. Loaded beside [_lastDeliveries] from the same file and kept apart
  /// from it, because an encoded delivery has a receipt and no frames to reuse.
  Map<String, String> _lastReceipts = {};

  /// The delivery an export of `profile` may copy frames from, if any.
  ///
  /// ONE function for the sentence the dialog shows and the request it sends,
  /// because two expressions of the same rule drift: a note promising a reuse the
  /// request never asked for makes the person wait for a fast path that is not
  /// coming, and a request the dialog did not announce is a silent surprise.
  String? _exportReuseFor(ExportProfile profile) =>
      profile == ExportProfile.pngSequence ? _exportReuseFrom : null;

  /// The reuse the dialog may PROMISE, which is not the same question.
  ///
  /// [_exportReuseFor] answers "which address would I send", and the host decides
  /// whether it holds a usable delivery. The dialog speaks before the host is
  /// asked, so a remembered address whose folder has since been deleted would be
  /// promised and then refused — the person waits for a fast path that is not
  /// coming, which is the exact failure the one-function rule exists to prevent.
  /// So the promise asks the cheap filesystem question first; the request still
  /// sends the address and the host still decides.
  Future<String?> _exportReusePromise(ExportProfile profile) async {
    final source = _exportReuseFor(profile);
    if (source == null) return null;
    return await widget.deliveryProbe(source) ? source : null;
  }

  /// The reuse this export may use: the active project's last sequence.
  ///
  /// The destination may BE this folder. Delivering to the same place twice is
  /// the ordinary way to re-render an episode after an edit, and the writer
  /// replaces the folder in place: it moves the old frames aside, copies the
  /// ones the plan says still match, renders the rest, and only then puts the
  /// new sequence where the old one was. A failed refresh puts the old delivery
  /// back. So the address is offered without asking where it is going — the host
  /// compares the two and chooses the in-place path itself.
  String? get _exportReuseFrom {
    final id = _activeProject?.projectId;
    if (id == null) return null;
    return _lastDeliveries[id];
  }

  /// Where the delivery memory lives, made on first use.
  late final DeliveryMemoryStore _deliveryMemory =
      widget.deliveryMemoryStore ?? DeliveryMemoryStore();

  /// The path of this project's last delivery of any profile, whose receipt sits
  /// beside it.
  ///
  /// Read from the memory the shell already loaded rather than asked of the bridge:
  /// a receipt path is a fact about this machine's file system, and the window has it
  /// before any project is open.
  String? _receiptFor(String? projectId) {
    if (projectId == null || projectId.isEmpty) return null;
    return _lastReceipts[projectId];
  }

  /// Reads the deliveries a previous launch recorded.
  ///
  /// A failure is not reported: the person loses a fast path they did not know
  /// about, and an error line about a preferences file would be noise in front of
  /// the work.
  Future<void> _loadDeliveryMemory() async {
    final memory = await _deliveryMemory.load();
    if (!mounted) return;
    setState(() {
      _lastDeliveries = {...memory.deliveries};
      _lastReceipts = {...memory.files};
    });
  }

  String? _importStatus;

  /// Set by the top bar's stop button and read by the import loop before each
  /// file, so a long folder batch can end without closing the project.
  bool _importCancelled = false;
  ProjectMediaPage? _mediaPage;
  final Map<String, ProjectMediaPreview> _mediaPreviews = {};

  /// Preview updates published without a shell rebuild. The media pane listens
  /// to this value so a thumbnail finishing for media that is not on the
  /// timeline never rebuilds the whole editor.
  final ValueNotifier<Map<String, ProjectMediaPreview>> _mediaPreviewUpdates =
      ValueNotifier<Map<String, ProjectMediaPreview>>(const {});
  late final MediaPreviewQueue _mediaPreviewQueue = MediaPreviewQueue(
    isCurrentSession: (session) =>
        mounted && identical(session, _activeSession),
    visibleItems: () => _mediaPage?.items,
    onStart: (session, item, kind) => unawaited(
      _requestMediaPreview(session as ProjectSessionHandle, item, kind),
    ),
    maxActive: _maxActiveMediaPreviewRequests,
  );
  final MediaArtifactMailbox _mediaArtifactMailbox = MediaArtifactMailbox();
  BigInt _lastMediaArtifactSequence = BigInt.zero;
  bool _mediaLoading = false;
  bool _mediaLoadingMore = false;
  String? _mediaLoadError;
  int _mediaRefreshGeneration = 0;

  /// The quiet interval after the last keystroke before the engine is asked.
  ///
  /// Long enough that a word typed at speed is one request, short enough that a
  /// person who has stopped typing does not wait for it: the panel's local filter
  /// narrows the list in the meantime, so the field never looks unresponsive.
  static const Duration _mediaSearchDelay = Duration(milliseconds: 180);
  Timer? _mediaSearchDebounce;
  ProjectTimelineTracks? _timelineTracks;
  final Map<String, ProjectTimelineClipPage> _timelineClipPages = {};
  ProjectTimelineMarkerPage? _timelineMarkerPage;

  /// A playhead the editor should move to once its project is in front.
  ///
  /// Two things ask for this: inserting an illustration (so the person sees what
  /// they just added) and restoring a remembered tab (so a reopened project comes
  /// back where it was left). They are the same request, which is why there is one
  /// field rather than two mechanisms.
  ProjectRationalTime? _pendingPreviewSeek;

  /// The project instance the seek belongs to.
  ///
  /// A seek is only applied to the instance it was made for: opening a different
  /// project between the request and the render would otherwise move the wrong
  /// playhead, and a playhead is exactly the kind of state a person does not want
  /// moved for them.
  String? _pendingPreviewSeekInstance;
  final Set<String> _timelineLoadingMoreTracks = {};
  bool _timelineLoadingMoreMarkers = false;
  bool _timelineLoading = false;
  String? _timelineLoadError;
  int _timelineRefreshGeneration = 0;
  late final AppLifecycleListener _lifecycleListener;
  bool _textInputFocused = false;

  /// The project instance that has already produced a file in this session, so
  /// the guided row stops asking for an export the user has done, and starts
  /// asking again after a different project is opened.
  String? _exportedProjectInstance;

  bool get _hasProjectWorkspace =>
      _destination == AppDestination.editorPreview && _activeSession != null;

  @override
  void initState() {
    super.initState();
    _ownsAssistant = widget.assistantController == null;
    FocusManager.instance.addListener(_handleFocusChange);
    _autosave = AutosaveController(
      attempt: _autosaveAttempt,
      interval: _autosaveInterval,
      onChanged: (_) {
        if (mounted) setState(() {});
      },
    )..start();
    _lifecycleListener = AppLifecycleListener(
      onExitRequested: _onExitRequested,
    );
    unawaited(_loadRecentProjects());
    final exportQueue = _exportQueue;
    if (widget.projectGateway is RemoteProjectGateway) {
      // A web remote learns queue updates from the host's SSE stream as well as
      // the poll; the poll covers reloads and a dropped stream.
    }
    exportQueue.start();
    if (kIsWeb && widget.projectGateway is RemoteProjectGateway) {
      final transport =
          (widget.projectGateway as RemoteProjectGateway).transport;
      _webFilesClient = HostFilesClient(transport);
      _webUploads = WebUploadController(
        transport: transport,
        onJobDone: _handleWebUploadCompleted,
      );
      _webWorkspaceSubscription = transport.events().listen((frame) {
        if (frame['kind'] == 'workspace_changed') {
          _onWebWorkspaceChanged();
        }
      }, onError: (Object _) {});
    }
    if (!kIsWeb) {
      unawaited(_serveRemoteWebAtLaunch());
      // The browser is a second view of this workspace and may open, switch or
      // close projects. Watch the canonical tab file instead of polling it
      // every 1.5 s: a directory watch reports the atomic temp+rename write the
      // browser performs, and the listener then runs the same sync it always
      // did. A store that cannot watch (a test's in-memory store) falls back to
      // the slow timer so the sync never silently disappears.
      final watched = _watchSharedWorkspace();
      if (!watched) {
        _workspaceSyncTimer = Timer.periodic(
          const Duration(seconds: 10),
          (_) => unawaited(_syncSharedWorkspace()),
        );
      }
    }
    if (widget.initialProjectPath != null) {
      unawaited(_openInitialProject());
    } else {
      unawaited(_restoreSession());
    }
    if (kIsWeb) startPageSessionWatch();
    unawaited(_loadDirections());
    unawaited(_loadWelcome());
    unawaited(_loadDeliveryMemory());
    unawaited(_loadFirstRunCheck());
  }

  /// Loads the person's own creative directions beside the bundled ones.
  Future<void> _loadDirections() async {
    try {
      final directory = await getApplicationSupportDirectory();
      final store = CreativeDirectionStore.inDirectory(directory);
      final items = await store.load();
      if (!mounted) return;
      setState(() {
        _directionStore = store;
        _myDirections = items;
      });
    } catch (_) {
      // The library still works with the bundled directions alone.
    }
  }

  /// The last motion clip the Motion panel put on the timeline. Owned here so
  /// it survives panel rebuilds and resets when the project changes.
  final MotionInsertLog _motionInsertLog = MotionInsertLog();

  @override
  void didChangeDependencies() {
    super.didChangeDependencies();
    _shellRouteIsCurrent = ModalRoute.of(context)?.isCurrent ?? true;
  }

  @override
  void dispose() {
    // The notice is a timer armed by `_saveProject`; a save still outlasting a
    // held destination when the window closes would leave it pending, holding a
    // callback that outlives this State.
    _saveNotice?.cancel();
    _saveNotice = null;
    // The editor's notice row is armed per statement; one still pending when the
    // window closes would fire into a State that is gone.
    _projectEventRefreshTimer?.cancel();
    _projectEventRefreshTimer = null;
    _pendingProjectEventSession = null;
    _pendingProjectEventRevision = null;
    _projectNoticeTimer?.cancel();
    _projectNoticeTimer = null;
    // A search the person was still typing when the window went away must not
    // outlive it: the same timer-leak the save notice had.
    _mediaSearchDebounce?.cancel();
    _mediaSearchDebounce = null;
    _viewRemembered?.cancel();
    _viewRemembered = null;
    _recoveryCheckpoint?.cancel();
    _recoveryCheckpoint = null;
    _workspaceSyncTimer?.cancel();
    _workspaceSyncTimer = null;
    unawaited(_workspaceWatchSubscription?.cancel());
    _workspaceWatchSubscription = null;
    _webWorkspaceDebounce?.cancel();
    _webWorkspaceDebounce = null;
    unawaited(_webWorkspaceSubscription?.cancel());
    _webWorkspaceSubscription = null;
    _webUploads?.dispose();
    _webUploads = null;
    _welcomeDeadline?.cancel();
    _motionInsertLog.dispose();
    _mediaPreviewUpdates.dispose();
    FocusManager.instance.removeListener(_handleFocusChange);
    _shellFocus.dispose();
    _shortcutManager.dispose();
    _autosave.stop();
    for (final flow in _exports.values) {
      flow.dispose();
    }
    _exports.clear();
    _exportQueueController?.removeListener(_handleExportQueueChanged);
    _exportQueueController?.dispose();
    _exportQueueController = null;
    _lifecycleListener.dispose();
    unawaited(_eventSubscription?.cancel());
    unawaited(_mediaArtifactSubscription?.cancel());
    if (_ownsAssistant) _assistant.dispose();
    super.dispose();
  }

  /// Keeps the assistant's MCP pointer in step with the open project. The
  /// pointer is what lets a running harness session edit the project the user
  /// switched to, without restarting the conversation.
  void _scheduleAssistantProjectSync() {
    if (_assistantSyncScheduled) return;
    _assistantSyncScheduled = true;
    WidgetsBinding.instance.addPostFrameCallback((_) {
      _assistantSyncScheduled = false;
      if (!mounted) return;
      final project = _activeProject;
      unawaited(
        _assistant.updateProject(
          descriptorPath: project?.descriptorPath ?? '',
          projectPath: _activeProjectPath ?? '',
          projectName: project?.name ?? '',
        ),
      );
    });
  }

  @override
  Widget build(BuildContext context) {
    _scheduleAssistantProjectSync();
    // While another route owns the keyboard, the shell must not claim
    // `escape`: a map below that route's modal scope would match the key first
    // and the dialog's own `DismissIntent` would never run. The flag is refreshed
    // by `didChangeDependencies` from the same `_ModalScopeStatus` dependency.
    return LayoutBuilder(
      builder: (context, constraints) {
        final compact = OrBreakpoints.isCompact(constraints.maxWidth);
        final editor = _destination == AppDestination.editorPreview;
        final title = _hasProjectWorkspace
            ? (_activeProject?.name ?? 'Opening project…')
            : _destination.label;

        _shortcutManager.shortcuts = orShellShortcuts(
          textInputFocused: _textInputFocused,
          shellRouteIsCurrent: _shellRouteIsCurrent,
        );
        return Shortcuts.manager(
          manager: _shortcutManager,
          child: Actions(
            actions: {
              OpenCommandPaletteIntent:
                  CallbackAction<OpenCommandPaletteIntent>(
                    onInvoke: (_) {
                      unawaited(_openCommandPalette());
                      return null;
                    },
                  ),
              NewProjectIntent: CallbackAction<NewProjectIntent>(
                onInvoke: (_) {
                  if (!orTextFieldHasFocus()) unawaited(_createProject());
                  return null;
                },
              ),
              OpenProjectIntent: CallbackAction<OpenProjectIntent>(
                onInvoke: (_) {
                  if (!orTextFieldHasFocus()) unawaited(_openProject());
                  return null;
                },
              ),
              OpenSettingsIntent: CallbackAction<OpenSettingsIntent>(
                onInvoke: (_) {
                  if (!orTextFieldHasFocus()) {
                    _select(AppDestination.settings);
                  }
                  return null;
                },
              ),
              SaveProjectIntent: CallbackAction<SaveProjectIntent>(
                onInvoke: (_) {
                  if (!orTextFieldHasFocus()) unawaited(_saveProject());
                  return null;
                },
              ),
              SaveProjectAsIntent: CallbackAction<SaveProjectAsIntent>(
                onInvoke: (_) {
                  if (!orTextFieldHasFocus()) unawaited(_saveProjectAs());
                  return null;
                },
              ),
              UndoProjectIntent: CallbackAction<UndoProjectIntent>(
                onInvoke: (_) {
                  if (!orTextFieldHasFocus()) unawaited(_undoProject());
                  return null;
                },
              ),
              RedoProjectIntent: CallbackAction<RedoProjectIntent>(
                onInvoke: (_) {
                  if (!orTextFieldHasFocus()) unawaited(_redoProject());
                  return null;
                },
              ),
              // Editor transport. The shell owns the map, because its own
              // Shortcuts is the layer that actually receives keys; the
              // editor hands the commands up through a GlobalKey.
              PlayPausePreviewIntent: CallbackAction<PlayPausePreviewIntent>(
                onInvoke: (_) {
                  if (editor && !_textInputFocused) {
                    _editorKey.currentState?.togglePlayPause();
                  }
                  return null;
                },
              ),
              StepPreviewFrameIntent: CallbackAction<StepPreviewFrameIntent>(
                onInvoke: (intent) {
                  if (editor && !_textInputFocused) {
                    _editorKey.currentState?.stepFrame(intent.backwards);
                  }
                  return null;
                },
              ),
              SeekPreviewIntent: CallbackAction<SeekPreviewIntent>(
                onInvoke: (intent) {
                  if (editor && !_textInputFocused) {
                    _editorKey.currentState?.seekBy(intent.seconds);
                  }
                  return null;
                },
              ),
              ImportMediaIntent: CallbackAction<ImportMediaIntent>(
                onInvoke: (_) {
                  if (editor &&
                      !_textInputFocused &&
                      widget.projectFilePicker.supportsMediaImport) {
                    unawaited(_importMedia());
                  }
                  return null;
                },
              ),
              ImportFolderIntent: CallbackAction<ImportFolderIntent>(
                onInvoke: (_) {
                  if (editor &&
                      !_textInputFocused &&
                      widget.projectFilePicker.supportsMediaImport) {
                    unawaited(_importMediaFolder());
                  }
                  return null;
                },
              ),
              ZoomTimelineIntent: CallbackAction<ZoomTimelineIntent>(
                onInvoke: (intent) {
                  if (editor && !_textInputFocused) {
                    _editorKey.currentState?.zoomTimelineBy(intent.factor);
                  }
                  return null;
                },
              ),
              FitTimelineIntent: CallbackAction<FitTimelineIntent>(
                onInvoke: (_) {
                  if (editor && !_textInputFocused) {
                    _editorKey.currentState?.fitTimeline();
                  }
                  return null;
                },
              ),
              DuplicateTimelineClipIntent:
                  CallbackAction<DuplicateTimelineClipIntent>(
                    onInvoke: (_) {
                      if (editor && !_textInputFocused) {
                        _editorKey.currentState?.duplicateSelectedClip();
                      }
                      return null;
                    },
                  ),
              DeleteTimelineClipIntent:
                  CallbackAction<DeleteTimelineClipIntent>(
                    onInvoke: (_) {
                      if (editor && !_textInputFocused) {
                        _editorKey.currentState?.confirmDeleteSelectedClip();
                      }
                      return null;
                    },
                  ),
              StaggerTimelineSelectionIntent:
                  CallbackAction<StaggerTimelineSelectionIntent>(
                    onInvoke: (_) {
                      if (editor && !_textInputFocused) {
                        _editorKey.currentState?.staggerSelectedClips();
                      }
                      return null;
                    },
                  ),
              ClearTimelineSelectionIntent:
                  CallbackAction<ClearTimelineSelectionIntent>(
                    onInvoke: (_) {
                      if (editor && !_textInputFocused) {
                        _editorKey.currentState?.clearSelection();
                      }
                      return null;
                    },
                  ),
              NudgeSelectedClipIntent: CallbackAction<NudgeSelectedClipIntent>(
                onInvoke: (intent) {
                  if (editor && !_textInputFocused) {
                    _editorKey.currentState?.nudgeSelectedTransform(
                      intent.dxMilliCanvas,
                      intent.dyMilliCanvas,
                    );
                  }
                  return null;
                },
              ),
              SplitClipIntent: CallbackAction<SplitClipIntent>(
                onInvoke: (_) {
                  if (editor && !_textInputFocused) {
                    _editorKey.currentState?.splitSelectedClip();
                  }
                  return null;
                },
              ),
              CopyClipIntent: CallbackAction<CopyClipIntent>(
                onInvoke: (intent) {
                  if (!editor || _textInputFocused) return null;
                  _editorKey.currentState?.copySelectedClip();
                  return null;
                },
              ),
              PasteClipIntent: CallbackAction<PasteClipIntent>(
                onInvoke: (intent) {
                  if (!editor || _textInputFocused) return null;
                  _editorKey.currentState?.pasteClipboardClip();
                  return null;
                },
              ),
              SetBladeModeIntent: CallbackAction<SetBladeModeIntent>(
                onInvoke: (intent) {
                  if (editor && !_textInputFocused) {
                    _editorKey.currentState?.setBladeMode(intent.enabled);
                  }
                  return null;
                },
              ),
              RippleDeleteClipIntent: CallbackAction<RippleDeleteClipIntent>(
                onInvoke: (_) {
                  if (editor && !_textInputFocused) {
                    _editorKey.currentState?.rippleDeleteSelectedClip();
                  }
                  return null;
                },
              ),
              ToggleGuidesIntent: CallbackAction<ToggleGuidesIntent>(
                onInvoke: (_) {
                  if (editor && !_textInputFocused) {
                    _editorKey.currentState?.toggleGuides();
                  }
                  return null;
                },
              ),
              MaskEditingIntent: CallbackAction<MaskEditingIntent>(
                onInvoke: (_) {
                  if (editor && !_textInputFocused) {
                    _editorKey.currentState?.toggleMaskEditing();
                  }
                  return null;
                },
              ),
              CornerPinEditingIntent: CallbackAction<CornerPinEditingIntent>(
                onInvoke: (_) {
                  if (editor && !_textInputFocused) {
                    _editorKey.currentState?.togglePinEditing();
                  }
                  return null;
                },
              ),
              ShowShortcutSheetIntent: CallbackAction<ShowShortcutSheetIntent>(
                onInvoke: (_) {
                  if (!_textInputFocused) {
                    unawaited(showOrShortcutSheet(context));
                  }
                  return null;
                },
              ),
              AddMarkerIntent: CallbackAction<AddMarkerIntent>(
                onInvoke: (_) {
                  if (editor && !_textInputFocused) {
                    _editorKey.currentState?.addMarkerAtPlayhead();
                  }
                  return null;
                },
              ),
              ShowAssistantIntent: CallbackAction<ShowAssistantIntent>(
                onInvoke: (_) {
                  if (editor && !_textInputFocused) {
                    _editorKey.currentState?.showAssistantPanel();
                  }
                  return null;
                },
              ),
              ExportProjectIntent: CallbackAction<ExportProjectIntent>(
                onInvoke: (_) {
                  if (editor &&
                      !_textInputFocused &&
                      _activeSession != null &&
                      widget.projectFilePicker.supportsExport &&
                      !(_export?.isActive ?? false)) {
                    unawaited(_startExport());
                  }
                  return null;
                },
              ),
              SelectToolIntent: CallbackAction<SelectToolIntent>(
                onInvoke: (intent) {
                  if (editor && !_textInputFocused) {
                    _editorKey.currentState?.selectTool(intent.tool);
                  }
                  return null;
                },
              ),
            },
            child: Focus(
              focusNode: _shellFocus,
              autofocus: true,
              child: PlatformMenus(
                isEditor: editor,
                textInputFocused: _textInputFocused,
                canExport:
                    editor &&
                    _activeSession != null &&
                    widget.projectFilePicker.supportsExport &&
                    !(_export?.isActive ?? false),
                canEditProject: editor && _activeSession != null,
                canImport:
                    editor && widget.projectFilePicker.supportsMediaImport,
                onNewProject: _createProject,
                onOpenProject: _openProject,
                onSaveProject: _saveProject,
                onSaveProjectAs: _saveProjectAs,
                onExport: () => unawaited(_startExport()),
                onExportOtio: () => unawaited(_exportOtio()),
                onImportOtio: () => unawaited(_importOtio()),
                onUndo: _undoProject,
                onRedo: _redoProject,
                onCloseProject: () => unawaited(_closeProject()),
                onHome: () => _select(AppDestination.home),
                onProjects: () => _select(AppDestination.projects),
                onFiles: kIsWeb ? () => _select(AppDestination.files) : null,
                onSettings: () => _select(AppDestination.settings),
                onCommandPalette: _openCommandPalette,
                onSplit: () => _editorKey.currentState?.splitSelectedClip(),
                onDuplicate: () =>
                    _editorKey.currentState?.duplicateSelectedClip(),
                onCopy: () => _editorKey.currentState?.copySelectedClip(),
                onPaste: () => _editorKey.currentState?.pasteClipboardClip(),
                onDelete: () =>
                    _editorKey.currentState?.confirmDeleteSelectedClip(),
                onRippleDelete: () =>
                    _editorKey.currentState?.rippleDeleteSelectedClip(),
                onFreezeClip: () =>
                    _editorKey.currentState?.toggleSelectedClipFrozen(),
                onImportMedia:
                    editor && widget.projectFilePicker.supportsMediaImport
                    ? () => unawaited(_importMedia())
                    : null,
                onImportFolder:
                    editor && widget.projectFilePicker.supportsMediaImport
                    ? () => unawaited(_importMediaFolder())
                    : null,
                onAddMarker: () =>
                    _editorKey.currentState?.addMarkerAtPlayhead(),
                onToggleSnapping: () =>
                    _editorKey.currentState?.toggleSnapping(),
                onReverseClip: () =>
                    _editorKey.currentState?.toggleSelectedClipReverse(),
                child: Scaffold(
                  // Native lets Flutter move the Scaffold for the keyboard.
                  // On the web `interactive-widget=resizes-content` already
                  // shrinks the layout viewport, and the sheets apply the one
                  // effective inset themselves; resizing the Scaffold too would
                  // reserve the keyboard a second time.
                  resizeToAvoidBottomInset: !kIsWeb,
                  body: SafeArea(
                    bottom: false,
                    child: Column(
                      children: [
                        // Above the title row, not below it: the strip is the
                        // workspace, and putting it inside the editor body would
                        // make it disappear the moment a person visits media or
                        // export — which is exactly when they are switching
                        // between projects.
                        if (_tabs.tabs.length > 1 && !compact)
                          ProjectTabStrip(
                            tabs: _tabs,
                            onActivate: _activateTab,
                            onClose: _closeTab,
                            // The destination is a slot among TABS: a collapsed group
                            // hides rows, and the model translates the visible order
                            // back onto the full one.
                            onMove: (id, to) => _rememberTabRow(
                              () => _tabs.moveWithinVisible(id, to),
                            ),
                            onToggleGroup: (groupId, collapsed) =>
                                _rememberTabRow(
                                  () => _tabs.setGroupCollapsed(
                                    groupId,
                                    collapsed,
                                  ),
                                ),
                            // Deleting a group must not close a tab: unsaved work in
                            // a project is not what the person asked to discard.
                            onDeleteGroup: (groupId) => _rememberTabRow(
                              () => _tabs.deleteGroup(groupId),
                            ),
                            onRenameGroup: (groupId) =>
                                unawaited(_renameTabGroup(groupId)),
                            onCreateGroup: _tabs.tabs.isEmpty
                                ? null
                                : () => _createTabGroup(),
                            onAssignGroup: (tabId, groupId) => _rememberTabRow(
                              () => _tabs.assignGroup(tabId, groupId),
                            ),
                          ),
                        AppTopBar(
                          title: title,
                          compact: compact,
                          tabCount: _tabs.tabs.length,
                          activeTabName: _tabs.active?.title ?? '',
                          activeTabDirty: _tabs.active?.dirty ?? false,
                          onOpenTabs: () => unawaited(_openTabsSheet()),
                          statusLabel: _statusLabel,
                          statusIsError: _statusIsError,
                          statusIcon: _importStatus != null
                              ? Icons.download_outlined
                              : (_saveStatus != null
                                    ? Icons.save_outlined
                                    : null),
                          importIsActive: _importStatus != null,
                          onCancelImport: () =>
                              setState(() => _importCancelled = true),
                          // The bar is the workspace's only title row: it also
                          // owns save state, history and the project menu.
                          projectDirty: editor && _activeSession != null
                              ? (_activeProject?.dirty ?? false)
                              : null,
                          onUndo: editor ? _undoProject : null,
                          onRedo: editor ? _redoProject : null,
                          onRenameProject: editor ? _renameProject : null,
                          onSaveProject: editor ? _saveProject : null,
                          onSaveProjectAs: editor ? _saveProjectAs : null,
                          onCloseProject: editor && !_busy
                              ? _closeProject
                              : null,
                          onExport:
                              editor &&
                                  _activeSession != null &&
                                  widget.projectFilePicker.supportsExport
                              ? _startExport
                              : null,
                          exportQueue: _exportQueue.queue,
                          exportQueueActive: _exportQueue.hasActive,
                          onOpenExportQueue: _openExportQueuePanel,
                          onHome: () => _select(AppDestination.home),
                          onOpenProjects: () =>
                              _select(AppDestination.projects),
                          onOpenLibrary: () => _select(AppDestination.library),
                          onOpenFiles: kIsWeb
                              ? () => _select(AppDestination.files)
                              : null,
                          onOpenSettings: () =>
                              _select(AppDestination.settings),
                          onOpenCommandPalette: _openCommandPalette,
                          onExitEditorPreview: editor
                              ? () => _select(AppDestination.home)
                              : null,
                        ),
                        Expanded(
                          // Stretch, not the Row default of center: a short page
                          // (Settings) otherwise shrank to its content
                          // height and floated in the middle of the workspace, so
                          // the same page title sat at y=120 on Projects and
                          // y=302 on Settings at 1280x800 (measured 2026-10-25).
                          child: Row(
                            crossAxisAlignment: CrossAxisAlignment.stretch,
                            children: [
                              if (!compact && !editor) ...[
                                DesktopNavigation(
                                  selected: _destination,
                                  onSelected: _select,
                                ),
                                const VerticalDivider(width: 1),
                              ],
                              Expanded(child: _workspaceBody()),
                            ],
                          ),
                        ),
                      ],
                    ),
                  ),
                  // In the compact editor the tool dock is the one bottom bar;
                  // the desktop editor has no app navigation bar either, so a
                  // second 60 px row here only shrank the timeline. Destinations
                  // stay one tap away from the top-bar menu.
                  bottomNavigationBar:
                      compact && !(editor && _activeSession != null)
                      ? CompactNavigation(
                          selected: _destination,
                          onSelected: _select,
                        )
                      : null,
                ),
              ),
            ),
          ),
        );
      },
    );
  }

  /// The editor's command surface, so the shell's single Shortcuts map can
  /// drive the transport and timeline the editor owns.
  final GlobalKey<EditorShellPreviewScreenState> _editorKey = GlobalKey(
    debugLabel: 'editor shell preview',
  );

  /// The node that owns the keyboard when no field and no dialog does. Without
  /// it the shell only had `autofocus`, which hands focus to the node once at
  /// mount: after a dialog closed, `primaryFocus` was null, so a shortcut like
  /// `C` for the blade tool reached no handler at all and the keystroke was
  /// silently dropped.
  final FocusNode _shellFocus = FocusNode(debugLabel: 'or shell');
  late final _GuardedShellShortcutManager _shortcutManager =
      _GuardedShellShortcutManager();

  /// Whether the shell's own route is the one currently on top.
  ///
  /// Kept in step by [didChangeDependencies]: `ModalRoute.of` registers a
  /// dependency on the route's `_ModalScopeStatus`, so a push or pop notifies
  /// this element and the flag updates before the next frame. The focus-reclaim
  /// path reads the flag rather than the route, because it runs from a focus
  /// notification, where registering an inherited dependency is not allowed.
  bool _shellRouteIsCurrent = true;

  /// Tracks whether a text field owns the keyboard. The shell rebuilds its key
  /// map when this changes, because a matching shortcut would otherwise consume
  /// typing keys before the field receives them.
  void _handleFocusChange() {
    if (!mounted) return;
    final focused = orTextFieldHasFocus();
    if (focused != _textInputFocused) {
      setState(() => _textInputFocused = focused);
    }
    // A dialog can hand focus back one frame after it pops, so the value read
    // during the notification is not always the value that will be true once
    // the frame is done. Re-read it after the frame: a stale `true` here is a
    // shortcut that silently stops working until the user clicks another field.
    WidgetsBinding.instance.addPostFrameCallback((_) {
      if (!mounted) return;
      final settled = orTextFieldHasFocus();
      if (settled != _textInputFocused) {
        setState(() => _textInputFocused = settled);
      }
      _reclaimShellFocus();
    });
  }

  /// Puts the keyboard back on the shell when nothing holds it.
  ///
  /// A dialog that pops, a panel that rebuilds its subtree or a field that is
  /// disposed mid-edit all leave `primaryFocus` null for a moment. At that
  /// point a shortcut key reaches no handler: it is not swallowed, it simply
  /// never arrives. Measured 2026-11-12 on the blade-cut journey, where `C`
  /// arrived with `primaryFocus == null` and the timeline stayed in select
  /// mode. The shell must never leave the keyboard ownerless; a text field that
  /// asks for focus later still wins, because this only acts when the slot is
  /// empty.
  void _reclaimShellFocus() {
    if (!mounted) return;
    if (_shellFocus.hasFocus) return;
    final primary = FocusManager.instance.primaryFocus;
    // A `FocusScopeNode` is not a key handler. Unfocusing, or a route that pops
    // without restoring focus, leaves the primary focus on the enclosing modal
    // scope; the shell's `Shortcuts` widget is a descendant of that scope, and
    // key dispatch walks up from the focused node, so the map is never reached.
    // The key is not swallowed and not handled elsewhere: it arrives nowhere.
    final ownerless =
        primary == null || (primary is FocusScopeNode && !primary.hasFocus);
    final scopeOnly = primary is FocusScopeNode && primary.hasFocus;
    if (!ownerless && !scopeOnly) return;
    // A dialog that just opened puts focus on its own modal scope, which looks
    // exactly like the ownerless/scope-only case above. Reclaiming then would
    // drag the keyboard back into the shell's route, and since key dispatch
    // starts at the focused node, the dialog's own `DismissIntent` could never
    // fire: Escape did nothing at all. A route on top owns the keyboard.
    if (!_shellRouteIsCurrent) return;
    if (!_shellFocus.canRequestFocus) return;
    _shellFocus.requestFocus();
  }

  TimelineClipClipboard? _clipboardClip;

  /// What the workspace slot draws. While an active project exists the editor
  /// stays mounted (offstage when Home/Settings is in front) so its timeline
  /// playhead, selection, scroll position, right-rail tab and Assistant panel
  /// survive ordinary navigation. Navigation never closes the project; only
  /// Close Project unmounts it through the explicit lifecycle path.
  Widget _workspaceBody() {
    if (_activeSession == null) return _screen();
    final showEditor = _destination == AppDestination.editorPreview;
    final editor = _screen(destination: AppDestination.editorPreview);
    return Stack(
      children: [
        Positioned.fill(
          child: showEditor ? const SizedBox.shrink() : _screen(),
        ),
        Positioned.fill(
          child: Offstage(offstage: !showEditor, child: editor),
        ),
      ],
    );
  }

  Widget _screen({AppDestination? destination}) => switch (destination ??
      _destination) {
    AppDestination.home => HomeScreen(
      canPickProjects: widget.projectFilePicker.isSupported,
      recentProjects: _recentProjects,
      recentProjectsLoaded: _recentProjectsLoaded,
      recentProjectsUnavailable: _recentProjectsUnavailable,
      onNewProject: _createProject,
      onOpenProject: _openProject,
      onOpenRecentProject: _openRecentProject,
      onOpenProjects: () => _select(AppDestination.projects),
      onOpenFiles: kIsWeb ? () => _select(AppDestination.files) : null,
      onOpenResources: _openResources,
      onOpenLibrary: _openLibrary,
      onOpenGuide: _openGuide,
      onUseTemplate: (template) =>
          unawaited(_createProject(template: template)),
      showWelcome: _welcomeLoaded && !_welcomeDismissed,
      onDismissWelcome: _dismissWelcome,
      machineSummary: _hostFacts?.summary,
      exportSummary: _capability?.summary,
      machineWarning: _hostFacts != null && !_hostFacts!.hasExportHeadroom
          ? 'Less than 4 GB free where exports are staged. Free some space '
                'before a long export.'
          : null,
    ),
    AppDestination.projects => ProjectsScreen(
      workspace: _workspaceTree,
      workspaceLoading: _workspaceLoading,
      workspaceError: _workspaceError,
      workspaceFindings: _workspaceFindings,
      onOpenWorkspaceProject: _openWorkspaceProject,
      project: _activeProject,
      canPickProjects: widget.projectFilePicker.isSupported,
      recentProjects: _recentProjects,
      recentProjectsLoaded: _recentProjectsLoaded,
      recentProjectsUnavailable: _recentProjectsUnavailable,
      onNewProject: _createProject,
      onOpenProject: _openProject,
      onOpenRecentProject: _openRecentProject,
      onOpenWorkspace: _openWorkspace,
      onRenameProject: _renameProject,
      onSaveProject: _saveProject,
      onCloseProject: _closeProject,
    ),
    AppDestination.library => LibraryScreen(
      canPickProjects: widget.projectFilePicker.isSupported,
      projectOpen: _activeSession != null,
      templatePreviews: _templatePreviews,
      onUseTemplate: _createProjectFromTemplate,
      onApplyEditStyle: _applyEditStyle,
      onReviewAgentPlan: () => unawaited(_reviewAgentPlan()),
      onReadDirection: _readCreativeDirection,
      myDirections: _myDirections,
      onAddTextPreset: _addTextPresetFromLibrary,
      onAddSoundEffect: _addSoundEffectFromLibrary,
      onOpenEditor: _openWorkspace,
      initialTab: _libraryInitialTab,
      searchAssets: _searchAssetLibrary,
      licenceSummary: _assetLicenceSummary,
      addAsset: _addCatalogueAsset,
      listUserAssets: _listUserAssets,
      pickUserAssetFile: _pickUserAssetFile,
      addUserAsset: _addUserAssetFile,
      removeUserAsset: _removeUserAsset,
      userAssetCredits: _userAssetCredits,
    ),
    AppDestination.files =>
      _webFilesClient != null && _webUploads != null
          ? WebFilesScreen(
              client: _webFilesClient!,
              uploads: _webUploads!,
              onOpenProject: _openHostProjectFromFiles,
            )
          : const SizedBox.shrink(),
    AppDestination.settings => SettingsScreen(
      gateway: widget.gateway,
      project: _activeProject,
      projectGateway: widget.projectGateway,
      session: _activeSession,
      editorSettingsStore: _editorSettingsStore,
      exportCapabilityCache: _exportCapability,
      onCopyDescriptor: _copyDescriptorPath,
      onOpenEditorPreview: () => _select(AppDestination.editorPreview),
      initialSection: _settingsInitialSection,
      onManageSpeechModels: _activeSession == null ? null : _manageSpeechModel,
      assistant: _assistant,
      // A companion renderer asks for its source file through the app's own
      // picker, so the sandbox grant and the bookmark are the ones media import
      // already uses.
      pickCompanionInput: (label, extensions) => widget.projectFilePicker
          .openCompanionInput(label: label, extensions: extensions),
      pickModelFile: () => widget.projectFilePicker.openCompanionInput(
        label: 'AI model',
        extensions: const ['onnx'],
      ),
      onImportCompanionOutput: _activeSession == null
          ? null
          : _importCompanionOutput,
    ),
    AppDestination.editorPreview =>
      _activeSession == null
          ? EditorShellPreviewScreen(
              assistant: _assistant,
              onRecordVoice: _recordVoice,
              onAdjustClipVolume: _adjustClipVolume,
              editorSettingsStore: _editorSettingsStore,
            )
          : EditorShellPreviewScreen(
              assistant: _assistant,
              onRecordVoice: _recordVoice,
              onAdjustClipVolume: _adjustClipVolume,
              editorSettingsStore: _editorSettingsStore,
              key: _editorKey,
              isProjectWorkspace: true,
              project: _activeProject,
              projectGateway: widget.projectGateway,
              projectSession: _activeSession,
              previewSeekPosition:
                  _activeProject?.projectInstanceId ==
                      _pendingPreviewSeekInstance
                  ? _pendingPreviewSeek
                  : null,
              onPreviewSeekConsumed: _consumePreviewSeek,
              onSetSequenceFrameRate: _setSequenceFrameRate,
              onProjectChanged: _adoptProjectView,
              notice: _projectNotice,
              initialMotionStarterId: _pendingMotionStarterId,
              onInitialMotionStarterConsumed: () {
                if (_pendingMotionStarterId == null) return;
                setState(() => _pendingMotionStarterId = null);
              },
              busy: _busy,
              mediaPage: _mediaPage,
              mediaPreviews: Map.unmodifiable(_mediaPreviews),
              mediaPreviewUpdates: _mediaPreviewUpdates,
              mediaLoading: _mediaLoading,
              mediaLoadingMore: _mediaLoadingMore,
              mediaLoadError: _mediaLoadError,
              timelineTracks: _timelineTracks,
              timelineClipPages: Map.unmodifiable(_timelineClipPages),
              timelineMarkerPage: _timelineMarkerPage,
              timelineLoadingMoreTracks: Set.unmodifiable(
                _timelineLoadingMoreTracks,
              ),
              timelineLoadingMoreMarkers: _timelineLoadingMoreMarkers,
              timelineLoading: _timelineLoading,
              timelineLoadError: _timelineLoadError,
              onImportMedia: widget.projectFilePicker.supportsMediaImport
                  ? _importMedia
                  : null,
              onImportMediaFolder: widget.projectFilePicker.supportsMediaImport
                  ? _importMediaFolder
                  : null,
              onLoadMoreMedia: _loadMoreMedia,
              onSearchMedia: _searchMedia,
              onRefreshMedia: _refreshMediaLibrary,
              onRemoveMedia: _removeMedia,
              onRelinkMedia: _relinkMedia,
              onRelinkMissingMedia: _relinkMissingMedia,
              onAddVideoTrack: () =>
                  _addTimelineTrack(ProjectTimelineTrackKind.video),
              onAddAudioTrack: () =>
                  _addTimelineTrack(ProjectTimelineTrackKind.audio),
              onAddTextTrack: () =>
                  _addTimelineTrack(ProjectTimelineTrackKind.text),
              onAddCaptionTrack: () =>
                  _addTimelineTrack(ProjectTimelineTrackKind.caption),
              onOpenMotion: () => unawaited(_openMotionMaterialize()),
              onCopyClip: _copyTimelineClip,
              onPasteClip: _pasteTimelineClip,
              onTimelineViewChanged: _onTimelineViewChanged,
              motionOutputDirectory: _motionOutputDirectory,
              motionInsertLog: _motionInsertLog,
              onInsertMotionClip: _addMaterializedIllustration,
              pickMotionImage: _pickMotionImage,
              pickMotionScene: _pickMotionScene,
              projectPath: _activeProjectPath ?? '',
              onImportCompanionOutput: _importCompanionOutput,
              pickModelFile: () => widget.projectFilePicker.openCompanionInput(
                label: '3D model',
                extensions: const ['gltf', 'glb'],
              ),
              onPreviewScene3d: _previewScene3d,
              onAddScene3dClip: _addScene3dClip,
              onUpdateScene3d: _updateScene3dMedia,
              pickLutTable: _pickLutTable,
              onImportCaptions: _importTimelineCaptions,
              onExportCaptions: _exportTimelineCaptions,
              onGenerateCaptions: _generateCaptions,
              onManageSpeechModel: _manageSpeechModel,
              onGenerateVoiceover: _generateVoiceover,
              onGenerateMusic: _generateMusic,
              onCleanUpAudio: _cleanUpMediaAudio,
              onRetryMediaPreview: _retryMediaPreview,
              onRemoveTimelineTrack: _removeTimelineTrack,
              onSetTimelineTrackState: _setTimelineTrackState,
              onCreateTimelineBus: _createTimelineBus,
              onSetTimelineBusRoom: _setTimelineBusRoom,
              onSetTimelineBusLevel: _setTimelineBusLevel,
              onSetTimelineBusState: _setTimelineBusState,
              onMoveTimelineTrack: _moveTimelineTrack,
              onLoadMoreTimelineClips: _loadMoreTimelineClips,
              onLoadMoreTimelineMarkers: _loadMoreTimelineMarkers,
              onRefreshTimeline: _refreshTimelineFromUi,
              onAddMediaToTimeline: _insertMediaIntoTimeline,
              onEnsureTrack: _ensureTimelineTrack,
              onInsertTimelineTextClip: _insertTimelineTextClip,
              onInsertTimelineCompoundClip: _insertTimelineCompoundClip,
              onListProjectSequences: _listProjectSequences,
              onCreateProjectSequence: _createProjectSequence,
              onRenameSequence: _renameProjectSequence,
              onRemoveSequence: _removeProjectSequence,
              onSetSequenceOutput: _setProjectSequenceOutput,
              onReadSequenceTimeline: _readProjectSequenceTimeline,
              onAddSequenceTrack: _addSequenceTrack,
              onRemoveSequenceClip: _removeSequenceClip,
              onInsertSequenceTitle: _insertSequenceTitle,
              onInsertSequenceMediaClip: _insertSequenceMediaClip,
              onInsertSequenceCaption: _insertSequenceCaption,
              onEditSequenceMarker: _editSequenceMarker,
              onAskMoveSequenceClip: _moveSequenceClip,
              onTrimSequenceClip: _trimSequenceClip,
              onUpdateSequenceTextClip: _updateSequenceTextClip,
              onMoveSequenceClips: _moveSequenceClips,
              onSlipSequenceClip: (id, clip, delta) => _spatialSequenceEdit(
                id,
                clip,
                delta,
                widget.projectGateway.slipSequenceClip,
              ),
              onRollSequenceClip: (id, clip, delta) => _spatialSequenceEdit(
                id,
                clip,
                delta,
                widget.projectGateway.rollSequenceClip,
              ),
              onSlideSequenceClip: (id, clip, delta) => _spatialSequenceEdit(
                id,
                clip,
                delta,
                widget.projectGateway.slideSequenceClip,
              ),
              onMoveSequenceTrack: _moveSequenceTrack,
              onRemoveSequenceTrack: _removeSequenceTrack,
              onSetSequenceTrackState: _setSequenceTrackState,
              onSplitSequenceClip: _splitSequenceClip,
              onRippleDeleteSequenceClip: _rippleDeleteSequenceClip,
              onAskTitleText: _askForTitleText,
              onUpdateTimelineTextClip: _updateTimelineTextClip,
              onUpdateTimelineClipVisualSettings:
                  _updateTimelineClipVisualSettings,
              onUpdateTimelineClipAudioSettings:
                  _updateTimelineClipAudioSettings,
              onUpdateTimelineClipPlaybackRate: _updateTimelineClipPlaybackRate,
              onSetTimelineClipReversed: _setTimelineClipReversed,
              onSetTimelineClipFrozen: _setTimelineClipFrozen,
              onDetectMediaBeats: _detectMediaBeats,
              onMoveTimelineClip: _moveTimelineClip,
              onMoveTimelineClips: _moveTimelineClips,
              onDuplicateTimelineClip: _duplicateTimelineClip,
              onResolveTimelineSnap: _resolveTimelineSnap,
              onDeleteTimelineClip: _deleteTimelineClip,
              onTrimTimelineClip: _trimTimelineClip,
              onResizeTimelineClip: _resizeTimelineClip,
              onSplitTimelineClip: _splitTimelineClip,
              onSlipTimelineClip: _slipTimelineClip,
              onRollTimelineClip: _rollTimelineClip,
              onSlideTimelineClip: _slideTimelineClip,
              onRippleDeleteTimelineClip: _rippleDeleteTimelineClip,
              onAddTimelineMarker: _addTimelineMarker,
              onAddSequenceMarker: _addSequenceTimelineMarker,
              onMoveTimelineMarker: _moveTimelineMarker,
              onRenameTimelineMarker: _renameTimelineMarker,
              onDeleteTimelineMarker: _deleteTimelineMarker,
              onSave: _saveProject,
              onRename: _renameProject,
              onUndo: _undoProject,
              onRedo: _redoProject,
              onClose: _closeProject,
              onDiscardRecovery: _projectNoticeIsStale
                  ? _discardStaleRecovery
                  : null,
              onExport: () => unawaited(_startExport()),
              hasExported:
                  _activeProject?.projectInstanceId != null &&
                  _exportedProjectInstance == _activeProject?.projectInstanceId,
            ),
  };

  void _select(AppDestination destination) {
    setState(() {
      if (destination == AppDestination.settings) {
        _settingsInitialSection = SettingsSection.appearance;
      }
      _destination = destination;
    });
  }

  void _openResources() {
    setState(() {
      _settingsInitialSection = SettingsSection.resources;
      _destination = AppDestination.settings;
    });
  }

  /// The bundled asset catalogue, read from the core rather than from a second
  /// hand-written list in the app.
  ///
  /// A failure is reported as an empty answer HERE only because the panel draws
  /// its own failure line when the call throws; swallowing it would hide the one
  /// case a person needs to see.
  /// The bundled catalogue, through the gateway rather than through `rust.` directly.
  ///
  /// The page is served by the window that owns the catalogue, and a direct binding call
  /// is a call the page cannot make: the library panel would show an empty catalogue in a
  /// browser beside a full one in the window, with nothing to explain the difference.
  Future<List<AssetEntry>> _searchAssetLibrary(String text, String kind) =>
      widget.gateway.searchAssets(query: text, kind: kind);

  Future<String> _assetLicenceSummary(String id) =>
      rust.assetLibraryLicenceSummary(id: id);

  /// The files the person added themselves, read from their own library.
  ///
  /// The root is asked for rather than assumed: `OR_ASSET_ROOT` moves the library,
  /// and a surface that hard-coded `~/.or/assets` would show an empty list on a host
  /// where the variable is set — after telling the person their files were gone.
  Future<List<UserAssetEntry>> _listUserAssets() async {
    final root = await rust.userAssetLibraryRoot();
    final entries = await rust.userAssetLibrary(root: root);
    return [
      for (final entry in entries)
        UserAssetEntry(
          id: entry.id,
          label: entry.label,
          kind: entry.kind,
          summary: entry.summary,
          licence: entry.licence,
          commercialUse: entry.commercialUse,
          needsCredit: entry.needsCredit,
          attribution: entry.attribution,
          author: entry.author,
          origin: entry.origin,
          sha256: entry.sha256,
          bytes: entry.bytes.toInt(),
          file: entry.file,
          state: entry.state,
          stateMessage: entry.stateMessage,
        ),
    ];
  }

  /// Asks the person for a file. The picker is the one media import already uses,
  /// so the sandbox grant and the bookmark are the same.
  Future<String?> _pickUserAssetFile() => widget.projectFilePicker
      .openMediaSources()
      .then((paths) => paths.isEmpty ? null : paths.first);

  /// Adds the chosen file under the facts the person stated.
  Future<String> _addUserAssetFile(String path, UserAssetDraft draft) async {
    final root = await rust.userAssetLibraryRoot();
    final result = await rust.addUserAsset(
      root: root,
      path: path,
      name: draft.name,
      kind: draft.kind,
      summary: draft.summary,
      licence: rust.UserAssetLicenceInput(
        name: draft.licence,
        requiresAttribution: draft.requiresAttribution,
        allowsCommercialUse: draft.allowsCommercialUse,
        allowsDerivatives: draft.allowsDerivatives,
        shareAlike: draft.shareAlike,
      ),
      attribution: draft.attribution,
      origin: draft.origin,
      author: draft.author,
    );
    if (!result.succeeded) {
      // The library's refusals go through the window's one sentence table like every
      // other refusal. This used to answer `${result.message} (${result.errorCode})`,
      // which put a wire identifier in brackets in front of a person -- "That file is
      // larger than the library takes (512 MB). (ASSET_TOO_LARGE)" -- and skipped the
      // table entirely, so six of the library's eight codes never had a sentence and
      // nobody noticed. `projectErrorMessage` falls back to the engine's own sentence
      // when a code is unknown, so this cannot hide a failure it does not explain.
      return projectErrorMessage(
        ProjectGatewayException(result.errorCode, result.message),
      );
    }
    final added = result.asset;
    return added == null
        ? 'The library accepted "${draft.name}".'
        : '"${added.label}" is in your library.';
  }

  /// Removes one entry, answering with what to tell the person.
  Future<String> _removeUserAsset(UserAssetEntry entry) async {
    final root = await rust.userAssetLibraryRoot();
    final result = await rust.deleteUserAsset(root: root, id: entry.id);
    if (!result.succeeded) {
      return projectErrorMessage(
        ProjectGatewayException(result.errorCode, result.message),
      );
    }
    return result.message.isEmpty
        ? '"${entry.label}" is out of your library.'
        : result.message;
  }

  Future<List<String>> _userAssetCredits() async {
    final root = await rust.userAssetLibraryRoot();
    return rust.userAssetCredits(root: root);
  }

  void _openLibrary() {
    setState(() {
      _libraryInitialTab = LibraryTab.templates;
      _destination = AppDestination.library;
    });
  }

  void _openGuide() {
    setState(() {
      _libraryInitialTab = LibraryTab.guide;
      _destination = AppDestination.library;
    });
  }

  /// Reads the dismissal flag. A failure here shows the panel: a preference
  /// file that cannot be read must not hide the only explanation a first-run
  /// user gets.
  /// The first-run panel states what this machine is and what it can write.
  ///
  /// It is measured once, off the frame that shows the panel, and a host that
  /// refuses a command leaves the line out rather than showing a guess.
  Future<void> _loadFirstRunCheck() async {
    HostFacts? facts;
    if (kIsWeb) {
      try {
        final profile = await defaultMachineProfileCache().load();
        facts = HostFacts(
          platformName: profile.osPrettyName,
          osVersion: profile.displayServer,
          cpuCount: profile.logicalCores,
          memoryBytes: profile.memoryBytes,
        );
      } catch (_) {
        facts = null;
      }
    } else {
      try {
        Directory volume;
        try {
          volume = await getApplicationSupportDirectory();
        } catch (_) {
          volume = Directory.current;
        }
        facts = await readHostFacts(volume: volume);
      } catch (_) {
        facts = null;
      }
    }
    // The export capability is NOT measured here. Asking for it opens the
    // FFmpeg encoder table (and on Linux libva/iHD) just to draw a line in the
    // first-run panel, which is not what Home needs (measured 2026-12-28: the
    // probe ran ~211–231 ms before the first frame and loaded ~30 MB of
    // libraries). The panel's machine line is enough at Home; the export line
    // is filled when a surface that needs it is shown: the Export dialog,
    // Settings → Export formats and the Performance report call
    // `<ExportCapabilityCache>.load()` themselves.
    if (!mounted) return;
    setState(() {
      _hostFacts = facts;
    });
  }

  Future<void> _loadWelcome() async {
    var dismissed = false;
    // A read that stalls must not swallow the panel: a first-run user would be
    // left with a bare home screen and no explanation. After this window the
    // panel shows anyway, and a resolved dismissal still hides it.
    _welcomeDeadline = Timer(const Duration(milliseconds: 600), () {
      if (!mounted || _welcomeLoaded) return;
      setState(() => _welcomeLoaded = true);
    });
    try {
      dismissed = (await _welcomeStore.load()).dismissed;
    } catch (_) {
      dismissed = false;
    }
    _welcomeDeadline?.cancel();
    _welcomeDeadline = null;
    if (!mounted) return;
    setState(() {
      _welcomeDismissed = dismissed;
      _welcomeLoaded = true;
    });
  }

  /// Hides the first-run panel and remembers it. A failed write is ignored on
  /// purpose: the panel has already closed, and asking the user to deal with a
  /// preference file to see the app would be a worse outcome than showing the
  /// panel once more on the next start.
  Future<void> _dismissWelcome() async {
    if (!mounted) return;
    setState(() => _welcomeDismissed = true);
    try {
      await _welcomeStore.save(const WelcomeState(dismissed: true));
    } catch (_) {
      // Ignored on purpose: the panel has already closed and the next start
      // shows it once more, which costs less than an error about a pref.
    }
  }

  /// Brings the first-run panel back. It is a real interface state, not a test
  /// hook: a user who dismissed the explanation without reading it has no other
  /// way back to the machine facts it names, and the panel also offers the only
  /// in-app route to the machine warning.
  Future<void> _showWelcome() async {
    if (!mounted) return;
    setState(() {
      _welcomeDismissed = false;
      _destination = AppDestination.home;
    });
    try {
      await _welcomeStore.save(const WelcomeState());
    } catch (_) {
      // Ignored on purpose: the panel is already on screen; a failed write
      // costs one extra showing on the next start, never a lost edit.
    }
  }

  Future<void> _openCommandPalette() => showOrCommandPalette(
    context,
    _select,
    actions: [
      CommandPaletteAction(label: 'New Project', onSelected: _createProject),
      CommandPaletteAction(label: 'Open Project', onSelected: _openProject),
      CommandPaletteAction(label: 'Open Library', onSelected: _openLibrary),
      CommandPaletteAction(label: 'Open Guide', onSelected: _openGuide),
      CommandPaletteAction(
        label: 'Show the Introduction',
        onSelected: () => unawaited(_showWelcome()),
      ),
      CommandPaletteAction(
        label: 'Keyboard Shortcuts',
        onSelected: () => unawaited(showOrShortcutSheet(context)),
      ),
      if (_exports.isNotEmpty)
        CommandPaletteAction(
          label: 'Show Work in Progress',
          onSelected: () => unawaited(_openJobCenter()),
        ),
      if (_activeSession != null) ...[
        CommandPaletteAction(label: 'Save Project', onSelected: _saveProject),
        CommandPaletteAction(
          label: 'Save Project As…',
          onSelected: () => unawaited(_saveProjectAs()),
        ),
        CommandPaletteAction(
          label: 'Rename Project',
          onSelected: _renameProject,
        ),
        CommandPaletteAction(
          label: 'Undo Project Change',
          onSelected: _undoProject,
        ),
        CommandPaletteAction(
          label: 'Redo Project Change',
          onSelected: _redoProject,
        ),
        CommandPaletteAction(label: 'Close Project', onSelected: _closeProject),
        CommandPaletteAction(
          label: 'Illustration Video',
          onSelected: () => unawaited(_openMotionMaterialize()),
        ),
        // Editing commands live where the editing happens: a pointer user
        // finds them in the timeline menu, a keyboard user types them here.
        if (_destination == AppDestination.editorPreview) ...[
          CommandPaletteAction(
            label: 'Split Clip at Playhead',
            onSelected: () => _editorKey.currentState?.splitSelectedClip(),
          ),
          CommandPaletteAction(
            label: 'Ripple Delete Selected Clip',
            onSelected: () =>
                _editorKey.currentState?.rippleDeleteSelectedClip(),
          ),
          CommandPaletteAction(
            label: 'Delete Selected Clip',
            onSelected: () =>
                _editorKey.currentState?.confirmDeleteSelectedClip(),
          ),
          CommandPaletteAction(
            label: 'Zoom Timeline In',
            onSelected: () => _editorKey.currentState?.zoomTimelineBy(1.25),
          ),
          CommandPaletteAction(
            label: 'Zoom Timeline Out',
            onSelected: () => _editorKey.currentState?.zoomTimelineBy(0.8),
          ),
          CommandPaletteAction(
            label: 'Fit Timeline to Window',
            onSelected: () => _editorKey.currentState?.fitTimeline(),
          ),
          CommandPaletteAction(
            label: 'Reverse Selected Clip',
            onSelected: () =>
                _editorKey.currentState?.toggleSelectedClipReverse(),
          ),
          CommandPaletteAction(
            label: 'Freeze Selected Clip',
            onSelected: () =>
                _editorKey.currentState?.toggleSelectedClipFrozen(),
          ),
          CommandPaletteAction(
            label: 'Select Next Clip',
            onSelected: () => _editorKey.currentState?.selectAdjacentClip(1),
          ),
          CommandPaletteAction(
            label: 'Select Previous Clip',
            onSelected: () => _editorKey.currentState?.selectAdjacentClip(-1),
          ),
          CommandPaletteAction(
            label: 'Open the Selected Sequence',
            onSelected: () =>
                _editorKey.currentState?.openSelectedCompoundClip(),
          ),
          CommandPaletteAction(
            label: 'Toggle Snapping',
            onSelected: () => _editorKey.currentState?.toggleSnapping(),
          ),
          CommandPaletteAction(
            label: 'Add Marker at Playhead',
            onSelected: () => _editorKey.currentState?.addMarkerAtPlayhead(),
          ),
          if (widget.projectFilePicker.supportsExport)
            CommandPaletteAction(
              label: 'Export Timeline as OTIO…',
              onSelected: () => unawaited(_exportOtio()),
            ),
          if (_activeSession != null)
            CommandPaletteAction(
              label: 'Import Timeline from OTIO…',
              onSelected: () => unawaited(_importOtio()),
            ),
          if (widget.projectFilePicker.supportsMediaImport) ...[
            CommandPaletteAction(
              label: 'Import Media…',
              onSelected: () => unawaited(_importMedia()),
            ),
            CommandPaletteAction(
              label: 'Import Media Folder…',
              onSelected: () => unawaited(_importMediaFolder()),
            ),
          ],
          for (final tool in const ['Media', 'Text', 'Audio', 'Motion'])
            CommandPaletteAction(
              label: 'Show $tool Panel',
              onSelected: () => _editorKey.currentState?.selectTool(tool),
            ),
          // The palette is the second door onto the advanced surface.
          // `docs/design/ux-invariants.md` promises it: the Inspector tab is
          // hidden unless Settings enables it OR the user opens it from here, and
          // opening it once reveals the tab for the session without changing the
          // stored preference. Measured 2026-12-08: the method existed and no
          // surface called it, so the promise and the switch both did nothing.
          CommandPaletteAction(
            label: 'Show Inspector Panel',
            onSelected: () => _editorKey.currentState?.showInspectorPanel(),
          ),
          CommandPaletteAction(
            label: 'Build a Cut in an Edit Style…',
            onSelected: () => unawaited(_chooseEditStyle()),
          ),
          CommandPaletteAction(
            label: 'Review an Assistant Plan…',
            onSelected: () => unawaited(_reviewAgentPlan()),
          ),
          if (widget.projectFilePicker.supportsExport)
            CommandPaletteAction(
              label: 'Export Video',
              onSelected: () => unawaited(_startExport()),
            ),
        ],
      ],
    ],
  );

  /// The project-adjacent folder for materialised motion clips. A project file
  /// always has a directory, and `generated/` is the same convention `or mcp`
  /// uses, so a rendered clip survives restarts like any imported media.
  String? get _motionOutputDirectory {
    final path = _activeProjectPath;
    if (path == null || path.isEmpty) return null;
    if (kIsWeb) {
      // The path belongs to the host; the browser cannot create folders, and
      // the host creates this one before it materialises the clip.
      final normalized = path.replaceAll('\\', '/');
      final slash = normalized.lastIndexOf('/');
      final parent = slash > 0 ? normalized.substring(0, slash) : '';
      return parent.isEmpty ? 'generated' : '$parent/generated';
    }
    try {
      final directory = Directory(
        '${Directory(path).parent.path}${Platform.pathSeparator}generated',
      );
      directory.createSync(recursive: true);
      return directory.path;
    } catch (_) {
      return null;
    }
  }

  /// Picks one PNG cutout through the shared picker, so the same path works on
  /// macOS and Android SAF and can be driven by the UI harness.
  Future<String?> _pickMotionImage() async {
    try {
      final sources = await widget.projectFilePicker.openMediaSources();
      for (final source in sources) {
        if (source.toLowerCase().endsWith('.png')) return source;
      }
      _showUnavailable('Choose a PNG image to import.');
      return null;
    } on ProjectSafStorageException catch (error) {
      _showUnavailable(error.message);
      return null;
    } catch (_) {
      _showUnavailable('An image could not be selected.');
      return null;
    }
  }

  /// Picks one `.ormotion.json` scene, one `.svg` drawing or one Lottie (`.json`
  /// or `.lottie`) animation, so a scene authored by the CLI or an agent — or a
  /// logo or a motion a designer sent — can be opened and edited in the canvas.
  ///
  /// An SVG arrives here rather than at the media importer because what a person
  /// wants from an imported logo is an editable drawing, not a picture of one:
  /// the reader turns its shapes into path nodes.
  ///
  /// This asks the picker for a scene file rather than reusing the multi-select
  /// media panel. The button is labelled "Open a scene file (.ormotion.json)",
  /// and a media panel that accepts video and audio is the wrong dialog for that
  /// promise: it offers files this action cannot open, it cannot be told which
  /// one the person meant when several are chosen, and on macOS the media panel
  /// takes no type filter at all. One labelled file dialog matches the control,
  /// and the extension is still checked afterwards because a platform picker is
  /// a hint, not a guarantee.
  /// Asks for one `.cube` lookup table to add to the open project.
  ///
  /// The extension is checked here as well as offered to the panel, because a
  /// platform picker is a hint and not a guarantee: a file with any other
  /// extension is refused before the bridge reads it.
  Future<String?> _pickLutTable() async {
    try {
      final source = await widget.projectFilePicker.openCompanionInput(
        label: 'Lookup table (.cube)',
        extensions: const ['cube'],
      );
      if (source == null || source.isEmpty) return null;
      if (!source.toLowerCase().endsWith('.cube')) {
        _showUnavailable('Choose a lookup table (.cube).');
        return null;
      }
      return source;
    } on ProjectSafStorageException catch (error) {
      _showUnavailable(error.message);
      return null;
    } catch (_) {
      _showUnavailable('A lookup table could not be selected.');
      return null;
    }
  }

  Future<String?> _pickMotionScene() async {
    try {
      final source = await widget.projectFilePicker.openCompanionInput(
        label: 'Motion scene, drawing or animation',
        extensions: const ['ormotion.json', 'json', 'svg', 'lottie'],
      );
      if (source == null || source.isEmpty) return null;
      final lowered = source.toLowerCase();
      if (!lowered.endsWith('.json') &&
          !lowered.endsWith('.svg') &&
          !lowered.endsWith('.lottie')) {
        _showUnavailable(
          'Choose a motion scene (.ormotion.json), a drawing (.svg) or an animation (.json, .lottie).',
        );
        return null;
      }
      return source;
    } on ProjectSafStorageException catch (error) {
      _showUnavailable(error.message);
      return null;
    } catch (_) {
      _showUnavailable('A scene file could not be selected.');
      return null;
    }
  }

  /// Turns a code file into a persistent, ordinary media item in the active project.
  Future<void> _openMotionMaterialize() async {
    final session = _activeSession;
    if (session == null) return;
    final rawGateway = widget.projectGateway;
    final aiGateway = rawGateway is ProjectAiGenerationGateway
        ? rawGateway as ProjectAiGenerationGateway
        : null;
    var currentSettings = const ProjectAiGenerationSettings(
      width: 1920,
      height: 1080,
      frameRateNumerator: 30,
      frameRateDenominator: 1,
    );
    if (aiGateway != null) {
      try {
        currentSettings = (await aiGateway.aiGenerationSettings(session))
            .settings;
      } catch (_) {
        // The dialog still opens with the documented default.
      }
    }
    if (!mounted) return;
    await showMotionMaterializeDialog(
      context: context,
      chooseSource: _pickMotionSource,
      chooseDestination: _pickMotionDestination,
      width: currentSettings.width,
      height: currentSettings.height,
      frameRateNumerator: currentSettings.frameRateNumerator,
      frameRateDenominator: currentSettings.frameRateDenominator,
      render: (request) async {
        _lastMotionRequest = request;
        if (aiGateway != null) {
          final target = ProjectAiGenerationSettings(
            width: request.width,
            height: request.height,
            frameRateNumerator: request.frameRate,
            frameRateDenominator: request.frameRateDenominator,
          );
          if (!currentSettings.matchesSize(
            target.width,
            target.height,
            target.frameRateNumerator,
            target.frameRateDenominator,
          )) {
            final project = _activeProject;
            if (project != null) {
              final updated = await _runProjectActionAtSnapshot(
                project,
                (session, current) => aiGateway.setAiGeneration(
                  session,
                  current,
                  width: target.width,
                  height: target.height,
                  frameRateNumerator: target.frameRateNumerator,
                  frameRateDenominator: target.frameRateDenominator,
                ),
              );
              if (updated == null) {
                return MotionMaterializationOutcome(
                  succeeded: false,
                  destinationPath: request.destinationPath,
                  frameCount: 0,
                  width: target.width,
                  height: target.height,
                  frameRateNumerator: target.frameRateNumerator,
                  frameRateDenominator: target.frameRateDenominator,
                  bytesWritten: 0,
                  errorCode: 'AI_GENERATION_SETTINGS_FAILED',
                  message:
                      'The project AI generation settings could not be saved.',
                );
              }
              currentSettings = target;
            }
          }
        }
        final outcome = await rawGateway.materializeIllustration(
          sourcePath: request.sourcePath,
          destinationPath: request.destinationPath,
          frameRateNumerator: request.frameRate,
          frameRateDenominator: request.frameRateDenominator,
          width: request.width,
          height: request.height,
          title: request.title,
        );
        return outcome;
      },
      addToTimeline: _addMaterializedIllustrationOutcome,
    );
  }

  Future<String?> _pickMotionSource() async {
    try {
      final sources = await widget.projectFilePicker.openMediaSources();
      if (sources.isEmpty) return null;
      if (sources.length != 1) {
        _showUnavailable('Select one code file to illustrate.');
        return null;
      }
      final source = sources.single;
      // The picker offers every file the platform will show, so a project file
      // can be chosen here; naming the requirement beats failing at render time.
      if (!source.toLowerCase().endsWith('.rs')) {
        _showUnavailable('Choose a Rust source file (.rs) to illustrate.');
        return null;
      }
      return source;
    } on ProjectSafStorageException catch (error) {
      _showUnavailable(error.message);
      return null;
    } catch (_) {
      _showUnavailable('A code file could not be selected.');
      return null;
    }
  }

  Future<String?> _pickMotionDestination(String suggestedName) async {
    if (!widget.projectFilePicker.supportsExport) {
      _showUnavailable('Choose an output location is unavailable here.');
      return null;
    }
    try {
      return await widget.projectFilePicker.saveExportPath(
        suggestedName: suggestedName,
        profile: ExportProfile.matroskaFfv1PcmS16le,
      );
    } on ProjectSafStorageException catch (error) {
      _showUnavailable(error.message);
      return null;
    } catch (_) {
      _showUnavailable(exportLocationUnavailableSentence);
      return null;
    }
  }

  /// The dialog owns the rendered outcome, so it records the clip it inserted.
  Future<bool> _addMaterializedIllustrationOutcome(
    MotionMaterializationOutcome outcome,
  ) async {
    final request = _lastMotionRequest;
    final added = await _addMaterializedIllustration(
      outcome.destinationPath,
      generationKind: 'code',
      generationSource: request?.sourcePath,
      generationWidth: outcome.width,
      generationHeight: outcome.height,
      generationFrameRateNumerator: outcome.frameRateNumerator,
      generationFrameRateDenominator: outcome.frameRateDenominator,
      generationSettings: ProjectAiGenerationSettings(
        width: outcome.width,
        height: outcome.height,
        frameRateNumerator: outcome.frameRateNumerator,
        frameRateDenominator: outcome.frameRateDenominator,
      ),
    );
    if (added) {
      _motionInsertLog.record(
        MotionInsertRecord(
          outputPath: outcome.destinationPath,
          sceneName: fileNameOf(outcome.destinationPath),
          width: outcome.width,
          height: outcome.height,
          frameCount: outcome.frameCount,
          source: MotionInsertSource.dialog,
        ),
      );
    }
    return added;
  }

  /// Puts a rendered motion clip on the timeline.
  ///
  /// `at` is where a drag released it. A landing inside an existing clip goes in
  /// `overwrite` mode rather than being nudged to a gap: the gesture said "here",
  /// and moving it would be the timeline quietly deciding it knows better. The
  /// engine splits the clip it lands in and reports no overlap, so a drop on top
  /// of something is an edit rather than a refusal.
  Future<bool> _addMaterializedIllustration(
    String path, {
    ProjectRationalTime? at,
    String generationKind = 'asset',
    String? generationSource,
    int? generationWidth,
    int? generationHeight,
    int? generationFrameRateNumerator,
    int? generationFrameRateDenominator,
    ProjectAiGenerationSettings? generationSettings,
  }) async {
    final session = _activeSession;
    var project = _activeProject;
    if (session == null || project == null) return false;
    if (_busy) {
      // The dialog that calls this stays open on `false`, so silence here is a
      // button that closes nothing and says nothing. Say which action it is
      // waiting for.
      _refuseWhileRunning();
      return false;
    }

    try {
      var media = await _findMaterializedMedia(session, project, path);
      if (media == null) {
        final imported = await _runProjectActionAtSnapshot(
          project,
          (session, current) =>
              widget.projectGateway.importMedia(session, current, path),
        );
        if (imported == null || !identical(session, _activeSession)) {
          return false;
        }
        project = imported;
        media = await _findMaterializedMedia(session, project, path);
      }
      if (media == null) {
        _showUnavailable(
          'The rendered video could not be found in the media library.',
        );
        return false;
      }
      final mediaId = media.mediaId;

      // Record what generated this asset: its actual resolution/frame rate and
      // the generation configuration it was produced with, so a later settings
      // change can name exactly which assets are outdated.
      final rawGateway = widget.projectGateway;
      final aiGateway = rawGateway is ProjectAiGenerationGateway
          ? rawGateway as ProjectAiGenerationGateway
          : null;
      if (aiGateway != null) {
        var settings = generationSettings;
        if (settings == null) {
          try {
            settings = (await aiGateway.aiGenerationSettings(session)).settings;
          } catch (_) {
            settings = null;
          }
        }
        final resolved = settings;
        if (resolved != null && identical(session, _activeSession)) {
          final recorded = await _runProjectActionAtSnapshot(
            project,
            (session, current) => aiGateway.recordMediaGeneration(
              session,
              current,
              mediaId: mediaId,
              kind: generationKind,
              source: generationSource,
              width: generationWidth ?? resolved.width,
              height: generationHeight ?? resolved.height,
              frameRateNumerator:
                  generationFrameRateNumerator ?? resolved.frameRateNumerator,
              frameRateDenominator:
                  generationFrameRateDenominator ??
                  resolved.frameRateDenominator,
              settingsWidth: resolved.width,
              settingsHeight: resolved.height,
              settingsFrameRateNumerator: resolved.frameRateNumerator,
              settingsFrameRateDenominator: resolved.frameRateDenominator,
            ),
          );
          if (recorded != null && identical(session, _activeSession)) {
            project = recorded;
          }
        }
      }

      var tracks = await widget.projectGateway.listTimelineTracks(session);
      if (!_matchesTimelineProject(tracks, project)) {
        await _refreshProjectState(session);
        _showUnavailable(
          'The timeline changed. Try adding the rendered video again.',
        );
        return false;
      }
      var videoTrack = _firstUnlockedVideoTrack(tracks.items);
      if (videoTrack == null) {
        final updated = await _runProjectActionAtSnapshot(
          project,
          (session, current) => widget.projectGateway.addTimelineTrack(
            session,
            current,
            ProjectTimelineTrackKind.video,
          ),
        );
        if (updated == null || !identical(session, _activeSession)) {
          return false;
        }
        project = updated;
        tracks = await widget.projectGateway.listTimelineTracks(session);
        if (!_matchesTimelineProject(tracks, project)) {
          await _refreshProjectState(session);
          _showUnavailable('The new video track could not be loaded.');
          return false;
        }
        videoTrack = _firstUnlockedVideoTrack(tracks.items);
      }
      if (videoTrack == null) {
        _showUnavailable('An unlocked video track could not be created.');
        return false;
      }

      // A drop says where it landed; anything else appends. A landing is placed
      // with `overwrite`, so a clip dropped on top of another splits it instead of
      // being refused for overlapping — the gesture named a moment, and moving it
      // to the first gap would be the timeline overriding the person.
      final landing = at;
      final timelineStart =
          landing ?? await _projectContentEnd(session, project, tracks);
      final duration =
          media.firstVideoDuration ??
          media.containerDuration ??
          ProjectRationalTime.tryParse(media.duration ?? '');
      if (duration == null || !duration.isPositive) {
        _showUnavailable('The rendered video has no readable duration.');
        return false;
      }

      final inserted = await _runProjectActionAtSnapshot(
        project,
        (session, current) => widget.projectGateway.insertTimelineClip(
          session,
          current,
          trackId: videoTrack!.trackId,
          mediaId: media!.mediaId,
          timelineStart: timelineStart,
          sourceStart: ProjectRationalTime(BigInt.zero, 1),
          duration: duration,
          mode: insertModeForDrop(landing),
        ),
      );
      if (inserted == null || !identical(session, _activeSession)) {
        return false;
      }
      _pendingPreviewSeek = timelineStart;
      _pendingPreviewSeekInstance = inserted.projectInstanceId;
      _select(AppDestination.editorPreview);
      setState(() => _projectNotice = 'Illustration added to the timeline.');
      return true;
    } on ProjectGatewayException catch (error) {
      if (error.code == 'PROJECT_CHANGED' &&
          identical(session, _activeSession)) {
        await _refreshProjectState(session);
      }
      _showUnavailable(projectErrorMessage(error));
      return false;
    } catch (_) {
      _showUnavailable(
        'The rendered video could not be added to the timeline.',
      );
      return false;
    }
  }

  Future<ProjectMediaItem?> _findMaterializedMedia(
    ProjectSessionHandle session,
    ProjectReadModel project,
    String path,
  ) async {
    final first = await widget.projectGateway.listMediaPage(
      session,
      offset: 0,
      limit: _mediaPageSize,
    );
    if (!_matchesProject(first, project)) {
      throw const ProjectGatewayException(
        'PROJECT_CHANGED',
        'The media library changed while the rendered video was being added.',
      );
    }
    if (first.totalCount == 0) return null;

    // The command path stores the source it read, which on macOS is the
    // resolved file: `/tmp` is a symlink to `/private/tmp`, and a library on a
    // linked volume resolves elsewhere again. Comparing raw absolute paths
    // silently misses the media that was just imported.
    final expectedPath = canonicalSourcePath(path);
    var offset = ((first.totalCount - 1) ~/ first.limit) * first.limit;
    while (true) {
      final page = offset == 0
          ? first
          : await widget.projectGateway.listMediaPage(
              session,
              offset: offset,
              limit: _mediaPageSize,
            );
      if (!_matchesProject(page, project)) {
        throw const ProjectGatewayException(
          'PROJECT_CHANGED',
          'The media library changed while the rendered video was being added.',
        );
      }
      for (final item in page.items.reversed) {
        final sourcePath = _mediaSourcePath(item);
        if (sourcePath != null &&
            canonicalSourcePath(sourcePath) == expectedPath) {
          return item;
        }
      }
      if (offset == 0) return null;
      offset = (offset - _mediaPageSize).clamp(0, offset).toInt();
    }
  }

  ProjectTimelineTrack? _firstUnlockedVideoTrack(
    List<ProjectTimelineTrack> tracks,
  ) {
    for (final track in tracks) {
      if (track.kind == ProjectTimelineTrackKind.video && !track.state.locked) {
        return track;
      }
    }
    return null;
  }

  Future<ProjectRationalTime> _projectContentEnd(
    ProjectSessionHandle session,
    ProjectReadModel project,
    ProjectTimelineTracks tracks,
  ) async {
    if (!_matchesTimelineProject(tracks, project)) {
      throw const ProjectGatewayException(
        'PROJECT_CHANGED',
        'The timeline changed while its content end was being read.',
      );
    }
    var end = ProjectRationalTime(BigInt.zero, 1);
    for (final track in tracks.items) {
      if (track.clipCount == 0) continue;
      // Canonical tracks are time-ordered and reject overlap, so their last
      // clip gives the exact end without paging through the whole project.
      final offset = (track.clipCount - _timelineClipPageSize)
          .clamp(0, track.clipCount)
          .toInt();
      final page = await widget.projectGateway.listTimelineClips(
        session,
        trackId: track.trackId,
        offset: offset,
        limit: _timelineClipPageSize,
      );
      if (!_matchesTimelineClipPage(
        page,
        project,
        trackId: track.trackId,
        offset: offset,
        clipCount: track.clipCount,
      )) {
        throw const ProjectGatewayException(
          'PROJECT_CHANGED',
          'The timeline changed while its content end was being read.',
        );
      }
      final trackEnd = page.items.last.timelineEnd;
      if (trackEnd.compareTo(end) > 0) end = trackEnd;
    }
    return end;
  }

  void _consumePreviewSeek() {
    if (_pendingPreviewSeek == null || !mounted) return;
    setState(() {
      _pendingPreviewSeek = null;
      _pendingPreviewSeekInstance = null;
    });
  }

  void _openWorkspace() {
    if (_activeSession != null) _select(AppDestination.editorPreview);
  }

  Future<void> _createProject({ProjectTemplate? template}) async {
    if (!_checkFileLifecycleAvailable()) return;
    if (_busy) {
      _refuseWhileRunning();
      return;
    }
    setState(() => _busy = true);
    // Starter text is placed after this action releases `_busy`: the timeline
    // commands refuse to run while another action owns the project, so placing
    // them inside the try would silently drop every template overlay.
    var startingOverlays = false;
    try {
      final request = await _askProjectName(
        initialName: template?.suggestedName ?? '',
        showFrameRate: template == null,
      );
      if (request == null || !mounted) return;
      final name = request.name;
      final String? selectedPath;
      final hostProjects = widget.projectGateway is HostRecentProjects
          ? widget.projectGateway as HostRecentProjects
          : null;
      if (kIsWeb && hostProjects != null) {
        final suggested = await hostProjects.suggestedProjectPath(
          _suggestedProjectFileName(name),
        );
        if (!mounted) return;
        selectedPath = await showDialog<String>(
          context: context,
          builder: (_) => HostProjectPathDialog(initialPath: suggested),
        );
      } else {
        selectedPath = await widget.projectFilePicker.saveProjectPath(
          suggestedName: _suggestedProjectFileName(name),
        );
      }
      if (selectedPath == null || !mounted) return;
      final path = _withProjectExtension(selectedPath);
      if (path == _activeProjectPath) {
        _showUnavailable('That project is already open.');
        return;
      }
      final recovery = await _prepareRecovery(path, forCreate: true);
      if (!recovery.proceed || !mounted) return;
      var resolvedRecovery = recovery;
      // A workspace — desktop or the host workspace behind a browser — adds a
      // tab on New Project and leaves the open project, its session and its
      // unsaved changes alone.
      resolvedRecovery = await _resolveRecovery(path, recovery);
      if (!resolvedRecovery.proceed || !mounted) return;
      final session = await widget.projectGateway.createProject(path, name);
      // Set the chosen rate before the workspace loads so the first summary,
      // timeline fetch and preview already agree on it, and creation does not
      // trigger a second refresh cycle. A template carries its own rate, so a
      // template project never asks for one.
      await _applyInitialFrameRate(
        session,
        request.frameRate ?? template?.frameRate,
      );
      if (template != null) await _applyTemplateCanvas(session, template);
      // A template that carries a composition opens the Motion panel with it
      // loaded. The panel shows the preview and the insert action, so the user
      // decides when the render happens.
      _pendingMotionStarterId = template?.motionStarterId;
      final syncNotice = await _syncNotice(path);
      await _startProject(
        session,
        path,
        notice: combineNotices(resolvedRecovery.notice, syncNotice),
      );
      startingOverlays = template != null;
    } on ProjectGatewayException catch (error) {
      _showProjectError(error);
    } on ProjectSafStorageException catch (error) {
      _showUnavailable(error.message);
    } on UnsupportedError {
      // A page has no host directory to name, so its picker throws instead of
      // answering a path. That used to read "The new project could not be
      // created" as if the host had refused the write.
      _showUnavailable(
        'Creating a project needs the machine that owns the project: create it '
        'in the window, then the page follows the project it has open. Open '
        'another project the same way.',
      );
    } catch (_) {
      _showUnavailable('The new project could not be created.');
    } finally {
      if (mounted) setState(() => _busy = false);
    }
    if (startingOverlays && template != null) {
      await _insertTemplateOverlays(template);
    }
  }

  /// Applies the frame rate chosen in the create dialog through the same
  /// validated setting command the Viewer uses. Without it a fresh project has
  /// no sequence rate, so Play and frame stepping stay disabled until the user
  /// finds that control.
  Future<void> _applyInitialFrameRate(
    ProjectSessionHandle session,
    ProjectRationalRate? rate,
  ) async {
    if (rate == null) return;
    try {
      final current = await widget.projectGateway.summary(session);
      final result = await widget.projectGateway.setTimelineSequenceFrameRate(
        session,
        current,
        rate,
      );
      if (!result.succeeded) {
        // The sequence settings are refused by code, so the window's one sentence
        // table answers first: the engine's own text for `INVALID_SEQUENCE_FRAME_RATE`
        // is a fragment, and a sentence for it already existed and was unreachable.
        _showUnavailable(
          projectErrorMessage(
            ProjectGatewayException(result.errorCode, result.message),
          ),
        );
      }
    } on ProjectGatewayException catch (error) {
      _showProjectError(error);
    }
  }

  Future<void> _createProjectFromTemplate(ProjectTemplate template) =>
      _createProject(template: template);

  /// Picks a style from the editor and hands it to [_applyEditStyle].
  ///
  /// The Library shows the same styles as cards; this is the one hop the palette
  /// and the editor offer, so a style is never something a person has to know
  /// lives on another screen.
  Future<void> _chooseEditStyle() async {
    final style = await showDialog<EditStyle>(
      context: context,
      builder: (context) => EditStylePickerDialog(styles: bundledEditStyles),
    );
    if (style == null || !mounted) return;
    await _applyEditStyle(style);
  }

  /// Cuts the open project's media with a style's pacing rules.
  ///
  /// The plan is computed from what the project actually holds, shown as a
  /// review, and only then written through the ordinary clip commands. The
  /// result is a normal timeline: a title clip, media clips that can be
  /// trimmed or moved, and one history step per insert.
  Future<void> _applyEditStyle(EditStyle style) async {
    final session = _activeSession;
    final current = _activeProject;
    if (session == null || current == null) {
      _showUnavailable(
        'Open a project first. ${style.name} cuts the media already in it.',
      );
      return;
    }
    final List<ProjectMediaItem> items;
    final ProjectTimelineSequenceSettings sequence;
    final ProjectTimelineTracks tracks;
    try {
      final collected = <ProjectMediaItem>[];
      var offset = 0;
      while (true) {
        final page = await widget.projectGateway.listMediaPage(
          session,
          offset: offset,
          limit: _mediaPageSize,
        );
        collected.addAll(page.items);
        final next = page.nextOffset;
        if (next == null || next <= offset || collected.length >= 500) break;
        offset = next;
      }
      items = collected;
      sequence = await widget.projectGateway.timelineSequenceSettings(session);
      tracks = await widget.projectGateway.listTimelineTracks(session);
    } on ProjectGatewayException catch (error) {
      _showUnavailable(projectErrorMessage(error));
      return;
    }
    if (!mounted) return;

    final rate = sequence.sequenceFrameRate;
    final fps = rate == null
        ? 30
        : (rate.numerator.toDouble() / rate.denominator).round().clamp(1, 240);
    final sources = <EditStyleSource>[];
    final labels = <String, String>{};
    for (final item in items) {
      final duration = item.firstVideoDuration ?? item.containerDuration;
      if (duration == null) continue;
      final label = _mediaLabel(item.sourceUri);
      labels[item.mediaId] = label;
      sources.add(
        EditStyleSource(
          mediaId: item.mediaId,
          frames: (duration.secondsForDisplay * fps).round(),
          hasVideo: item.hasVideo,
          label: label,
        ),
      );
    }
    final plan = planEditStyleCut(
      style: style,
      sources: sources,
      frameRate: fps,
    );
    if (plan.isEmpty) {
      _showUnavailable(plan.notes.first);
      return;
    }
    final baseFrame = (_projectContentEndFromTracks(
      tracks,
      fps,
    )).clamp(0, 1 << 40);
    final titleText = style.title
        ? editStyleTitle(style, projectName: current.name)
        : null;
    final approved = await showDialog<bool>(
      context: context,
      builder: (context) => EditStylePlanDialog(
        plan: plan,
        title: titleText,
        labels: labels,
        appendsAfter: baseFrame > 0,
        onPlanWithAssistant: _activeSession == null
            ? null
            : () => unawaited(_reviewAgentPlan(style: plan.style)),
      ),
    );
    if (approved != true || !mounted) return;

    await _insertPlanClips(
      session: session,
      tracks: tracks,
      baseFrame: baseFrame,
      fps: fps,
      shots: [
        for (final shot in plan.shots)
          (
            mediaId: shot.mediaId,
            startFrame: shot.startFrame,
            sourceStartFrame: shot.sourceStartFrame,
            frameCount: shot.frameCount,
          ),
      ],
      title: titleText,
      notice:
          '${style.name}: ${plan.shots.length} '
          '${plan.shots.length == 1 ? 'clip' : 'clips'}'
          '${titleText == null ? '' : ' and a title'} added to the timeline.',
    );
  }

  /// Writes a reviewed plan through the ordinary clip commands.
  ///
  /// Every insert is its own history step, so Undo removes the cut one clip at
  /// a time and each clip is editable like any other. Each command is sent
  /// against the project revision the previous one returned, so a plan cannot
  /// fail because the media import that preceded it advanced the revision. A
  /// failure stops the run and reports why; it never leaves half a plan
  /// silently applied.
  Future<void> _insertPlanClips({
    required ProjectSessionHandle session,
    required ProjectTimelineTracks tracks,
    required int baseFrame,
    required int fps,
    required List<
      ({String mediaId, int startFrame, int sourceStartFrame, int frameCount})
    >
    shots,
    required String? title,
    required String notice,
  }) async {
    try {
      await _refreshProjectState(session);
      if (!mounted || !identical(session, _activeSession)) return;
      var current = _activeProject;
      if (current == null) return;
      var knownTracks = await widget.projectGateway.listTimelineTracks(session);
      var track = _firstUnlockedVideoTrack(knownTracks.items);
      if (track == null) {
        final updated = await _runProjectActionAtSnapshot(
          current,
          (session, current) => widget.projectGateway.addTimelineTrack(
            session,
            current,
            ProjectTimelineTrackKind.video,
          ),
        );
        if (updated == null || !mounted) return;
        current = updated;
        knownTracks = await widget.projectGateway.listTimelineTracks(session);
        track = _firstUnlockedVideoTrack(knownTracks.items);
      }
      if (track == null) {
        _showUnavailable('The timeline has no video track to build on.');
        return;
      }
      final trackId = track.trackId;
      for (final shot in shots) {
        if (!mounted) return;
        final updated = await _runProjectActionAtSnapshot(
          current!,
          (session, current) => widget.projectGateway.insertTimelineClip(
            session,
            current,
            trackId: trackId,
            mediaId: shot.mediaId,
            timelineStart: ProjectRationalTime(
              BigInt.from(baseFrame + shot.startFrame),
              fps,
            ),
            sourceStart: ProjectRationalTime(
              BigInt.from(shot.sourceStartFrame),
              fps,
            ),
            duration: ProjectRationalTime(BigInt.from(shot.frameCount), fps),
          ),
        );
        if (updated == null) return;
        current = updated;
        await _reloadAfterStyleEdit(session);
      }
      if (title != null) {
        await _insertStyleTitle(session, title, baseFrame, fps, knownTracks);
      }
      if (!mounted) return;
      setState(() => _projectNotice = notice);
      _openWorkspace();
    } on ProjectGatewayException catch (error) {
      _showUnavailable(projectErrorMessage(error));
    }
  }

  /// Opens the assistant-plan review for the project that is open.
  ///
  /// The assistant is the planner; OR is the reviewer and the writer. Nothing
  /// here calls a model: it parses the plan, checks it against the project's
  /// media, shows every shot, and applies only what was approved.
  Future<void> _reviewAgentPlan({String? direction, EditStyle? style}) async {
    final session = _activeSession;
    final current = _activeProject;
    if (session == null || current == null) {
      _showUnavailable(
        'Open a project first. A plan is checked against its media.',
      );
      return;
    }
    final facts = await _collectPlanContext(session);
    if (facts == null || !mounted) return;
    final media = [
      for (final item in facts.items)
        if (item.hasVideo)
          AgentPlanMedia(
            mediaId: item.mediaId,
            label: facts.labels[item.mediaId] ?? item.mediaId,
            seconds:
                (item.firstVideoDuration ?? item.containerDuration)
                    ?.secondsForDisplay ??
                0,
          ),
    ];
    final plan = await showDialog<AgentEditPlan>(
      context: context,
      builder: (context) => AgentPlanImportDialog(
        media: media,
        frameRate: facts.fps,
        brief: buildAgentPlanBrief(
          media: media,
          frameRate: facts.fps,
          direction: direction,
          style: direction != null
              ? 'Follow the creative direction in the brief. It is a method, '
                    'not a script: write the script, shot plan and pacing this '
                    'footage can carry.'
              : style != null
              ? 'Cut in the ${style.name} style: ${style.description} '
                    '${style.pacing} Keep the cut to about '
                    '${style.maxShots} shots.'
              : 'The open project. Keep the pacing of its existing cut.',
        ),
      ),
    );
    if (plan == null || !mounted) return;
    final byName = <String, List<String>>{};
    for (final item in facts.items) {
      final label = facts.labels[item.mediaId];
      if (label == null) continue;
      (byName[label.toLowerCase()] ??= []).add(item.mediaId);
    }
    final resolved = <String>[];
    for (final (index, shot) in plan.shots.indexed) {
      var mediaId = shot.mediaId;
      if (mediaId.isEmpty) {
        final matches = byName[shot.name!.toLowerCase()] ?? const <String>[];
        if (matches.isEmpty) {
          _showUnavailable(
            'Shot ${index + 1} names "${shot.name}", which is not in this '
            'project. Import it, or ask the assistant to use one of the names '
            'in the brief.',
          );
          return;
        }
        if (matches.length > 1) {
          _showUnavailable(
            'Shot ${index + 1} names "${shot.name}", which matches '
            '${matches.length} media items. Use the mediaId from the brief '
            'instead.',
          );
          return;
        }
        mediaId = matches.single;
      } else if (!facts.labels.containsKey(mediaId)) {
        _showUnavailable(
          'Shot ${index + 1} uses a media id this project does not have. Ask '
          'the assistant to plan again with the ids in the brief.',
        );
        return;
      }
      resolved.add(mediaId);
    }
    final available = {
      for (final item in facts.items)
        item.mediaId:
            (((item.firstVideoDuration ?? item.containerDuration)
                            ?.secondsForDisplay ??
                        0) *
                    facts.fps)
                .round(),
    };
    int scaled(int frames) => (frames * facts.fps / plan.frameRate).round();
    for (final (index, shot) in plan.shots.indexed) {
      final end = scaled(shot.sourceStartFrame + shot.frameCount);
      final mediaId = resolved[index];
      final limit = available[mediaId] ?? 0;
      if (limit > 0 && end > limit) {
        _showUnavailable(
          'Shot ${index + 1} runs past the end of '
          '${facts.labels[mediaId] ?? shot.name ?? 'its source'} '
          '(${(end / facts.fps).toStringAsFixed(1)} s of '
          '${(limit / facts.fps).toStringAsFixed(1)} s). '
          'Ask the assistant for a shorter shot.',
        );
        return;
      }
    }
    final approved = await showDialog<bool>(
      context: context,
      builder: (context) => AgentPlanReviewDialog(
        plan: plan,
        labels: facts.labels,
        appendsAfter: facts.baseFrame > 0,
      ),
    );
    if (approved != true || !mounted) return;
    var start = 0;
    final shots =
        <
          ({
            String mediaId,
            int startFrame,
            int sourceStartFrame,
            int frameCount,
          })
        >[];
    for (final (index, shot) in plan.shots.indexed) {
      final frameCount = scaled(shot.frameCount);
      if (frameCount < 1) continue;
      shots.add((
        mediaId: resolved[index],
        startFrame: start,
        sourceStartFrame: scaled(shot.sourceStartFrame),
        frameCount: frameCount,
      ));
      start += frameCount;
    }
    await _insertPlanClips(
      session: session,
      tracks: facts.tracks,
      baseFrame: facts.baseFrame,
      fps: facts.fps,
      shots: shots,
      title: plan.title,
      notice:
          'Assistant plan: ${shots.length} '
          '${shots.length == 1 ? 'clip' : 'clips'}'
          '${plan.title == null ? '' : ' and a title'} added to the timeline.',
    );
  }

  /// The project facts a plan is checked against, gathered once.
  Future<
    ({
      List<ProjectMediaItem> items,
      int fps,
      ProjectTimelineTracks tracks,
      int baseFrame,
      Map<String, String> labels,
    })?
  >
  _collectPlanContext(ProjectSessionHandle session) async {
    final List<ProjectMediaItem> items;
    final ProjectTimelineSequenceSettings sequence;
    final ProjectTimelineTracks tracks;
    try {
      final collected = <ProjectMediaItem>[];
      var offset = 0;
      while (true) {
        final page = await widget.projectGateway.listMediaPage(
          session,
          offset: offset,
          limit: _mediaPageSize,
        );
        collected.addAll(page.items);
        final next = page.nextOffset;
        if (next == null || next <= offset || collected.length >= 500) break;
        offset = next;
      }
      items = collected;
      sequence = await widget.projectGateway.timelineSequenceSettings(session);
      tracks = await widget.projectGateway.listTimelineTracks(session);
    } on ProjectGatewayException catch (error) {
      _showUnavailable(projectErrorMessage(error));
      return null;
    }
    if (!mounted) return null;
    final rate = sequence.sequenceFrameRate;
    final fps = rate == null
        ? 30
        : (rate.numerator.toDouble() / rate.denominator).round().clamp(1, 240);
    final labels = <String, String>{
      for (final item in items) item.mediaId: _mediaLabel(item.sourceUri),
    };
    final baseFrame = _projectContentEndFromTracks(
      tracks,
      fps,
    ).clamp(0, 1 << 40);
    return (
      items: items,
      fps: fps,
      tracks: tracks,
      baseFrame: baseFrame,
      labels: labels,
    );
  }

  /// A short name for a media item, for the review list only.
  String _mediaLabel(String sourceUri) {
    final path = Uri.tryParse(sourceUri)?.path ?? sourceUri;
    final name = fileNameOf(path);
    return name.isEmpty ? sourceUri : name;
  }

  /// Where the existing clips end, in frames, so a style cut appends.
  int _projectContentEndFromTracks(ProjectTimelineTracks tracks, int fps) {
    var end = 0;
    for (final track in tracks.items) {
      if (track.kind != ProjectTimelineTrackKind.video) continue;
      final page = _timelineClipPages[track.trackId];
      if (page == null || page.items.isEmpty) continue;
      final frames = (page.items.last.timelineEnd.secondsForDisplay * fps)
          .round();
      if (frames > end) end = frames;
    }
    return end;
  }

  /// Puts the style's title on a text track above the first shot.
  Future<void> _insertStyleTitle(
    ProjectSessionHandle session,
    String text,
    int startFrame,
    int fps,
    ProjectTimelineTracks tracks,
  ) async {
    var current = _activeProject;
    if (current == null) return;
    var textTrack = tracks.items
        .where((track) => track.kind == ProjectTimelineTrackKind.text)
        .firstOrNull;
    if (textTrack == null) {
      final updated = await _runProjectActionAtSnapshot(
        current,
        (session, current) => widget.projectGateway.addTimelineTrack(
          session,
          current,
          ProjectTimelineTrackKind.text,
        ),
      );
      if (updated == null || !mounted) return;
      current = updated;
      final relisted = await widget.projectGateway.listTimelineTracks(session);
      textTrack = relisted.items
          .where((track) => track.kind == ProjectTimelineTrackKind.text)
          .firstOrNull;
      if (textTrack == null) return;
    }
    final trackId = textTrack.trackId;
    await _runProjectActionAtSnapshot(
      current,
      (session, current) => widget.projectGateway.insertTimelineTextClip(
        session,
        current,
        trackId: trackId,
        timelineStart: ProjectRationalTime(BigInt.from(startFrame), fps),
        timelineDuration: ProjectRationalTime(BigInt.from(3 * fps), fps),
        content: ProjectTimelineTextContent(
          kind: ProjectTimelineClipContentKind.text,
          text: text,
          formatting: ProjectTextFormatting.defaults,
        ),
      ),
    );
  }

  /// Re-reads the timeline after a style insert so the next insert and the
  /// editor both see the new revision.
  Future<void> _reloadAfterStyleEdit(ProjectSessionHandle session) async {
    final tracks = await widget.projectGateway.listTimelineTracks(session);
    if (!mounted) return;
    setState(() => _timelineTracks = tracks);
  }

  /// Copies a creative direction as a brief, and keeps a copy when asked.
  Future<void> _readCreativeDirection(CreativeDirection direction) async {
    final store = _directionStore;
    const nextStep =
        'Paste it into the assistant, or keep it as a starting point for '
        'your own.';
    await showDialog<void>(
      context: context,
      builder: (context) => CreativeDirectionDialog(
        direction: direction,
        onCopy: () {
          Clipboard.setData(ClipboardData(text: direction.toBrief()));
          _showNotice('Brief copied. $nextStep');
        },
        onAddPinned: () => _keepDirectionCopy(direction, store),
        onEdit: direction.isMine && store != null
            ? () => _editDirectionCopy(direction, store)
            : null,
        onPlanWithAssistant: _activeSession == null
            ? null
            : () => unawaited(_reviewAgentPlan(direction: direction.toBrief())),
      ),
    );
  }

  /// Edits a direction the person kept. The bundled directions are the
  /// product's own copy of a method, so only a kept copy is editable here.
  Future<void> _editDirectionCopy(
    CreativeDirection direction,
    CreativeDirectionStore store,
  ) async {
    final edited = await showDialog<CreativeDirection>(
      context: context,
      builder: (context) => CreativeDirectionEditorDialog(direction: direction),
    );
    if (edited == null || !mounted) return;
    final items = await store.upsert(edited);
    if (!mounted) return;
    setState(() => _myDirections = items);
    _showNotice('Direction saved: ${edited.name}.');
  }

  Future<void> _keepDirectionCopy(
    CreativeDirection direction,
    CreativeDirectionStore? store,
  ) async {
    if (store == null) {
      _showNotice('A copy cannot be kept on this build.');
      return;
    }
    final existing = await store.load();
    final copy = direction.copyWith(
      id: copiedDirectionId(direction.id, [
        ...existing.map((item) => item.id),
        direction.id,
      ]),
      name: '${direction.name} (mine)',
      isMine: true,
    );
    final items = await store.upsert(copy);
    if (!mounted) return;
    setState(() => _myDirections = items);
    _showNotice('Kept "${copy.name}" in your directions.');
  }

  void _showNotice(String message) {
    if (!mounted) return;
    // In the editor a statement about the editor goes in the editor's own row
    // (`_ProjectNotice`, inside the layout, above the panes) rather than in a
    // band drawn over the bottom of the window, where the timeline is. The band
    // still serves the screens that have no such row, and it is still the answer
    // for a message that carries an ACTION -- the export's reveal -- because the
    // row has no button to put it on.
    if (_editorOpen) {
      _showEditorNotice(message);
    } else {
      OrSnackBar.show(context, message);
    }
  }

  /// Applies the template's canvas through the same validated command the
  /// Viewer uses, so a project's canvas is set exactly once, before the
  /// workspace reads it.
  Future<void> _applyTemplateCanvas(
    ProjectSessionHandle session,
    ProjectTemplate template,
  ) async {
    try {
      final current = await widget.projectGateway.summary(session);
      final result = await widget.projectGateway.setTimelineSequenceCanvas(
        session,
        current,
        template.canvas,
      );
      if (!result.succeeded && mounted) {
        _showUnavailable(
          projectErrorMessage(
            ProjectGatewayException(result.errorCode, result.message),
          ),
        );
      }
    } on ProjectGatewayException catch (error) {
      _showProjectError(error);
    }
  }

  /// Places a template's starter text on the timeline.
  ///
  /// The template contributes layout and words, never a second editing path:
  /// every clip goes through the ordinary insert command, so undo, overlap
  /// checks and the timeline refresh behave as they do for hand-placed text.
  Future<void> _insertTemplateOverlays(ProjectTemplate template) async {
    // Overlays that share a moment (a title and its subtitle, a name and a
    // role) cannot share one track: the insert command rejects an overlap, and
    // the earlier code put every overlay on the first text track, so a template
    // with two simultaneous lines placed one and stopped. Each overlay now takes
    // the first text track with room for it, adding a track when none has.
    final occupancy = <String, List<(int, int)>>{};
    var placed = 0;
    for (final overlay in template.overlays) {
      final preset = textPresetById(overlay.presetId);
      if (preset == null) continue;
      final range = (
        overlay.startMilliseconds,
        overlay.startMilliseconds + overlay.durationMilliseconds,
      );
      var track = _templateTextTrack(occupancy, range);
      if (track == null) {
        final added = await _ensureTimelineTrack(ProjectTimelineTrackKind.text);
        if (added == null) break;
        track = _templateTextTrack(occupancy, range, tracks: added.$2.items);
        if (track == null) break;
      }
      final model = _activeProject;
      if (model == null) break;
      final updated = await _insertTimelineTextClip(
        model,
        track,
        overlay.start,
        overlay.duration,
        ProjectTimelineTextContent(
          kind: ProjectTimelineClipContentKind.text,
          text: overlay.text,
          formatting: preset.formatting,
        ),
      );
      if (updated == null) break;
      occupancy.putIfAbsent(track.trackId, () => []).add(range);
      placed++;
    }
    if (!mounted || placed == 0) return;
    setState(
      () => _projectNotice =
          '${template.name}: $placed starter '
          '${placed == 1 ? 'text clip' : 'text clips'} placed. '
          'Drag them where you want, or retype the words.',
    );
  }

  /// The first text track with no clip covering [range], so an overlay is never
  /// silently dropped by the overlap check.
  ProjectTimelineTrack? _templateTextTrack(
    Map<String, List<(int, int)>> occupancy,
    (int, int) range, {
    Iterable<ProjectTimelineTrack>? tracks,
  }) {
    for (final track
        in tracks ?? _timelineTracks?.items ?? const <ProjectTimelineTrack>[]) {
      if (track.kind != ProjectTimelineTrackKind.text || track.state.locked) {
        continue;
      }
      final used = occupancy[track.trackId] ?? const <(int, int)>[];
      final collides = used.any(
        (span) => range.$1 < span.$2 && span.$1 < range.$2,
      );
      if (!collides) return track;
    }
    return null;
  }

  ProjectTimelineTrack? _firstTextTrack(Iterable<ProjectTimelineTrack> tracks) {
    for (final track in tracks) {
      if (track.kind == ProjectTimelineTrackKind.text && !track.state.locked) {
        return track;
      }
    }
    return null;
  }

  /// Finds a text track, adding one only when the project has none that can
  /// accept a clip.
  Future<(ProjectReadModel, ProjectTimelineTrack)?> _ensureTextTrack() async {
    final current = _activeProject;
    if (current == null) return null;
    final existing = _firstTextTrack(_timelineTracks?.items ?? const []);
    if (existing != null) return (current, existing);
    final added = await _ensureTimelineTrack(ProjectTimelineTrackKind.text);
    if (added == null) return null;
    final track = _firstTextTrack(added.$2.items);
    return track == null ? null : (added.$1, track);
  }

  /// Adds one library text look at the end of the timeline.
  Future<void> _addTextPresetFromLibrary(TextPreset preset) async {
    final session = _activeSession;
    if (session == null || _activeProject == null) return;
    if (_busy) {
      _refuseWhileRunning();
      return;
    }
    final pair = await _ensureTextTrack();
    if (pair == null) return;
    final tracks = _timelineTracks;
    final start = tracks == null
        ? ProjectRationalTime(BigInt.zero, 1)
        : await _projectContentEnd(session, pair.$1, tracks);
    final updated = await _insertTimelineTextClip(
      pair.$1,
      pair.$2,
      start,
      ProjectRationalTime(BigInt.from(3), 1),
      ProjectTimelineTextContent(
        kind: ProjectTimelineClipContentKind.text,
        text: preset.sample,
        formatting: preset.formatting,
      ),
    );
    if (updated == null || !mounted) return;
    setState(
      () => _projectNotice =
          '"${preset.name}" added as a 3 s text clip at the end of the '
          'timeline. Retype the sample words in the Text panel.',
    );
    _select(AppDestination.editorPreview);
  }

  /// Generates one library sound, writes it beside the app's own data and
  /// imports it as ordinary media.
  ///
  /// The project therefore holds a real file, like any imported audio: export,
  /// relink, removal and undo all keep working without a special case.
  Future<void> _addSoundEffectFromLibrary(SoundEffect effect) async {
    final session = _activeSession;
    if (session == null || _activeProject == null) return;
    if (_busy) {
      _refuseWhileRunning();
      return;
    }
    final notice = await _importCatalogueFile(
      id: effect.id,
      name: effect.name,
      kind: 'sound',
    );
    if (notice != null) _showUnavailable(notice);
  }

  /// Adds one catalogue entry's bytes to the open project, answering with what
  /// to tell the person.
  ///
  /// The same path for a sound from the Sound tab and for a row in the bundled
  /// catalogue: one renderer, one integrity check, one import. A refusal comes
  /// back as a sentence rather than a silent no-op, because a person who pressed
  /// "Add" has to learn why nothing appeared.
  Future<String> _addCatalogueAsset(AssetEntry entry) async {
    final session = _activeSession;
    if (session == null || _activeProject == null) {
      return 'Open a project first: "${entry.label}" is added to the open project.';
    }
    if (_busy) return busySentence;
    final refused = await _importCatalogueFile(
      id: entry.id,
      name: entry.label,
      kind: entry.kind == 'sound_effect' ? 'sound' : entry.kind,
    );
    if (refused != null) return refused;
    return '"${entry.label}" added to the media library. Drag it onto a track.';
  }

  /// Writes one generated file and imports it, or answers why it did not.
  ///
  /// Returns null on success and a sentence on refusal, so a caller decides how
  /// to say it.
  Future<String?> _importCatalogueFile({
    required String id,
    required String name,
    required String kind,
  }) async {
    final session = _activeSession;
    if (session == null || _activeProject == null) {
      return 'Open a project first: "$name" is added to the open project.';
    }
    if (widget.projectGateway is RemoteProjectGateway) {
      String? failure;
      final updated = await _runProjectAction((session, _) async {
        final current = await widget.projectGateway.summary(session);
        if (!mounted || !identical(session, _activeSession)) {
          return const ProjectActionResult(
            succeeded: false,
            errorCode: 'PROJECT_CLOSING',
            message: 'The project is closing.',
          );
        }
        setState(() => _activeProject = current);
        return (widget.projectGateway as RemoteProjectGateway)
            .importCatalogueAssetFromHost(session, current, id);
      }, onFailure: (message) => failure = message);
      if (updated == null) {
        return failure ?? 'The $kind could not be added.';
      }
      setState(
        () => _projectNotice =
            '$name added to the media library. Drag it onto a track.',
      );
      _select(AppDestination.editorPreview);
      return null;
    }
    File file;
    try {
      final directory = await _soundLibraryDirectory();
      await directory.create(recursive: true);
      // The bytes come from the one renderer, which also says whether they are
      // the bytes the catalogue describes, and which names the file — so the
      // app, the CLI and the catalogue spell it the same way.
      final plan = planAssetBytesWrite(
        id: id,
        label: name,
        rendered: await rust.renderAssetBytes(id: id),
      );
      if (!plan.writes) return plan.refusal;
      file = File('${directory.path}${Platform.pathSeparator}${plan.fileName}');
      if (!await file.exists() || await file.length() == 0) {
        await file.writeAsBytes(plan.bytes!, flush: true);
      }
    } catch (_) {
      return 'The $kind could not be generated on this machine.';
    }
    if (!mounted) return null;
    String? failure;
    final updated = await _runProjectAction((session, _) async {
      // Probe the file through the same command an imported file takes, with
      // the revision read immediately before it.
      final current = await widget.projectGateway.summary(session);
      if (!mounted || !identical(session, _activeSession)) {
        return const ProjectActionResult(
          succeeded: false,
          errorCode: 'PROJECT_CLOSING',
          message: 'The project is closing.',
        );
      }
      setState(() => _activeProject = current);
      // The import records which catalogue entry these bytes are, so the credit a
      // project owes is answerable from the project rather than from a command line
      // or from re-hashing the file on every open.
      return widget.projectGateway.importCatalogueAsset(
        session,
        current,
        file.path,
        assetId: id,
      );
    }, onFailure: (message) => failure = message);
    if (updated == null) {
      return failure ?? 'The $kind could not be imported.';
    }
    setState(
      () => _projectNotice =
          '$name added to the media library. Drag it onto a track.',
    );
    _select(AppDestination.editorPreview);
    return null;
  }

  Future<Directory> _soundLibraryDirectory() async {
    final override = widget.soundLibraryDirectory;
    if (override != null) return override();
    final support = await getApplicationSupportDirectory();
    return Directory('${support.path}${Platform.pathSeparator}library-sounds');
  }

  Future<void> _openProject() => _openProjectLocation();

  Future<void> _openRecentProject(RecentProject recent) =>
      _openProjectLocation(recent);

  Future<void> _openProjectLocation([RecentProject? recent]) async {
    // A row with no path is not a file: it is the project the host window already has
    // open, and a browser attaches to it (`/api/session`). Everything below this —
    // the picker, the recovery inspection, the file-lifecycle check — describes a
    // project *this* process owns on *this* disk, and a page has neither. Measured on
    // 2026-12-09: pressing that row did nothing at all, because the picker's
    // `isSupported` is false in a browser and the press was refused in silence.
    if (recent != null && recent.path.isEmpty) {
      if (_busy) {
        _refuseWhileRunning();
        return;
      }
      setState(() => _busy = true);
      try {
        final session = await widget.projectGateway.openProject('');
        await _startProject(session, '', notice: null);
      } on ProjectGatewayException catch (error) {
        _showProjectError(error);
      } catch (error) {
        _showUnavailable('PROBE-ATTACH-FAILED $error');
      } finally {
        if (mounted) setState(() => _busy = false);
      }
      return;
    }
    if (!_checkFileLifecycleAvailable()) return;
    if (_busy) {
      _refuseWhileRunning();
      return;
    }
    setState(() => _busy = true);
    try {
      final String? path;
      final gateway = widget.projectGateway;
      final hostProjects = gateway is HostRecentProjects
          ? gateway as HostRecentProjects
          : null;
      if (recent == null && kIsWeb && hostProjects != null) {
        final known = await hostProjects.recentHostProjects();
        if (!mounted) return;
        path = await showDialog<String>(
          context: context,
          builder: (_) => HostProjectDialog(projects: known),
        );
      } else {
        path = recent == null
            ? await widget.projectFilePicker.openProjectPath()
            : await widget.projectFilePicker.restoreRecentProject(
                recent.path,
                documentUri: recent.documentUri,
              );
      }
      if (path == null || !mounted) return;
      await _openProjectPath(path);
    } on ProjectGatewayException catch (error) {
      _showProjectError(error);
    } on ProjectSafStorageException catch (error) {
      _showUnavailable(error.message);
    } catch (_) {
      _showUnavailable('The selected project could not be opened.');
    } finally {
      if (mounted) setState(() => _busy = false);
    }
  }

  /// Opens a project at a known path, with the same recovery the picker path runs.
  ///
  /// Shared with the workspace panel, which knows a path from the manifest and must
  /// not get a lighter version of opening: a crash-recovered project opened from a
  /// series needs the same repair it would get from the file dialog.
  Future<void> _openProjectPath(String path) async {
    if (path == _activeProjectPath) {
      _openWorkspace();
      return;
    }
    // A project already open behind this tab is the same tab, not a second
    // session: opening it again would create a new session handle while the tab
    // still held the old one, and closing it later would leave the stale tab.
    final existing = _tabs.tabForPath(path);
    if (existing != null) {
      await _activateTab(existing.id);
      _openWorkspace();
      return;
    }
    final recovery = await _prepareRecovery(path);
    if (!recovery.proceed || !mounted) return;
    final resolvedRecovery = await _resolveRecovery(path, recovery);
    if (!resolvedRecovery.proceed || !mounted) return;
    // Opening a project ADDS a tab; it does not close the one in front. That is
    // the difference between a workspace and a single-document window, and it is
    // why the current project is left alone here — its session, playhead and
    // unsaved changes stay exactly as they were.
    final session = await widget.projectGateway.openProject(path);
    await _startProject(session, path, notice: resolvedRecovery.notice);
  }

  /// The one sentence a refused press reads as.
  ///
  /// It was retyped at each guarded surface, which is how the media importer came
  /// to say "…then import again." while every other surface said "…then try
  /// again.": two spellings of one rule, and the importer's own variant is gone now
  /// that the string lives once.
  static const String busySentence =
      'Another project action is still running. Wait for it to finish, then try again.';

  /// Says why a press did nothing while another action owns the project.
  ///
  /// Three surfaces — New Project, Open Project and Close Project — used to
  /// `return` here, so a press during an import or an export moved nothing and
  /// said nothing, which reads as a broken button. Ten more had the same shape for
  /// a different reason: their controls are drawn by callers that do not pass
  /// `busy`, so the guard was the only thing standing between a press and silence.
  void _refuseWhileRunning() => _showUnavailable(busySentence);

  bool _checkFileLifecycleAvailable() {
    if (widget.projectFilePicker.isSupported) return true;
    // A browser has no project storage of its own — it is a view of the project
    // the desktop window has open. "Not available" alone would send a person
    // looking for a switch; the sentence says where the project actually lives.
    _showUnavailable(
      kIsWeb
          ? 'Projects are created and opened in the desktop window; this page '
                'follows the project that window has open.'
          : 'Project storage is not available on this platform.',
    );
    return false;
  }

  Future<_NewProjectRequest?> _askProjectName({
    String initialName = '',
    bool showFrameRate = true,
  }) async {
    return showDialog<_NewProjectRequest>(
      context: context,
      builder: (_) => _ProjectNameDialog(
        title: 'New Project',
        initialName: initialName,
        fieldKey: 'new-project-name',
        confirmKey: 'confirm-new-project',
        confirmLabel: 'Continue',
        showFrameRate: showFrameRate,
      ),
    );
  }

  String _suggestedProjectFileName(String name) {
    var baseName = name.trim();
    if (baseName.toLowerCase().endsWith('.orproj')) {
      baseName = baseName.substring(0, baseName.length - '.orproj'.length);
    }
    baseName = baseName
        .replaceAll(RegExp(r'[<>:"/\\|?*\x00-\x1f]'), '_')
        .replaceAll(RegExp(r'[. ]+$'), '');
    if (baseName.isEmpty) baseName = 'project';
    if (RegExp(
      r'^(CON|PRN|AUX|NUL|COM[1-9]|LPT[1-9])$',
      caseSensitive: false,
    ).hasMatch(baseName)) {
      baseName = '_$baseName';
    }
    return '$baseName.orproj';
  }

  String _withProjectExtension(String path) =>
      path.toLowerCase().endsWith('.orproj') ? path : '$path.orproj';

  Future<RecoveryPreparation> _prepareRecovery(
    String path, {
    bool forCreate = false,
  }) async {
    final inspection = await widget.projectGateway.inspectRecovery(path);
    switch (planRecovery(inspection, forCreate: forCreate)) {
      case RecoveryStep.refuseExisting:
        _showUnavailable(recoveryExistingMessage);
        return const RecoveryPreparation(proceed: false);
      case RecoveryStep.openDirectly:
        return const RecoveryPreparation(proceed: true);
      case RecoveryStep.openWithStaleNotice:
        return const RecoveryPreparation(
          proceed: true,
          notice: staleRecoveryNotice,
        );
      case RecoveryStep.askCandidate:
        return preparationForChoice(await _askCandidateRecovery(inspection));
      case RecoveryStep.askConflictDiscard:
        if (!await _askConflictingRecoveryDiscard(inspection.conflictReason)) {
          return const RecoveryPreparation(proceed: false);
        }
        return discardPreparation();
      case RecoveryStep.askInvalidDiscard:
        if (!await _askInvalidRecoveryDiscard()) {
          return const RecoveryPreparation(proceed: false);
        }
        return discardPreparation();
    }
  }

  Future<RecoveryChoice?> _askCandidateRecovery(
    ProjectRecoveryInspection inspection,
  ) => showRecoveryCheckpointDialog(context, inspection);

  Future<bool> _askConflictingRecoveryDiscard(String reason) =>
      showConflictingRecoveryDiscardDialog(context, reason);

  Future<bool> _askInvalidRecoveryDiscard() =>
      showInvalidRecoveryDiscardDialog(context);

  Future<RecoveryPreparation> _resolveRecovery(
    String path,
    RecoveryPreparation preparation,
  ) async {
    final mutation = preparation.mutation;
    if (mutation == null) return preparation;
    final result = mutation == RecoveryMutation.apply
        ? await widget.projectGateway.applyRecovery(path)
        : await widget.projectGateway.discardRecovery(path);
    if (!result.succeeded) {
      _showUnavailable(
        result.message.isEmpty ? recoveryFailedMessage : result.message,
      );
      return const RecoveryPreparation(proceed: false);
    }
    final syncNotice = mutation == RecoveryMutation.apply
        ? await _syncNotice(path)
        : null;
    return RecoveryPreparation(
      proceed: true,
      notice: recoveryNoticeAfter(
        mutation: mutation,
        resultMessage: result.message,
        priorNotice: preparation.notice,
        syncNotice: syncNotice,
      ),
    );
  }

  Future<bool> _leaveCurrentProject({
    Future<bool> Function()? beforeClose,
  }) async {
    if ((_export?.isActive ?? false)) {
      _showUnavailable(
        'Wait for the export to finish, or cancel it from the Export Status Queue, before '
        'closing the project.',
      );
      return false;
    }
    final session = _activeSession;
    if (session == null) {
      return beforeClose == null ? true : beforeClose();
    }

    final current = await widget.projectGateway.summary(session);
    if (mounted && identical(session, _activeSession)) {
      setState(() => _activeProject = current);
    }
    if (current.dirty) {
      // Flush the recovery sidecar before a close decision so a failed save or
      // a cancelled close still leaves the newest revision recoverable.
      try {
        await _autosave.request();
      } catch (_) {
        // The canonical save below remains the authority; a recovery flush
        // failure must not make closing impossible.
      }
    }
    if (!current.dirty) {
      final path = _activeProjectPath;
      if (path != null && !await _syncBeforeClose(path)) return false;
      if (beforeClose != null && !await beforeClose()) return false;
      await _closeSessionOnPurpose(session, discardUnsaved: false);
      _clearActiveProject(session);
      return true;
    }

    final choice = await _askDirtyProjectChoice();
    if (!mounted || !identical(session, _activeSession)) {
      return _activeSession == null;
    }
    if (choice == _LeaveChoice.cancel || choice == null) return false;

    if (choice == _LeaveChoice.save) {
      final result = await widget.projectGateway.save(session);
      if (!result.succeeded) {
        if (result.errorCode == 'PROJECT_FILE_CHANGED') {
          // The mapper's sentence, plus the one fact only this path knows: the
          // project is still open because the close was what the save was for.
          // Written as a composition rather than a second copy of the sentence,
          // because a second copy is how this code ended up with two wordings.
          _showUnavailable(
            '${projectErrorMessage(ProjectGatewayException(result.errorCode, result.message))} '
            'The project remains open.',
          );
        } else {
          _showProjectError(
            ProjectGatewayException(result.errorCode, result.message),
          );
        }
        return false;
      }
      final saved = result.view ?? await widget.projectGateway.summary(session);
      if (mounted) setState(() => _activeProject = saved);
      final path = _activeProjectPath;
      if (path != null) {
        await _updateRecentProjectName(path, saved.name);
        if (!await _syncBeforeClose(path)) return false;
      }
    }
    if (beforeClose != null && !await beforeClose()) return false;
    await _closeSessionOnPurpose(
      session,
      discardUnsaved: choice == _LeaveChoice.discard,
      discardRecoveryCheckpoint: choice == _LeaveChoice.discard,
    );
    _clearActiveProject(session);
    return true;
  }

  Future<_LeaveChoice?> _askDirtyProjectChoice() => showDialog<_LeaveChoice>(
    context: context,
    builder: (context) => AlertDialog(
      title: const Text('Unsaved project changes'),
      content: const Text(
        'Save your changes before continuing. Discard closes the project and '
        'deletes its recovery copy.',
      ),
      actions: [
        TextButton(
          onPressed: () => Navigator.pop(context, _LeaveChoice.cancel),
          child: const Text('Cancel'),
        ),
        TextButton(
          onPressed: () => Navigator.pop(context, _LeaveChoice.discard),
          child: const Text('Discard'),
        ),
        FilledButton(
          onPressed: () => Navigator.pop(context, _LeaveChoice.save),
          child: const Text('Save'),
        ),
      ],
    ),
  );

  /// Starts the browser surface for [session] when the stored preference asks.
  ///
  /// Deliberately silent on refusal. A project must open even when the port is
  /// taken, when this build has no surface, or when the host platform cannot
  /// serve — and every one of those states is already answered in words where a
  /// person looks for it, the Settings row, which reads the core's own state. A
  /// notice here would be a message about a surface they did not ask for at the
  /// moment they asked to open a project.
  /// Starts the browser surface while the window is still at Home.
  ///
  /// The Web interface has to be able to create its first project without the
  /// desktop having one open first. The surface therefore runs with an empty
  /// workspace; the first project the page creates fills it. A project later
  /// opened in the window seeds the same surface when the workspace is empty.
  Future<void> _stopRemoteWebSurface() async {
    final gateway = widget.projectGateway;
    try {
      if (gateway is DetachedWebSurfaceGateway) {
        await (gateway as DetachedWebSurfaceGateway).stopDetachedWebSurface();
      } else if (_activeSession != null) {
        await gateway.stopWebSurface(_activeSession!);
      }
    } catch (_) {
      // The process is exiting; a surface already gone needs no notice.
    }
  }

  Future<void> _serveRemoteWebAtLaunch() async {
    final gateway = widget.projectGateway;
    if (gateway is! DetachedWebSurfaceGateway) return;
    final detached = gateway as DetachedWebSurfaceGateway;
    try {
      final settings = await _editorSettingsStore.load();
      if (!settings.remoteWebAutoStart) return;
      if (!mounted) return;
      final state = await detached.startDetachedWebSurface(
        host: 'auto',
        port: settings.remoteWebPort,
      );
      if (!mounted || !state.running) return;
    } on ProjectGatewayException {
      // The Settings row names why the socket is down; Home still works.
    } catch (_) {
      // A platform with no embedded surface can still be a desktop editor.
    }
  }

  Future<void> _serveRemoteWebIfPreferred(ProjectSessionHandle session) async {
    try {
      final settings = await _editorSettingsStore.load();
      if (!settings.remoteWebAutoStart) return;
      if (!mounted) return;
      // A server started at Home is already listening when the window opens a
      // project. Returning early on that state left the browser workspace at
      // Home while the desktop edited the project. `startWebSurface` seeds the
      // running workspace with this host and only binds when none is running;
      // the core still answers with the port it actually bound.
      await widget.projectGateway.startWebSurface(
        session,
        host: 'auto',
        port: settings.remoteWebPort,
      );
    } on ProjectGatewayException {
      // The Settings row reports it; opening a project does not depend on it.
    } catch (_) {
      // Same rule for a gateway that does not implement the surface at all.
    }
  }

  Future<void> _startProject(
    ProjectSessionHandle session,
    String path, {
    String? notice,
  }) async {
    final refreshGeneration = ++_mediaRefreshGeneration;
    // Cancels the previous project's streams first. A second subscription without
    // the cancel would leave the old project's events arriving while the new one
    // is in front, and every handler here guards on `identical(session,
    // _activeSession)` precisely so that cannot corrupt the timeline.
    _subscribeTo(session);
    _timelineRefreshGeneration++;
    _mediaPreviewQueue.reset();
    _mediaArtifactMailbox.reset();
    _motionInsertLog.clear();
    // Issued before the editor is drawn but NOT awaited: opening a project must
    // not wait on a preference file, and a lane whose settings store cannot answer
    // inside fake async would otherwise never reach the editor at all (measured
    // 2026-12-09 -- six lanes hung on this in one run). The start reports its own
    // outcome in the Settings row, which reads the core's state when it is drawn.
    unawaited(_serveRemoteWebIfPreferred(session));
    setState(() {
      _activeSession = session;
      _tabs = _tabs.open(ProjectTab(id: path, path: path, session: session));
      _activeProject = null;
      _mediaPage = null;
      // The remembered filter belongs to the project that was open. Keeping it
      // would load the NEXT project's library narrowed by the previous one's word,
      // with an empty field on screen — a library that looks like it lost most of
      // its files, and no visible cause.
      _mediaSearchQuery = null;
      _mediaSearchDebounce?.cancel();
      _mediaSearchDebounce = null;
      _mediaPreviews.clear();
      _mediaPreviewUpdates.value = const {};
      _mediaLoading = true;
      _mediaLoadingMore = false;
      _mediaLoadError = null;
      _timelineTracks = null;
      _timelineClipPages.clear();
      _timelineMarkerPage = null;
      _timelineLoadingMoreTracks.clear();
      _timelineLoadingMoreMarkers = false;
      _timelineLoading = true;
      _timelineLoadError = null;
      _activeProjectPath = path;
      _projectNotice = notice;
      _destination = AppDestination.editorPreview;
    });
    // A project inside a series brings its series: the workspace is read from the
    // project's own path, so nobody has to point at the folder again.
    unawaited(_loadWorkspaceFor(path));

    try {
      final view = await widget.projectGateway.summary(session);
      if (!mounted ||
          !identical(session, _activeSession) ||
          refreshGeneration != _mediaRefreshGeneration) {
        return;
      }
      setState(() {
        _activeProject = view;
        // The tab keeps its own copy of the name and the dirty flag so the strip
        // can answer "which project is unsaved" without asking every session.
        _tabs = _tabs.update(
          path,
          (tab) => tab.copyWith(name: view.name, dirty: view.dirty),
        );
        _rememberedPlayheads[path] = _pendingPreviewSeek;
        // The project id is known from here on, which is what makes the tab row
        // worth remembering: a session file records ids, not paths.
        _projectIdsByPath[path] = view.projectId;
        unawaited(_rememberSession());
      });
      // The recents write is local bookkeeping; awaiting it here made the first
      // media and timeline fetch wait for a disk round trip.
      await Future.wait([
        _recordRecentProject(path, view.name),
        _refreshMediaPage(
          session,
          project: view,
          refreshGeneration: refreshGeneration,
        ),
        _refreshTimeline(session, project: view),
      ]);
      if (!mounted || !identical(session, _activeSession)) return;
    } catch (_) {
      await widget.projectGateway.close(session, discardUnsaved: true);
      _clearActiveProject(session);
      rethrow;
    }
  }

  Future<void> _loadRecentProjects() async {
    try {
      final projects = await widget.recentProjectStore.load();
      if (!mounted) return;
      _recentProjectsSignature = projects
          .map(
            (project) =>
                '${project.identity}|${project.name}|${project.lastOpened.microsecondsSinceEpoch}',
          )
          .join('\n');
      setState(() {
        _recentProjects = projects;
        _recentProjectsLoaded = true;
      });
    } catch (_) {
      if (!mounted) return;
      setState(() {
        _recentProjectsLoaded = true;
        _recentProjectsUnavailable = true;
      });
    }
  }

  Future<void> _recordRecentProject(String path, String name) async {
    try {
      final projects = await widget.recentProjectStore.record(
        path: path,
        name: name,
        documentUri: widget.projectFilePicker.projectDocumentUriFor(path),
      );
      if (!mounted) return;
      setState(() {
        _recentProjects = projects;
        _recentProjectsLoaded = true;
        _recentProjectsUnavailable = false;
      });
    } catch (_) {
      if (mounted) {
        _showUnavailable(
          'The project is open, but it could not be added to Recent Projects.',
        );
      }
    }
  }

  Future<void> _updateRecentProjectName(String path, String name) async {
    try {
      final projects = await widget.recentProjectStore.updateName(
        path: path,
        name: name,
        documentUri: widget.projectFilePicker.projectDocumentUriFor(path),
      );
      if (!mounted) return;
      setState(() {
        _recentProjects = projects;
        _recentProjectsLoaded = true;
        _recentProjectsUnavailable = false;
      });
    } catch (_) {
      if (mounted) {
        _showUnavailable(
          'The project is saved, but its recent project name could not be updated.',
        );
      }
    }
  }

  Future<void> _handleProjectEvent(
    ProjectSessionHandle session,
    ProjectHostEvent event,
  ) async {
    if (!mounted || !identical(session, _activeSession)) return;
    if (event.kind == 'workspace_changed') return;
    if (event.sequence <= _lastEventSequence) return;
    _lastEventSequence = event.sequence;

    if (event.kind == 'session_closing') {
      // A close this shell asked for is not news: the window is already moving
      // away from the project, and a message about it covers whatever the person
      // opens next. Only a session the runtime ended on its own is a refusal
      // sentence worth a band.
      final intended = identical(_sessionBeingClosed, session);
      if (intended) _sessionBeingClosed = null;
      _clearActiveProject(session);
      if (kIsWeb) {
        // The page now owns project lifecycle: the closed project is gone and
        // Home is the right place to choose the next one. The periodic host
        // watch still notices a process that actually went away.
        return;
      }
      if (!intended) {
        _showUnavailable('The attached local project session was closed.');
      }
      return;
    }
    if (event.kind == 'project_changed' || event.kind == 'project_saved') {
      if (event.kind == 'project_saved') {
        setState(_autosave.clear);
      }
      // An action in flight adopts its own returned view and refreshes once when
      // it lands; refreshing again for the event it emitted doubled the viewer
      // seek and recovery schedule. An external change during the action is
      // picked up by that same refresh.
      if (_busy && event.kind == 'project_changed') return;
      if (event.kind == 'project_changed') {
        // A burst of edits can announce several revisions before the first
        // refresh lands. Coalesce them into one refresh of the newest revision,
        // and skip an announcement whose revision is already on screen (the
        // command that produced it refreshed with its own returned view).
        final active = _activeProject;
        if (active != null &&
            event.revision > BigInt.zero &&
            event.revision <= active.revision) {
          return;
        }
        _pendingProjectEventSession = session;
        _pendingProjectEventRevision = event.revision;
        if (_projectEventRefreshInFlight) {
          _projectEventRefreshPending = true;
          return;
        }
        _projectEventRefreshTimer?.cancel();
        _projectEventRefreshTimer = Timer(Duration.zero, () {
          _projectEventRefreshTimer = null;
          final pending = _pendingProjectEventSession;
          final pendingRevision = _pendingProjectEventRevision;
          _pendingProjectEventSession = null;
          _pendingProjectEventRevision = null;
          if (!mounted ||
              pending == null ||
              !identical(pending, _activeSession)) {
            return;
          }
          final active = _activeProject;
          if (active != null &&
              pendingRevision != null &&
              pendingRevision > BigInt.zero &&
              pendingRevision <= active.revision) {
            return;
          }
          unawaited(_runProjectEventRefresh(pending));
        });
        return;
      }
      await _refreshProjectState(session);
    }
  }

  /// Runs one event-driven refresh at a time; an edit that arrived while it
  /// was running is folded into a single follow-up refresh of the newest state.
  Future<void> _runProjectEventRefresh(ProjectSessionHandle session) async {
    if (_projectEventRefreshInFlight) {
      _projectEventRefreshPending = true;
      return;
    }
    _projectEventRefreshInFlight = true;
    _projectEventRefreshPending = false;
    try {
      await _refreshProjectState(session);
    } finally {
      _projectEventRefreshInFlight = false;
    }
    if (!mounted || !_projectEventRefreshPending) return;
    _projectEventRefreshPending = false;
    final pending = _pendingProjectEventSession ?? session;
    final pendingRevision = _pendingProjectEventRevision;
    _pendingProjectEventSession = null;
    _pendingProjectEventRevision = null;
    if (!identical(pending, _activeSession)) return;
    final active = _activeProject;
    if (active != null &&
        pendingRevision != null &&
        pendingRevision > BigInt.zero &&
        pendingRevision <= active.revision) {
      return;
    }
    await _runProjectEventRefresh(pending);
  }

  Future<ProjectReadModel?> _runProjectAction(
    Future<ProjectActionResult> Function(ProjectSessionHandle, ProjectReadModel)
    operation, {
    ValueChanged<String>? onFailure,
    ValueChanged<String>? onSuccess,
  }) {
    final current = _activeProject;
    if (current == null) return Future.value(null);
    return _runProjectActionAtSnapshot(
      current,
      operation,
      onFailure: onFailure,
      onSuccess: onSuccess,
    );
  }

  Future<ProjectReadModel?> _runProjectActionAtSnapshot(
    ProjectReadModel expected,
    Future<ProjectActionResult> Function(ProjectSessionHandle, ProjectReadModel)
    operation, {
    ValueChanged<String>? onFailure,
    ValueChanged<String>? onSuccess,
  }) async {
    final session = _activeSession;
    final current = _activeProject;
    if (session == null || current == null) return null;
    if (_busy) {
      // A silent no-op here read as a broken button: the owner clicked Import or
      // Add track, nothing moved, and no message said why. The guard still
      // refuses to stack commands, but it now says so.
      _refuseWhileRunning();
      return null;
    }
    if (!_sameProjectIdentity(expected, current)) {
      _showUnavailable(
        'The project changed while this action was open. Refresh the project before trying again.',
      );
      return null;
    }
    setState(() => _busy = true);
    try {
      final result = await operation(session, expected);
      if (!mounted || !identical(session, _activeSession)) return null;
      if (!result.succeeded) {
        if (result.errorCode == 'REVISION_CONFLICT') {
          await _refreshProjectState(session);
          _reportProjectActionFailure(
            'The project changed while this action was open. The current state is refreshed; this action was not retried.',
            onFailure,
          );
        } else {
          // Every code except `REVISION_CONFLICT` goes through the one mapper,
          // so a code with a sentence of its own reads the same whichever
          // surface failed. Three were intercepted here instead, and each was
          // wrong in its own way: `MEDIA_NOT_FOUND` printed `SOURCE_NOT_FOUND`'s
          // sentence — the words for a file that went missing, about an item
          // that is no longer in the project — while the mapper already had a
          // sentence for it; and `NOTHING_TO_UNDO`/`NOTHING_TO_REDO` restated
          // two sentences the mapper owns, in a different voice, so the same
          // refusal read two ways depending on which button produced it
          // (`Nothing to undo. This project has no earlier change in this
          // session.` here, `There is nothing to undo: this project has no
          // change behind it yet.` there).
          _reportProjectActionFailure(
            projectErrorMessage(
              ProjectGatewayException(result.errorCode, result.message),
            ),
            onFailure,
          );
        }
        return null;
      }
      if (result.message.isNotEmpty) onSuccess?.call(result.message);
      final updated =
          result.view ?? await widget.projectGateway.summary(session);
      final changed = updated.revision != expected.revision;
      if (mounted && identical(session, _activeSession)) {
        setState(() {
          _activeProject = updated;
          if (changed) {
            _mediaLoading = _mediaPage == null;
            _timelineLoading = _timelineTracks == null;
            _timelineLoadingMoreMarkers = false;
          }
        });
        if (changed) await _refreshProjectState(session, known: updated);
      }
      return updated;
    } on ProjectGatewayException catch (error) {
      _reportProjectActionFailure(projectErrorMessage(error), onFailure);
      return null;
    } catch (_) {
      _reportProjectActionFailure('The project action failed.', onFailure);
      return null;
    } finally {
      if (mounted) setState(() => _busy = false);
    }
  }

  void _reportProjectActionFailure(
    String message,
    ValueChanged<String>? onFailure,
  ) {
    if (onFailure == null) {
      _showUnavailable(message);
    } else {
      onFailure(message);
    }
  }

  Future<void> _saveProject() async {
    final session = _activeSession;
    if (session == null) return;
    final current = _activeProject;
    if (current == null) return;
    _announceSlowSave();
    final updated = await _runProjectAction(
      (session, _) => widget.projectGateway.save(session),
    );
    _stopSaveNotice();
    if (updated == null || !mounted) return;
    final path = _activeProjectPath;
    if (path == null) return;
    await _updateRecentProjectName(path, updated.name);
    if (!mounted) return;
    final notice = await _syncNotice(path);
    if (!mounted) return;
    setState(() => _projectNotice = notice);
    if (notice != null) {
      _showUnavailable(notice);
    }
    unawaited(_rememberSession());
  }

  /// Saves the open project and switches the window to the new copy.
  ///
  /// The host writes the copy but keeps its current file; opening the copy then
  /// makes it the edit target, so a failed open leaves the original untouched
  /// and the copy complete on disk. The original tab is closed only after the
  /// copy is in front, and only because the Save As just saved it.
  Future<void> _saveProjectAs() async {
    if (!_checkFileLifecycleAvailable()) return;
    final session = _activeSession;
    final current = _activeProject;
    final oldPath = _activeProjectPath;
    if (session == null || current == null || oldPath == null) return;
    if (_busy) {
      _refuseWhileRunning();
      return;
    }
    final gateway = widget.projectGateway;
    if (gateway is! ProjectSaveAsGateway) {
      _showUnavailable(
        'Saving a project copy is not available on this surface.',
      );
      return;
    }
    final saveAs = gateway as ProjectSaveAsGateway;
    String? destination;
    if (kIsWeb && gateway is HostRecentProjects) {
      final suggested = await (gateway as HostRecentProjects)
          .suggestedProjectPath(fileNameOf(oldPath));
      if (!mounted) return;
      destination = await showDialog<String>(
        context: context,
        builder: (_) => HostProjectPathDialog(
          initialPath: suggested,
          title: 'Save a copy',
          confirmLabel: 'Save copy',
        ),
      );
    } else {
      destination = await widget.projectFilePicker.saveProjectPath(
        suggestedName: fileNameOf(oldPath),
      );
    }
    if (destination == null || !mounted) return;
    final path = _withProjectExtension(destination);
    if (path == oldPath) {
      await _saveProject();
      return;
    }
    _announceSlowSave();
    try {
      setState(() => _busy = true);
      await saveAs.saveProjectAs(session, path);
      if (!mounted || !identical(session, _activeSession)) return;
      // The save event updates the model asynchronously; ask once so the next
      // step does not decide the old project is dirty merely because the shell
      // has not handled that event yet.
      final view = await widget.projectGateway.summary(session);
      if (!mounted || !identical(session, _activeSession)) return;
      setState(() {
        _activeProject = view;
        _tabs = _tabs.update(
          oldPath,
          (tab) => tab.copyWith(name: view.name, dirty: view.dirty),
        );
      });
      if (kIsWeb) {
        // A copied project keeps the same project id in the file. Close the old
        // host entry first so project-id routing lands on the copy rather than
        // matching the original entry that is still open behind it.
        await _closeSessionOnPurpose(
          session,
          discardUnsaved: false,
          discardRecoveryCheckpoint: false,
        );
        if (!mounted) return;
        _mediaRefreshGeneration++;
        _timelineRefreshGeneration++;
        setState(() {
          _tabs = _tabs.close(oldPath);
          _projectIdsByPath.remove(oldPath);
          _timelineViews.remove(oldPath);
          _rememberedPlayheads.remove(oldPath);
          _selectedClipsByPath.remove(oldPath);
          _activeSession = null;
          _activeProject = null;
          _activeProjectPath = null;
          _destination = AppDestination.home;
        });
        await _openProjectPath(path);
      } else {
        await _openProjectPath(path);
        if (!mounted) return;
        await _closeTab(oldPath);
      }
    } on ProjectGatewayException catch (error) {
      _showProjectError(error);
    } on ProjectSafStorageException catch (error) {
      _showUnavailable(error.message);
    } catch (_) {
      _showUnavailable('The project could not be saved as a copy.');
    } finally {
      _stopSaveNotice();
      if (mounted) setState(() => _busy = false);
    }
  }

  /// Starts the delay after which a still-running save says so.
  ///
  /// The save itself can now spend up to eight seconds outlasting a destination
  /// another program holds, which is the right budget — losing a save costs the
  /// person their edit — but eight seconds of a button that looks unpressed is
  /// a hang. The word appears only once the save has lasted longer than a
  /// person would call instant.
  void _announceSlowSave() {
    _saveNotice?.cancel();
    _saveNotice = Timer(_saveNoticeDelay, () {
      if (!mounted) return;
      setState(() => _saveStatus = 'Saving…');
    });
  }

  void _stopSaveNotice() {
    _saveNotice?.cancel();
    _saveNotice = null;
    if (_saveStatus == null) return;
    if (!mounted) {
      _saveStatus = null;
      return;
    }
    setState(() => _saveStatus = null);
  }

  Future<bool> _syncBeforeClose(String path) async {
    try {
      final result = await widget.projectFilePicker.synchronizeProjectPath(
        path,
      );
      if (result?.verified == false) {
        _showUnavailable(
          'The project was saved, but the external document did not support readback verification.',
        );
      }
      return true;
    } on ProjectSafStorageException catch (error) {
      _showUnavailable(error.message);
      return false;
    } catch (_) {
      _showUnavailable(projectSyncFailedSentence);
      return false;
    }
  }

  Future<String?> _syncNotice(String path) async {
    try {
      final result = await widget.projectFilePicker.synchronizeProjectPath(
        path,
      );
      if (result?.verified == false) {
        return 'The project was saved, but the external document did not support readback verification.';
      }
      return null;
    } on ProjectSafStorageException catch (error) {
      return error.message;
    } catch (_) {
      return projectSyncFailedSentence;
    }
  }

  Future<void> _startExport() async {
    final session = _activeSession;
    if (session == null) return;
    if (widget.projectGateway
        case final ProjectDiagnosticsGateway diagnostics) {
      try {
        final result = await diagnostics.loadProjectDiagnostics(session);
        if (result.errors.isNotEmpty && mounted) {
          final proceed = await showDialog<bool>(
            context: context,
            builder: (dialogContext) => AlertDialog(
              key: const ValueKey('export-preflight-dialog'),
              title: const Text('Project needs attention before export'),
              content: SizedBox(
                width: 440,
                child: SingleChildScrollView(
                  child: Column(
                    mainAxisSize: MainAxisSize.min,
                    crossAxisAlignment: CrossAxisAlignment.stretch,
                    children: [
                      Text(
                        '${result.errors.length} error'
                        '${result.errors.length == 1 ? '' : 's'} '
                        '${result.errors.length == 1 ? 'was' : 'were'} found. '
                        'Exporting now may fail or produce an incomplete file.',
                        style: const TextStyle(color: OrColors.warning),
                      ),
                      const SizedBox(height: OrSpacing.x2),
                      for (final error in result.errors.take(8))
                        Padding(
                          padding: const EdgeInsets.only(bottom: OrSpacing.x1),
                          child: Text('• ${error.message}'),
                        ),
                      if (result.errors.length > 8)
                        Text('…and ${result.errors.length - 8} more.'),
                      const SizedBox(height: OrSpacing.x2),
                      const Text(
                        'Use “Check project” on the timeline to review every '
                        'finding before exporting.',
                        style: TextStyle(color: OrColors.textMuted),
                      ),
                    ],
                  ),
                ),
              ),
              actions: [
                TextButton(
                  key: const ValueKey('export-preflight-cancel'),
                  onPressed: () => Navigator.of(dialogContext).pop(false),
                  child: const Text('Go back'),
                ),
                FilledButton(
                  key: const ValueKey('export-preflight-continue'),
                  onPressed: () => Navigator.of(dialogContext).pop(true),
                  child: const Text('Export anyway'),
                ),
              ],
            ),
          );
          if (proceed != true) return;
        }
      } catch (_) {
        // A check that cannot run must not block an export the person asked for.
      }
    }
    await _exportFor(session).start(session);
    await _exportQueue.refresh();
  }

  /// Asks for the sequence rate a project needs before it can be exported.
  ///
  /// [ExportFlow] only calls this when the project has no rate yet, which is
  /// the state every project saved before the rate existed comes back in.
  Future<ProjectRationalRate?> _chooseExportFrameRate() {
    if (!mounted) return Future<ProjectRationalRate?>.value(null);
    return showDialog<ProjectRationalRate>(
      context: context,
      builder: (context) => const _ExportFrameRateDialog(),
    );
  }

  void _handleExportChanged(ProjectSessionHandle session) {
    if (!mounted) return;
    // The tab strip is the only place that says which project is busy, and a
    // background project's export is exactly the work a person cannot otherwise
    // see: without this the strip showed nothing while three encoders ran.
    _syncTabActivity(session);
    setState(() {});
    if (!identical(session, _activeSession)) return;
    // A failed export's message is the whole answer — it names the folder the
    // system refused and what to do next — but the top bar only keeps a short
    // line (and drops the text entirely on a compact layout). The same text is
    // repeated as a notice so the explanation is readable when the export is
    // the only thing on screen.
    final status = _export?.status;
    if ((_export?.failed ?? false) && status != null) {
      if (status != _lastExportFailure) {
        _lastExportFailure = status;
        OrSnackBar.show(context, status, duration: const Duration(seconds: 12));
      }
    } else {
      _lastExportFailure = null;
    }
  }

  /// Puts the flow's state on its tab.
  ///
  /// `null` when the project is idle, so the strip draws no spinner for a
  /// project that finished — the marker means "work right now", not "has
  /// exported at some point".
  void _syncTabActivity(ProjectSessionHandle session) {
    final flow = _exports[session];
    final busy =
        (flow?.isActive ?? false) || _exportQueue.activeForSession(session);
    final tab = _tabs.tabs
        .where((candidate) => identical(candidate.session, session))
        .firstOrNull;
    if (tab == null) return;
    if (busy == (tab.activity != null)) return;
    _tabs = _tabs.update(
      tab.id,
      (current) => busy
          ? current.copyWith(activity: 'exporting')
          : current.copyWith(clearActivity: true),
    );
  }

  /// Every export the workspace is running, grouped by project.
  ///
  /// A dialog rather than a strip because the question it answers — "what is my
  /// machine doing?" — is asked from anywhere, and there is no project whose
  /// panel could own the answer. Rows are read from the flows the shell already
  /// holds, so the centre never asks the engine a second question and cannot
  /// disagree with the tab strip.
  void _handleExportQueueChanged() {
    if (!mounted) return;
    for (final tab in _tabs.tabs) {
      _syncTabActivity(tab.session);
    }
    setState(() {});
  }

  Future<void> _openExportQueuePanel() async {
    final session = _queueSession();
    if (session != null) {
      unawaited(_exportQueue.refresh());
    }
    final size = MediaQuery.of(context).size;
    final controller = _exportQueue;
    Future<void> cancelJob(String jobId) async {
      await controller.cancel(jobId);
    }

    Future<void> reorderJob(String jobId, int newIndex) async {
      final result = await controller.reorder(jobId, newIndex);
      if (result != null && !result.succeeded && mounted) {
        _showNotice(result.message);
      }
    }

    if (size.width < 700) {
      await showModalBottomSheet<void>(
        context: context,
        isScrollControlled: true,
        showDragHandle: true,
        builder: (sheetContext) => SafeArea(
          top: false,
          child: ConstrainedBox(
            constraints: BoxConstraints(maxHeight: size.height * 0.82),
            child: ExportStatusQueuePanel(
              queue: controller.queue,
              onCancel: cancelJob,
              onReorder: reorderJob,
              onClearFinished: controller.clearFinished,
              onClose: () => Navigator.of(sheetContext).pop(),
            ),
          ),
        ),
      );
      return;
    }
    final panelWidth = (size.width - 32).clamp(320.0, 440.0);
    await showGeneralDialog<void>(
      context: context,
      barrierDismissible: true,
      barrierLabel: 'Close export status queue',
      barrierColor: Colors.black.withValues(alpha: 0.18),
      transitionDuration: const Duration(milliseconds: 120),
      pageBuilder: (dialogContext, _, _) => Stack(
        children: [
          Positioned(
            top: OrSpacing.topBarHeight + 6,
            right: 16,
            width: panelWidth,
            child: Material(
              elevation: 12,
              color: OrColors.backgroundRaised,
              borderRadius: BorderRadius.circular(OrRadii.panel),
              clipBehavior: Clip.antiAlias,
              child: ConstrainedBox(
                constraints: BoxConstraints(maxHeight: size.height - 100),
                child: ExportStatusQueuePanel(
                  queue: controller.queue,
                  onCancel: cancelJob,
                  onReorder: reorderJob,
                  onClearFinished: controller.clearFinished,
                  onClose: () => Navigator.of(dialogContext).pop(),
                ),
              ),
            ),
          ),
        ],
      ),
    );
  }

  Future<void> _openBatchExport() async {
    if (!widget.projectFilePicker.supportsExport) {
      _showUnavailable('This surface cannot export files.');
      return;
    }
    final projects = [
      for (final tab in _tabs.tabs)
        BatchExportProject(
          id: tab.id,
          name: tab.title,
          defaultProfile: ExportProfile.defaultForPlatform,
        ),
    ];
    if (projects.isEmpty) {
      _showUnavailable('Open a project before queueing exports.');
      return;
    }
    final selections = await showBatchExportDialog(context, projects: projects);
    if (selections == null || selections.isEmpty || !mounted) return;
    final queue = _exportQueue;
    var queued = 0;
    String? failure;
    for (final selection in selections) {
      if (!mounted) break;
      final tab = _tabs.tabFor(selection.projectId);
      if (tab == null) continue;
      try {
        final current = await widget.projectGateway.summary(tab.session);
        final destination = await widget.projectFilePicker.saveExportPath(
          suggestedName: selection.profile.suggestedName(current.name),
          profile: selection.profile,
        );
        if (destination == null) continue;
        final result = await queue.enqueue(
          session: tab.session,
          projectName: current.name.isEmpty ? tab.title : current.name,
          profile: selection.profile,
          quality: selection.quality,
          destination: destination,
        );
        if (result != null && result.succeeded) {
          queued += 1;
        } else if (result != null) {
          failure = exportJobLabel(result);
        }
      } on ProjectGatewayException catch (error) {
        failure = projectErrorMessage(error);
      } catch (error) {
        failure = '$error';
      }
    }
    if (!mounted) return;
    if (queued > 0) {
      _showUnavailable(
        queued == 1 ? 'Queued 1 export.' : 'Queued $queued exports.',
      );
    } else if (failure != null) {
      _showUnavailable(failure);
    }
  }

  Future<void> _openJobCenter() async {
    await JobCenterDialog.show(
      context,
      jobs: _jobEntries(),
      onBatchExport: () {
        Navigator.of(context).pop();
        unawaited(_openBatchExport());
      },
      onRefresh: () {
        Navigator.of(context).pop();
        unawaited(_openJobCenter());
      },
      onCancel: (job) {
        if (job.queueJobId != null) {
          unawaited(_exportQueue.cancel(job.queueJobId!));
          return;
        }
        // By the tab's own id, never by the displayed name: two projects can be
        // called the same thing, and a cancel that guessed would stop the wrong
        // export.
        final tab = _tabs.tabFor(job.projectId);
        final flow = tab == null ? null : _exports[tab.session];
        if (flow != null) unawaited(flow.cancel());
      },
    );
  }

  /// The tab a session is drawn as, which is how a job row names its cancel
  /// target without trusting a display name to be unique.
  String? _tabIdFor(ProjectSessionHandle session) {
    for (final tab in _tabs.tabs) {
      if (identical(tab.session, session)) return tab.id;
    }
    return null;
  }

  /// The project name a session is shown under, which is what a job row says.
  String _nameFor(ProjectSessionHandle session) {
    for (final tab in _tabs.tabs) {
      if (identical(tab.session, session)) return tab.title;
    }
    return 'A project';
  }

  List<OrJobEntry> _jobEntries() {
    final entries = <OrJobEntry>[];
    for (final entry in _exports.entries) {
      final flow = entry.value;
      final job = flow.job;
      if (job == null) continue;
      entries.add(
        OrJobEntry(
          projectId: _tabIdFor(entry.key) ?? '',
          projectName: _nameFor(entry.key),
          kind: 'Export',
          state: job.state,
          completed: job.progressCompleted,
          total: job.progressTotal,
          detail: job.detail,
          // The sentence the export panel shows, not the engine's text: the
          // centre is a second surface for the same refusal, and two wordings
          // for one code is the defect the project lifecycle's AC15 names. A
          // code the table does not know still falls through to the engine's
          // message, so a new one is not swallowed.
          failureMessage:
              exportRefusalSentence(job.errorCode) ?? job.failureMessage,
        ),
      );
    }
    final queueSnapshot = _exportQueue.snapshot;
    final activeQueueItems = [?queueSnapshot.running, ...queueSnapshot.waiting];
    for (final job in activeQueueItems) {
      entries.add(
        OrJobEntry(
          projectId: job.projectId,
          projectName: job.projectName,
          kind: job.isRunning ? 'Export' : 'Queued export',
          state: job.status,
          completed: job.currentFrame,
          total: job.totalFrames,
          detail: [
            job.profile,
            if (job.resolution.isNotEmpty) job.resolution,
            job.outputName,
          ].join(' · '),
          queueJobId: job.jobId,
        ),
      );
    }
    return entries;
  }

  /// The last failed-export message already shown, so a rebuild does not stack
  /// another notice on top of the one the owner is reading.
  String? _lastExportFailure;

  /// A finished export is a file, not a message: name it, size it, and let the
  /// owner take the path without hunting through a file manager.
  ///
  /// The reveal itself belongs to the platform seam, so Finder, Explorer and a
  /// freedesktop file manager all answer to the same call.
  Future<void> _revealExport(String path) async {
    try {
      await HostPlatform.current().revealFile(path);
    } on ProcessException catch (error) {
      _showUnavailable(
        error.message.isEmpty
            ? 'The file could not be revealed.'
            : error.message,
      );
    }
  }

  /// Opens the receipt an export left beside its output, and says what it means.
  ///
  /// The dialog promised the receipt and the CLI could read one, so a person who
  /// wanted to know "has this project moved on since I shipped it" had to leave the
  /// window and run a command they would have to know exists. The answer is one
  /// bridge read: `<output>.snapshot.json` against the snapshot this session resolves
  /// to now.
  Future<void> _openDeliveryReceipt(String destination) async {
    final session = _activeSession;
    if (session == null || !mounted) return;
    DeliveryReceipt? receipt;
    String? failure;
    try {
      receipt = await widget.projectGateway.deliveryReceipt(
        session,
        destination,
      );
    } on ProjectGatewayException catch (error) {
      failure = projectErrorMessage(error);
    }
    if (!mounted) return;
    if (receipt == null) {
      _showUnavailable(
        failure ??
            'No receipt was found beside ${fileNameOf(destination)}. '
                'An export writes one named after the file it delivered.',
      );
      return;
    }
    await _showDeliveryReceipt(receipt);
  }

  /// Draws one receipt. Separated from the read so a surface that already holds a
  /// receipt — the export dialog, which reads one to decide whether to offer the
  /// button — shows the same thing rather than reading it a second time.
  Future<void> _showDeliveryReceipt(DeliveryReceipt receipt) async {
    final closed = receipt;
    if (!mounted) return;
    await showDialog<void>(
      context: context,
      builder: (context) => AlertDialog(
        key: const ValueKey('delivery-receipt'),
        title: const Text('Delivery receipt'),
        content: SizedBox(
          width: 460,
          child: SingleChildScrollView(
            child: Column(
              mainAxisSize: MainAxisSize.min,
              crossAxisAlignment: CrossAxisAlignment.start,
              children: [
                Text(
                  closed.summary,
                  key: const ValueKey('delivery-receipt-summary'),
                  style: const TextStyle(fontSize: OrType.bodySize),
                ),
                const SizedBox(height: OrSpacing.x3),
                SelectableText(
                  '"${closed.sidecar}"',
                  key: const ValueKey('delivery-receipt-sidecar'),
                  style: const TextStyle(
                    color: OrColors.textMuted,
                    fontSize: OrType.metadataSize,
                  ),
                ),
                const SizedBox(height: OrSpacing.x2),
                Text(
                  'Delivered with ${closed.clips} '
                  'clip${closed.clips == 1 ? '' : 's'}, resolved to '
                  '${closed.digest.substring(0, closed.digest.length.clamp(0, 12))}…',
                  key: const ValueKey('delivery-receipt-facts'),
                  style: const TextStyle(
                    color: OrColors.textSecondary,
                    fontSize: OrType.metadataSize,
                  ),
                ),
                if (closed.codec.isNotEmpty ||
                    closed.width > 0 ||
                    closed.audioCodec.isNotEmpty) ...[
                  const SizedBox(height: OrSpacing.x2),
                  const Text(
                    'Encoding settings',
                    style: TextStyle(
                      fontSize: OrType.metadataSize,
                      fontWeight: FontWeight.w600,
                    ),
                  ),
                  const SizedBox(height: 2),
                  Text(
                    [
                      if (closed.codec.isNotEmpty) closed.codec,
                      if (closed.encoder.isNotEmpty) closed.encoder,
                      if (closed.width > 0 && closed.height > 0)
                        '${closed.width}×${closed.height}',
                      if (closed.frameRateNumerator > 0 &&
                          closed.frameRateDenominator > 0)
                        '${closed.frameRateNumerator}/${closed.frameRateDenominator} fps',
                      if (closed.videoQuality.isNotEmpty) closed.videoQuality,
                      if (closed.bitDepth > 0) '${closed.bitDepth}-bit video',
                      if (closed.proresProfile.isNotEmpty)
                        'ProRes ${closed.proresProfile}',
                      if (closed.videoBitrateBps > 0)
                        '${(closed.videoBitrateBps / 1000000).toStringAsFixed(1)} Mbps',
                      if (closed.videoCrf != null) 'CRF ${closed.videoCrf}',
                      if (closed.audioCodec.isNotEmpty)
                        closed.audioCodec == 'none'
                            ? 'no audio'
                            : [
                                closed.audioCodec,
                                if (closed.audioBitrateBps > 0)
                                  '${(closed.audioBitrateBps / 1000).round()} kbps',
                                if (closed.audioSampleRate > 0)
                                  '${closed.audioSampleRate} Hz',
                                if (closed.audioBitDepth.isNotEmpty)
                                  closed.audioBitDepth == '32f'
                                      ? '32-bit float'
                                      : '${closed.audioBitDepth}-bit',
                                if (closed.audioChannels > 0)
                                  closed.audioChannels == 1 ? 'mono' : 'stereo',
                              ].join(' '),
                    ].join(' · '),
                    key: const ValueKey('delivery-receipt-encoding'),
                    style: const TextStyle(
                      color: OrColors.textSecondary,
                      fontSize: OrType.metadataSize,
                    ),
                  ),
                ],
                // The exposure is listed apart from the clips because it is not a
                // clip: every clip can be untouched while the shutter that
                // gathered each frame's light, or the canvas every clip was
                // scaled into, moved. The summary above already says so in words;
                // this is the row a person scans for the NAME after reading it.
                if (closed.sequenceDifferences.isNotEmpty) ...[
                  const SizedBox(height: OrSpacing.x3),
                  for (final difference in closed.sequenceDifferences)
                    Padding(
                      padding: const EdgeInsets.only(bottom: OrSpacing.x1),
                      child: Text(
                        'Sequence $difference changed',
                        key: ValueKey('delivery-receipt-sequence-$difference'),
                        style: const TextStyle(fontSize: OrType.metadataSize),
                      ),
                    ),
                ],
                if (closed.differences.isNotEmpty) ...[
                  const SizedBox(height: OrSpacing.x3),
                  for (final difference in closed.differences.take(20))
                    Padding(
                      padding: const EdgeInsets.only(bottom: OrSpacing.x1),
                      child: Text(
                        // A person scanning the receipt knows which shot they
                        // edited, not its id. The id stays in the widget key,
                        // where only a lane reads it.
                        'Shot ${difference.clip + 1} on track '
                        '${difference.track + 1} — ${difference.sentence}',
                        key: ValueKey(
                          'delivery-receipt-clip-${difference.clipId}',
                        ),
                        style: const TextStyle(fontSize: OrType.metadataSize),
                      ),
                    ),
                  if (closed.differences.length > 20)
                    Text(
                      '…and ${closed.differences.length - 20} more.',
                      style: const TextStyle(
                        color: OrColors.textMuted,
                        fontSize: OrType.metadataSize,
                      ),
                    ),
                ],
              ],
            ),
          ),
        ),
        actions: [
          TextButton(
            key: const ValueKey('delivery-receipt-close'),
            onPressed: () => Navigator.of(context).pop(),
            child: const Text('Close'),
          ),
        ],
      ),
    );
  }

  Future<void> _showExportReceipt(
    String destination,
    String? detail, {
    ExportProfile? profile,
  }) async {
    final host = HostPlatform.current();
    final archive = kIsWeb && (profile?.writesDirectory ?? false);
    // Not `Platform.pathSeparator`: on web `dart:io`'s Platform is a stub whose
    // getters throw, and this line runs inside the export receipt — the one place
    // that must survive a finished export. Both separators are handled because the
    // destination is the HOST's path and a page does not know its separator.
    final name = archive
        ? '${fileNameOf(destination)}.zip'
        : fileNameOf(destination);
    var size = '';
    if (!kIsWeb) {
      try {
        // The file can be gigabytes on a slow volume; a synchronous stat on the
        // UI isolate would stall the frame that reports a finished export.
        final bytes = await File(destination).length();
        size = bytes >= 1024 * 1024
            ? ' · ${(bytes / (1024 * 1024)).toStringAsFixed(1)} MB'
            : ' · ${(bytes / 1024).toStringAsFixed(0)} KB';
      } on FileSystemException {
        size = '';
      }
    }
    if (!mounted) return;
    // The engine names the encoder it actually opened; showing it proves the
    // performance profile reached the file rather than only the dialog.
    final message = detail == null
        ? 'Exported $name$size'
        : 'Exported $name$size\n$detail';
    // A browser has no folder to reveal: the export is on the host, and the only
    // way to get it is through the route that answers the exports this surface
    // started. Directories are packed into one ZIP archive by that route.
    OrSnackBar.show(
      context,
      message,
      duration: const Duration(seconds: 8),
      actionLabel: kIsWeb
          ? (archive ? 'Download ZIP' : 'Download')
          : host.revealLabel,
      onAction: kIsWeb
          ? () => unawaited(
              showWebDownloadDialog(
                context,
                url: Uri.base
                    .resolve(
                      '/api/export/download?path=${Uri.encodeQueryComponent(destination)}',
                    )
                    .toString(),
                name: name,
                size: 0,
              ),
            )
          : () => unawaited(_revealExport(destination)),
    );
  }

  Future<AutosaveOutcome?> _autosaveAttempt() async {
    final session = _activeSession;
    final project = _activeProject;
    // Nothing to checkpoint is not a failure: an idle project that matches the
    // file on disk should not carry a warning chip.
    if (session == null || project == null || !project.dirty) {
      return AutosaveOutcome.skipped;
    }
    final result = await widget.projectGateway.autosaveCheckpoint(session);
    if (!identical(session, _activeSession)) return null;
    return result.succeeded ? AutosaveOutcome.saved : AutosaveOutcome.failed;
  }

  Future<void> _undoProject() async {
    await _runProjectAction(widget.projectGateway.undo);
  }

  Future<void> _redoProject() async {
    await _runProjectAction(widget.projectGateway.redo);
  }

  /// Adopts a project view from a viewer-owned sequence command (canvas or
  /// frame rate) and reloads the reads that depend on it.
  ///
  /// Without this the shell kept the revision it had before the command, so the
  /// next timeline edit sent a stale base and was refused as a conflict.
  void _adoptProjectView(ProjectReadModel view) {
    final session = _activeSession;
    if (!mounted || session == null) return;
    if (_activeProject?.projectInstanceId != view.projectInstanceId) return;
    setState(() {
      _activeProject = view;
      final activePath = _activeProjectPath;
      if (activePath != null) {
        _tabs = _tabs.update(
          activePath,
          (tab) => tab.copyWith(name: view.name, dirty: view.dirty),
        );
      }
    });
    unawaited(_refreshProjectState(session, known: view));
  }

  /// Sequence frame rate is a project setting, so it goes through the same
  /// command runner as every other edit: revision check, notice and undo.
  Future<void> _setSequenceFrameRate(ProjectRationalRate? rate) async {
    await _runProjectAction(
      (session, current) => widget.projectGateway.setTimelineSequenceFrameRate(
        session,
        current,
        rate,
      ),
    );
  }

  Future<void> _addTimelineTrack(ProjectTimelineTrackKind kind) async {
    await _runProjectAction(
      (session, current) =>
          widget.projectGateway.addTimelineTrack(session, current, kind),
    );
  }

  /// Adds the track a media insert needs and hands back the refreshed pair.
  ///
  /// Adding media to a timeline with no compatible track used to answer "Add a
  /// compatible Video or Audio track first." -- a dead end the owner has to walk
  /// out of by hand. The insert dialog now calls this once, so the track exists
  /// before the dialog asks where the clip goes.
  Future<(ProjectReadModel, ProjectTimelineTracks)?> _ensureTimelineTrack(
    ProjectTimelineTrackKind kind,
  ) async {
    final session = _activeSession;
    final current = _activeProject;
    if (session == null || current == null) return null;
    if (_busy) {
      _refuseWhileRunning();
      return null;
    }
    try {
      final result = await widget.projectGateway.addTimelineTrack(
        session,
        current,
        kind,
      );
      final view = result.view;
      if (!result.succeeded || view == null) {
        if (mounted) {
          // The refusal is a code, and the window's one table already answers every
          // one this command can return — `TIMELINE_LIMIT_EXCEEDED` (a timeline is
          // full at 256 tracks), `TIMELINE_TRACK_ID_ALREADY_EXISTS`,
          // `HISTORY_STORAGE_FAILURE`, `REVISION_CONFLICT`. This used to answer
          // "The track could not be added." for all of them, so the one case a person
          // can act on — a full timeline — read like a collapsed button.
          _showUnavailable(
            result.errorCode.isEmpty
                ? 'The track could not be added.'
                : projectErrorMessage(
                    ProjectGatewayException(result.errorCode, result.message),
                  ),
          );
        }
        return null;
      }
      final tracks = await widget.projectGateway.listTimelineTracks(session);
      if (!mounted) return null;
      setState(() {
        _activeProject = view;
        _timelineTracks = tracks;
      });
      return (view, tracks);
    } on ProjectSafStorageException catch (error) {
      if (mounted) _showUnavailable(error.message);
      return null;
    }
  }

  Future<void> _importTimelineCaptions() async {
    final session = _activeSession;
    final snapshot = _activeProject;
    if (session == null || snapshot == null) return;
    if (_busy) {
      _refuseWhileRunning();
      return;
    }
    String? path;
    try {
      path = await widget.projectFilePicker.openCaptionFile();
      if (path == null || !mounted) return;
      final preview = await widget.projectGateway.previewTimelineCaptions(
        session,
        path,
      );
      if (!mounted) return;
      final reviewed = await showCaptionImportDialog(context, preview);
      if (reviewed == null || !mounted) return;
      await _runProjectActionAtSnapshot(
        snapshot,
        (session, current) => widget.projectGateway
            .importReviewedTimelineCaptions(session, current, reviewed),
        onSuccess: (message) => setState(() => _projectNotice = message),
      );
    } on UnsupportedError {
      // The page's picker has no host to choose from: it throws
      // UnsupportedError, which used to fall through to the generic sentence
      // "The selected caption file could not be imported" as if a file had
      // been chosen and failed.
      _showUnavailable(
        'Choosing a caption file needs the machine that owns the project: pick '
        'the .srt in the window, then the page follows the project it has open.',
      );
    } on ProjectSafStorageException catch (error) {
      _showUnavailable(error.message);
    } on ProjectGatewayException catch (error) {
      // The import path reports a precise reason for a file it cannot read:
      // CAPTION_FILE_TOO_LARGE, CAPTION_FORMAT_UNSUPPORTED, CAPTION_FILE_INVALID
      // or CAPTION_FILE_READ_FAILED. The table answers none of those, and its
      // fallback IS `error.message`, so the precise reason still reaches the
      // person while a code the table does know reads as its sentence instead of
      // the engine's log line.
      _showUnavailable(projectErrorMessage(error));
    } catch (_) {
      _showUnavailable('The selected caption file could not be imported.');
    } finally {
      if (path != null) {
        try {
          await widget.projectFilePicker.cleanupCaptionFile(path);
        } on Object {
          if (mounted) {
            _showUnavailable(
              'The temporary caption copy could not be removed.',
            );
          }
        }
      }
    }
  }

  /// Offers the one-click speech-runtime install when the caption flow finds no
  /// runtime, with progress, and returns true when the runtime is now present.
  ///
  /// The message used to say the feature was "not included in this
  /// installation" with no way forward; a clean machine can install the same
  /// pinned Whisper engine the settings panel uses (2026-12-30 audit).
  Future<bool> _offerSpeechRuntimeInstall() async {
    var received = 0;
    var total = 0;
    var busy = false;
    var errorText = '';
    var installed = false;
    await showDialog<void>(
      context: context,
      barrierDismissible: false,
      builder: (dialogContext) => StatefulBuilder(
        builder: (dialogContext, setDialogState) {
          return AlertDialog(
            scrollable: true,
            key: const ValueKey('speech-runtime-install-dialog'),
            title: const Text('Speech runtime needed'),
            content: Column(
              mainAxisSize: MainAxisSize.min,
              crossAxisAlignment: CrossAxisAlignment.stretch,
              children: [
                const Text(
                  'Local caption generation needs the speech runtime (Whisper). '
                  'It is not installed yet; the app can download and verify the '
                  'pinned engine now.',
                ),
                if (busy) ...[
                  const SizedBox(height: 12),
                  LinearProgressIndicator(
                    value: total > 0 ? received / total : null,
                  ),
                  const SizedBox(height: 6),
                  Text(
                    total > 0
                        ? 'Downloading ${(received / (1024 * 1024)).toStringAsFixed(1)} of ${(total / (1024 * 1024)).toStringAsFixed(1)} MiB…'
                        : 'Installing…',
                    key: const ValueKey('speech-runtime-install-progress'),
                    style: const TextStyle(
                      color: OrColors.textSecondary,
                      fontSize: OrType.tinySize,
                    ),
                  ),
                ],
                if (errorText.isNotEmpty) ...[
                  const SizedBox(height: 8),
                  Text(
                    errorText,
                    key: const ValueKey('speech-runtime-install-error'),
                    style: TextStyle(
                      color: Theme.of(dialogContext).colorScheme.error,
                    ),
                  ),
                ],
              ],
            ),
            actions: [
              TextButton(
                onPressed: busy
                    ? null
                    : () => Navigator.of(dialogContext).pop(),
                child: const Text('Cancel'),
              ),
              FilledButton(
                key: const ValueKey('speech-runtime-install-confirm'),
                onPressed: busy
                    ? null
                    : () async {
                        setDialogState(() {
                          busy = true;
                          errorText = '';
                          received = 0;
                          total = 0;
                        });
                        try {
                          await widget.resourceCenterService
                              .installSpeechRuntimeForPanel(
                                onProgress: (now, target) {
                                  if (!dialogContext.mounted) return;
                                  setDialogState(() {
                                    received = now;
                                    total = target;
                                  });
                                },
                              );
                          if (!dialogContext.mounted) return;
                          installed = true;
                          setDialogState(() => busy = false);
                          Navigator.of(dialogContext).pop();
                        } on GithubReleaseException catch (error) {
                          if (!mounted || !dialogContext.mounted) return;
                          setDialogState(() {
                            busy = false;
                            errorText = error.message;
                          });
                        } catch (_) {
                          if (!mounted || !dialogContext.mounted) return;
                          setDialogState(() {
                            busy = false;
                            errorText =
                                'The speech runtime could not be installed. '
                                'Try again.';
                          });
                        }
                      },
                child: Text(busy ? 'Installing…' : 'Install speech runtime'),
              ),
            ],
          );
        },
      ),
    );
    return installed;
  }

  Future<void> _generateCaptions(ProjectMediaItem media) async {
    final session = _activeSession;
    final snapshot = _activeProject;
    if (session == null || snapshot == null) return;
    if (_busy) {
      _refuseWhileRunning();
      return;
    }
    if (!media.hasAudio) {
      _showUnavailable(
        'Choose media with an audio stream to generate captions.',
      );
      return;
    }

    setState(() => _busy = true);
    String? jobId;
    Future<bool?>? transcriptionDialog;
    var transcriptionDialogOpen = false;
    ValueNotifier<ProjectTranscriptionJob?>? transcriptionDialogState;
    try {
      var models = await widget.projectGateway.transcriptionModels(session);
      if (models.isEmpty) {
        models = [await widget.projectGateway.transcriptionModel(session)];
      }
      var model = models.firstWhere(
        (candidate) => candidate.active,
        orElse: () => models.first,
      );
      if (!model.providerAvailable) {
        // Offer the same one-click install the settings panel has, then re-read
        // the catalogue: the host recognises the installed runtime without a
        // restart, so the caption run can continue right away.
        final installedHere = await _offerSpeechRuntimeInstall();
        if (!installedHere || !mounted) return;
        models = await widget.projectGateway.transcriptionModels(session);
        if (models.isEmpty) return;
        model = models.firstWhere(
          (candidate) => candidate.active,
          orElse: () => models.first,
        );
        if (!model.providerAvailable) {
          _showUnavailable(
            'The speech runtime is still not available after installing it. '
            'Reopen the app and try again.',
          );
          return;
        }
      }
      if (!model.installed) {
        final chosen = await _chooseSpeechModel(session, models);
        if (chosen == null || !mounted) return;
        model = chosen;
        if (!model.installed) {
          final install = await _confirmSpeechModelDownload(model);
          if (!install || !mounted) return;
          final downloadedModel = await _downloadSpeechModel(
            session,
            modelId: model.modelId,
          );
          if (downloadedModel == null) return;
          model = downloadedModel;
          if (!mounted) return;
        }
      }
      if (!mounted) return;

      final dialogState = ValueNotifier<ProjectTranscriptionJob?>(null);
      transcriptionDialogState = dialogState;
      var cancelRequested = false;
      transcriptionDialogOpen = true;
      transcriptionDialog = showDialog<bool>(
        context: context,
        barrierDismissible: false,
        builder: (dialogContext) => ValueListenableBuilder(
          valueListenable: dialogState,
          builder: (context, job, _) => AlertDialog(
            title: const Text('Generating captions'),
            content: Row(
              children: [
                const SizedBox.square(
                  dimension: 20,
                  child: CircularProgressIndicator(strokeWidth: 2),
                ),
                const SizedBox(width: 16),
                Expanded(
                  child: Text(
                    job?.state == 'queued'
                        ? 'Waiting to prepare audio…'
                        : 'Preparing audio and transcribing locally…',
                  ),
                ),
              ],
            ),
            actions: [
              TextButton(
                onPressed: cancelRequested
                    ? null
                    : () {
                        cancelRequested = true;
                        dialogState.value = job;
                      },
                child: Text(cancelRequested ? 'Cancelling…' : 'Cancel'),
              ),
            ],
          ),
        ),
      );

      final started = await widget.projectGateway.startTranscription(
        session,
        snapshot,
        media.mediaId,
      );
      jobId = started.jobId;
      var job = started;
      dialogState.value = job;
      var cancelSent = false;
      while (job.isActive && mounted && identical(session, _activeSession)) {
        if (cancelRequested && !cancelSent) {
          cancelSent = true;
          await widget.projectGateway.cancelTranscription(session, job.jobId);
        }
        await Future<void>.delayed(const Duration(milliseconds: 350));
        job = await widget.projectGateway.transcriptionJob(
          session,
          started.jobId,
        );
        dialogState.value = job;
      }
      if (mounted && Navigator.of(context).canPop()) {
        Navigator.of(context).pop(cancelRequested);
      }
      transcriptionDialogOpen = false;
      await transcriptionDialog;
      if (!mounted || !identical(session, _activeSession)) return;
      if (cancelRequested || job.state == 'cancelled') return;
      if (job.state != 'succeeded') {
        _showUnavailable(
          job.failureMessage ?? 'Local caption generation did not complete.',
        );
        return;
      }

      final proposal = await widget.projectGateway.transcriptionProposal(
        session,
        started.jobId,
      );
      if (proposal == null) {
        _showUnavailable('The transcript proposal is no longer available.');
        return;
      }
      if (proposal.projectId != snapshot.projectId ||
          proposal.projectRevision != snapshot.revision ||
          proposal.mediaId != media.mediaId) {
        _showUnavailable(
          'The project or source media changed during transcription. Generate captions again.',
        );
        return;
      }
      final preview = ProjectCaptionImportPreview(
        formatName: 'Local ${proposal.language.toUpperCase()} transcript',
        cueCount: BigInt.from(proposal.segments.length),
        formattingLossCount: BigInt.zero,
        emptyCuesSkipped: BigInt.zero,
        maxCaptionTextBytes: proposal.maxCaptionTextBytes,
        cues: proposal.segments
            .map(
              (segment) => ProjectCaptionCue(
                startMs: segment.startMs,
                endMs: segment.endMs,
                text: segment.text,
              ),
            )
            .toList(growable: false),
      );
      if (!mounted) return;
      final reviewed = await showCaptionImportDialog(context, preview);
      if (reviewed == null || !mounted) return;
      setState(() => _busy = false);
      await _runProjectActionAtSnapshot(
        snapshot,
        (session, current) => widget.projectGateway
            .importReviewedTimelineCaptions(session, current, reviewed),
        onSuccess: (message) => setState(() => _projectNotice = message),
      );
    } on ProjectGatewayException catch (error) {
      _showUnavailable(projectErrorMessage(error));
    } on SocketException {
      _showUnavailable(
        'The speech model could not be downloaded. Check your internet connection.',
      );
    } catch (_) {
      _showUnavailable('Local caption generation could not be completed.');
    } finally {
      if (transcriptionDialogOpen &&
          mounted &&
          Navigator.of(context).canPop()) {
        Navigator.of(context).pop(true);
      }
      transcriptionDialogOpen = false;
      if (transcriptionDialog != null) {
        try {
          await transcriptionDialog;
        } on Object {
          // The progress dialog is already dismissed when its job completes.
        }
      }
      transcriptionDialogState?.dispose();
      if (jobId != null) {
        try {
          await widget.projectGateway.clearTranscriptionProposal(
            session,
            jobId,
          );
        } on Object {
          // Proposal data is in-memory and is also cleared when this project host closes.
        }
      }
      if (mounted && _busy) setState(() => _busy = false);
    }
  }

  Future<bool> _confirmSpeechModelDownload(
    ProjectTranscriptionModel model,
  ) async =>
      await showDialog<bool>(
        context: context,
        builder: (context) => AlertDialog(
          title: const Text('Download local speech model?'),
          content: Text(
            '${model.language} speech recognition needs a ${(model.sizeBytes / BigInt.from(1024 * 1024)).toInt()} MiB model. It is licensed ${model.license} and will be saved in the app’s private model folder. The download is fetched from ${Uri.parse(model.source).host}. Audio is processed locally.',
          ),
          actions: [
            TextButton(
              onPressed: () => Navigator.of(context).pop(false),
              child: const Text('Cancel'),
            ),
            FilledButton(
              onPressed: () => Navigator.of(context).pop(true),
              child: const Text('Download model'),
            ),
          ],
        ),
      ) ??
      false;

  /// Audio tool workflows live in [AudioToolFlows]; these forward to them so
  /// the shell keeps one place that knows how a result becomes a notice.
  AudioToolFlows get _audioFlows => AudioToolFlows(
    gateway: widget.projectGateway,
    activeSession: () => _activeSession,
    activeProject: () => _activeProject,
    isBusy: () => _busy,
    refresh: _refreshProjectState,
    notice: (message) => setState(() => _projectNotice = message),
    unavailable: _showUnavailable,
  );

  Future<void> _generateVoiceover() => _audioFlows.generateVoiceover(context);

  Future<void> _recordVoice() => _audioFlows.recordVoice(context);

  Future<void> _generateMusic() => _audioFlows.generateMusic(context);

  /// Asks which local speech model to use and persists the choice.
  ///
  /// Selecting an installed model is immediate; a model that is not installed
  /// is installed by the caller so the download prompt can show its real size.
  Future<ProjectTranscriptionModel?> _chooseSpeechModel(
    ProjectSessionHandle session,
    List<ProjectTranscriptionModel> models,
  ) async {
    if (models.isEmpty) {
      _showUnavailable('No local speech model catalog is available.');
      return null;
    }
    var catalog = [...models];
    // A catalogue that answers no active model still has to name one to draw, so
    // the initial pick falls back to the first row. Every RE-pick below does not:
    // silently selecting a different model than the one just downloaded is a
    // promise about which model will run the captions, and it would be false.
    ProjectTranscriptionModel? byId(String modelId) =>
        speechModelById(catalog, modelId);

    ProjectTranscriptionModel? activeOne() => activeSpeechModel(catalog);

    var choice = activeOne()!;
    var errorText = '';

    /// Adopts a refreshed catalogue answer, saying so when the row the person was
    /// working with is gone from it.
    ///
    /// Selecting a neighbour silently is the defect this exists to avoid: after a
    /// download the selected row must be the model that was downloaded, and after
    /// a removal it must not become an unrelated model without a word.
    void adopt(
      List<ProjectTranscriptionModel> refreshed, {
      required String? wantedId,
      required String wantedLabel,
      required String what,
    }) {
      catalog = refreshed;
      final wanted = wantedId == null ? null : byId(wantedId);
      final fallback = activeOne();
      if (wanted != null) {
        choice = wanted;
        errorText = '';
        return;
      }
      if (fallback == null) {
        errorText =
            'No speech model is left in the catalogue this build reports.';
        return;
      }
      choice = fallback;
      errorText =
          'The catalogue this build reports does not carry $wantedLabel after '
          '$what, so "${fallback.label.isEmpty ? fallback.modelId : fallback.label}" is selected. Check it before using it.';
    }

    final selected = await showDialog<ProjectTranscriptionModel>(
      context: context,
      builder: (dialogContext) => StatefulBuilder(
        builder: (dialogContext, setDialogState) {
          final installed = catalog.where((model) => model.installed).toList();
          final installedBytes = installed.fold<BigInt>(
            BigInt.zero,
            (sum, model) => sum + model.sizeBytes,
          );
          final providerAvailable = catalog.any(
            (model) => model.providerAvailable,
          );
          return AlertDialog(
            // The body is a paragraph, an optional warning and a bounded list of
            // models: the list is capped, the paragraph is not, and at a large
            // text setting the three together are taller than a phone. The
            // dialog scrolls so the model rows stay reachable.
            scrollable: true,
            title: const Text('Speech model'),
            content: SizedBox(
              width: 600,
              child: Column(
                mainAxisSize: MainAxisSize.min,
                crossAxisAlignment: CrossAxisAlignment.stretch,
                children: [
                  Text(
                    'Choose the local model used for captions. Larger models take '
                    'longer to download and run, and are more accurate — '
                    'especially for Vietnamese. '
                    '${installed.isEmpty ? 'No model is installed yet.' : 'Installed: ${_speechModelBytes(installedBytes)} across ${installed.length} ${installed.length == 1 ? 'model' : 'models'}.'}',
                  ),
                  if (!providerAvailable) ...[
                    const SizedBox(height: 8),
                    Text(
                      'The local speech runtime (Whisper) is not installed, so '
                      'models cannot be downloaded or run yet. Install it here '
                      'or from Settings → Resources.',
                      key: const ValueKey('speech-model-runtime-missing'),
                      style: TextStyle(
                        color: Theme.of(dialogContext).colorScheme.error,
                      ),
                    ),
                    const SizedBox(height: 6),
                    Align(
                      alignment: Alignment.centerLeft,
                      child: OutlinedButton.icon(
                        key: const ValueKey('speech-model-install-runtime'),
                        onPressed: () async {
                          final installedHere =
                              await _offerSpeechRuntimeInstall();
                          if (!installedHere || !dialogContext.mounted) return;
                          final refreshed = await widget.projectGateway
                              .transcriptionModels(session);
                          if (!dialogContext.mounted) return;
                          setDialogState(() {
                            if (refreshed.isNotEmpty) {
                              catalog = refreshed;
                              choice = activeOne() ?? refreshed.first;
                            }
                            errorText = '';
                          });
                        },
                        icon: const Icon(Icons.download_outlined, size: 16),
                        label: const Text('Install speech runtime'),
                      ),
                    ),
                  ],
                  const SizedBox(height: 12),
                  ConstrainedBox(
                    constraints: const BoxConstraints(maxHeight: 420),
                    child: SingleChildScrollView(
                      child: Column(
                        mainAxisSize: MainAxisSize.min,
                        children: [
                          for (final model in catalog)
                            ListTile(
                              key: ValueKey('speech-model-${model.modelId}'),
                              selected: model.modelId == choice.modelId,
                              leading: Icon(
                                model.modelId == choice.modelId
                                    ? Icons.radio_button_checked
                                    : Icons.radio_button_unchecked,
                                size: 20,
                              ),
                              title: Text(
                                model.label.isEmpty
                                    ? model.modelId
                                    : model.label,
                              ),
                              subtitle: Text(
                                '${_speechModelSize(model)} · '
                                '${!model.providerAvailable
                                    ? 'Not available in this build'
                                    : model.installed
                                    ? 'Installed'
                                    : 'Download needed'} · '
                                '${model.license}',
                              ),
                              trailing: Row(
                                mainAxisSize: MainAxisSize.min,
                                children: [
                                  if (!model.installed &&
                                      model.providerAvailable)
                                    IconButton(
                                      key: ValueKey(
                                        'speech-model-download-${model.modelId}',
                                      ),
                                      tooltip: 'Download model',
                                      icon: const Icon(
                                        Icons.download_outlined,
                                        size: 20,
                                      ),
                                      onPressed: () async {
                                        try {
                                          final downloaded =
                                              await _downloadSpeechModel(
                                                session,
                                                modelId: model.modelId,
                                              );
                                          if (downloaded == null ||
                                              !dialogContext.mounted) {
                                            return;
                                          }
                                          final refreshed = await widget
                                              .projectGateway
                                              .transcriptionModels(session);
                                          if (!dialogContext.mounted) return;
                                          setDialogState(
                                            () => adopt(
                                              refreshed,
                                              wantedId: downloaded.modelId,
                                              wantedLabel:
                                                  downloaded.label.isEmpty
                                                  ? downloaded.modelId
                                                  : '"${downloaded.label}"',
                                              what: 'it was downloaded',
                                            ),
                                          );
                                        } on ProjectGatewayException catch (
                                          error
                                        ) {
                                          if (!dialogContext.mounted) return;
                                          setDialogState(
                                            () => errorText =
                                                projectErrorMessage(error),
                                          );
                                        } catch (error) {
                                          if (!dialogContext.mounted) return;
                                          setDialogState(
                                            () => errorText =
                                                speechModelFailureMessage(
                                                  error,
                                                ),
                                          );
                                        }
                                      },
                                    ),
                                  if (model.installed)
                                    IconButton(
                                      key: ValueKey(
                                        'speech-model-remove-${model.modelId}',
                                      ),
                                      tooltip: 'Remove downloaded model',
                                      icon: const Icon(
                                        Icons.delete_outline,
                                        size: 20,
                                      ),
                                      onPressed: () async {
                                        final confirmed = await showDialog<bool>(
                                          context: dialogContext,
                                          builder: (confirmContext) => AlertDialog(
                                            title: const Text(
                                              'Remove speech model?',
                                            ),
                                            content: Text(
                                              'Remove ${model.label.isEmpty ? model.modelId : model.label} '
                                              'and free ${_speechModelSize(model)}? '
                                              'Captions that need it will offer the '
                                              'download again.',
                                            ),
                                            actions: [
                                              TextButton(
                                                onPressed: () =>
                                                    Navigator.of(confirmContext)
                                                        .pop(false),
                                                child: const Text('Cancel'),
                                              ),
                                              FilledButton(
                                                onPressed: () =>
                                                    Navigator.of(confirmContext)
                                                        .pop(true),
                                                child: const Text('Remove'),
                                              ),
                                            ],
                                          ),
                                        );
                                        if (confirmed != true) return;
                                        try {
                                          await widget.projectGateway
                                              .removeTranscriptionModel(
                                                session,
                                                model.modelId,
                                              );
                                          final refreshed = await widget
                                              .projectGateway
                                              .transcriptionModels(session);
                                          if (!dialogContext.mounted) return;
                                          setDialogState(
                                            () => adopt(
                                              refreshed,
                                              wantedId: choice.modelId,
                                              wantedLabel: choice.label.isEmpty
                                                  ? choice.modelId
                                                  : '"${choice.label}"',
                                              what: 'it was removed',
                                            ),
                                          );
                                        } on ProjectGatewayException catch (
                                          error
                                        ) {
                                          if (!dialogContext.mounted) return;
                                          setDialogState(
                                            () => errorText =
                                                projectErrorMessage(error),
                                          );
                                        } catch (_) {
                                          if (!dialogContext.mounted) return;
                                          setDialogState(
                                            () => errorText = 'The speech model could not be removed.',
                                          );
                                        }
                                      },
                                    ),
                                  if (!model.installed &&
                                      !model.providerAvailable)
                                    const Icon(Icons.block, size: 20),
                                ],
                              ),
                              onTap: () => setDialogState(() => choice = model),
                            ),
                        ],
                      ),
                    ),
                  ),
                  if (errorText.isNotEmpty) ...[
                    const SizedBox(height: 8),
                    Text(
                      errorText,
                      key: const ValueKey('speech-model-error'),
                      style: TextStyle(
                        color: Theme.of(dialogContext).colorScheme.error,
                      ),
                    ),
                  ],
                ],
              ),
            ),
            actions: [
              TextButton(
                onPressed: () => Navigator.of(dialogContext).pop(),
                child: const Text('Cancel'),
              ),
              FilledButton(
                key: const ValueKey('speech-model-use'),
                onPressed: choice.providerAvailable
                    ? () => Navigator.of(dialogContext).pop(choice)
                    : null,
                // The primary action names the work it will start: picking a
                // model that is not on disk downloads it, it does not use it.
                child: Text(choice.installed ? 'Use model' : 'Download model'),
              ),
            ],
          );
        },
      ),
    );
    if (selected == null) return null;
    try {
      return await widget.projectGateway.selectTranscriptionModel(
        session,
        selected.modelId,
      );
    } on ProjectGatewayException catch (error) {
      _showUnavailable(projectErrorMessage(error));
      return null;
    }
  }

  String _speechModelBytes(BigInt bytes) =>
      mibLabel(bytes.toInt(), decimals: 1);

  String _speechModelSize(ProjectTranscriptionModel model) =>
      _speechModelBytes(model.sizeBytes);

  /// Lets the user switch or install a speech model without starting a
  /// transcription first.
  Future<void> _manageSpeechModel() async {
    final session = _activeSession;
    if (session == null) return;
    if (_busy) {
      _refuseWhileRunning();
      return;
    }
    setState(() => _busy = true);
    try {
      final models = await widget.projectGateway.transcriptionModels(session);
      if (!mounted) return;
      final chosen = await _chooseSpeechModel(session, models);
      if (chosen == null || !mounted) return;
      if (!chosen.providerAvailable) {
        _showUnavailable(
          'Local caption generation needs the speech runtime. Install it from '
          'Settings → Resources.',
        );
        return;
      }
      if (!chosen.installed) {
        final install = await _confirmSpeechModelDownload(chosen);
        if (!install || !mounted) return;
        final downloaded = await _downloadSpeechModel(
          session,
          modelId: chosen.modelId,
        );
        if (downloaded == null || !mounted) return;
        setState(
          () => _projectNotice =
              '${downloaded.label.isEmpty ? downloaded.modelId : downloaded.label} '
              'installed and selected.',
        );
      } else {
        setState(
          () => _projectNotice =
              '${chosen.label.isEmpty ? chosen.modelId : chosen.label} selected.',
        );
      }
    } on ProjectGatewayException catch (error) {
      _showUnavailable(projectErrorMessage(error));
    } catch (error) {
      // A refused download (non-HTTPS source, truncated transfer, unreachable
      // network) used to collapse into 'could not be changed', which hides
      // whether retrying is even useful.
      _showUnavailable(speechModelFailureMessage(error));
    } finally {
      if (mounted && _busy) setState(() => _busy = false);
    }
  }

  Future<ProjectTranscriptionModel?> _downloadSpeechModelOnHost(
    TranscriptionModelHostDownloadGateway gateway,
    ProjectSessionHandle session,
    String modelId,
  ) async {
    BuildContext? dialogContext;
    var dialogOpen = true;
    final dialog = showDialog<void>(
      context: context,
      barrierDismissible: false,
      builder: (context) {
        dialogContext = context;
        return const AlertDialog(
          scrollable: true,
          title: Text('Downloading local speech model'),
          content: Row(
            children: [
              SizedBox.square(
                dimension: 18,
                child: CircularProgressIndicator(strokeWidth: 2),
              ),
              SizedBox(width: 12),
              Expanded(
                child: Text('The host is downloading and verifying the model…'),
              ),
            ],
          ),
        );
      },
    );
    try {
      final model = await gateway.downloadTranscriptionModelOnHost(
        session,
        modelId,
      );
      if (!mounted) return model;
      final ui = dialogContext;
      if (dialogOpen && ui != null && ui.mounted) {
        dialogOpen = false;
        Navigator.of(ui).pop();
      }
      await dialog;
      return model;
    } finally {
      if (dialogOpen) {
        final ui = dialogContext;
        if (ui != null && ui.mounted) {
          dialogOpen = false;
          Navigator.of(ui).pop();
        }
      }
    }
  }

  Future<ProjectTranscriptionModel?> _downloadSpeechModel(
    ProjectSessionHandle session, {
    String modelId = 'whisper-small-multilingual',
  }) async {
    if (kIsWeb &&
        widget.projectGateway is TranscriptionModelHostDownloadGateway) {
      return _downloadSpeechModelOnHost(
        widget.projectGateway as TranscriptionModelHostDownloadGateway,
        session,
        modelId,
      );
    }
    final download = await widget.projectGateway
        .beginTranscriptionModelDownload(session, modelId);
    if (!mounted) {
      await widget.projectGateway.cancelTranscriptionModelDownload(
        session,
        download.downloadId,
      );
      return null;
    }
    final client = HttpClient();
    final destination = File(download.destination);
    final downloadProgress = ValueNotifier<(int, bool)>((0, false));
    var cancelled = false;
    var verifying = false;
    var dialogOpen = true;
    BuildContext? dialogContext;
    final dialog = showDialog<bool>(
      context: context,
      barrierDismissible: false,
      builder: (context) {
        dialogContext = context;
        return ValueListenableBuilder<(int, bool)>(
          valueListenable: downloadProgress,
          builder: (context, progress, _) {
            final (received, isVerifying) = progress;
            return AlertDialog(
              scrollable: true,
              title: const Text('Downloading local speech model'),
              content: Column(
                mainAxisSize: MainAxisSize.min,
                crossAxisAlignment: CrossAxisAlignment.stretch,
                children: [
                  LinearProgressIndicator(
                    value: received / download.sizeBytes.toInt(),
                  ),
                  const SizedBox(height: 12),
                  Text(
                    isVerifying
                        ? 'Verifying and installing the model…'
                        : downloadProgressLabel(
                            received: received,
                            total: download.sizeBytes,
                          ),
                  ),
                ],
              ),
              actions: [
                TextButton(
                  onPressed: cancelled || verifying
                      ? null
                      : () {
                          if (cancelled || verifying) return;
                          cancelled = true;
                          client.close(force: true);
                          dialogOpen = false;
                          Navigator.of(context).pop(false);
                        },
                  child: Text(cancelled ? 'Cancelling…' : 'Cancel'),
                ),
              ],
            );
          },
        );
      },
    );
    final transfer = () async {
      var uri = Uri.parse(download.source);
      HttpClientResponse? response;
      for (var redirect = 0; redirect <= 5; redirect++) {
        if (uri.scheme != 'https') {
          throw const FormatException('Model source must remain HTTPS.');
        }
        final request = await client.getUrl(uri);
        request.followRedirects = false;
        response = await request.close();
        if (response.statusCode >= 300 && response.statusCode < 400) {
          final location = response.headers.value(HttpHeaders.locationHeader);
          if (location == null || redirect == 5) {
            throw const HttpException(
              'The model download redirect is invalid.',
            );
          }
          uri = uri.resolve(location);
          continue;
        }
        if (response.statusCode != HttpStatus.ok ||
            (response.contentLength >= 0 &&
                response.contentLength != download.sizeBytes.toInt())) {
          throw const HttpException('The model download response is invalid.');
        }
        break;
      }
      if (response == null || response.statusCode != HttpStatus.ok) {
        throw const HttpException('The model download did not complete.');
      }
      final sink = destination.openWrite(mode: FileMode.write);
      var received = 0;
      try {
        await for (final chunk in response) {
          received += chunk.length;
          if (received > download.sizeBytes.toInt()) {
            throw const HttpException(
              'The model download exceeded its expected size.',
            );
          }
          sink.add(chunk);
          downloadProgress.value = (received, false);
        }
        await sink.flush();
      } finally {
        await sink.close();
      }
      if (received != download.sizeBytes.toInt()) {
        throw const HttpException('The model download was incomplete.');
      }
      if (cancelled) {
        throw const HttpException('The model download was cancelled.');
      }
      verifying = true;
      downloadProgress.value = (received, true);
      return await widget.projectGateway.finishTranscriptionModelDownload(
        session,
        download.downloadId,
      );
    }();
    try {
      final model = await transfer;
      final dialogUi = dialogContext;
      if (dialogOpen && dialogUi != null && dialogUi.mounted) {
        dialogOpen = false;
        Navigator.of(dialogUi).pop(true);
      }
      if (mounted) await dialog;
      return model;
    } catch (_) {
      await widget.projectGateway.cancelTranscriptionModelDownload(
        session,
        download.downloadId,
      );
      final dialogUi = dialogContext;
      if (dialogOpen && dialogUi != null && dialogUi.mounted) {
        dialogOpen = false;
        Navigator.of(dialogUi).pop(false);
      }
      if (mounted) {
        try {
          await dialog;
        } on Object {
          // The download dialog is already dismissed on cancellation.
        }
      }
      if (cancelled) return null;
      rethrow;
    } finally {
      dialogOpen = false;
      downloadProgress.dispose();
      client.close(force: true);
    }
  }

  Future<void> _exportTimelineCaptions() async {
    final session = _activeSession;
    final snapshot = _activeProject;
    if (session == null || snapshot == null) return;
    if (_busy) {
      _refuseWhileRunning();
      return;
    }
    final format = await _chooseCaptionExportFormat();
    if (format == null || !mounted) return;
    final extension = format == ProjectCaptionFileFormat.webVtt ? 'vtt' : 'srt';
    String? path;
    try {
      path = await widget.projectFilePicker.saveCaptionPath(
        suggestedName: 'captions.$extension',
      );
      if (path == null || !mounted) return;
      final result = await _runProjectActionAtSnapshot(
        snapshot,
        (session, current) => widget.projectGateway.exportTimelineCaptions(
          session,
          current,
          path: path!,
          format: format,
        ),
      );
      if (result == null || !mounted) return;
      await widget.projectFilePicker.publishCaptionPath(path);
      if (mounted) {
        setState(() => _projectNotice = 'Caption file exported.');
      }
    } on UnsupportedError {
      _showUnavailable(
        'Saving a caption file needs the machine that owns the project: export '
        'it in the window.',
      );
    } on ProjectSafStorageException catch (error) {
      _showUnavailable(error.message);
    } catch (_) {
      _showUnavailable('The caption file could not be exported.');
    } finally {
      if (path != null) {
        try {
          await widget.projectFilePicker.discardCaptionPath(path);
        } on Object {
          if (mounted) {
            _showUnavailable(
              'The temporary caption export could not be removed.',
            );
          }
        }
      }
    }
  }

  Future<ProjectCaptionFileFormat?> _chooseCaptionExportFormat() =>
      showDialog<ProjectCaptionFileFormat>(
        context: context,
        builder: (context) {
          var selected = ProjectCaptionFileFormat.srt;
          return StatefulBuilder(
            builder: (context, setDialogState) => AlertDialog(
              scrollable: true,
              title: const Text('Export captions'),
              content: Column(
                mainAxisSize: MainAxisSize.min,
                children: [
                  ListTile(
                    onTap: () => setDialogState(
                      () => selected = ProjectCaptionFileFormat.srt,
                    ),
                    title: const Text('SubRip (.srt)'),
                    trailing: selected == ProjectCaptionFileFormat.srt
                        ? const Icon(Icons.check)
                        : null,
                  ),
                  ListTile(
                    onTap: () => setDialogState(
                      () => selected = ProjectCaptionFileFormat.webVtt,
                    ),
                    title: const Text('WebVTT (.vtt)'),
                    trailing: selected == ProjectCaptionFileFormat.webVtt
                        ? const Icon(Icons.check)
                        : null,
                  ),
                ],
              ),
              actions: [
                TextButton(
                  onPressed: () => Navigator.of(context).pop(),
                  child: const Text('Cancel'),
                ),
                FilledButton(
                  onPressed: () => Navigator.of(context).pop(selected),
                  child: const Text('Continue'),
                ),
              ],
            ),
          );
        },
      );

  /// The measured plan, or null when this build cannot answer. The dialog then
  /// keeps its format and quality rows and leaves the profile alone.
  Future<PerformanceReportView?> _performanceReport() async {
    try {
      return await widget.gateway.performanceReport();
    } catch (_) {
      return null;
    }
  }

  /// Names the encoder this export will open, and whether the person pinned
  /// it, so the dialog answers "what will write this file?" without offering a
  /// performance tier to pick.
  static String _exportEncoderLine(
    EditorSettings settings,
    EncodingPlanView? plan,
  ) {
    final pinned = settings.preferredH264Encoder;
    if (pinned != null) return 'Pinned to $pinned.';
    if (plan == null) {
      return 'This machine could not be measured; the export uses the '
          'default encoder.';
    }
    return 'This export encodes with ${plan.summary}.';
  }

  /// A byte count the way a person reads one: no decimals above a gigabyte.
  ///
  /// Deliberately one decimal place and binary units, because the estimate is
  /// rough: "about 1.4 GB" is honest, "about 1 437 253 632 bytes" claims a
  /// precision the arithmetic does not have.
  static String formatByteSize(BigInt bytes) {
    final value = bytes.toDouble();
    if (value >= 1024 * 1024 * 1024) {
      return '${(value / (1024 * 1024 * 1024)).toStringAsFixed(1)} GB';
    }
    if (value >= 1024 * 1024) {
      return '${(value / (1024 * 1024)).toStringAsFixed(1)} MB';
    }
    if (value >= 1024) {
      return '${(value / 1024).toStringAsFixed(0)} kB';
    }
    return '${bytes.toInt()} bytes';
  }

  /// How many frames a timeline of this duration holds at this rate.
  ///
  /// Rounded UP, the way the exporter counts: a 3.0 s timeline at 30 fps is 90
  /// frames, and a 3.01 s one is 91 because the last frame has to exist for the
  /// tail to be drawn at all.
  static BigInt _frameCount(ProjectRationalTime end, ProjectRationalRate rate) {
    if (end.denominator <= 0 || rate.numerator <= 0 || rate.denominator <= 0) {
      return BigInt.zero;
    }
    final numerator =
        end.numerator *
        BigInt.from(rate.numerator) *
        BigInt.from(rate.denominator);
    final denominator =
        BigInt.from(end.denominator) * BigInt.from(rate.denominator);
    if (denominator == BigInt.zero) return BigInt.zero;
    final whole = numerator ~/ denominator;
    return numerator % denominator == BigInt.zero ? whole : whole + BigInt.one;
  }

  Future<ExportOptions?> _chooseExportOptions() async {
    // The preference is read at open time: the dialog is an occasional surface
    // and a second copy of the setting in the shell would be one more thing to
    // keep in sync.
    final settings = await _editorSettingsStore.load();
    // The sequence each profile could copy frames from, resolved BEFORE the
    // dialog is drawn so the sentence and the request are the same answer. Both
    // are Futures because the promise asks the filesystem; computing them once
    // here is also what keeps the dialog's rebuilds from asking again.
    final reusableSequence = await _exportReusePromise(
      ExportProfile.pngSequence,
    );
    // Still keyed by profile: an encoded delivery is one inter-frame stream, so a
    // sequence's frames are not something an MP4 can copy. Resolving the promise
    // once and forgetting which profile asked for it was exactly the drift the
    // one-function rule below exists to prevent, and the lane caught it.
    String? reuseFor(ExportProfile profile) =>
        profile == ExportProfile.pngSequence ? reusableSequence : null;
    // What this build can write is measured by the engine, not assumed from the
    // operating system: a package without an H.264 encoder must offer WebM as
    // the default instead of starting an export that cannot run.
    final capability = await _exportCapability.load();
    // The plan names the encoder this machine will actually open, so the dialog
    // shows the outcome of the profile instead of asking the person to trust a
    // label. A failed measurement hides the section rather than blocking export.
    final performance = await _performanceReport();
    // What the estimate needs: the canvas the frames are shaped to and how many
    // of them there are. Both come from surfaces that already exist, so the
    // dialog does not parse a project a second time to guess.
    final session = _activeSession;
    // The credits the open project owes, read before the dialog is drawn so the
    // row is a fact rather than a spinner. A project that uses a catalogue sound
    // obliges a credit its licence names, and the one person who needs that
    // sentence is the person choosing where to publish — who until now had to
    // leave the app and run a command they would have to know exists.
    //
    // An empty list is the honest answer for a project of ordinary files, and it
    // draws no row at all rather than a heading over nothing.
    var credits = const <String>[];
    ProjectSequenceCanvas? canvas;
    BigInt frames = BigInt.zero;
    ProjectRationalRate? frameRate;
    String? aiGenerationWarning;
    if (session != null) {
      try {
        final sequence = await widget.projectGateway.timelineSequenceSettings(
          session,
        );
        canvas = sequence.sequenceCanvas;
        frameRate = sequence.sequenceFrameRate;
        final end = await _previewContentEnd(session);
        if (end != null && frameRate != null) {
          frames = _frameCount(end, frameRate);
        }
        credits = await widget.projectGateway.projectAssetCredits(session);
        if (widget.projectGateway is ProjectAiGenerationGateway) {
          final status =
              await (widget.projectGateway as ProjectAiGenerationGateway)
                  .aiGenerationSettings(session);
          aiGenerationWarning = status.exportWarning;
        }
      } catch (_) {
        // An estimate is a courtesy; a project that cannot answer it must still
        // export. Both stay at their empty values and the row is not shown.
      }
    }
    if (!mounted) return null;
    final simple = settings.simpleMode;
    // A browser downloads one archive. A PNG sequence publishes a folder on the
    // host, which the export download route packs as a ZIP before answering, so
    // the page offers the same formats as the desktop sheet.
    final profiles = ExportProfile.available
        .where(capability.supports)
        .toList(growable: false);
    if (profiles.isEmpty) return null;
    final platformDefault = capability.preferredProfile;
    // Advanced mode keeps "Match project" (no short side) as the default it has
    // always had; the guided intents carry their own resolution, and "Share or
    // upload" deliberately names 1080p so the first file is not a 4K surprise.
    final defaultChoice = (
      profile: platformDefault,
      quality: ExportQuality.defaultChoice,
      shortSide: simple ? 1080 as int? : null,
    );
    return showDialog<ExportOptions>(
      context: context,
      builder: (context) {
        var selected = defaultChoice.profile;
        var quality = defaultChoice.quality;
        int? shortSide = defaultChoice.shortSide;
        var transparent = selected.defaultsToTransparent;
        var exportSettings = ExportSettings.defaults.copyWith(
          audioBitDepth: selected.isWav || selected.isProres ? '24' : '16',
          proresProfile: selected.isProres ? 'hq' : null,
        );
        var customResolution = false;
        int? customWidth;
        int? customHeight;
        var fpsChoice = 'Match project';
        var customFpsText = '';
        String? fpsError;
        var customQuality = false;
        var customCrfText = '';
        var customBitrateText = '';
        String? customPreset;

        int evenSide(int value) {
          final rounded = value < 16 ? 16 : value;
          return rounded & ~1;
        }

        ProjectRationalRate? effectiveExportRate() {
          if (fpsChoice == 'Custom') {
            return _parseExportRate(customFpsText);
          }
          for (final entry in exportFpsPresets) {
            if (entry.$1 == fpsChoice && entry.$2 != null && entry.$3 != null) {
              return ProjectRationalRate(entry.$2!, entry.$3!);
            }
          }
          return null;
        }

        (int, int)? outputDimensions() {
          if (customResolution) {
            if (customWidth == null || customHeight == null) return null;
            return (evenSide(customWidth!), evenSide(customHeight!));
          }
          final source = canvas;
          if (source == null) return null;
          final side = shortSide;
          if (side == null || (side >= source.width && side >= source.height)) {
            return (source.width, source.height);
          }
          if (source.width >= source.height) {
            return ((side * source.width / source.height).round(), side);
          }
          return (side, (side * source.height / source.width).round());
        }

        String defaultAudioCodecFor(ExportProfile profile) => switch (profile) {
          ExportProfile.mp4H264Aac ||
          ExportProfile.mp4H265Aac ||
          ExportProfile.mp4Av1Aac => 'aac',
          ExportProfile.webmVp9Opus || ExportProfile.webmAv1Opus => 'opus',
          ExportProfile.wavPcmS16le ||
          ExportProfile.proresMovPcmS16le ||
          ExportProfile.matroskaFfv1PcmS16le => 'pcm',
          ExportProfile.pngSequence => 'none',
        };

        List<(String, String)> audioCodecChoices(ExportProfile profile) {
          if (profile.isMp4) {
            return const [('aac', 'AAC'), ('none', 'No audio')];
          }
          if (profile.isWebm) {
            return const [('opus', 'Opus'), ('none', 'No audio')];
          }
          if (profile.isMatroska) {
            return const [
              ('flac', 'FLAC (lossless compressed)'),
              ('pcm', 'PCM (uncompressed)'),
              ('opus', 'Opus'),
              ('none', 'No audio'),
            ];
          }
          if (profile.isProres) {
            return const [('pcm', 'PCM (uncompressed)'), ('none', 'No audio')];
          }
          if (profile.isWav) {
            return const [('pcm', 'PCM (uncompressed)')];
          }
          return const [];
        }

        List<int> sampleRatesFor(String codec) {
          if (codec == 'opus') return const [48000];
          if (codec == 'aac') return const [44100, 48000, 96000];
          return const [44100, 48000, 96000, 192000];
        }

        Future<BigInt?> estimateFor(
          ExportProfile profile,
          ExportQuality chosen,
          ExportSettings settings,
          int? shortSide,
          bool customResolution,
          int? customWidth,
          int? customHeight,
          ProjectRationalRate? exportRate,
        ) async {
          final source = canvas;
          final projectRate = frameRate;
          if (source == null || frames <= BigInt.zero || projectRate == null) {
            return null;
          }
          final ProjectSequenceCanvas shaped;
          if (customResolution && customWidth != null && customHeight != null) {
            shaped = ProjectSequenceCanvas(
              evenSide(customWidth),
              evenSide(customHeight),
            );
          } else if (shortSide == null ||
              (shortSide >= source.width && shortSide >= source.height)) {
            shaped = source;
          } else if (source.width >= source.height) {
            shaped = ProjectSequenceCanvas(
              (shortSide * source.width / source.height).round(),
              shortSide,
            );
          } else {
            shaped = ProjectSequenceCanvas(
              shortSide,
              (shortSide * source.height / source.width).round(),
            );
          }
          final rate = exportRate ?? projectRate;
          final seconds =
              frames.toDouble() *
              projectRate.denominator /
              projectRate.numerator;
          final exportFrames = BigInt.from(
            (seconds * rate.numerator / rate.denominator).ceil().clamp(
              1,
              1 << 40,
            ),
          );
          return widget.projectGateway.exportSizeBound(
            profile: profile.wireName,
            width: shaped.width,
            height: shaped.height,
            quality: chosen.wireName,
            frames: exportFrames,
            frameRateNumerator: BigInt.from(rate.numerator),
            frameRateDenominator: BigInt.from(rate.denominator),
            settings: settings,
          );
        }

        _ExportIntent? intent = simple
            ? _intentFor(selected, quality, shortSide, platformDefault)
            : null;

        Future<void> showLastReceipt() async {
          final receiptAt = _receiptFor(_activeProject?.projectId);
          if (receiptAt == null) return;
          await _openDeliveryReceipt(receiptAt);
        }

        return StatefulBuilder(
          builder: (context, setDialogState) {
            void pickIntent(_ExportIntent next) {
              final options = _intentOptions(next, platformDefault);
              setDialogState(() {
                intent = next;
                selected = options.profile;
                quality = options.quality;
                shortSide = options.shortSide;
                customResolution = false;
                transparent = selected.defaultsToTransparent;
                exportSettings = exportSettings.copyWith(
                  clearAudioCodec: true,
                  clearProresProfile: true,
                  audioSampleRate: 48000,
                  audioBitDepth: selected.isWav || selected.isProres
                      ? '24'
                      : '16',
                  proresProfile: selected.isProres ? 'hq' : null,
                  videoBitDepth: 8,
                  clearVideoBitrate: true,
                  clearVideoCrf: true,
                );
              });
            }

            void selectProfile(ExportProfile profile) {
              setDialogState(() {
                selected = profile;
                intent = null;
                transparent = profile.defaultsToTransparent;
                customQuality = false;
                exportSettings = exportSettings.copyWith(
                  clearAudioCodec: true,
                  audioSampleRate: 48000,
                  audioBitDepth: profile.isWav || profile.isProres
                      ? '24'
                      : '16',
                  proresProfile: profile.isProres ? 'hq' : null,
                  clearProresProfile: !profile.isProres,
                  videoBitDepth: profile == ExportProfile.proresMovPcmS16le
                      ? 10
                      : 8,
                  clearVideoBitrate: true,
                  clearVideoCrf: true,
                );
              });
            }

            final dimensions = outputDimensions();
            final targetWidth = dimensions?.$1;
            final targetHeight = dimensions?.$2;
            final profileAudioCodec =
                exportSettings.audioCodec ?? defaultAudioCodecFor(selected);
            final normalizedCodec = selected.carriesAudio
                ? profileAudioCodec
                : 'none';
            final opusLocked48k = normalizedCodec == 'opus';
            final sampleRates = sampleRatesFor(normalizedCodec);
            var audioSampleRate = exportSettings.audioSampleRate;
            if (!sampleRates.contains(audioSampleRate)) {
              audioSampleRate = opusLocked48k ? 48000 : 48000;
            }
            final lossyAudio =
                normalizedCodec == 'aac' || normalizedCodec == 'opus';
            final pcmAudio =
                normalizedCodec == 'pcm' ||
                normalizedCodec == 'flac' ||
                normalizedCodec == 'alac';
            final noAudio = normalizedCodec == 'none';
            final effectiveSettings = exportSettings.copyWith(
              exportFrameRateNumerator: effectiveExportRate()?.numerator,
              exportFrameRateDenominator: effectiveExportRate()?.denominator,
              clearExportFrameRate: effectiveExportRate() == null,
              customWidth: customResolution ? evenSide(customWidth ?? 0) : null,
              customHeight: customResolution
                  ? evenSide(customHeight ?? 0)
                  : null,
              clearCustomSize: !customResolution,
              videoCrf: customQuality
                  ? int.tryParse(customCrfText.trim())
                  : null,
              clearVideoCrf: !customQuality || customCrfText.trim().isEmpty,
              videoBitrateBps: customQuality
                  ? ((double.tryParse(customBitrateText.trim()) ?? 0) * 1000000)
                                .round()
                                .clamp(0, 1000000000) ==
                            0
                        ? null
                        : ((double.parse(customBitrateText.trim()) * 1000000)
                                  .round())
                              .clamp(1, 1000000000)
                  : null,
              clearVideoBitrate:
                  !customQuality || customBitrateText.trim().isEmpty,
              encodePreset: customQuality ? customPreset : null,
              clearEncodePreset: !customQuality || customPreset == null,
              proresProfile: selected.isProres
                  ? (exportSettings.proresProfile ?? 'hq')
                  : null,
              clearProresProfile: !selected.isProres,
              audioCodec: selected.carriesAudio ? normalizedCodec : null,
              audioBitrateBps: lossyAudio
                  ? (exportSettings.audioBitrateBps ??
                        (normalizedCodec == 'aac' ? 192000 : 128000))
                  : null,
              clearAudioBitrate: !lossyAudio,
              audioSampleRate: audioSampleRate,
              audioBitDepth: pcmAudio ? exportSettings.audioBitDepth : '16',
              audioChannels: noAudio ? 2 : exportSettings.audioChannels,
            );

            final customResolutionInvalid =
                customResolution &&
                (customWidth == null ||
                    customHeight == null ||
                    customWidth! < 16 ||
                    customHeight! < 16 ||
                    customWidth! > 7680 ||
                    customHeight! > 7680 ||
                    customWidth! <= 0 ||
                    customHeight! <= 0);
            final customFpsInvalid = fpsChoice == 'Custom' && fpsError != null;
            final h264Limited =
                selected == ExportProfile.mp4H264Aac &&
                targetWidth != null &&
                targetHeight != null &&
                capability.h264MaxDimension > 0 &&
                (targetWidth > capability.h264MaxDimension ||
                    targetHeight > capability.h264MaxDimension);
            final over4k =
                (targetWidth ?? 0) * (targetHeight ?? 0) > 3840 * 2160;
            final upscaled =
                canvas != null &&
                targetWidth != null &&
                targetHeight != null &&
                (targetWidth > canvas.width || targetHeight > canvas.height);

            Widget pair(Widget first, Widget second) => LayoutBuilder(
              builder: (context, constraints) => constraints.maxWidth < 360
                  ? Column(
                      children: [
                        first,
                        const SizedBox(height: OrSpacing.x2),
                        second,
                      ],
                    )
                  : Row(
                      children: [
                        Expanded(child: first),
                        const SizedBox(width: OrSpacing.x2),
                        Expanded(child: second),
                      ],
                    ),
            );

            Widget remount(Object state, Widget child) =>
                KeyedSubtree(key: ValueKey(state), child: child);

            EncodingPlanView? planFor(String wire) {
              for (final plan
                  in performance?.plans ?? const <EncodingPlanView>[]) {
                if (plan.profile == wire) return plan;
              }
              return null;
            }

            Widget advancedRows() => Column(
              mainAxisSize: MainAxisSize.min,
              crossAxisAlignment: CrossAxisAlignment.start,
              children: [
                const ExportDialogSection('Format / Codec'),
                for (final profile in profiles)
                  ExportChoiceTile(
                    key: ValueKey('export-profile-${profile.wireName}'),
                    title: profile.label,
                    subtitle: profile.description,
                    selected: selected == profile,
                    onTap: () => selectProfile(profile),
                  ),
                if (selected.isProres) ...[
                  const ExportDialogSection('ProRes profile'),
                  remount(
                    exportSettings.proresProfile ?? 'hq',
                    DropdownButtonFormField<String>(
                      key: const ValueKey('export-prores-profile'),
                      initialValue: exportSettings.proresProfile ?? 'hq',
                      isExpanded: true,
                      decoration: const InputDecoration(
                        isDense: true,
                        border: OutlineInputBorder(),
                      ),
                      items: [
                        for (final entry in exportProresProfiles)
                          DropdownMenuItem(
                            value: entry.$1,
                            child: Text(entry.$2),
                          ),
                      ],
                      onChanged: (value) => setDialogState(() {
                        if (value != null) {
                          exportSettings = exportSettings.copyWith(
                            proresProfile: value,
                          );
                        }
                      }),
                    ),
                  ),
                ],
                const ExportDialogSection('Resolution'),
                remount(
                  '${shortSide ?? 'project'}-$customResolution',
                  DropdownButtonFormField<int?>(
                    key: const ValueKey('export-resolution'),
                    initialValue: customResolution ? -1 : shortSide,
                    isExpanded: true,
                    decoration: const InputDecoration(
                      isDense: true,
                      border: OutlineInputBorder(),
                    ),
                    items: [
                      for (final option in exportResolutions)
                        DropdownMenuItem<int?>(
                          key: ValueKey(
                            'export-resolution-${option.$1 ?? 'project'}',
                          ),
                          value: option.$1,
                          child: Text(option.$2),
                        ),
                      const DropdownMenuItem<int?>(
                        key: ValueKey('export-resolution-custom'),
                        value: -1,
                        child: Text('Custom'),
                      ),
                    ],
                    onChanged: (value) => setDialogState(() {
                      intent = null;
                      if (value == -1) {
                        customResolution = true;
                        shortSide = null;
                        customWidth ??= canvas?.width ?? 1920;
                        customHeight ??= canvas?.height ?? 1080;
                      } else {
                        customResolution = false;
                        shortSide = value;
                      }
                    }),
                  ),
                ),
                if (customResolution) ...[
                  const SizedBox(height: OrSpacing.x2),
                  pair(
                    TextFormField(
                      key: const ValueKey('export-custom-width'),
                      initialValue: customWidth?.toString() ?? '',
                      keyboardType: TextInputType.number,
                      decoration: const InputDecoration(
                        isDense: true,
                        border: OutlineInputBorder(),
                        labelText: 'Width (px)',
                      ),
                      onChanged: (value) => setDialogState(() {
                        customWidth = int.tryParse(value.trim());
                      }),
                    ),
                    TextFormField(
                      key: const ValueKey('export-custom-height'),
                      initialValue: customHeight?.toString() ?? '',
                      keyboardType: TextInputType.number,
                      decoration: const InputDecoration(
                        isDense: true,
                        border: OutlineInputBorder(),
                        labelText: 'Height (px)',
                      ),
                      onChanged: (value) => setDialogState(() {
                        customHeight = int.tryParse(value.trim());
                      }),
                    ),
                  ),
                  if (customResolutionInvalid)
                    const Padding(
                      padding: EdgeInsets.only(top: 4),
                      child: Text(
                        'Enter width and height between 16 and 7680 pixels.',
                        key: ValueKey('export-custom-resolution-error'),
                        style: TextStyle(color: OrColors.warning),
                      ),
                    ),
                ],
                const SizedBox(height: OrSpacing.x1),
                Text(
                  dimensions != null
                      ? 'Output: ${dimensions.$1} × ${dimensions.$2} pixels'
                            '${customResolution ? ' (rounded to even dimensions)' : ''}'
                      : shortSide == null
                      ? 'The video keeps the shape you chose for the canvas.'
                      : 'The short side is $shortSide pixels; the other side follows the canvas shape.',
                  key: const ValueKey('export-resolution-hint'),
                  style: const TextStyle(
                    color: OrColors.textSecondary,
                    fontSize: OrType.metadataSize,
                  ),
                ),
                if (upscaled)
                  Padding(
                    padding: const EdgeInsets.only(top: 4),
                    child: Text(
                      'This is larger than the project canvas (${canvas!.width}×${canvas.height}); '
                      'upscaling does not create new source detail.',
                      key: const ValueKey('export-upscale-warning'),
                      style: const TextStyle(
                        color: OrColors.warning,
                        fontSize: OrType.metadataSize,
                      ),
                    ),
                  ),
                if (over4k)
                  Padding(
                    padding: const EdgeInsets.only(top: 4),
                    child: Text(
                      'Above 4K uses much more RAM, encoding time and disk space. '
                      'OR streams one frame at a time and keeps cancellation clean.',
                      key: const ValueKey('export-highres-warning'),
                      style: const TextStyle(
                        color: OrColors.warning,
                        fontSize: OrType.metadataSize,
                      ),
                    ),
                  ),
                if (h264Limited)
                  Padding(
                    padding: const EdgeInsets.only(top: 4),
                    child: Text(
                      'H.264 hardware is limited to '
                      '${capability.h264MaxDimension}×${capability.h264MaxDimension} on this host. '
                      'This export will automatically use software libx264 (or choose '
                      'MP4 (HEVC), VP9 or ProRes for hardware encoding).',
                      key: const ValueKey('export-h264-limit-warning'),
                      style: const TextStyle(
                        color: OrColors.warning,
                        fontSize: OrType.metadataSize,
                      ),
                    ),
                  ),
                const ExportDialogSection('Export FPS'),
                remount(
                  '$fpsChoice-${effectiveExportRate()?.numerator}/${effectiveExportRate()?.denominator}',
                  DropdownButtonFormField<String>(
                    key: const ValueKey('export-fps'),
                    initialValue: fpsChoice,
                    isExpanded: true,
                    decoration: const InputDecoration(
                      isDense: true,
                      border: OutlineInputBorder(),
                    ),
                    items: [
                      for (final entry in exportFpsPresets)
                        DropdownMenuItem(
                          key: ValueKey(
                            'export-fps-${entry.$2 == -1 ? 'custom' : entry.$1}',
                          ),
                          value: entry.$1,
                          child: Text(entry.$1),
                        ),
                    ],
                    onChanged: (value) => setDialogState(() {
                      if (value == null) return;
                      fpsChoice = value;
                      fpsError = null;
                      intent = null;
                    }),
                  ),
                ),
                if (fpsChoice == 'Custom') ...[
                  const SizedBox(height: OrSpacing.x2),
                  TextFormField(
                    key: const ValueKey('export-fps-custom'),
                    initialValue: customFpsText,
                    decoration: InputDecoration(
                      isDense: true,
                      border: const OutlineInputBorder(),
                      labelText: 'Export FPS (24, 29.97 or 30000/1001)',
                      errorText: fpsError,
                    ),
                    onChanged: (value) => setDialogState(() {
                      customFpsText = value;
                      final parsed = _parseExportRate(value);
                      fpsError = parsed == null
                          ? 'Enter a rate between 1 and 240 fps or a valid num/den fraction.'
                          : null;
                    }),
                  ),
                ],
                const Padding(
                  padding: EdgeInsets.only(top: 4),
                  child: Text(
                    'Export FPS controls the delivered file only. Preview FPS / '
                    'Remote preview frame rate in Settings stays separate.',
                    key: ValueKey('export-fps-note'),
                    style: TextStyle(
                      color: OrColors.textMuted,
                      fontSize: OrType.metadataSize,
                    ),
                  ),
                ),
                if (selected.hasQualityChoice || selected.isProres) ...[
                  const ExportDialogSection(
                    'Video quality / bitrate / bit depth',
                  ),
                  if (selected.hasQualityChoice) ...[
                    for (final option in ExportQuality.values)
                      ExportChoiceTile(
                        key: ValueKey('export-quality-${option.wireName}'),
                        title: option.label,
                        subtitle: option.description,
                        selected: !customQuality && quality == option,
                        onTap: () => setDialogState(() {
                          customQuality = false;
                          quality = option;
                          exportSettings = exportSettings.copyWith(
                            clearVideoBitrate: true,
                            clearVideoCrf: true,
                          );
                          intent = null;
                        }),
                      ),
                    ExportChoiceTile(
                      key: const ValueKey('export-quality-custom'),
                      title: 'Custom',
                      subtitle:
                          'Choose CRF/CQ or target bitrate and encode preset.',
                      selected: customQuality,
                      onTap: () => setDialogState(() {
                        customQuality = true;
                        intent = null;
                      }),
                    ),
                    if (customQuality) ...[
                      pair(
                        TextFormField(
                          key: const ValueKey('export-custom-crf'),
                          initialValue: customCrfText,
                          keyboardType: TextInputType.number,
                          decoration: const InputDecoration(
                            isDense: true,
                            border: OutlineInputBorder(),
                            labelText: 'CRF / CQ (optional)',
                          ),
                          onChanged: (value) => setDialogState(() {
                            customCrfText = value;
                          }),
                        ),
                        TextFormField(
                          key: const ValueKey('export-custom-bitrate'),
                          initialValue: customBitrateText,
                          keyboardType: const TextInputType.numberWithOptions(
                            decimal: true,
                          ),
                          decoration: const InputDecoration(
                            isDense: true,
                            border: OutlineInputBorder(),
                            labelText: 'Target bitrate Mbps (optional)',
                          ),
                          onChanged: (value) => setDialogState(() {
                            customBitrateText = value;
                          }),
                        ),
                      ),
                      const SizedBox(height: OrSpacing.x2),
                      remount(
                        customPreset ?? 'auto',
                        DropdownButtonFormField<String>(
                          key: const ValueKey('export-custom-preset'),
                          initialValue: customPreset ?? 'auto',
                          isExpanded: true,
                          decoration: const InputDecoration(
                            isDense: true,
                            border: OutlineInputBorder(),
                            labelText: 'Encode preset',
                          ),
                          items: const [
                            DropdownMenuItem(
                              value: 'auto',
                              child: Text('Auto'),
                            ),
                            DropdownMenuItem(
                              value: 'veryfast',
                              child: Text('veryfast'),
                            ),
                            DropdownMenuItem(
                              value: 'faster',
                              child: Text('faster'),
                            ),
                            DropdownMenuItem(
                              value: 'medium',
                              child: Text('medium'),
                            ),
                            DropdownMenuItem(
                              value: 'slow',
                              child: Text('slow'),
                            ),
                            DropdownMenuItem(
                              value: 'veryslow',
                              child: Text('veryslow'),
                            ),
                          ],
                          onChanged: (value) => setDialogState(() {
                            customPreset = value == 'auto' ? null : value;
                          }),
                        ),
                      ),
                    ],
                  ],
                  if (selected.hasBitDepthChoice) ...[
                    const SizedBox(height: OrSpacing.x1),
                    const Text(
                      'Bit depth',
                      style: TextStyle(
                        color: OrColors.textMuted,
                        fontSize: OrType.tinySize,
                        fontWeight: FontWeight.w600,
                      ),
                    ),
                    remount(
                      '${exportSettings.videoBitDepth}-${selected.wireName}',
                      DropdownButtonFormField<int>(
                        key: const ValueKey('export-bit-depth'),
                        initialValue: exportSettings.videoBitDepth == 10
                            ? 10
                            : 8,
                        isExpanded: true,
                        decoration: const InputDecoration(
                          isDense: true,
                          border: OutlineInputBorder(),
                        ),
                        items: [
                          const DropdownMenuItem(
                            value: 8,
                            child: Text('8-bit'),
                          ),
                          DropdownMenuItem(
                            value: 10,
                            enabled: capability.supports10Bit(selected),
                            child: Text(
                              capability.supports10Bit(selected)
                                  ? '10-bit'
                                  : '10-bit (not supported by this codec here)',
                            ),
                          ),
                        ],
                        onChanged: (value) {
                          if (value == null) return;
                          if (value == 10 &&
                              !capability.supports10Bit(selected)) {
                            return;
                          }
                          setDialogState(() {
                            exportSettings = exportSettings.copyWith(
                              videoBitDepth: value,
                            );
                          });
                        },
                      ),
                    ),
                    if (exportSettings.videoBitDepth == 10 &&
                        selected == ExportProfile.mp4H264Aac &&
                        !capability.h26410BitHardware)
                      Padding(
                        padding: const EdgeInsets.only(top: 4),
                        child: Text(
                          capability.h265Available &&
                                  capability.h26510BitHardware
                              ? '10-bit H.264 has no hardware encoder on this '
                                    'host: libx264 encodes it on the CPU, about '
                                    '1.5x slower than 8-bit. For GPU encoding '
                                    'use MP4 (H.265 / HEVC) 10-bit'
                                    '${capability.h265Encoder == null ? '' : ' (${capability.h265Encoder})'}.'
                              : '10-bit H.264 has no hardware encoder on this '
                                    'host: libx264 encodes it on the CPU, about '
                                    '1.5x slower than 8-bit.',
                          key: const ValueKey('export-h264-10bit-warning'),
                          style: const TextStyle(
                            color: OrColors.warning,
                            fontSize: OrType.tinySize,
                          ),
                        ),
                      ),
                  ],
                ],
                const ExportDialogSection('Audio quality'),
                if (!selected.carriesAudio)
                  const Padding(
                    padding: EdgeInsets.only(bottom: 4),
                    child: Text(
                      'PNG sequence writes pictures only; audio controls are locked.',
                      key: ValueKey('export-png-no-audio-note'),
                      style: TextStyle(
                        color: OrColors.textSecondary,
                        fontSize: OrType.metadataSize,
                      ),
                    ),
                  )
                else ...[
                  if (selected == ExportProfile.wavPcmS16le &&
                      !_previewCarriesSound)
                    const Padding(
                      padding: EdgeInsets.only(bottom: 8),
                      child: Text(
                        'Nothing on this timeline makes a sound, so there would be '
                        'nothing in this file. Add an audio clip, or export a picture '
                        'instead.',
                        key: ValueKey('export-silent-project-note'),
                        style: TextStyle(color: OrColors.warning),
                      ),
                    ),
                  remount(
                    '$normalizedCodec-${selected.wireName}',
                    DropdownButtonFormField<String>(
                      key: const ValueKey('export-audio-codec'),
                      initialValue: normalizedCodec,
                      isExpanded: true,
                      decoration: const InputDecoration(
                        isDense: true,
                        border: OutlineInputBorder(),
                        labelText: 'Audio codec / mode',
                      ),
                      items: [
                        for (final entry in audioCodecChoices(selected))
                          DropdownMenuItem(
                            key: ValueKey('export-audio-codec-${entry.$1}'),
                            value: entry.$1,
                            child: Text(entry.$2),
                          ),
                      ],
                      onChanged: (value) => setDialogState(() {
                        if (value == null) return;
                        var next = exportSettings.copyWith(audioCodec: value);
                        if (value == 'opus') {
                          next = next.copyWith(audioSampleRate: 48000);
                        }
                        if (value == 'aac' &&
                            !const [
                              44100,
                              48000,
                              96000,
                            ].contains(next.audioSampleRate)) {
                          next = next.copyWith(audioSampleRate: 48000);
                        }
                        if (value == 'none') {
                          next = next.copyWith(clearAudioBitrate: true);
                        }
                        exportSettings = next;
                      }),
                    ),
                  ),
                  if (selected.isMp4)
                    const Padding(
                      padding: EdgeInsets.only(top: 4),
                      child: Text(
                        'MP4 offers AAC or no audio. ALAC, FLAC and PCM are not '
                        'enabled for MP4 in this build because player support varies.',
                        style: TextStyle(
                          color: OrColors.textMuted,
                          fontSize: OrType.metadataSize,
                        ),
                      ),
                    ),
                  if (!noAudio && lossyAudio) ...[
                    const SizedBox(height: OrSpacing.x2),
                    remount(
                      '$normalizedCodec-${exportSettings.audioBitrateBps}',
                      DropdownButtonFormField<int>(
                        key: const ValueKey('export-audio-bitrate'),
                        initialValue:
                            (exportSettings.audioBitrateBps ??
                                (normalizedCodec == 'aac' ? 192000 : 128000)) ~/
                            1000,
                        isExpanded: true,
                        decoration: const InputDecoration(
                          isDense: true,
                          border: OutlineInputBorder(),
                          labelText: 'Audio bitrate',
                        ),
                        items: [
                          for (final kbps
                              in normalizedCodec == 'aac'
                                  ? const [128, 192, 256, 320, 512]
                                  : const [96, 128, 192, 256])
                            if (kbps * 1000 <=
                                (normalizedCodec == 'aac'
                                    ? capability.aacMaxBitrateBps
                                    : capability.opusMaxBitrateBps))
                              DropdownMenuItem(
                                value: kbps,
                                child: Text('$kbps kbps'),
                              ),
                        ],
                        onChanged: (value) => setDialogState(() {
                          if (value != null) {
                            exportSettings = exportSettings.copyWith(
                              audioBitrateBps: value * 1000,
                            );
                          }
                        }),
                      ),
                    ),
                  ],
                  if (!noAudio && (lossyAudio || pcmAudio)) ...[
                    const SizedBox(height: OrSpacing.x2),
                    pair(
                      remount(
                        '$normalizedCodec-$audioSampleRate',
                        DropdownButtonFormField<int>(
                          key: const ValueKey('export-audio-sample-rate'),
                          initialValue: audioSampleRate,
                          isExpanded: true,
                          decoration: const InputDecoration(
                            isDense: true,
                            border: OutlineInputBorder(),
                            labelText: 'Sample rate',
                          ),
                          items: [
                            for (final rate in sampleRates)
                              DropdownMenuItem(
                                value: rate,
                                child: Text(
                                  rate == 44100
                                      ? '44.1 kHz'
                                      : '${rate ~/ 1000} kHz',
                                ),
                              ),
                          ],
                          onChanged: (value) => setDialogState(() {
                            if (value != null) {
                              exportSettings = exportSettings.copyWith(
                                audioSampleRate: value,
                              );
                            }
                          }),
                        ),
                      ),
                      remount(
                        exportSettings.audioChannels,
                        DropdownButtonFormField<int>(
                          key: const ValueKey('export-audio-channels'),
                          initialValue: exportSettings.audioChannels,
                          isExpanded: true,
                          decoration: const InputDecoration(
                            isDense: true,
                            border: OutlineInputBorder(),
                            labelText: 'Channels',
                          ),
                          items: const [
                            DropdownMenuItem(value: 1, child: Text('Mono')),
                            DropdownMenuItem(value: 2, child: Text('Stereo')),
                          ],
                          onChanged: (value) => setDialogState(() {
                            if (value != null) {
                              exportSettings = exportSettings.copyWith(
                                audioChannels: value,
                              );
                            }
                          }),
                        ),
                      ),
                    ),
                    if (opusLocked48k)
                      const Padding(
                        padding: EdgeInsets.only(top: 4),
                        child: Text(
                          'Opus encodes internally at 48 kHz, so 48 kHz is locked.',
                          key: ValueKey('export-opus-48k-note'),
                          style: TextStyle(
                            color: OrColors.textMuted,
                            fontSize: OrType.metadataSize,
                          ),
                        ),
                      ),
                  ],
                  if (!noAudio && pcmAudio) ...[
                    const SizedBox(height: OrSpacing.x2),
                    remount(
                      '${exportSettings.audioBitDepth}-$normalizedCodec',
                      DropdownButtonFormField<String>(
                        key: const ValueKey('export-audio-bit-depth'),
                        initialValue:
                            const [
                              '16',
                              '24',
                              '32f',
                            ].contains(exportSettings.audioBitDepth)
                            ? exportSettings.audioBitDepth
                            : '16',
                        isExpanded: true,
                        decoration: const InputDecoration(
                          isDense: true,
                          border: OutlineInputBorder(),
                          labelText: 'Audio bit depth',
                        ),
                        items: [
                          const DropdownMenuItem(
                            value: '16',
                            child: Text('16-bit'),
                          ),
                          DropdownMenuItem(
                            value: '24',
                            enabled: capability.pcm24Available,
                            child: const Text('24-bit'),
                          ),
                          if (normalizedCodec != 'flac')
                            DropdownMenuItem(
                              value: '32f',
                              enabled: capability.pcmF32Available,
                              child: const Text('32-bit float'),
                            ),
                        ],
                        onChanged: (value) => setDialogState(() {
                          if (value != null) {
                            exportSettings = exportSettings.copyWith(
                              audioBitDepth: value,
                            );
                          }
                        }),
                      ),
                    ),
                  ],
                  if (noAudio)
                    const Padding(
                      padding: EdgeInsets.only(top: 4),
                      child: Text(
                        'No audio track will be written.',
                        key: ValueKey('export-no-audio-note'),
                        style: TextStyle(
                          color: OrColors.textSecondary,
                          fontSize: OrType.metadataSize,
                        ),
                      ),
                    ),
                ],
                if (performance != null && selected.writesVideo) ...[
                  const ExportDialogSection('Encoder'),
                  Text(
                    _exportEncoderLine(settings, planFor('automatic')),
                    key: const ValueKey('export-encoder-line'),
                    style: const TextStyle(
                      color: OrColors.textSecondary,
                      fontSize: OrType.metadataSize,
                    ),
                  ),
                  const Padding(
                    padding: EdgeInsets.only(top: 2),
                    child: Text(
                      'OR chose this from what opened on this machine. '
                      'Settings → Performance changes it.',
                      style: TextStyle(
                        color: OrColors.textMuted,
                        fontSize: OrType.metadataSize,
                      ),
                    ),
                  ),
                ],
                if (capability.caveat.isNotEmpty) ...[
                  const SizedBox(height: OrSpacing.x2),
                  Text(
                    capability.caveat,
                    key: const ValueKey('export-capability-caveat'),
                    style: const TextStyle(
                      color: OrColors.warning,
                      fontSize: OrType.metadataSize,
                    ),
                  ),
                ],
              ],
            );

            final content = Column(
              mainAxisSize: MainAxisSize.min,
              crossAxisAlignment: CrossAxisAlignment.start,
              children: [
                if (aiGenerationWarning != null) ...[
                  Text(
                    aiGenerationWarning,
                    key: const ValueKey('export-ai-regeneration-warning'),
                    style: const TextStyle(
                      color: OrColors.warning,
                      fontSize: OrType.metadataSize,
                      height: 1.4,
                    ),
                  ),
                  const SizedBox(height: OrSpacing.x2),
                ],
                if (simple) ...[
                  const ExportDialogSection('What is this for?'),
                  for (final option in _ExportIntent.values)
                    ExportChoiceTile(
                      key: ValueKey('export-intent-${option.name}'),
                      title: option.title(platformDefault),
                      subtitle: option.detail(platformDefault),
                      selected: intent == option,
                      onTap: () => pickIntent(option),
                    ),
                  if (kIsWeb)
                    const Padding(
                      padding: EdgeInsets.only(top: 4),
                      child: Text(
                        'A PNG sequence is packed as one ZIP archive on the '
                        'host so this page can download it.',
                        key: ValueKey('export-web-folder-note'),
                        style: TextStyle(
                          color: OrColors.textSecondary,
                          fontSize: OrType.metadataSize,
                        ),
                      ),
                    ),
                  const SizedBox(height: OrSpacing.x2),
                  Text(
                    _exportSummary(selected, quality, shortSide),
                    key: const ValueKey('export-summary'),
                    style: const TextStyle(
                      color: OrColors.textSecondary,
                      fontSize: OrType.metadataSize,
                    ),
                  ),
                ],
                advancedRows(),
                if (selected.storesAlpha ||
                    (selected.isProres &&
                        (exportSettings.proresProfile ?? '') == '4444')) ...[
                  const SizedBox(height: OrSpacing.x2),
                  const ExportDialogSection('Background'),
                  ExportChoiceTile(
                    title: 'Transparent',
                    subtitle:
                        'Frames carry the alpha the timeline leaves '
                        'unwritten, for laying over something else.',
                    selected: transparent,
                    key: const ValueKey('export-background-transparent'),
                    onTap: () => setDialogState(() => transparent = true),
                  ),
                  ExportChoiceTile(
                    title: 'Opaque black',
                    subtitle:
                        'Frames are finished pictures with nothing '
                        'missing. Pick this to see them the way a player '
                        'will.',
                    selected: !transparent,
                    key: const ValueKey('export-background-opaque'),
                    onTap: () => setDialogState(() => transparent = false),
                  ),
                ],
                if (reuseFor(selected) != null) ...[
                  const SizedBox(height: OrSpacing.x2),
                  const Text(
                    'Frames this project has not changed are copied from '
                    'the last sequence it delivered, so only the edited '
                    'part is rendered again. Choosing the same folder '
                    'again replaces it in place, once the new frames are '
                    'written.',
                    key: ValueKey('export-reuse-note'),
                    style: TextStyle(
                      color: OrColors.textMuted,
                      fontSize: OrType.metadataSize,
                    ),
                  ),
                ],
                Text(
                  selected.writesDirectory
                      ? 'A receipt named after the folder is written '
                            'beside it, so you can tell later which '
                            'project and which settings produced these '
                            'frames.'
                      : 'A receipt named after the file is written '
                            'beside it, so you can tell later which '
                            'project and which settings produced this.',
                  key: const ValueKey('export-receipt-note'),
                  style: const TextStyle(
                    color: OrColors.textMuted,
                    fontSize: OrType.metadataSize,
                  ),
                ),
                Builder(
                  builder: (context) {
                    final receiptAt = _receiptFor(_activeProject?.projectId);
                    if (receiptAt == null) return const SizedBox.shrink();
                    return Align(
                      alignment: Alignment.centerLeft,
                      child: TextButton(
                        key: const ValueKey('export-open-last-receipt'),
                        onPressed: () => unawaited(showLastReceipt()),
                        child: const Text('Open the last receipt'),
                      ),
                    );
                  },
                ),
                FutureBuilder<BigInt?>(
                  future: estimateFor(
                    selected,
                    quality,
                    effectiveSettings,
                    shortSide,
                    customResolution,
                    customWidth,
                    customHeight,
                    effectiveExportRate(),
                  ),
                  builder: (context, snapshot) {
                    final estimateBytes = snapshot.data;
                    if (estimateBytes == null) {
                      return const SizedBox.shrink();
                    }
                    return Padding(
                      padding: const EdgeInsets.only(bottom: OrSpacing.x2),
                      child: Text(
                        'At most about ${formatByteSize(estimateBytes)} '
                        'at this shape, quality and length.',
                        key: const ValueKey('export-size-estimate'),
                        style: const TextStyle(
                          color: OrColors.textSecondary,
                          fontSize: OrType.metadataSize,
                        ),
                      ),
                    );
                  },
                ),
                if (credits.isNotEmpty) ...[
                  const SizedBox(height: OrSpacing.x2),
                  Container(
                    key: const ValueKey('export-credits'),
                    padding: const EdgeInsets.all(OrSpacing.x2),
                    decoration: BoxDecoration(
                      color: OrColors.backgroundRaised,
                      border: Border.all(color: OrColors.border),
                      borderRadius: BorderRadius.circular(OrRadii.small),
                    ),
                    child: Column(
                      crossAxisAlignment: CrossAxisAlignment.start,
                      children: [
                        Text(
                          credits.length == 1
                              ? 'This video owes one credit'
                              : 'This video owes ${credits.length} credits',
                          key: const ValueKey('export-credits-heading'),
                          style: const TextStyle(
                            color: OrColors.text,
                            fontSize: OrType.metadataSize,
                            fontWeight: FontWeight.w600,
                          ),
                        ),
                        const SizedBox(height: OrSpacing.x1),
                        for (final line in credits)
                          Padding(
                            padding: const EdgeInsets.only(top: OrSpacing.x1),
                            child: SelectableText(
                              line,
                              style: const TextStyle(
                                color: OrColors.textSecondary,
                                fontSize: OrType.metadataSize,
                              ),
                            ),
                          ),
                        const SizedBox(height: OrSpacing.x1),
                        const Text(
                          'Publish these lines with the video. They come '
                          'from the licences of the sounds and templates '
                          'this project uses.',
                          style: TextStyle(
                            color: OrColors.textMuted,
                            fontSize: OrType.metadataSize,
                          ),
                        ),
                      ],
                    ),
                  ),
                ],
                const SizedBox(height: OrSpacing.x3),
                Text(
                  kIsWeb
                      ? selected.writesDirectory
                            ? 'The frames are written to a folder beside '
                                  'the project on the host, and the '
                                  'receipt offers it as one ZIP download.'
                            : 'The file is written beside the project on '
                                  'the host, and its receipt offers a '
                                  'download.'
                      : selected.writesDirectory
                      ? 'Next you choose the folder the frames go into.'
                      : 'Next you choose where to save the file.',
                  key: const ValueKey('export-destination-hint'),
                  style: const TextStyle(
                    color: OrColors.textMuted,
                    fontSize: OrType.metadataSize,
                  ),
                ),
              ],
            );

            final screenHeight = MediaQuery.sizeOf(context).height;
            final scrollArea = ConstrainedBox(
              constraints: BoxConstraints(
                maxHeight: (screenHeight * 0.66).clamp(220.0, 720.0),
              ),
              child: SingleChildScrollView(
                key: const ValueKey('export-dialog-scroll'),
                child: content,
              ),
            );

            return AlertDialog(
              title: Text(
                selected.writesVideo || _previewCarriesSound
                    ? (selected.writesVideo ? 'Export video' : 'Export audio')
                    : 'Nothing to export as audio',
              ),
              content: SizedBox(
                width: OrDialogSizes.width(context, 460),
                child: scrollArea,
              ),
              actions: [
                TextButton(
                  onPressed: () => Navigator.of(context).pop(),
                  child: const Text('Cancel'),
                ),
                FilledButton(
                  onPressed:
                      (!selected.writesVideo && !_previewCarriesSound) ||
                          customResolutionInvalid ||
                          customFpsInvalid
                      ? null
                      : () => Navigator.of(context).pop((
                          profile: selected,
                          quality: quality,
                          shortSide: customResolution ? null : shortSide,
                          performanceProfile: settings.performanceProfile,
                          preferredH264Encoder: settings.preferredH264Encoder,
                          transparentBackground:
                              (selected.storesAlpha ||
                                  (selected.isProres &&
                                      (exportSettings.proresProfile ?? '') ==
                                          '4444'))
                              ? transparent
                              : null,
                          reuseFrom: reuseFor(selected),
                          settings: effectiveSettings,
                        )),
                  child: const Text('Continue'),
                ),
              ],
            );
          },
        );
      },
    );
  }

  Future<void> _removeTimelineTrack(
    ProjectReadModel expected,
    ProjectTimelineTrack track,
  ) async {
    await _runProjectActionAtSnapshot(
      expected,
      (session, current) => widget.projectGateway.removeTimelineTrack(
        session,
        current,
        track.trackId,
      ),
    );
  }

  Future<void> _setTimelineTrackState(
    ProjectReadModel expected,
    ProjectTimelineTrack track,
    ProjectTimelineTrackState state,
  ) async {
    await _runProjectActionAtSnapshot(
      expected,
      (session, current) => widget.projectGateway.setTimelineTrackState(
        session,
        current,
        trackId: track.trackId,
        state: state,
      ),
    );
  }

  /// Creates a group and returns it, so the mixer can select it.
  ///
  /// A name is generated rather than asked for: the picker's "New group" is a
  /// one-tap affordance inside a dialog that is already carrying six controls, and
  /// a second modal on top of it would be a form in the way. The name is
  /// "Group N" from the count the project already has, so two groups made in a
  /// row are distinguishable, and the CLI can rename one properly.
  Future<ProjectAudioBus?> _createTimelineBus(
    ProjectReadModel expected,
    String name,
  ) async {
    ProjectAudioBus? created;
    final trimmed = name.trim();
    if (trimmed.isEmpty) return null;
    await _runProjectActionAtSnapshot(expected, (session, current) async {
      final result = await widget.projectGateway.addTimelineBus(
        session,
        current,
        name: trimmed,
        roomDecayMilliseconds: 900,
        roomMixHundredths: 2500,
      );
      if (result.succeeded) {
        created = ProjectAudioBus(
          id: result.busId,
          name: trimmed,
          summary: 'room 0.9s at 25%',
          // The numbers the bridge just wrote, so the room sliders open where the
          // group actually is rather than where the default is.
          roomDecayMilliseconds: 900,
          roomMixHundredths: 2500,
        );
      }
      return ProjectActionResult(
        succeeded: result.succeeded,
        errorCode: result.errorCode,
        message: result.message,
      );
    });
    return created;
  }

  /// Changes the room on a group tracks already feed.
  Future<void> _setTimelineBusRoom(
    ProjectReadModel expected,
    String busId,
    int roomDecayMilliseconds,
    int roomMixHundredths,
  ) async {
    await _runProjectActionAtSnapshot(expected, (session, current) async {
      final result = await widget.projectGateway.updateTimelineBusRoom(
        session,
        current,
        busId: busId,
        roomDecayMilliseconds: roomDecayMilliseconds,
        roomMixHundredths: roomMixHundredths,
      );
      return ProjectActionResult(
        succeeded: result.succeeded,
        errorCode: result.errorCode,
        message: result.message,
      );
    });
  }

  /// Silences a group, or auditions it.
  ///
  /// Mute and solo are set together because they are the two halves of one
  /// question — who is heard — and a surface that sent one without the other would
  /// clear a flag the person set a moment ago in another panel.
  Future<void> _setTimelineBusState(
    ProjectReadModel expected,
    String busId,
    bool muted,
    bool solo,
  ) async {
    await _runProjectActionAtSnapshot(expected, (session, current) async {
      final result = await widget.projectGateway.setTimelineBusState(
        session,
        current,
        busId: busId,
        muted: muted,
        solo: solo,
      );
      return ProjectActionResult(
        succeeded: result.succeeded,
        errorCode: result.errorCode,
        message: result.message,
      );
    });
  }

  Future<void> _setTimelineBusLevel(
    ProjectReadModel expected,
    String busId,
    int gainMillidecibels,
    int panBasisPoints,
  ) async {
    final gateway = widget.projectGateway;
    if (gateway is! TimelineBusLevelGateway) {
      _showUnavailable('This surface cannot adjust group levels.');
      return;
    }
    final busGateway = gateway as TimelineBusLevelGateway;
    await _runProjectActionAtSnapshot(expected, (session, current) async {
      final result = await busGateway.setTimelineBusLevel(
        session,
        current,
        busId: busId,
        gainMillidecibels: gainMillidecibels,
        panBasisPoints: panBasisPoints,
      );
      return ProjectActionResult(
        succeeded: result.succeeded,
        errorCode: result.errorCode,
        message: result.message,
      );
    });
  }

  Future<void> _moveTimelineTrack(
    ProjectReadModel expected,
    ProjectTimelineTrack track,
    int toIndex,
  ) async {
    await _runProjectActionAtSnapshot(
      expected,
      (session, current) => widget.projectGateway.moveTimelineTrack(
        session,
        current,
        trackId: track.trackId,
        toIndex: toIndex,
      ),
    );
  }

  Future<void> _insertMediaIntoTimeline(
    ProjectReadModel expected,
    ProjectMediaItem media,
    String trackId,
    ProjectRationalTime timelineStart,
    ProjectRationalTime sourceStart,
    ProjectRationalTime duration,
    String mode,
  ) async {
    await _runProjectActionAtSnapshot(
      expected,
      (session, current) => widget.projectGateway.insertTimelineClip(
        session,
        current,
        trackId: trackId,
        mediaId: media.mediaId,
        timelineStart: timelineStart,
        sourceStart: sourceStart,
        duration: duration,
        mode: mode,
      ),
    );
  }

  /// Places a compound clip: a clip whose picture is a held sequence.
  Future<ProjectReadModel?> _insertTimelineCompoundClip(
    ProjectReadModel expected,
    ProjectTimelineTrack track,
    ProjectRationalTime timelineStart,
    ProjectRationalTime timelineDuration,
    String sequenceId,
  ) async {
    return _runProjectActionAtSnapshot(
      expected,
      (session, current) => widget.projectGateway.insertTimelineCompoundClip(
        session,
        current,
        trackId: track.trackId,
        sequenceId: sequenceId,
        timelineStart: timelineStart,
        timelineDuration: timelineDuration,
      ),
    );
  }

  /// States a sequence's own canvas, frame rate and shutter.
  ///
  /// One call for three values because they are ONE answer to "what is this shot?", and
  /// because the engine records a command per value: sending three from a panel would leave a
  /// person undoing one gesture three times.
  Future<String?> _setProjectSequenceOutput(
    String sequenceId,
    ProjectSequenceTimeline read,
    SequenceOutputAnswer answer,
  ) async {
    if (answer.isEmpty) return null;
    final session = _activeSession;
    final current = _activeProject;
    if (session == null || current == null) {
      return 'There is no open project.';
    }
    try {
      final result = await widget.projectGateway.setSequenceOutput(
        session,
        current,
        sequenceId: sequenceId,
        canvasWidth: answer.width,
        canvasHeight: answer.height,
        frameRateNumerator: answer.rateNumerator,
        frameRateDenominator: answer.rateDenominator,
        shutterBasisPoints: answer.shutterBasisPoints,
      );
      return result.succeeded
          ? null
          : projectErrorMessage(
              ProjectGatewayException(result.errorCode, result.message),
            );
    } catch (error) {
      return failureSentence(error);
    }
  }

  /// Renames a sequence from the contents panel.
  ///
  /// The panel knows WHICH sequence is on screen and the person knows WHAT it should be
  /// called, so the shell asks with the same dialog creation uses — one rule about what a
  /// name may be, in one widget. Answers whether the rename landed, so the panel can say
  /// so; the list is re-read afterwards because the engine trims the name it was given.
  Future<String?> _renameProjectSequence(
    String sequenceId,
    String currentName,
  ) async {
    final current = _activeProject;
    if (current == null) return 'There is no open project.';
    final name = await showDialog<String>(
      context: context,
      builder: (_) => SequenceNameDialog(initialName: currentName),
    );
    if (!mounted || name == null) return null;
    final session = _activeSession;
    if (session == null) return 'There is no open project.';
    try {
      // Asked directly rather than through `_runProjectActionAtSnapshot`: that helper
      // answers the NEW read model, and a rename's caller needs only whether it landed —
      // the panel re-reads the sequence itself, which is the answer that has to be true.
      final result = await widget.projectGateway.renameTimelineSequence(
        session,
        current,
        sequenceId: sequenceId,
        name: name,
      );
      return result.succeeded
          ? null
          : projectErrorMessage(
              ProjectGatewayException(result.errorCode, result.message),
            );
    } catch (error) {
      return failureSentence(error);
    }
  }

  /// Removes a held sequence, answering a sentence when the engine refused.
  ///
  /// `null` is success. The refusal is passed through as the engine worded it, because
  /// the only refusal a person meets here is `TIMELINE_SEQUENCE_IN_USE` — and that one
  /// tells them to take the clip off the timeline, which a generic failure would not.
  ///
  /// Not routed through `_runProjectActionAtSnapshot`: that helper answers the new read
  /// model and reports failure as an unavailable banner, and the caller here needs the
  /// sentence back so the panel can print it beside the control that produced it.
  Future<String?> _removeProjectSequence(
    String sequenceId,
    String currentName,
  ) async {
    final session = _activeSession;
    final current = _activeProject;
    if (session == null || current == null) {
      return 'There is no open project, so nothing was removed.';
    }
    try {
      final result = await widget.projectGateway.removeTimelineSequence(
        session,
        current,
        sequenceId: sequenceId,
      );
      if (result.succeeded) {
        // The panel re-reads the project's own lists; the shell only adopts the
        // revision the command answered with.
        final updated = result.view;
        if (mounted && updated != null && identical(session, _activeSession)) {
          setState(() => _activeProject = updated);
          await _refreshProjectState(session, known: updated);
        }
        return null;
      }
      return projectErrorMessage(
        ProjectGatewayException(result.errorCode, result.message),
      );
    } on ProjectGatewayException catch (error) {
      return projectErrorMessage(error);
    } catch (_) {
      return 'The sequence "$currentName" could not be removed.';
    }
  }

  /// Makes a sequence, then answers the list it now belongs to.
  ///
  /// The list is re-read rather than appended to locally: the engine trims the name and
  /// chooses the id, and a row the app invented would disagree with the one the project
  /// holds.
  /// Makes a sequence, answering the list it now belongs to or the sentence the
  /// engine refused it with.
  ///
  /// The three refusals this door can answer are told apart by the caller's
  /// sentence table, which is why the reason travels: the screen used to print one
  /// guess naming two of them and the third was never mentioned.
  Future<(List<ProjectSequenceSummary>?, String?)> _createProjectSequence(
    String name,
  ) async {
    final current = _activeProject;
    if (current == null) {
      return (null, 'There is no open project, so nothing was made.');
    }
    // The refusal is carried to the caller rather than shown here: the picker is the
    // surface standing in front of the person, and a snackbar behind a dialog is how
    // this door's reason went unseen. `onFailure` also stops the shared runner from
    // reporting the same sentence a second time.
    String? refusal;
    final result = await _runProjectActionAtSnapshot(
      current,
      (session, snapshot) => widget.projectGateway.createTimelineSequence(
        session,
        snapshot,
        name: name,
        // The sequence's own rate and shape, stated rather than inherited from the
        // project: a sequence may nest inside another whose rate differs, and a
        // canvas copied from the root would make every inner timeline the root's
        // shape. 24 fps at 1920x1080 is the same default the CLI uses.
        frameRateNumerator: 24,
        frameRateDenominator: 1,
        canvasWidth: 1920,
        canvasHeight: 1080,
      ),
      onFailure: (message) => refusal = message,
    );
    // A null answer with no refusal means the action never ran: a newer revision,
    // another action in flight, or a lost session. Each of those already showed its
    // own message, so the answer here must not add a second, contradicting one.
    if (result == null) return (null, refusal);
    return (await _listProjectSequences(), null);
  }

  /// Every sequence the project holds, for the picker.
  ///
  /// Answers null when there is no live session, so the picker can say the project
  /// has no sequences rather than opening an empty list on a failed read.
  Future<List<ProjectSequenceSummary>?> _listProjectSequences() async {
    final session = _activeSession;
    if (session == null) return null;
    try {
      final list = await widget.projectGateway.listProjectSequences(session);
      return list.items;
    } catch (_) {
      return null;
    }
  }

  /// Reads one held sequence whole, for the contents panel.
  ///
  /// Answers null rather than throwing: the panel has a sentence for "could not be
  /// read", and an exception at this seam would reach the person as a red banner about
  /// a file instead of a sentence about a sequence.
  Future<ProjectSequenceTimeline?> _readProjectSequenceTimeline(
    String sequenceId,
  ) async {
    final session = _activeSession;
    if (session == null) return null;
    try {
      return await widget.projectGateway.sequenceTimeline(session, sequenceId);
    } catch (_) {
      return null;
    }
  }

  /// Adds a track inside a held sequence, answering whether it landed.
  Future<String?> _addSequenceTrack(
    String sequenceId,
    ProjectTimelineTrackKind kind,
  ) async {
    final session = _activeSession;
    final current = _activeProject;
    if (session == null || current == null) {
      return 'There is no open project.';
    }
    try {
      final result = await widget.projectGateway.addSequenceTrack(
        session,
        current,
        sequenceId: sequenceId,
        kind: kind,
      );
      return result.succeeded
          ? null
          : projectErrorMessage(
              ProjectGatewayException(result.errorCode, result.message),
            );
    } catch (error) {
      return failureSentence(error);
    }
  }

  /// Asks for the words a title will carry.
  ///
  /// Answers null when the person backed out, so the caller does not insert an empty
  /// title. The dialog refuses a blank one itself; this is the second half, because a
  /// cancelled dialog and a blank one must not be the same answer.
  Future<String?> _askForTitleText() => showDialog<String>(
    context: context,
    builder: (_) => const TitleTextDialog(),
  );

  /// Moves, renames or deletes a marker of a held sequence, answering whether it landed.
  ///
  /// Which verb runs comes from WHICH argument arrived — a time moves, a label renames, neither
  /// deletes — because the engine has one command per action and each is one undo step.
  Future<String?> _editSequenceMarker(
    String sequenceId,
    String markerId, {
    ProjectRationalTime? timelineTime,
    String? label,
  }) async {
    final session = _activeSession;
    final current = _activeProject;
    if (session == null || current == null) {
      return 'There is no open project.';
    }
    try {
      final ProjectActionResult result;
      if (timelineTime != null) {
        result = await widget.projectGateway.moveSequenceMarker(
          session,
          current,
          sequenceId: sequenceId,
          markerId: markerId,
          timelineTime: timelineTime,
        );
      } else if (label != null) {
        result = await widget.projectGateway.renameSequenceMarker(
          session,
          current,
          sequenceId: sequenceId,
          markerId: markerId,
          label: label,
        );
      } else {
        result = await widget.projectGateway.deleteSequenceMarker(
          session,
          current,
          sequenceId: sequenceId,
          markerId: markerId,
        );
      }
      return result.succeeded
          ? null
          : projectErrorMessage(
              ProjectGatewayException(result.errorCode, result.message),
            );
    } catch (error) {
      return failureSentence(error);
    }
  }

  /// Puts a caption inside a held sequence, answering whether it landed.
  ///
  /// The same shape as the title's, and a different verb: the engine refuses a title on a
  /// caption track and a caption on a text track, so one door could not serve both.
  Future<String?> _insertSequenceCaption(
    String sequenceId,
    ProjectSequenceTitleTarget target,
    String text,
  ) async {
    final session = _activeSession;
    final current = _activeProject;
    if (session == null || current == null) {
      return 'There is no open project.';
    }
    try {
      final result = await widget.projectGateway.insertSequenceCaptionClip(
        session,
        current,
        sequenceId: sequenceId,
        trackId: target.trackId,
        timelineStart: target.timelineStart,
        timelineDuration: target.timelineDuration,
        text: text,
      );
      return result.succeeded
          ? null
          : projectErrorMessage(
              ProjectGatewayException(result.errorCode, result.message),
            );
    } catch (error) {
      return failureSentence(error);
    }
  }

  /// Puts a title INSIDE a sequence, through the scoped verb.
  ///
  /// The gap this closes: the window could make a sequence, add a track and take a clip
  /// out, but had no way to put one in — so every sequence made here stayed empty and the
  /// compound clip drawing it was transparent.
  Future<String?> _insertSequenceTitle(
    String sequenceId,
    ProjectSequenceTitleTarget target,
    String text,
  ) async {
    final session = _activeSession;
    final current = _activeProject;
    if (session == null || current == null) {
      return 'There is no open project.';
    }
    try {
      final result = await widget.projectGateway.insertSequenceTextClip(
        session,
        current,
        sequenceId: sequenceId,
        trackId: target.trackId,
        timelineStart: target.timelineStart,
        timelineDuration: target.timelineDuration,
        text: text,
      );
      return result.succeeded
          ? null
          : projectErrorMessage(
              ProjectGatewayException(result.errorCode, result.message),
            );
    } catch (error) {
      return failureSentence(error);
    }
  }

  Future<String?> _insertSequenceMediaClip(
    String sequenceId,
    String trackId,
    String mediaId,
    ProjectRationalTime timelineStart,
    ProjectRationalTime sourceStart,
    ProjectRationalTime duration,
  ) async {
    final session = _activeSession;
    final current = _activeProject;
    if (session == null || current == null) {
      return 'There is no open project.';
    }
    try {
      final result = await widget.projectGateway.insertSequenceMediaClip(
        session,
        current,
        sequenceId: sequenceId,
        trackId: trackId,
        mediaId: mediaId,
        timelineStart: timelineStart,
        sourceStart: sourceStart,
        duration: duration,
      );
      return result.succeeded
          ? null
          : projectErrorMessage(
              ProjectGatewayException(result.errorCode, result.message),
            );
    } catch (error) {
      return failureSentence(error);
    }
  }

  /// Takes a clip out of a held sequence, answering whether it landed.
  Future<String?> _removeSequenceClip(String sequenceId, String clipId) async {
    final session = _activeSession;
    final current = _activeProject;
    if (session == null || current == null) {
      return 'There is no open project.';
    }
    try {
      final result = await widget.projectGateway.removeSequenceClip(
        session,
        current,
        sequenceId: sequenceId,
        clipId: clipId,
      );
      return result.succeeded
          ? null
          : projectErrorMessage(
              ProjectGatewayException(result.errorCode, result.message),
            );
    } catch (error) {
      return failureSentence(error);
    }
  }

  Future<String?> _moveSequenceClip(
    String sequenceId,
    ProjectSequenceClipTarget target,
    ProjectRationalTime timelineStart,
  ) async {
    final session = _activeSession;
    final current = _activeProject;
    if (session == null || current == null) {
      return 'There is no open project.';
    }
    try {
      final result = await widget.projectGateway.moveSequenceClip(
        session,
        current,
        sequenceId: sequenceId,
        clipId: target.clipId,
        trackId: target.trackId,
        timelineStart: timelineStart,
      );
      return result.succeeded
          ? null
          : projectErrorMessage(
              ProjectGatewayException(result.errorCode, result.message),
            );
    } catch (error) {
      return failureSentence(error);
    }
  }

  /// Rewrites a title inside a held sequence, at the level it lives on.
  Future<String?> _updateSequenceTextClip(
    String sequenceId,
    String clipId,
    ProjectRationalTime timelineDuration,
    ProjectTimelineTextContent content,
  ) async {
    final session = _activeSession;
    final current = _activeProject;
    if (session == null || current == null) {
      return 'There is no open project.';
    }
    try {
      final result = await widget.projectGateway.updateSequenceTextClip(
        session,
        current,
        sequenceId: sequenceId,
        clipId: clipId,
        timelineDuration: timelineDuration,
        content: content,
      );
      return result.succeeded
          ? null
          : projectErrorMessage(
              ProjectGatewayException(result.errorCode, result.message),
            );
    } catch (error) {
      return failureSentence(error);
    }
  }

  /// Moves several clips inside a held sequence by one delta.
  Future<String?> _moveSequenceClips(
    String sequenceId,
    String trackId,
    List<String> clipIds,
    ProjectRationalTime delta,
  ) async {
    final session = _activeSession;
    final current = _activeProject;
    if (session == null || current == null) {
      return 'There is no open project.';
    }
    try {
      final result = await widget.projectGateway.moveSequenceClips(
        session,
        current,
        sequenceId: sequenceId,
        trackId: trackId,
        clipIds: clipIds,
        delta: delta,
      );
      return result.succeeded
          ? null
          : projectErrorMessage(
              ProjectGatewayException(result.errorCode, result.message),
            );
    } catch (error) {
      return failureSentence(error);
    }
  }

  /// Runs one of the three one-clip spatial edits inside a held sequence.
  Future<String?> _spatialSequenceEdit(
    String sequenceId,
    String clipId,
    ProjectRationalTime delta,
    Future<ProjectActionResult> Function(
      ProjectSessionHandle,
      ProjectReadModel, {
      required String sequenceId,
      required String clipId,
      required ProjectRationalTime delta,
    })
    verb,
  ) async {
    final session = _activeSession;
    final current = _activeProject;
    if (session == null || current == null) {
      return 'There is no open project.';
    }
    try {
      final result = await verb(
        session,
        current,
        sequenceId: sequenceId,
        clipId: clipId,
        delta: delta,
      );
      return result.succeeded
          ? null
          : projectErrorMessage(
              ProjectGatewayException(result.errorCode, result.message),
            );
    } catch (error) {
      return failureSentence(error);
    }
  }

  /// Moves a track inside a held sequence.
  Future<String?> _moveSequenceTrack(
    String sequenceId,
    String trackId,
    int toIndex,
  ) async {
    final session = _activeSession;
    final current = _activeProject;
    if (session == null || current == null) {
      return 'There is no open project.';
    }
    try {
      final result = await widget.projectGateway.moveSequenceTrack(
        session,
        current,
        sequenceId: sequenceId,
        trackId: trackId,
        toIndex: toIndex,
      );
      return result.succeeded
          ? null
          : projectErrorMessage(
              ProjectGatewayException(result.errorCode, result.message),
            );
    } catch (error) {
      return failureSentence(error);
    }
  }

  /// Removes a track from a held sequence.
  Future<String?> _removeSequenceTrack(
    String sequenceId,
    String trackId,
  ) async {
    final session = _activeSession;
    final current = _activeProject;
    if (session == null || current == null) {
      return 'There is no open project.';
    }
    try {
      final result = await widget.projectGateway.removeSequenceTrack(
        session,
        current,
        sequenceId: sequenceId,
        trackId: trackId,
      );
      return result.succeeded
          ? null
          : projectErrorMessage(
              ProjectGatewayException(result.errorCode, result.message),
            );
    } catch (error) {
      return failureSentence(error);
    }
  }

  /// Changes a track's state inside a held sequence.
  Future<String?> _setSequenceTrackState(
    String sequenceId,
    String trackId,
    ProjectTimelineTrackState state,
  ) async {
    final session = _activeSession;
    final current = _activeProject;
    if (session == null || current == null) {
      return 'There is no open project.';
    }
    try {
      final result = await widget.projectGateway.setSequenceTrackState(
        session,
        current,
        sequenceId: sequenceId,
        trackId: trackId,
        state: state,
      );
      return result.succeeded
          ? null
          : projectErrorMessage(
              ProjectGatewayException(result.errorCode, result.message),
            );
    } catch (error) {
      return failureSentence(error);
    }
  }

  /// Splits a clip inside a held sequence at a time.
  Future<String?> _splitSequenceClip(
    String sequenceId,
    String clipId,
    ProjectRationalTime timelineTime,
  ) async {
    final session = _activeSession;
    final current = _activeProject;
    if (session == null || current == null) {
      return 'There is no open project.';
    }
    try {
      final result = await widget.projectGateway.splitSequenceClip(
        session,
        current,
        sequenceId: sequenceId,
        clipId: clipId,
        timelineTime: timelineTime,
      );
      return result.succeeded
          ? null
          : projectErrorMessage(
              ProjectGatewayException(result.errorCode, result.message),
            );
    } catch (error) {
      return failureSentence(error);
    }
  }

  /// Removes a clip inside a held sequence and closes the gap it left.
  Future<String?> _rippleDeleteSequenceClip(
    String sequenceId,
    String clipId,
  ) async {
    final session = _activeSession;
    final current = _activeProject;
    if (session == null || current == null) {
      return 'There is no open project.';
    }
    try {
      final result = await widget.projectGateway.rippleDeleteSequenceClip(
        session,
        current,
        sequenceId: sequenceId,
        clipId: clipId,
      );
      return result.succeeded
          ? null
          : projectErrorMessage(
              ProjectGatewayException(result.errorCode, result.message),
            );
    } catch (error) {
      return failureSentence(error);
    }
  }

  Future<String?> _trimSequenceClip(
    String sequenceId,
    ProjectSequenceClipTarget target,
    ProjectRationalTime timelineTime,
    String edge,
  ) async {
    final session = _activeSession;
    final current = _activeProject;
    if (session == null || current == null) {
      return 'There is no open project.';
    }
    try {
      final result = await widget.projectGateway.trimSequenceClip(
        session,
        current,
        sequenceId: sequenceId,
        clipId: target.clipId,
        edge: edge,
        timelineTime: timelineTime,
        ripple: false,
      );
      return result.succeeded
          ? null
          : projectErrorMessage(
              ProjectGatewayException(result.errorCode, result.message),
            );
    } catch (error) {
      return failureSentence(error);
    }
  }

  Future<ProjectReadModel?> _insertTimelineTextClip(
    ProjectReadModel expected,
    ProjectTimelineTrack track,
    ProjectRationalTime timelineStart,
    ProjectRationalTime timelineDuration,
    ProjectTimelineTextContent content,
  ) async {
    return _runProjectActionAtSnapshot(
      expected,
      (session, current) => widget.projectGateway.insertTimelineTextClip(
        session,
        current,
        trackId: track.trackId,
        timelineStart: timelineStart,
        timelineDuration: timelineDuration,
        content: content,
      ),
    );
  }

  Future<void> _updateTimelineTextClip(
    ProjectReadModel expected,
    ProjectTimelineTrack track,
    ProjectTimelineClip clip,
    ProjectRationalTime timelineDuration,
    ProjectTimelineTextContent content,
  ) async {
    await _runProjectActionAtSnapshot(
      expected,
      (session, current) => widget.projectGateway.updateTimelineTextClip(
        session,
        current,
        trackId: track.trackId,
        clipId: clip.clipId,
        timelineDuration: timelineDuration,
        content: content,
      ),
    );
  }

  Future<ProjectReadModel?> _updateTimelineClipVisualSettings(
    ProjectReadModel expected,
    String trackId,
    String clipId,
    ProjectTimelineVisualSettings settings,
  ) => _runProjectActionAtSnapshot(
    expected,
    (session, current) =>
        widget.projectGateway.updateTimelineClipVisualSettings(
          session,
          current,
          trackId: trackId,
          clipId: clipId,
          settings: settings,
        ),
  );

  Future<ProjectReadModel?> _updateTimelineClipAudioSettings(
    ProjectReadModel expected,
    String trackId,
    String clipId,
    ProjectTimelineAudioSettings settings,
  ) => _runProjectActionAtSnapshot(
    expected,
    (session, current) => widget.projectGateway.updateTimelineClipAudioSettings(
      session,
      current,
      trackId: trackId,
      clipId: clipId,
      settings: settings,
    ),
  );

  /// Opens one gain slider for the selected audio clip and writes it as the
  /// ordinary audio command, preserving pan and fades read from the clip.
  Future<void> _adjustClipVolume(
    ProjectReadModel project,
    String trackId,
    String clipId,
  ) async {
    final session = _activeSession;
    if (session == null) return;
    if (_busy) {
      _refuseWhileRunning();
      return;
    }
    ProjectTimelineAudioSettings current;
    try {
      current = await widget.projectGateway.getTimelineClipAudioSettings(
        session,
        project,
        trackId: trackId,
        clipId: clipId,
      );
    } on ProjectGatewayException catch (error) {
      _showUnavailable(projectErrorMessage(error));
      return;
    }
    if (!mounted) return;
    final chosen = await showClipVolumeDialog(
      context,
      current.gainMilliDecibels / 1000,
    );
    if (chosen == null || !mounted) return;
    await _runProjectActionAtSnapshot(
      project,
      (
        session,
        currentProject,
      ) => widget.projectGateway.updateTimelineClipAudioSettings(
        session,
        currentProject,
        trackId: trackId,
        clipId: clipId,
        // The slider only means "louder", so it derives the value it writes
        // from the one it read. Rebuilding it by hand carried the five fields
        // this dialog shows and dropped the rest, and the gateway states the
        // stages that have no flag of their own — so moving a fader cleared
        // the clip's room, its doubled voices and its shift.
        settings: current.copyWith(gainMilliDecibels: (chosen * 1000).round()),
      ),
    );
  }

  Future<ProjectReadModel?> _updateTimelineClipPlaybackRate(
    ProjectReadModel expected,
    String trackId,
    String clipId,
    ProjectRationalRate rate,
  ) => _runProjectActionAtSnapshot(
    expected,
    (session, current) => widget.projectGateway.updateTimelineClipPlaybackRate(
      session,
      current,
      trackId: trackId,
      clipId: clipId,
      rate: rate,
    ),
  );

  Future<ProjectReadModel?> _setTimelineClipReversed(
    ProjectReadModel expected,
    String trackId,
    String clipId,
    bool reversed,
  ) => _runProjectActionAtSnapshot(
    expected,
    (session, current) => widget.projectGateway.setTimelineClipReversed(
      session,
      current,
      trackId: trackId,
      clipId: clipId,
      reversed: reversed,
    ),
  );

  Future<ProjectReadModel?> _setTimelineClipFrozen(
    ProjectReadModel expected,
    String trackId,
    String clipId,
    bool frozen,
  ) => _runProjectActionAtSnapshot(
    expected,
    (session, current) => widget.projectGateway.setTimelineClipFrozen(
      session,
      current,
      trackId: trackId,
      clipId: clipId,
      frozen: frozen,
    ),
  );

  Future<ProjectReadModel?> _detectMediaBeats(
    ProjectReadModel expected,
    String mediaId,
    ProjectRationalTime timelineOffset,
    String detector,
    bool addMarkers,
  ) => _runProjectActionAtSnapshot(
    expected,
    (session, current) => widget.projectGateway.detectMediaBeats(
      session,
      current,
      mediaId: mediaId,
      timelineOffset: timelineOffset,
      detector: detector,
      addMarkers: addMarkers,
    ),
  );

  Future<void> _moveTimelineClip(
    ProjectReadModel expected,
    ProjectTimelineClip clip,
    String trackId,
    ProjectRationalTime timelineStart,
  ) async {
    final session = _activeSession;
    final result = await _runProjectActionAtSnapshot(
      expected,
      (session, current) => widget.projectGateway.moveTimelineClip(
        session,
        current,
        clipId: clip.clipId,
        trackId: trackId,
        timelineStart: timelineStart,
      ),
    );
    if (result == null &&
        mounted &&
        session != null &&
        identical(session, _activeSession)) {
      await _refreshProjectState(session);
    }
  }

  /// Moves a multi-clip selection on one track as a single undo step.
  Future<void> _moveTimelineClips(
    ProjectReadModel expected,
    String trackId,
    List<String> clipIds,
    ProjectRationalTime delta,
  ) async {
    final session = _activeSession;
    final result = await _runProjectActionAtSnapshot(
      expected,
      (session, current) => widget.projectGateway.moveTimelineClips(
        session,
        current,
        trackId: trackId,
        clipIds: clipIds,
        delta: delta,
      ),
    );
    if (result == null &&
        mounted &&
        session != null &&
        identical(session, _activeSession)) {
      await _refreshProjectState(session);
    }
  }

  void _copyTimelineClip(
    ProjectReadModel project,
    ProjectTimelineTrack track,
    ProjectTimelineClip clip,
  ) {
    unawaited(_copyTimelineClipSnapshot(project, track, clip));
  }

  Future<void> _copyTimelineClipSnapshot(
    ProjectReadModel expected,
    ProjectTimelineTrack track,
    ProjectTimelineClip clip,
  ) async {
    final session = _activeSession;
    if (session == null || !identical(session, _activeSession)) return;
    try {
      final snapshot = await widget.projectGateway.getTimelineClipSnapshot(
        session,
        expected,
        trackId: track.trackId,
        clipId: clip.clipId,
      );
      if (!mounted || !identical(session, _activeSession)) return;
      final copied = TimelineClipClipboard.fromClip(
        clip,
        trackKind: track.kind,
        snapshot: snapshot,
      );
      setState(() {
        _clipboardClip = copied;
        _projectNotice = 'Clip copied.';
      });
    } on ProjectGatewayException catch (error) {
      if (mounted) _showUnavailable(projectErrorMessage(error));
    } catch (_) {
      if (mounted) _showUnavailable('The clip could not be copied.');
    }
  }

  /// Paste at the playhead on the track the owner is working on. The content
  /// kinds and source track kind are gated here rather than at the command
  /// path so the refusal names the reason instead of surfacing a raw overlap
  /// or kind error.
  Future<void> _pasteTimelineClip(
    ProjectReadModel expected,
    ProjectTimelineTrack track,
    ProjectRationalTime position,
  ) async {
    final clip = _clipboardClip;
    if (clip == null) return;
    final requiredTrack = switch (clip.contentKind) {
      ProjectTimelineClipContentKind.compound => ProjectTimelineTrackKind.video,
      ProjectTimelineClipContentKind.text => ProjectTimelineTrackKind.text,
      ProjectTimelineClipContentKind.caption =>
        ProjectTimelineTrackKind.caption,
      ProjectTimelineClipContentKind.media => clip.trackKind,
    };
    if (track.kind != requiredTrack) {
      final needed = trackKindLabel(requiredTrack).toLowerCase();
      _showUnavailable(
        'This clip belongs on a $needed track. Select a $needed track to paste it.',
      );
      return;
    }
    final clipId = uuidV4();
    final result = await _runProjectActionAtSnapshot(
      expected,
      (session, current) => widget.projectGateway.insertTimelineClipSnapshot(
        session,
        current,
        trackId: track.trackId,
        clipId: clipId,
        timelineStart: position,
        timelineDuration: clip.duration,
        contentJson: clip.snapshot.contentJson,
        settingsJson: clip.snapshot.settingsJson,
      ),
    );
    if (result != null && mounted) _selectTimelineClipAfterRefresh(clipId);
  }

  /// Selects a freshly pasted clip once the refreshed clip pages reach the
  /// timeline. The rebuild that carries them happens after this action
  /// returns, so the selection is retried on a bounded number of frames.
  void _selectTimelineClipAfterRefresh(String clipId, {int attempt = 0}) {
    WidgetsBinding.instance.addPostFrameCallback((_) {
      if (!mounted) return;
      final editor = _editorKey.currentState;
      if (editor != null && editor.selectClipById(clipId)) return;
      if (attempt < 20) {
        _selectTimelineClipAfterRefresh(clipId, attempt: attempt + 1);
      }
    });
  }

  Future<void> _duplicateTimelineClip(
    ProjectReadModel expected,
    ProjectTimelineTrack track,
    ProjectTimelineClip clip,
  ) async {
    final timelineStart = ProjectRationalTime.tryParse(
      clip.timelineStart.add(clip.timelineDuration).canonical,
    );
    if (timelineStart == null) {
      _showUnavailable('The clip cannot be duplicated at that exact time.');
      return;
    }
    // The kind decides the DOOR. A compound clip is neither media nor text — it names a
    // sequence — and the text door refuses it by name ("Only text and caption content can
    // use the text editor"), so routing it there failed on the button for exactly the kind
    // of clip a sequence holds. The decision lives in `duplicateRouteFor` so a lane can test
    // which door is taken rather than only which branch is written.
    if (duplicateRouteFor(clip.contentKind) == DuplicateRoute.sequence) {
      final sequenceId = clip.sequenceId;
      if (sequenceId == null) {
        _showUnavailable('The sequence clip is missing the sequence it draws.');
        return;
      }
      await _runProjectActionAtSnapshot(
        expected,
        (session, current) => widget.projectGateway.insertTimelineCompoundClip(
          session,
          current,
          trackId: track.trackId,
          sequenceId: sequenceId,
          timelineStart: timelineStart,
          timelineDuration: clip.timelineDuration,
        ),
      );
      return;
    }
    if (duplicateRouteFor(clip.contentKind) == DuplicateRoute.text) {
      await _insertTimelineTextClip(
        expected,
        track,
        timelineStart,
        clip.timelineDuration,
        ProjectTimelineTextContent(
          kind: clip.contentKind,
          text: clip.text ?? '',
          formatting: clip.formatting ?? ProjectTextFormatting.defaults,
        ),
      );
      return;
    }
    final mediaId = clip.mediaId;
    final sourceStart = clip.sourceStart;
    if (mediaId == null || sourceStart == null) {
      _showUnavailable('The media clip is missing its source range.');
      return;
    }
    await _runProjectActionAtSnapshot(
      expected,
      (session, current) => widget.projectGateway.insertTimelineClip(
        session,
        current,
        trackId: track.trackId,
        mediaId: mediaId,
        timelineStart: timelineStart,
        sourceStart: sourceStart,
        duration: clip.timelineDuration,
      ),
    );
  }

  Future<ProjectTimelineSnapResult> _resolveTimelineSnap(
    ProjectReadModel expected,
    ProjectTimelineSnapOperation operation,
    String clipId,
    String? targetTrackId,
    ProjectRationalTime targetTime,
  ) async {
    final session = _activeSession;
    final current = _activeProject;
    if (session == null ||
        current == null ||
        _busy ||
        !_sameProjectIdentity(expected, current) ||
        expected.revision != current.revision) {
      if (session != null && mounted && identical(session, _activeSession)) {
        await _refreshProjectState(session);
      }
      throw ProjectGatewayException(
        'REVISION_CONFLICT',
        'The project changed while the timeline gesture was active.',
      );
    }
    final result = await widget.projectGateway.resolveTimelineSnap(
      session,
      expected,
      operation: operation,
      clipId: clipId,
      targetTrackId: targetTrackId,
      targetTime: targetTime,
    );
    final latest = _activeProject;
    if (!mounted ||
        !identical(session, _activeSession) ||
        latest == null ||
        !_sameProjectIdentity(expected, latest) ||
        expected.revision != latest.revision ||
        result.projectId != expected.projectId ||
        result.projectInstanceId != expected.projectInstanceId ||
        result.projectRevision != expected.revision ||
        result.rawTargetTime.canonical != targetTime.canonical) {
      throw ProjectGatewayException(
        'REVISION_CONFLICT',
        'The timeline snap result is stale.',
      );
    }
    return result;
  }

  Future<void> _deleteTimelineClip(
    ProjectReadModel expected,
    ProjectTimelineClip clip,
  ) async {
    await _runProjectActionAtSnapshot(
      expected,
      (session, current) => widget.projectGateway.deleteTimelineClip(
        session,
        current,
        clip.clipId,
      ),
    );
  }

  Future<void> _resizeTimelineClip(
    ProjectReadModel expected,
    ProjectTimelineClip clip,
    ProjectTimelineTrimEdge edge,
    ProjectRationalTime timelineTime,
  ) async {
    final session = _activeSession;
    final result = await _runProjectActionAtSnapshot(
      expected,
      (session, current) => widget.projectGateway.resizeTimelineClip(
        session,
        current,
        clipId: clip.clipId,
        edge: edge,
        timelineTime: timelineTime,
      ),
    );
    if (result == null &&
        mounted &&
        session != null &&
        identical(session, _activeSession)) {
      await _refreshProjectState(session);
    }
  }

  Future<void> _trimTimelineClip(
    ProjectReadModel expected,
    ProjectTimelineClip clip,
    ProjectTimelineTrimEdge edge,
    ProjectRationalTime timelineTime,
    bool ripple,
  ) async {
    final session = _activeSession;
    final result = await _runProjectActionAtSnapshot(
      expected,
      (session, current) => widget.projectGateway.trimTimelineClip(
        session,
        current,
        clipId: clip.clipId,
        edge: edge,
        timelineTime: timelineTime,
        ripple: ripple,
      ),
    );
    if (result == null &&
        mounted &&
        session != null &&
        identical(session, _activeSession)) {
      await _refreshProjectState(session);
    }
  }

  Future<void> _splitTimelineClip(
    ProjectReadModel expected,
    ProjectTimelineClip clip,
    ProjectRationalTime timelineTime,
  ) async {
    await _runProjectActionAtSnapshot(
      expected,
      (session, current) => widget.projectGateway.splitTimelineClip(
        session,
        current,
        clipId: clip.clipId,
        timelineTime: timelineTime,
      ),
    );
  }

  Future<void> _slipTimelineClip(
    ProjectReadModel expected,
    ProjectTimelineClip clip,
    ProjectRationalTime delta,
  ) async {
    await _runProjectActionAtSnapshot(
      expected,
      (session, current) => widget.projectGateway.slipTimelineClip(
        session,
        current,
        clipId: clip.clipId,
        delta: delta,
      ),
    );
  }

  Future<void> _rollTimelineClip(
    ProjectReadModel expected,
    ProjectTimelineClip clip,
    ProjectRationalTime delta,
  ) async {
    await _runProjectActionAtSnapshot(
      expected,
      (session, current) => widget.projectGateway.rollTimelineClip(
        session,
        current,
        clipId: clip.clipId,
        delta: delta,
      ),
    );
  }

  Future<void> _slideTimelineClip(
    ProjectReadModel expected,
    ProjectTimelineClip clip,
    ProjectRationalTime delta,
  ) async {
    await _runProjectActionAtSnapshot(
      expected,
      (session, current) => widget.projectGateway.slideTimelineClip(
        session,
        current,
        clipId: clip.clipId,
        delta: delta,
      ),
    );
  }

  Future<void> _rippleDeleteTimelineClip(
    ProjectReadModel expected,
    ProjectTimelineClip clip,
  ) async {
    await _runProjectActionAtSnapshot(
      expected,
      (session, current) => widget.projectGateway.rippleDeleteTimelineClip(
        session,
        current,
        clip.clipId,
      ),
    );
  }

  /// Adds a marker to the sequence a drill-in is showing, answering whether it landed.
  ///
  /// The shell owns the PROJECT session, so it runs the verb; the SCREEN owns the open
  /// sequence, so it decides which one. That split is why this takes the id rather than
  /// reading it: the shell has no business knowing what the timeline panel is drawing.
  Future<String?> _addSequenceTimelineMarker(
    String sequenceId,
    ProjectRationalTime timelineTime,
    String label,
  ) async {
    // The same shape as every other scoped edit: read the session and the read model, run the
    // verb, answer whether it landed. It does NOT go through `_runProjectActionAtSnapshot`
    // because that helper refreshes the window's model, and the panel then re-reads the
    // SEQUENCE itself — two reads for one edit, with the second able to disagree with the
    // first.
    final session = _activeSession;
    final current = _activeProject;
    if (session == null || current == null) {
      return 'There is no open project.';
    }
    try {
      final result = await widget.projectGateway.addSequenceMarker(
        session,
        current,
        sequenceId: sequenceId,
        timelineTime: timelineTime,
        label: label,
      );
      return result.succeeded
          ? null
          : projectErrorMessage(
              ProjectGatewayException(result.errorCode, result.message),
            );
    } catch (error) {
      return failureSentence(error);
    }
  }

  Future<void> _addTimelineMarker(
    ProjectReadModel expected,
    ProjectRationalTime timelineTime,
    String label,
  ) async {
    await _runProjectActionAtSnapshot(
      expected,
      (session, current) => widget.projectGateway.addTimelineMarker(
        session,
        current,
        timelineTime: timelineTime,
        label: label,
      ),
    );
  }

  Future<void> _moveTimelineMarker(
    ProjectReadModel expected,
    ProjectTimelineMarker marker,
    ProjectRationalTime timelineTime,
  ) async {
    await _runProjectActionAtSnapshot(
      expected,
      (session, current) => widget.projectGateway.moveTimelineMarker(
        session,
        current,
        markerId: marker.markerId,
        timelineTime: timelineTime,
      ),
    );
  }

  Future<void> _renameTimelineMarker(
    ProjectReadModel expected,
    ProjectTimelineMarker marker,
    String label,
  ) async {
    await _runProjectActionAtSnapshot(
      expected,
      (session, current) => widget.projectGateway.renameTimelineMarker(
        session,
        current,
        markerId: marker.markerId,
        label: label,
      ),
    );
  }

  Future<void> _deleteTimelineMarker(
    ProjectReadModel expected,
    ProjectTimelineMarker marker,
  ) async {
    await _runProjectActionAtSnapshot(
      expected,
      (session, current) => widget.projectGateway.deleteTimelineMarker(
        session,
        current,
        marker.markerId,
      ),
    );
  }

  Future<void> _renameProject() async {
    final current = _activeProject;
    if (current == null) return;
    final name = await _askProjectRename(current.name);
    if (name == null) return;
    await _runProjectAction(
      (session, view) => widget.projectGateway.rename(session, view, name),
    );
    unawaited(_rememberSession());
  }

  /// Writes the cut as OpenTimelineIO — the tape another editor can import.
  ///
  /// The host converts; where the text lands is the surface's question. A window
  /// writes it beside the project, which is where its exports already go, and a
  /// browser downloads it, because a page has no disk to write to. The notice
  /// names what OTIO could not carry: a cut with titles is still worth moving,
  /// and silence about the holes would be the surprise.
  Future<void> _exportOtio() async {
    final session = _activeSession;
    if (session == null) return;
    if (_busy) {
      _refuseWhileRunning();
      return;
    }
    setState(() => _busy = true);
    try {
      final export = await widget.projectGateway.exportOtio(session);
      if (!mounted) return;
      final stem = _suggestedProjectFileName(_activeProject?.name ?? 'timeline')
          .replaceAll(RegExp(r'\.orproj$'), '');
      final fileName = '$stem.otio';
      String? where;
      if (kIsWeb) {
        downloadTextFromBrowser(fileName, export.json);
      } else {
        final projectPath = _activeProjectPath;
        if (projectPath == null || projectPath.isEmpty) {
          _showUnavailable(
            'The project has no file on disk to write the timeline beside.',
          );
          return;
        }
        final directory = File(projectPath).parent;
        final destination =
            '${directory.path}${Platform.pathSeparator}$fileName';
        await File(destination).writeAsString(export.json);
        where = destination;
      }
      if (!mounted) return;
      final holes = export.skipped.isEmpty
          ? ''
          : ' OTIO cannot carry ${export.skipped.length} '
                '${export.skipped.length == 1 ? 'clip' : 'clips'} (titles, captions '
                'and compound clips); the cut keeps their timing as gaps.';
      final landed = where ?? fileName;
      _showUnavailable('Exported $landed$holes');
    } on ProjectGatewayException catch (error) {
      if (mounted) _showProjectError(error);
    } catch (error) {
      if (mounted) _showUnavailable('PROBE-OTIO-FAILED $error');
    } finally {
      if (mounted) setState(() => _busy = false);
    }
  }

  /// Adds the tracks and clips an OpenTimelineIO file names.
  ///
  /// The picker supplies a path on this machine, never a URL: the host resolves
  /// each reference against the library and then the disk before it runs a single
  /// command, so a file it cannot find leaves no half-built timeline behind. The
  /// notice names those references and skips their clips rather than placing them
  /// against a guess.
  Future<void> _importOtio() async {
    final session = _activeSession;
    if (session == null) return;
    if (_busy) {
      _refuseWhileRunning();
      return;
    }
    setState(() => _busy = true);
    try {
      final path = await widget.projectFilePicker.openTimelineFile();
      if (!mounted || path == null) return;
      final imported = await widget.projectGateway.importOtio(session, path);
      if (!mounted) return;
      final shown = imported.unresolved.take(3).join(', ');
      final holes = imported.unresolved.isEmpty
          ? ''
          : ' ${imported.unresolved.length} reference'
                '${imported.unresolved.length == 1 ? ' is' : 's are'} not on this '
                'machine ($shown${imported.unresolved.length > 3 ? '…' : ''}); '
                'those clips were skipped.';
      // A file can exist and still not play where the timeline put it: a sound
      // file on a Video track, or a picture on an Audio one. Naming it is the
      // difference between "the import lost a clip" and "the file disagreed".
      final wrongTrack = imported.mismatched.isEmpty
          ? ''
          : ' ${imported.mismatched.length} '
                '${imported.mismatched.length == 1 ? 'clip names a file that cannot' : 'clips name files that cannot'} '
                'play on the track the timeline gives '
                '${imported.mismatched.length == 1 ? 'it' : 'them'}; '
                'skipped.';
      _showUnavailable(
        'Imported ${imported.tracks} '
        '${imported.tracks == 1 ? 'track' : 'tracks'} and ${imported.clips} '
        '${imported.clips == 1 ? 'clip' : 'clips'}.$holes$wrongTrack',
      );
    } on ProjectGatewayException catch (error) {
      if (mounted) _showProjectError(error);
    } catch (error) {
      if (mounted) _showUnavailable('PROBE-OTIO-IMPORT-FAILED $error');
    } finally {
      if (mounted) setState(() => _busy = false);
    }
  }

  /// Imports a finished companion render and places it on the timeline.
  ///
  /// A 3D or motion render finishes outside the project as a file on the host.
  /// Treating the completion as a path someone must copy between two screens is
  /// the gap that kept the workflow unfinished: the render is imported through
  /// the ordinary probe and `media.add`, then placed at the end of the first
  /// unlocked video track as an ordinary `timeline.insert-clip`. Preview and
  /// export then see a normal clip with no special 3D path.
  Future<Uint8List> _previewScene3d(
    String sceneJson,
    int timeMs,
    int width,
    int height,
  ) async {
    final session = _activeSession;
    if (session == null) {
      throw const ProjectGatewayException(
        'PROJECT_NOT_OPEN',
        'Open a project before previewing a 3D scene.',
      );
    }
    return widget.projectGateway.previewScene3d(
      session,
      sceneJson,
      timeMs: timeMs,
      width: width,
      height: height,
    );
  }

  Future<String?> _addScene3dClip(String sceneJson) async {
    final session = _activeSession;
    if (session == null) return null;
    if (_busy) {
      _refuseWhileRunning();
      return null;
    }
    try {
      final current = await widget.projectGateway.summary(session);
      if (!mounted || !identical(session, _activeSession)) return null;
      setState(() => _activeProject = current);
      final added = await widget.projectGateway.addScene3d(
        session,
        current,
        sceneJson,
      );
      if (!added.result.succeeded) {
        if (mounted) {
          _showProjectError(
            ProjectGatewayException(
              added.result.errorCode,
              added.result.message,
            ),
          );
        }
        return null;
      }
      var model =
          added.result.view ?? await widget.projectGateway.summary(session);
      if (!mounted) return added.mediaId;
      setState(() => _activeProject = model);
      var tracks = await widget.projectGateway.listTimelineTracks(session);
      var track = tracks.items
          .where(
            (candidate) =>
                candidate.kind == ProjectTimelineTrackKind.video &&
                !candidate.state.locked,
          )
          .firstOrNull;
      if (track == null) {
        final withTrack = await widget.projectGateway.addTimelineTrack(
          session,
          model,
          ProjectTimelineTrackKind.video,
        );
        if (!withTrack.succeeded || withTrack.view == null) {
          if (mounted) {
            _showProjectError(
              ProjectGatewayException(withTrack.errorCode, withTrack.message),
            );
          }
          return added.mediaId;
        }
        model = withTrack.view!;
        tracks = await widget.projectGateway.listTimelineTracks(session);
        track = tracks.items
            .where(
              (candidate) =>
                  candidate.kind == ProjectTimelineTrackKind.video &&
                  !candidate.state.locked,
            )
            .firstOrNull;
      }
      if (track == null) return added.mediaId;
      var end = 0.0;
      var offset = 0;
      for (;;) {
        final page = await widget.projectGateway.listTimelineClips(
          session,
          trackId: track.trackId,
          offset: offset,
          limit: 100,
        );
        for (final clip in page.items) {
          final clipEnd =
              clip.timelineStart.secondsForDisplay +
              clip.timelineDuration.secondsForDisplay;
          if (clipEnd > end) end = clipEnd;
        }
        final next = page.nextOffset;
        if (next == null || page.items.isEmpty) break;
        offset = next;
      }
      var duration = ProjectRationalTime(BigInt.from(8), 1);
      try {
        final decoded = jsonDecode(sceneJson);
        if (decoded is Map<String, dynamic>) {
          final ms = decoded['duration_ms'];
          if (ms is num && ms > 0) {
            duration = ProjectRationalTime(BigInt.from(ms.round()), 1000);
          }
        }
      } catch (_) {}
      final inserted = await widget.projectGateway.insertTimelineClip(
        session,
        model,
        trackId: track.trackId,
        mediaId: added.mediaId,
        timelineStart: ProjectRationalTime(
          BigInt.from((end * 24000).round()),
          24000,
        ),
        sourceStart: ProjectRationalTime(BigInt.zero, 1),
        duration: duration,
      );
      if (!mounted) return added.mediaId;
      if (inserted.succeeded) {
        final view =
            inserted.view ?? await widget.projectGateway.summary(session);
        setState(() => _activeProject = view);
        unawaited(_refreshTimeline(session, project: view));
        _showUnavailable('Added the native 3D scene to the timeline.');
      } else {
        _showProjectError(
          ProjectGatewayException(inserted.errorCode, inserted.message),
        );
      }
      return added.mediaId;
    } catch (error) {
      if (mounted) _showUnavailable('$error');
      return null;
    }
  }

  Future<bool> _updateScene3dMedia(String mediaId, String sceneJson) async {
    final session = _activeSession;
    if (session == null) return false;
    try {
      final current = await widget.projectGateway.summary(session);
      final result = await widget.projectGateway.updateScene3d(
        session,
        current,
        mediaId,
        sceneJson,
      );
      if (!mounted) return result.succeeded;
      if (!result.succeeded) {
        _showProjectError(
          ProjectGatewayException(result.errorCode, result.message),
        );
        return false;
      }
      final view = result.view ?? await widget.projectGateway.summary(session);
      setState(() => _activeProject = view);
      unawaited(_refreshTimeline(session, project: view));
      _showUnavailable('Updated the 3D scene; linked clips will re-render it.');
      return true;
    } catch (error) {
      if (mounted) _showUnavailable('$error');
      return false;
    }
  }

  Future<void> _importCompanionOutput(String path) async {
    final session = _activeSession;
    if (session == null) return;
    if (_busy) {
      _refuseWhileRunning();
      return;
    }
    final gateway = widget.projectGateway;
    final imported = await _runProjectAction((session, _) async {
      final current = await gateway.summary(session);
      if (!mounted || !identical(session, _activeSession)) {
        return const ProjectActionResult(
          succeeded: false,
          errorCode: 'PROJECT_CLOSING',
          message: 'The project is closing.',
        );
      }
      setState(() => _activeProject = current);
      return gateway.importMedia(session, current, path);
    }, onFailure: _showUnavailable);
    if (imported == null || !mounted || !identical(session, _activeSession)) {
      return;
    }
    // Find the media row the import just created so the clip can name it.
    ProjectReadModel model = imported;
    ProjectMediaItem? media;
    var offset = 0;
    for (;;) {
      final page = await gateway.listMediaPage(
        session,
        offset: offset,
        limit: 100,
      );
      for (final item in page.items) {
        if (_sameMediaPath(item.sourceUri, path)) {
          media = item;
          break;
        }
      }
      final next = page.nextOffset;
      if (media != null || next == null || page.items.isEmpty) break;
      offset = next;
    }
    if (media == null) {
      _showUnavailable(
        'Rendered ${fileNameOf(path)}, but the imported media row could not be found.',
      );
      return;
    }
    var tracks = await gateway.listTimelineTracks(session);
    var track = tracks.items
        .where(
          (candidate) =>
              candidate.kind == ProjectTimelineTrackKind.video &&
              !candidate.state.locked,
        )
        .firstOrNull;
    if (track == null) {
      final added = await _runProjectAction(
        (session, current) => gateway.addTimelineTrack(
          session,
          current,
          ProjectTimelineTrackKind.video,
        ),
      );
      if (added == null || !mounted) return;
      model = added;
      tracks = await gateway.listTimelineTracks(session);
      track = tracks.items
          .where(
            (candidate) =>
                candidate.kind == ProjectTimelineTrackKind.video &&
                !candidate.state.locked,
          )
          .firstOrNull;
    }
    if (track == null) {
      _showUnavailable(
        'Rendered ${fileNameOf(path)} and imported it, but there is no unlocked video track to place it on.',
      );
      return;
    }
    var end = 0.0;
    var clipOffset = 0;
    for (;;) {
      final page = await gateway.listTimelineClips(
        session,
        trackId: track.trackId,
        offset: clipOffset,
        limit: 100,
      );
      for (final clip in page.items) {
        final clipEnd =
            clip.timelineStart.secondsForDisplay +
            clip.timelineDuration.secondsForDisplay;
        if (clipEnd > end) end = clipEnd;
      }
      final next = page.nextOffset;
      if (next == null || page.items.isEmpty) break;
      clipOffset = next;
    }
    final duration = media.containerDuration ?? media.firstVideoDuration;
    if (duration == null || !duration.isPositive) {
      _showUnavailable(
        'Rendered ${fileNameOf(path)} and imported it, but the file reported no playable duration.',
      );
      return;
    }
    final result = await gateway.insertTimelineClip(
      session,
      model,
      trackId: track.trackId,
      mediaId: media.mediaId,
      timelineStart: ProjectRationalTime(
        BigInt.from((end * 24000).round()),
        24000,
      ),
      sourceStart: ProjectRationalTime(BigInt.zero, 1),
      duration: duration,
    );
    if (!mounted) return;
    if (!result.succeeded) {
      _showProjectError(
        ProjectGatewayException(result.errorCode, result.message),
      );
      return;
    }
    final view = result.view ?? await gateway.summary(session);
    if (!mounted) return;
    setState(() => _activeProject = view);
    _showUnavailable(
      'Rendered ${fileNameOf(path)} and added it to the timeline.',
    );
  }

  bool _sameMediaPath(String uri, String path) {
    var text = uri;
    if (text.startsWith('file://')) {
      try {
        text = Uri.parse(text).toFilePath();
      } catch (_) {
        text = text.substring('file://'.length);
      }
    }
    try {
      text = Uri.decodeFull(text);
    } catch (_) {
      // Leave the raw text when it is not valid percent-encoding.
    }
    final left = text.replaceAll('\\', '/');
    final right = path.replaceAll('\\', '/');
    return left == right ||
        left.endsWith('/$right') ||
        right.endsWith('/$left');
  }

  /// Converts a selected GIF into an ordinary project-owned video before the
  /// normal import runs, asking for resolution, FPS, loop and transparency
  /// handling. Returns the converted path, or null when cancelled/failed.
  Future<String?> _convertGifForImport(
    ProjectSessionHandle session,
    String source,
  ) async {
    final gateway = widget.projectGateway;
    if (gateway is! GifConversionGateway) {
      _showUnavailable('This surface cannot convert GIF files.');
      return null;
    }
    final gifGateway = gateway as GifConversionGateway;
    final GifInfo info;
    try {
      info = await gifGateway.inspectGif(session, source);
    } on ProjectGatewayException catch (error) {
      _showUnavailable(projectErrorMessage(error));
      return null;
    } catch (_) {
      _showUnavailable('The GIF could not be read.');
      return null;
    }
    if (!mounted || !identical(session, _activeSession)) return null;
    final options = await showGifConvertDialog(
      context,
      name: fileNameOf(source),
      info: info,
    );
    if (options == null || !mounted || !identical(session, _activeSession)) {
      return null;
    }
    _setImportStatus('Converting ${fileNameOf(source)}…');
    try {
      final outcome = await gifGateway.convertGif(session, source, options);
      if (!outcome.succeeded) {
        _showUnavailable(
          outcome.message.isEmpty
              ? 'The GIF could not be converted.'
              : outcome.message,
        );
        return null;
      }
      if (!outcome.transparencyPreserved && info.hasTransparency) {
        _showUnavailable(
          'Converted ${fileNameOf(source)} to ${outcome.format.toUpperCase()} '
          'without transparency (the selected format cannot store alpha).',
        );
      }
      return outcome.destination;
    } on ProjectGatewayException catch (error) {
      _showUnavailable(projectErrorMessage(error));
      return null;
    } catch (_) {
      _showUnavailable('The GIF could not be converted.');
      return null;
    } finally {
      _setImportStatus(null);
    }
  }

  bool _isGifName(String source) => source.toLowerCase().endsWith('.gif');

  /// Shows the live queue while browser files upload to the host, with cancel
  /// and retry. Returns when every job is finished or the person closes it.
  Future<void> _showBrowserUploadProgress(List<String> jobIds) async {
    final controller = _webUploads;
    if (controller == null || jobIds.isEmpty || !mounted) return;
    await showDialog<void>(
      context: context,
      barrierDismissible: false,
      builder: (dialogContext) =>
          _BrowserUploadProgressDialog(controller: controller, jobIds: jobIds),
    );
  }

  Future<void> _importMedia() => _importMediaSources(folder: false);

  Future<void> _importMediaFolder() => _importMediaSources(folder: true);

  Future<void> _importMediaSources({required bool folder}) async {
    final session = _activeSession;
    if (session == null) return;
    if (_busy) {
      _refuseWhileRunning();
      return;
    }
    if (kIsWeb) {
      await _importMediaFromBrowser(session, folder: folder);
      return;
    }
    List<String> sources;
    try {
      sources = folder
          ? await widget.projectFilePicker.openMediaFolderSources()
          : await widget.projectFilePicker.openMediaSources();
    } on ProjectSafStorageException catch (error) {
      _showUnavailable(error.message);
      return;
    } catch (_) {
      _showUnavailable(
        folder
            ? 'A media folder could not be selected.'
            : 'A media file could not be selected.',
      );
      return;
    }
    _importCancelled = false;
    sources = sources.toSet().toList(growable: false);
    if (sources.isEmpty || !mounted || !identical(session, _activeSession)) {
      return;
    }

    if (folder && Platform.isAndroid) {
      try {
        // Preview and import share Android's 64-source descriptor registry.
        await OrViewerTexture.clearMediaSources();
      } on PlatformException catch (error) {
        _showUnavailable(
          error.message ?? 'Android media access could not be prepared.',
        );
        return;
      }
    }

    final outcome = await MediaImportFlow(
      onStatus: _setImportStatus,
      cancelled: () => _importCancelled,
      importOne: (source) async {
        if (!mounted || !identical(session, _activeSession)) {
          return (imported: false, failure: null, aborted: true);
        }
        var importSource = source;
        if (_isGifName(source)) {
          final converted = await _convertGifForImport(session, source);
          if (converted == null) {
            return (
              imported: false,
              failure: 'GIF conversion was cancelled or failed.',
              aborted: false,
            );
          }
          importSource = converted;
        }
        if (!kIsWeb && Platform.isAndroid) {
          final failure = await registerAndroidMediaSource(
            importSource,
            register: OrViewerTexture.registerMediaSourceForImport,
          );
          if (failure != null) {
            return (imported: false, failure: failure, aborted: false);
          }
          if (!mounted || !identical(session, _activeSession)) {
            return (imported: false, failure: null, aborted: true);
          }
        }
        String? failure;
        final updated = await _runProjectAction((session, _) async {
          // Capture identity and revision immediately before Rust probes each
          // file.
          final current = await widget.projectGateway.summary(session);
          if (!mounted || !identical(session, _activeSession)) {
            return const ProjectActionResult(
              succeeded: false,
              errorCode: 'PROJECT_CLOSING',
              message: 'The project is closing.',
            );
          }
          setState(() => _activeProject = current);
          return widget.projectGateway.importMedia(
            session,
            current,
            importSource,
          );
        }, onFailure: (message) => failure = message);
        if (updated == null) {
          return (
            imported: false,
            failure: failure,
            aborted: !mounted || !identical(session, _activeSession),
          );
        }
        return (imported: true, failure: null, aborted: false);
      },
    ).run(sources, folder: folder);
    if (outcome.aborted || !mounted) return;
    final message = outcome.summary;
    if (message == null) return;
    // An import's closing statement is about the editor, and the editor already
    // has a row for a statement about itself: `_ProjectNotice`, which sits INSIDE
    // the layout, above the panes. The bottom band sits ON the timeline, and at a
    // large text setting it covered the empty timeline's only import button for
    // its whole display time -- measured 2026-12-08 at `text_scale: 3.0` in
    // `scripts/ui_scenarios/editor-journey.json`: the band was `0,635 1280x165`
    // and the button `455,700 368x49`, i.e. under the band's first line, so step
    // 16 answered `not_hittable: {'key': 'timeline-empty-import-media'} covered by
    // RenderPointerListener -> …`. On the Projects screen there is no editor row,
    // so the band is still what a person sees there.
    _showUnavailable(message);
  }

  /// Imports what the page's own file dialog returned.
  ///
  /// The window's import is a path plus a probe; a page has neither, so the bytes
  /// cross to the host and the host writes them beside the project before running
  /// its ordinary import. Everything after that — the notice, the media library
  /// refresh, the revision — is the same flow a desktop import takes.
  Future<void> _importMediaFromBrowser(
    ProjectSessionHandle session, {
    required bool folder,
  }) async {
    final gateway = widget.projectGateway;
    if (folder) {
      List<String> sources;
      try {
        sources = await widget.projectFilePicker.openMediaFolderSources();
      } catch (_) {
        _showUnavailable('A media folder could not be selected.');
        return;
      }
      if (sources.isEmpty || !mounted || !identical(session, _activeSession)) {
        return;
      }
      _importCancelled = false;
      var imported = 0;
      String? failure;
      for (final source in sources) {
        if (!mounted || !identical(session, _activeSession)) break;
        _setImportStatus('Importing $source…');
        final updated = await _runProjectAction(
          (session, current) => gateway.importMedia(session, current, source),
          onFailure: (message) => failure = message,
        );
        if (updated == null) break;
        imported += 1;
      }
      _setImportStatus(null);
      if (!mounted) return;
      if (imported > 0) {
        _showUnavailable(
          imported == 1 ? 'Imported 1 file.' : 'Imported $imported files.',
        );
      } else if (failure != null) {
        _showUnavailable(failure!);
      }
      return;
    }
    if (gateway is! WebMediaImportGateway) {
      _showUnavailable('This surface cannot import media.');
      return;
    }
    List<BrowserUploadFile> picked;
    try {
      picked = await pickBrowserUploadFiles(
        accept: 'video/*,audio/*,image/*,.gif',
      );
    } catch (_) {
      _showUnavailable('A media file could not be selected.');
      return;
    }
    if (picked.isEmpty || !mounted || !identical(session, _activeSession)) {
      return;
    }
    final uploader = gateway as WebMediaImportGateway;
    final conversion = gateway is GifConversionGateway
        ? gateway as GifConversionGateway
        : null;
    var imported = 0;
    String? failure;
    final uploadJobs = <WebUploadFile>[];
    for (final file in picked) {
      if (!mounted || !identical(session, _activeSession)) break;
      if (_isGifName(file.name)) {
        if (conversion == null) {
          failure = 'This surface cannot convert GIF files.';
          continue;
        }
        _setImportStatus('Uploading ${file.name}…');
        final bytes = file.size > 0
            ? await file.readRange(0, file.size)
            : Uint8List(0);
        if (!mounted || !identical(session, _activeSession)) break;
        WebStagedUpload? staged;
        try {
          final current = await widget.projectGateway.summary(session);
          staged = await uploader.stageUploadedMedia(
            session,
            current,
            file.name,
            bytes,
          );
        } catch (error) {
          failure = error is ProjectGatewayException
              ? projectErrorMessage(error)
              : '$error';
          continue;
        }
        if (!staged.result.succeeded || staged.source.isEmpty) {
          failure = staged.result.message.isEmpty
              ? 'The GIF upload was refused.'
              : staged.result.message;
          continue;
        }
        final converted = await _convertGifForImport(session, staged.source);
        if (converted == null) continue;
        _setImportStatus('Importing ${file.name}…');
        final updated = await _runProjectAction(
          (session, current) =>
              widget.projectGateway.importMedia(session, current, converted),
          onFailure: (message) => failure = message,
        );
        if (updated != null) imported += 1;
        continue;
      }
      uploadJobs.add(
        WebUploadFile(
          name: file.name,
          size: file.size,
          readRange: file.readRange,
        ),
      );
    }
    _setImportStatus(null);
    if (uploadJobs.isNotEmpty && _webUploads != null) {
      final controller = _webUploads!;
      final ids = controller.enqueue(uploadJobs);
      await _showBrowserUploadProgress(ids);
      for (final id in ids) {
        final job = controller.jobById(id);
        if (job == null) continue;
        if (job.status == WebUploadStatus.done) {
          imported += 1;
        } else if (job.status == WebUploadStatus.error) {
          failure = job.error.isEmpty ? 'A media upload failed.' : job.error;
        } else if (job.status == WebUploadStatus.cancelled) {
          failure ??= 'A media upload was cancelled.';
        }
      }
    }
    if (!mounted) return;
    if (imported > 0) {
      _showUnavailable(
        imported == 1 ? 'Imported 1 file.' : 'Imported $imported files.',
      );
    } else if (failure != null) {
      _showUnavailable(failure!);
    }
  }

  void _setImportStatus(String? value) {
    if (!mounted || _importStatus == value) return;
    setState(() => _importStatus = value);
  }

  /// Reduces noise in one media item's audio and imports the result as a new item.
  ///
  /// The clean-up itself is a file operation: nothing in the project changes until
  /// the import below, which is an ordinary revision-checked `media.add`. Leaving the
  /// original untouched is the point — the two sit side by side and the user compares
  /// them, or removes one.
  Future<void> _cleanUpMediaAudio(ProjectMediaItem item) async {
    final session = _activeSession;
    if (session == null) return;
    if (_busy) {
      _refuseWhileRunning();
      return;
    }
    final sourcePath = _mediaSourcePath(item);
    if (sourcePath == null) {
      _showUnavailable('This item has no readable source path to clean up.');
      return;
    }
    var destination = '';
    if (!kIsWeb) {
      Directory directory;
      try {
        final resolved =
            await (widget.audioCleanupDirectory ??
                getApplicationSupportDirectory)();
        directory = Directory(
          '${resolved.path}${Platform.pathSeparator}audio-cleanup',
        );
        // Synchronous on purpose: this is one mkdir, and awaiting real filesystem
        // I/O here leaves the continuation parked in a widget test's fake async zone.
        directory.createSync(recursive: true);
      } catch (_) {
        _showUnavailable('A folder for the cleaned audio is unavailable.');
        return;
      }
      if (!mounted || !identical(session, _activeSession)) return;
      final name = fileNameOf(sourcePath);
      destination =
          '${directory.path}${Platform.pathSeparator}'
          '${DateTime.now().millisecondsSinceEpoch}-$name.cleaned.wav';
    }

    AudioCleanupOutcome outcome;
    try {
      outcome = await widget.projectGateway.cleanUpAudio(
        session,
        sourcePath: sourcePath,
        destinationPath: destination,
        reductionDb: 12,
      );
    } on ProjectGatewayException catch (error) {
      // The sentence already says what happened; the "Audio cleanup failed:"
      // prefix in front of it read as a second report of the same thing.
      _showUnavailable(projectErrorMessage(error));
      return;
    }
    if (!mounted || !identical(session, _activeSession)) return;
    if (!outcome.succeeded) {
      // The bridge wrote its own line for every cleanup refusal —
      // `noise reduction failed: CLEANUP_SILENT_SOURCE` — which names neither what
      // happened nor what to do. Ask the window's table, whose fallback IS the
      // engine's message, so a code it does not know still reaches the person.
      _showUnavailable(
        projectErrorMessage(
          ProjectGatewayException(outcome.errorCode, outcome.message),
        ),
      );
      return;
    }

    final imported = await _runProjectAction((session, current) {
      return widget.projectGateway.importMedia(
        session,
        current,
        outcome.destination,
      );
    });
    if (!mounted || !identical(session, _activeSession)) return;
    if (imported == null) return;
    _showUnavailable(
      'Cleaned audio added to the project '
      '(noise floor ${outcome.noiseFloorDb} dBFS, ${outcome.reductionDb} dB reduction).',
    );
  }

  /// The filesystem path behind a media item, when the platform exposed one.
  String? _mediaSourcePath(ProjectMediaItem item) {
    final uri = Uri.tryParse(item.sourceUri);
    if (uri == null) return null;
    if (uri.scheme == 'file') return uri.toFilePath();
    if (uri.scheme.isEmpty) return item.sourceUri;
    return null;
  }

  Future<void> _removeMedia(ProjectMediaItem item) async {
    final session = _activeSession;
    if (session == null || _activeProject == null) return;
    if (_busy) {
      _refuseWhileRunning();
      return;
    }
    final confirmed = await showDialog<bool>(
      context: context,
      builder: (context) => AlertDialog(
        title: const Text('Remove media from project?'),
        content: const Text(
          'This removes the item from the project library. The source file will not be deleted.',
        ),
        actions: [
          TextButton(
            onPressed: () => Navigator.pop(context, false),
            child: const Text('Cancel'),
          ),
          FilledButton(
            key: const ValueKey('confirm-remove-media'),
            onPressed: () => Navigator.pop(context, true),
            child: const Text('Remove from Project'),
          ),
        ],
      ),
    );
    if (confirmed != true || !mounted || !identical(session, _activeSession)) {
      return;
    }
    await _runProjectAction(
      (session, current) =>
          widget.projectGateway.removeMedia(session, current, item.mediaId),
    );
  }

  /// Relinks every missing source to a file in a folder the person picks.
  ///
  /// The per-row menu fixes one file; this is the same batch the CLI answers with
  /// one command, for the folder that moved and broke every file in it. It sends
  /// the files the folder holds and lets the engine decide which source each one
  /// belongs to — `or_core::match_missing_source`, the same function the CLI uses,
  /// so the two surfaces cannot relink different files from the same candidates.
  Future<void> _relinkMissingMedia() async {
    final session = _activeSession;
    if (session == null || _activeProject == null) return;
    if (_busy) {
      _refuseWhileRunning();
      return;
    }
    List<String> candidates;
    try {
      candidates = await widget.projectFilePicker.openMediaFolderPaths();
    } catch (_) {
      _showUnavailable('A folder could not be selected.');
      return;
    }
    if (candidates.isEmpty || !mounted || !identical(session, _activeSession)) {
      return;
    }
    await _runProjectAction((session, current) async {
      final result = await widget.projectGateway.relinkMissingMedia(
        session,
        current,
        candidates,
      );
      if (!result.succeeded) {
        return ProjectActionResult(
          succeeded: false,
          errorCode: result.errorCode,
          message: result.errorMessage,
        );
      }
      // Said out loud even when everything matched, because a batch that silently
      // fixes four rows leaves a person checking each one to find out.
      final relinked = result.relinked.length;
      final skipped = result.skipped.length;
      // The same surface the importer uses for its own summary: a batch that fixed
      // four rows and said nothing leaves a person checking each one.
      if (skipped == 0) {
        _showUnavailable(
          relinked == 1 ? 'Relinked 1 source.' : 'Relinked $relinked sources.',
        );
      } else {
        _showUnavailable(
          'Relinked $relinked source${relinked == 1 ? '' : 's'}; '
          'left $skipped alone because the folder did not determine '
          '${skipped == 1 ? 'it' : 'them'}.',
        );
      }
      return const ProjectActionResult(succeeded: true);
    });
  }

  Future<void> _relinkMedia(ProjectMediaItem item) async {
    final session = _activeSession;
    if (session == null || _activeProject == null) return;
    if (_busy) {
      _refuseWhileRunning();
      return;
    }
    List<String> sources;
    try {
      sources = await widget.projectFilePicker.openMediaSources();
    } catch (_) {
      _showUnavailable('A replacement media file could not be selected.');
      return;
    }
    _importCancelled = false;
    sources = sources.toSet().toList(growable: false);
    if (sources.isEmpty || !mounted || !identical(session, _activeSession)) {
      return;
    }
    if (sources.length != 1) {
      _showUnavailable('Select exactly one replacement media file.');
      return;
    }
    if (!kIsWeb && Platform.isAndroid) {
      try {
        if (!await OrViewerTexture.setMediaSources(sources)) {
          _showUnavailable('Android media access could not be opened.');
          return;
        }
      } on PlatformException catch (error) {
        _showUnavailable(
          error.message ?? 'Android media access is unavailable.',
        );
        return;
      } on MissingPluginException {
        _showUnavailable('Android media access is unavailable.');
        return;
      }
    }
    // Which catalogue entry the replacement bytes are is a question only the
    // catalogue can answer: a relink states a PATH, so an item that recorded
    // `or-sfx-tick` and is pointed at `or-sfx-click` keeps crediting the tick. The
    // credit a licence owes is then wrong, and no surface could correct it while
    // the app only called the relink that says nothing.
    final replacement = sources.single;
    final recorded = item.assetId;
    // On the Web the gateway is the host's client: ask the host, which owns the
    // filesystem and the catalogue, rather than a browser File that dart:io
    // cannot open. Desktop and test surfaces keep their injected lookup.
    final lookup = widget.projectGateway is RemoteProjectGateway
        ? (widget.projectGateway as RemoteProjectGateway).catalogueLookup
        : widget.catalogueLookup;
    final match = await lookup(replacement);
    if (!mounted || !identical(session, _activeSession)) return;
    final restated = match != null && match.id != recorded;
    final settled = await _runProjectAction((session, current) {
      if (!identical(session, _activeSession)) {
        return Future.value(
          const ProjectActionResult(
            succeeded: false,
            errorCode: 'PROJECT_CLOSING',
            message: 'The project is closing.',
          ),
        );
      }
      if (restated) {
        return widget.projectGateway.relinkCatalogueAsset(
          session,
          current,
          item.mediaId,
          replacement,
          assetId: match.id,
        );
      }
      return widget.projectGateway.relinkMedia(
        session,
        current,
        item.mediaId,
        replacement,
      );
    });
    if (settled == null || !mounted || !identical(session, _activeSession)) {
      return;
    }
    if (restated) {
      _showNotice(
        recorded == null
            ? 'Relinked to ${match.label}, so the credit its licence asks for is '
                  'now recorded.'
            : 'Relinked to ${match.label}, so its credit replaced the one this '
                  'file recorded.',
      );
    } else if (match == null && recorded != null) {
      // The engine keeps the recorded credit when a relink says nothing, and this
      // replacement's bytes are no catalogue entry — so the credit is now a claim
      // about a file that is not that asset. Saying which one is still recorded is
      // the honest answer; the command has no way to be told to forget it.
      _showNotice(
        'Relinked. The new file is not the bundled asset this item recorded, so '
        'the credit it owes has not changed.',
      );
    }
  }

  Future<void> _loadMoreMedia() async {
    final session = _activeSession;
    final project = _activeProject;
    final page = _mediaPage;
    final offset = page?.nextOffset;
    final refreshGeneration = _mediaRefreshGeneration;
    if (session == null || project == null || page == null || offset == null) {
      return;
    }
    if (_mediaLoading || _mediaLoadingMore) return;
    // The page's `nextOffset` is an offset into the MATCHES, so the request that
    // fetches it has to carry the same filter: asking for the next page of the
    // library instead appended rows the search had excluded and lost the ones it
    // had matched, leaving a list that was neither.
    final query = _mediaSearchQuery;
    setState(() => _mediaLoadingMore = true);
    try {
      final next = await widget.projectGateway.listMediaPage(
        session,
        offset: offset,
        limit: _mediaPageSize,
        query: query,
      );
      if (!mounted ||
          !identical(session, _activeSession) ||
          refreshGeneration != _mediaRefreshGeneration) {
        return;
      }
      if (!_matchesProject(next, project)) {
        await _refreshProjectState(session);
        return;
      }
      final items = List<ProjectMediaItem>.unmodifiable([
        ...page.items,
        ...next.items,
      ]);
      setState(() {
        _mediaPage = ProjectMediaPage(
          projectId: page.projectId,
          projectInstanceId: page.projectInstanceId,
          projectRevision: page.projectRevision,
          items: items,
          totalCount: next.totalCount,
          offset: 0,
          limit: page.limit,
          nextOffset: next.nextOffset,
        );
        _mediaLoadError = null;
      });
      // `_queueMediaPreviews` treats its list as the complete loaded set and
      // drops previews outside it, so pass the accumulated page rather than only
      // the newly fetched items; otherwise loading page two discards every
      // preview already generated for page one.
      _queueMediaPreviews(session, items);
    } on ProjectGatewayException catch (error) {
      if (mounted && identical(session, _activeSession)) {
        setState(() => _mediaLoadError = projectErrorMessage(error));
      }
    } catch (_) {
      if (mounted && identical(session, _activeSession)) {
        setState(() => _mediaLoadError = 'The media library could not load.');
      }
    } finally {
      if (mounted && identical(session, _activeSession)) {
        setState(() => _mediaLoadingMore = false);
      }
    }
  }

  /// Asks the engine to search the WHOLE library, once the typing stops.
  ///
  /// The panel keeps filtering the rows it has so the list narrows as a person types,
  /// but that filter cannot say whether anything else matches: it never sees the
  /// pages it did not load. This asks the only surface that can, and the page that
  /// comes back carries a `totalCount` that is a count of MATCHES.
  ///
  /// The search is per LIBRARY, not per page, so one request per keystroke is one
  /// walk of the whole library per keystroke — measured at 0.94 ms over twenty
  /// thousand items and 4.4 ms over a hundred thousand, on this host, before the
  /// request has crossed IPC at all. A person typing "holiday" describes one word,
  /// not seven searches, so a quiet interval decides when the word is finished.
  ///
  /// A later answer never overtakes an earlier one: `_mediaRefreshGeneration` is the
  /// same guard a refresh uses, so a slow answer to "hol" cannot replace the page for
  /// "holiday" even if the timer somehow ran twice.
  /// The last filter the engine was asked for, as the engine was given it.
  ///
  /// The shell does not own the search field — the editor screen does — so this is
  /// the one fact it needs to keep: what the loaded page was cut from. A page's
  /// `nextOffset` counts MATCHES, so "load more" that asked without this was
  /// fetching a page of the whole library instead.
  String? _mediaSearchQuery;

  void _searchMedia(String query) {
    _mediaSearchQuery = query.trim().isEmpty ? null : query.trim();
    _mediaSearchDebounce?.cancel();
    _mediaSearchDebounce = Timer(_mediaSearchDelay, () {
      unawaited(_searchMediaNow(query));
    });
  }

  Future<void> _searchMediaNow(String query) async {
    final session = _activeSession;
    final project = _activeProject;
    if (session == null || project == null) return;
    final generation = ++_mediaRefreshGeneration;
    try {
      final page = await widget.projectGateway.listMediaPage(
        session,
        offset: 0,
        limit: _mediaPageSize,
        query: query.trim().isEmpty ? null : query.trim(),
      );
      if (!mounted ||
          !identical(session, _activeSession) ||
          generation != _mediaRefreshGeneration) {
        return;
      }
      setState(() {
        _mediaPage = page;
        _mediaLoadError = null;
      });
      _queueMediaPreviews(session, page.items);
    } on ProjectGatewayException catch (error) {
      if (!mounted ||
          !identical(session, _activeSession) ||
          generation != _mediaRefreshGeneration) {
        return;
      }
      setState(() => _mediaLoadError = projectErrorMessage(error));
    }
  }

  Future<void> _refreshMediaLibrary() async {
    final session = _activeSession;
    if (session != null) await _refreshProjectState(session);
  }

  Future<void> _refreshTimelineFromUi() async {
    final session = _activeSession;
    final project = _activeProject;
    if (session != null && project != null) {
      await _refreshTimeline(session, project: project);
    }
  }

  Future<void> _refreshTimeline(
    ProjectSessionHandle session, {
    required ProjectReadModel project,
  }) async {
    if (!mounted || !identical(session, _activeSession)) return;
    final generation = ++_timelineRefreshGeneration;
    final mediaGeneration = _mediaRefreshGeneration;
    var current = project;
    setState(() {
      // Keep the previous tracks and clips visible while the new revision
      // loads; the success branch replaces them in one frame. Nulling them
      // here was the visible part of "every edit looks like a project reopen".
      _timelineLoadingMoreTracks.clear();
      _timelineLoadingMoreMarkers = false;
      // A retry after a failed load has no visible progress otherwise: the
      // error stays on screen and the button stays tappable while the refresh
      // runs.
      if (_timelineTracks == null || _timelineLoadError != null) {
        _timelineLoading = true;
      }
      _timelineLoadError = null;
    });

    for (var attempt = 0; attempt < 2; attempt++) {
      var inconsistent = false;
      try {
        final tracks = await widget.projectGateway.listTimelineTracks(session);
        if (!_timelineRequestIsCurrent(session, generation)) return;
        if (!_matchesTimelineProject(tracks, current)) {
          inconsistent = true;
        } else {
          // Every track page and the marker page are independent reads; issuing
          // them serially made an eight-track refresh ten round trips (tracks,
          // eight clip pages, markers) before any retry path.
          final clipFuture = Future.wait<ProjectTimelineClipPage>([
            for (final track in tracks.items)
              track.clipCount == 0
                  ? Future.value(
                      ProjectTimelineClipPage(
                        projectId: tracks.projectId,
                        projectInstanceId: tracks.projectInstanceId,
                        projectRevision: tracks.projectRevision,
                        trackId: track.trackId,
                        items: const [],
                        totalCount: 0,
                        offset: 0,
                        limit: _timelineClipPageSize,
                        nextOffset: null,
                      ),
                    )
                  : widget.projectGateway.listTimelineClips(
                      session,
                      trackId: track.trackId,
                      offset: 0,
                      limit: _timelineClipPageSize,
                    ),
          ]);
          final combined = await Future.wait<Object>([
            clipFuture,
            widget.projectGateway.listTimelineMarkers(
              session,
              offset: 0,
              limit: _timelineMarkerPageSize,
            ),
          ]);
          if (!_timelineRequestIsCurrent(session, generation)) return;
          final clipPages = combined[0] as List<ProjectTimelineClipPage>;
          final markers = combined[1] as ProjectTimelineMarkerPage;
          final pages = <String, ProjectTimelineClipPage>{};
          for (var index = 0; index < tracks.items.length; index++) {
            final track = tracks.items[index];
            final page = clipPages[index];
            if (!_matchesTimelineClipPage(
              page,
              current,
              trackId: track.trackId,
              offset: 0,
              clipCount: track.clipCount,
            )) {
              inconsistent = true;
              break;
            }
            pages[track.trackId] = page;
          }
          if (!inconsistent &&
              !_matchesTimelineMarkerPage(markers, current, offset: 0)) {
            inconsistent = true;
          }

          if (!inconsistent) {
            setState(() {
              _activeProject = current;
              _timelineTracks = tracks;
              _timelineClipPages
                ..clear()
                ..addAll(pages);
              _timelineMarkerPage = markers;
              _timelineLoading = false;
              _timelineLoadError = null;
            });
            if (current.revision != project.revision) {
              await _refreshMediaPage(
                session,
                project: current,
                refreshGeneration: mediaGeneration,
              );
            }
            return;
          }
        }
      } on ProjectGatewayException catch (error) {
        if (_timelineRequestIsCurrent(session, generation)) {
          setState(() {
            _timelineLoading = false;
            _timelineLoadError = projectErrorMessage(error);
          });
        }
        return;
      } catch (_) {
        if (_timelineRequestIsCurrent(session, generation)) {
          setState(() {
            _timelineLoading = false;
            _timelineLoadError = 'The timeline could not load.';
          });
        }
        return;
      }

      if (!inconsistent) return;
      if (attempt == 1) break;
      try {
        current = await widget.projectGateway.summary(session);
      } on Object {
        if (_timelineRequestIsCurrent(session, generation)) {
          setState(() {
            _timelineLoading = false;
            _timelineLoadError = 'The project summary could not be refreshed.';
          });
        }
        return;
      }
      if (!_timelineRequestIsCurrent(session, generation)) return;
      setState(() => _activeProject = current);
    }

    if (!_timelineRequestIsCurrent(session, generation)) return;
    // A newer refresh owns the timeline now. Dropping the tracks or showing an
    // error here would flash an empty timeline and fight the newer result.
    if (current.revision != project.revision) {
      await _refreshMediaPage(
        session,
        project: current,
        refreshGeneration: mediaGeneration,
      );
    }
  }

  bool _timelineRequestIsCurrent(
    ProjectSessionHandle session,
    int generation,
  ) =>
      mounted &&
      identical(session, _activeSession) &&
      generation == _timelineRefreshGeneration;

  Future<void> _loadMoreTimelineClips(String trackId) async {
    final session = _activeSession;
    final project = _activeProject;
    final tracks = _timelineTracks;
    final page = _timelineClipPages[trackId];
    final offset = page?.nextOffset;
    ProjectTimelineTrack? track;
    for (final candidate in tracks?.items ?? const <ProjectTimelineTrack>[]) {
      if (candidate.trackId == trackId) {
        track = candidate;
        break;
      }
    }
    final generation = _timelineRefreshGeneration;
    if (session == null ||
        project == null ||
        tracks == null ||
        page == null ||
        offset == null ||
        track == null ||
        _timelineLoading ||
        _timelineLoadingMoreTracks.contains(trackId)) {
      return;
    }

    setState(() => _timelineLoadingMoreTracks.add(trackId));
    try {
      final next = await widget.projectGateway.listTimelineClips(
        session,
        trackId: trackId,
        offset: offset,
        limit: _timelineClipPageSize,
      );
      if (!_timelineRequestIsCurrent(session, generation)) return;
      if (!_matchesTimelineClipPage(
            next,
            project,
            trackId: trackId,
            offset: offset,
            clipCount: track.clipCount,
          ) ||
          !_matchesTimelineProject(tracks, project) ||
          page.projectRevision != project.revision) {
        await _refreshProjectState(session);
        return;
      }
      setState(() {
        _timelineClipPages[trackId] = ProjectTimelineClipPage(
          projectId: page.projectId,
          projectInstanceId: page.projectInstanceId,
          projectRevision: page.projectRevision,
          trackId: page.trackId,
          items: [...page.items, ...next.items],
          totalCount: next.totalCount,
          offset: 0,
          limit: page.limit,
          nextOffset: next.nextOffset,
        );
        _timelineLoadError = null;
      });
    } on ProjectGatewayException catch (error) {
      if (_timelineRequestIsCurrent(session, generation)) {
        setState(() => _timelineLoadError = projectErrorMessage(error));
      }
    } catch (_) {
      if (_timelineRequestIsCurrent(session, generation)) {
        setState(() => _timelineLoadError = 'The timeline could not load.');
      }
    } finally {
      if (mounted && identical(session, _activeSession)) {
        setState(() => _timelineLoadingMoreTracks.remove(trackId));
      }
    }
  }

  Future<void> _loadMoreTimelineMarkers() async {
    final session = _activeSession;
    final project = _activeProject;
    final page = _timelineMarkerPage;
    final offset = page?.nextOffset;
    final generation = _timelineRefreshGeneration;
    if (session == null ||
        project == null ||
        page == null ||
        offset == null ||
        _timelineLoading ||
        _timelineLoadingMoreMarkers) {
      return;
    }

    setState(() => _timelineLoadingMoreMarkers = true);
    try {
      final next = await widget.projectGateway.listTimelineMarkers(
        session,
        offset: offset,
        limit: _timelineMarkerPageSize,
      );
      if (!_timelineRequestIsCurrent(session, generation)) return;
      if (!_matchesTimelineMarkerPage(next, project, offset: offset) ||
          page.projectId != project.projectId ||
          page.projectInstanceId != project.projectInstanceId ||
          page.projectRevision != project.revision) {
        await _refreshProjectState(session);
        return;
      }
      setState(() {
        _timelineMarkerPage = ProjectTimelineMarkerPage(
          projectId: page.projectId,
          projectInstanceId: page.projectInstanceId,
          projectRevision: page.projectRevision,
          items: [...page.items, ...next.items],
          totalCount: next.totalCount,
          offset: 0,
          limit: page.limit,
          nextOffset: next.nextOffset,
        );
        _timelineLoadError = null;
      });
    } on ProjectGatewayException catch (error) {
      if (_timelineRequestIsCurrent(session, generation)) {
        setState(() => _timelineLoadError = projectErrorMessage(error));
      }
    } catch (_) {
      if (_timelineRequestIsCurrent(session, generation)) {
        setState(() => _timelineLoadError = 'The timeline could not load.');
      }
    } finally {
      if (mounted && identical(session, _activeSession)) {
        setState(() => _timelineLoadingMoreMarkers = false);
      }
    }
  }

  /// Refreshes the read model after a revision change.
  ///
  /// [known] is the summary the command already returned. Passing it avoids a
  /// second round trip, and the previous library/timeline stay on screen while
  /// the new revision loads instead of blanking on every edit.
  Future<void> _refreshProjectState(
    ProjectSessionHandle session, {
    ProjectReadModel? known,
  }) async {
    if (!mounted || !identical(session, _activeSession)) return;
    final refreshGeneration = ++_mediaRefreshGeneration;
    // A retry from the error footer arrives with a page and an error; the
    // panel needs the loading state before the summary is awaited, or the
    // button stays live and the user can only guess that anything happened.
    if (_mediaLoadError != null) {
      setState(() => _mediaLoading = true);
    }
    try {
      final view = known ?? await widget.projectGateway.summary(session);
      if (!mounted ||
          !identical(session, _activeSession) ||
          refreshGeneration != _mediaRefreshGeneration) {
        return;
      }
      setState(() {
        _activeProject = view;
        final activePath = _activeProjectPath;
        if (activePath != null) {
          _tabs = _tabs.update(
            activePath,
            (tab) => tab.copyWith(name: view.name, dirty: view.dirty),
          );
        }
        _mediaLoadError = null;
        _timelineLoadingMoreTracks.clear();
        _timelineLoadingMoreMarkers = false;
        _timelineLoadError = null;
        if (_mediaPage == null) _mediaLoading = true;
        if (_timelineTracks == null) _timelineLoading = true;
      });
      if (view.dirty) _scheduleRecoveryCheckpoint();
      final gateway = widget.projectGateway;
      if (gateway is ProjectRefreshSnapshotGateway) {
        try {
          final snapshot = await (gateway as ProjectRefreshSnapshotGateway)
              .refreshSnapshot(
                session,
                mediaLimit: _mediaPageSize,
                mediaQuery: _mediaSearchQuery,
                clipLimit: _timelineClipPageSize,
                markerLimit: _timelineMarkerPageSize,
              );
          if (!mounted ||
              !identical(session, _activeSession) ||
              refreshGeneration != _mediaRefreshGeneration) {
            return;
          }
          if (snapshot.tracks.projectRevision == view.revision &&
              snapshot.markers.projectRevision == view.revision &&
              snapshot.mediaPage.projectRevision == view.revision) {
            setState(() {
              _activeProject = view;
              _mediaPage = snapshot.mediaPage;
              _mediaLoading = false;
              _mediaLoadError = null;
              _timelineTracks = snapshot.tracks;
              _timelineClipPages
                ..clear()
                ..addAll(snapshot.clipPages);
              _timelineMarkerPage = snapshot.markers;
              _timelineLoading = false;
              _timelineLoadError = null;
              _timelineLoadingMoreTracks.clear();
              _timelineLoadingMoreMarkers = false;
            });
            _queueMediaPreviews(session, snapshot.mediaPage.items);
            return;
          }
        } catch (_) {
          // Fall through to the individual reads; an older host without the
          // snapshot route still refreshes through the compatible doors.
        }
      }
      await Future.wait([
        _refreshMediaPage(
          session,
          project: view,
          refreshGeneration: refreshGeneration,
        ),
        _refreshTimeline(session, project: view),
      ]);
    } catch (_) {
      if (mounted && identical(session, _activeSession)) {
        _showUnavailable('The project summary could not be refreshed.');
      }
    }
  }

  Future<void> _refreshMediaPage(
    ProjectSessionHandle session, {
    required ProjectReadModel project,
    int? refreshGeneration,
  }) async {
    final generation = refreshGeneration ?? ++_mediaRefreshGeneration;
    var current = project;
    try {
      for (var attempt = 0; attempt < 2; attempt++) {
        // The page being refreshed is the one the FIELD is asking for. Reading the
        // first page of the whole library instead replaced a filtered list with the
        // unfiltered one while the search text sat in the field, so the two halves of
        // one control disagreed about what had been asked.
        final page = await widget.projectGateway.listMediaPage(
          session,
          offset: 0,
          limit: _mediaPageSize,
          query: _mediaSearchQuery,
        );
        if (!mounted ||
            !identical(session, _activeSession) ||
            generation != _mediaRefreshGeneration) {
          return;
        }
        if (_matchesProject(page, current)) {
          setState(() {
            _activeProject = current;
            _mediaPage = page;
            _mediaLoading = false;
            _mediaLoadError = null;
          });
          _queueMediaPreviews(session, page.items);
          return;
        }
        current = await widget.projectGateway.summary(session);
        if (!mounted ||
            !identical(session, _activeSession) ||
            generation != _mediaRefreshGeneration) {
          return;
        }
        setState(() => _activeProject = current);
      }
      // A newer refresh took over this session while this one was running. It
      // publishes the page; clearing the page here emptied the library for a
      // frame and told the user about a race they cannot act on.
      if (mounted && identical(session, _activeSession)) return;
    } on ProjectGatewayException catch (error) {
      if (mounted &&
          identical(session, _activeSession) &&
          generation == _mediaRefreshGeneration) {
        setState(() {
          _mediaLoading = false;
          _mediaLoadError = projectErrorMessage(error);
        });
      }
    } catch (_) {
      if (mounted &&
          identical(session, _activeSession) &&
          generation == _mediaRefreshGeneration) {
        setState(() {
          _mediaLoading = false;
          _mediaLoadError = 'The media library could not load.';
        });
      }
    }
  }

  /// Re-requests the preview for one item whose artifact failed.
  ///
  /// The failed state stays visible until a new request replaces it, so the
  /// library offers the retry instead of a silent placeholder that never
  /// resolves.
  void _retryMediaPreview(ProjectMediaItem item) {
    final session = _activeSession;
    if (session == null || !mounted) return;
    final queued = retryablePreview(item, _mediaPreviews[item.mediaId]);
    if (queued == null) return;
    _updateMediaPreview(session, item.mediaId, queued);
    _mediaPreviewQueue.retry(item);
    _scheduleMediaPreviewRequests(session);
  }

  void _queueMediaPreviews(
    ProjectSessionHandle session,
    List<ProjectMediaItem> items,
  ) {
    if (!mounted || !identical(session, _activeSession)) return;

    final visibleIds = items.map((item) => item.mediaId).toSet();
    final nextPreviews = planMediaPreviews(items, _mediaPreviews);
    _mediaPreviewQueue.removeInvisible(visibleIds);
    if (_mediaPreviewUpdates.value.keys.any(
      (mediaId) => !visibleIds.contains(mediaId),
    )) {
      _mediaPreviewUpdates.value =
          Map<String, ProjectMediaPreview>.unmodifiable(
            Map.fromEntries(
              _mediaPreviewUpdates.value.entries.where(
                (entry) => visibleIds.contains(entry.key),
              ),
            ),
          );
    }

    // Only the items whose preview is MISSING are queued. Enqueueing the whole
    // page on every refresh re-requested and re-decoded every thumbnail on each
    // `project_changed` event: one edit read ~50 PNGs and rebuilt the image
    // cache again (measured 2026-12-29: RSS +20 MB per edit, 450–1000 ms per
    // command while the decoder ran). `planMediaPreviews` already keeps a
    // ready preview of the same kind; the queue must be given the same list.
    _mediaPreviewQueue.enqueue([
      for (final item in items)
        if (mediaPreviewKind(item) != null &&
            _mediaPreviews[item.mediaId]?.kind != mediaPreviewKind(item))
          item,
    ]);

    setState(() {
      _mediaPreviews
        ..clear()
        ..addAll(nextPreviews);
    });
    _scheduleMediaPreviewRequests(session);
  }

  void _scheduleMediaPreviewRequests(ProjectSessionHandle session) =>
      _mediaPreviewQueue.drain(session);

  Future<void> _requestMediaPreview(
    ProjectSessionHandle session,
    ProjectMediaItem item,
    ProjectMediaArtifactKind kind,
  ) async {
    _mediaArtifactMailbox.beginSubmission();
    try {
      final request = switch (kind) {
        ProjectMediaArtifactKind.thumbnail =>
          await widget.projectGateway.requestMediaThumbnail(
            session,
            item.mediaId,
          ),
        ProjectMediaArtifactKind.waveform =>
          await widget.projectGateway.requestMediaWaveform(
            session,
            item.mediaId,
          ),
      };
      if (!mounted || !identical(session, _activeSession)) return;
      if (request.kind != kind) {
        _updateMediaPreview(
          session,
          item.mediaId,
          ProjectMediaPreview(
            kind: kind,
            state: ProjectMediaArtifactRequestState.failed,
            errorCode: 'INVALID_ARTIFACT_RESPONSE',
          ),
        );
        _finishMediaPreviewRequest(session);
        return;
      }

      final preview = ProjectMediaPreview(
        kind: kind,
        state: request.state,
        cacheKey: request.cacheKey,
        jobId: request.jobId,
        errorCode: request.errorCode,
      );
      _updateMediaPreview(session, item.mediaId, preview);
      switch (request.state) {
        case ProjectMediaArtifactRequestState.ready:
          final cacheKey = request.cacheKey;
          if (cacheKey == null) {
            _updateMediaPreview(
              session,
              item.mediaId,
              ProjectMediaPreview(
                kind: kind,
                state: ProjectMediaArtifactRequestState.failed,
                errorCode: 'INVALID_ARTIFACT_RESPONSE',
              ),
            );
          } else {
            await _readReadyMediaPreview(session, item.mediaId, kind, cacheKey);
          }
          _finishMediaPreviewRequest(session);
        case ProjectMediaArtifactRequestState.queued ||
            ProjectMediaArtifactRequestState.running:
          final cacheKey = request.cacheKey;
          final jobId = request.jobId;
          if (cacheKey == null || jobId == null) {
            _updateMediaPreview(
              session,
              item.mediaId,
              ProjectMediaPreview(
                kind: kind,
                state: ProjectMediaArtifactRequestState.failed,
                errorCode: 'INVALID_ARTIFACT_RESPONSE',
              ),
            );
            _finishMediaPreviewRequest(session);
          } else {
            final ticket = MediaPreviewTicket(
              mediaId: item.mediaId,
              kind: kind,
              cacheKey: cacheKey,
              jobId: jobId,
            );
            _mediaArtifactMailbox.add(ticket);
            final earlyEvent = _mediaArtifactMailbox.earlyFor(
              mediaArtifactEventKey(kind, cacheKey, jobId),
            );
            if (earlyEvent != null) {
              unawaited(_processMediaArtifactEvent(session, earlyEvent));
            }
          }
        case ProjectMediaArtifactRequestState.notApplicable ||
            ProjectMediaArtifactRequestState.failed:
          _finishMediaPreviewRequest(session);
      }
    } catch (_) {
      if (mounted && identical(session, _activeSession)) {
        _updateMediaPreview(
          session,
          item.mediaId,
          ProjectMediaPreview(
            kind: kind,
            state: ProjectMediaArtifactRequestState.failed,
            errorCode: 'PREVIEW_UNAVAILABLE',
          ),
        );
        _finishMediaPreviewRequest(session);
      }
    } finally {
      if (identical(session, _activeSession)) {
        _mediaArtifactMailbox.endSubmission();
      }
    }
  }

  Future<void> _readReadyMediaPreview(
    ProjectSessionHandle session,
    String mediaId,
    ProjectMediaArtifactKind kind,
    String cacheKey,
  ) async {
    final preview = await _mediaPreviewReader.read(
      session,
      mediaId: mediaId,
      kind: kind,
      cacheKey: cacheKey,
    );
    if (preview == null || !mounted) return;
    _updateMediaPreview(session, mediaId, preview);
  }

  late final MediaPreviewReader _mediaPreviewReader = MediaPreviewReader(
    isCurrentSession: (session) =>
        mounted && identical(session, _activeSession),
    readArtifact: (session, kind, cacheKey) =>
        widget.projectGateway.readMediaArtifact(
          session as ProjectSessionHandle,
          kind: kind,
          cacheKey: cacheKey,
        ),
    current: (mediaId) => _mediaPreviews[mediaId],
  );

  void _updateMediaPreview(
    ProjectSessionHandle session,
    String mediaId,
    ProjectMediaPreview preview,
  ) => _mediaPreviewPublisher.publish(
    session,
    mediaId,
    preview,
    store: (value) => _mediaPreviews[mediaId] = value,
  );

  late final MediaPreviewPublisher _mediaPreviewPublisher =
      MediaPreviewPublisher(
        isMounted: () => mounted,
        isCurrentSession: (session) => identical(session, _activeSession),
        holds: _mediaPreviews.containsKey,
        isOnTimeline: (mediaId) => _timelineClipPages.values.any(
          (page) => page.items.any((clip) => clip.mediaId == mediaId),
        ),
        rebuildEditor: () => setState(() {}),
        updates: _mediaPreviewUpdates,
      );

  void _finishMediaPreviewRequest(ProjectSessionHandle session) =>
      _mediaPreviewQueue.finishRequest(session);

  void _handleMediaArtifactEvent(
    ProjectSessionHandle session,
    ProjectMediaArtifactEvent event,
  ) {
    if (!mounted || !identical(session, _activeSession)) return;
    if (event.sequence <= _lastMediaArtifactSequence) return;
    _lastMediaArtifactSequence = event.sequence;
    _dispatchMediaArtifactEvent(session, event);
  }

  void _dispatchMediaArtifactEvent(
    ProjectSessionHandle session,
    ProjectMediaArtifactEvent event,
  ) {
    _mediaArtifactMailbox.rememberEarly(
      mediaArtifactEventKey(event.kind, event.cacheKey, event.jobId),
      event,
    );
    if (_mediaArtifactMailbox.matching(event).isEmpty) return;
    unawaited(_processMediaArtifactEvent(session, event));
  }

  Future<void> _processMediaArtifactEvent(
    ProjectSessionHandle session,
    ProjectMediaArtifactEvent event,
  ) async {
    if (!mounted || !identical(session, _activeSession)) return;
    final matching = _mediaArtifactMailbox.takeMatching(event);
    if (matching.isEmpty) return;
    _mediaPreviewQueue.settle(matching.length, session);

    final targetIds = matching.map((ticket) => ticket.mediaId).where((mediaId) {
      final preview = _mediaPreviews[mediaId];
      return preview != null &&
          preview.kind == event.kind &&
          preview.cacheKey == event.cacheKey &&
          preview.jobId == event.jobId;
    }).toSet();
    if (event.state != ProjectMediaArtifactEventState.succeeded) {
      for (final mediaId in targetIds) {
        final current = _mediaPreviews[mediaId]!;
        _updateMediaPreview(
          session,
          mediaId,
          ProjectMediaPreview(
            kind: current.kind,
            state: ProjectMediaArtifactRequestState.failed,
            cacheKey: current.cacheKey,
            jobId: current.jobId,
            errorCode: event.errorCode ?? 'PREVIEW_UNAVAILABLE',
          ),
        );
      }
      _scheduleMediaPreviewRequests(session);
      return;
    }

    _scheduleMediaPreviewRequests(session);
    if (targetIds.isEmpty) return;
    try {
      final artifact = await widget.projectGateway.readMediaArtifact(
        session,
        kind: event.kind,
        cacheKey: event.cacheKey,
      );
      if (!mounted || !identical(session, _activeSession)) return;
      final ready =
          artifact != null &&
          artifact.bytes.isNotEmpty &&
          artifact.mimeType.startsWith('image/');
      for (final mediaId in targetIds) {
        final current = _mediaPreviews[mediaId];
        if (current == null ||
            current.cacheKey != event.cacheKey ||
            current.jobId != event.jobId) {
          continue;
        }
        _updateMediaPreview(
          session,
          mediaId,
          ProjectMediaPreview(
            kind: current.kind,
            state: ready
                ? ProjectMediaArtifactRequestState.ready
                : ProjectMediaArtifactRequestState.failed,
            cacheKey: current.cacheKey,
            jobId: current.jobId,
            bytes: ready ? artifact.bytes : null,
            errorCode: ready ? null : 'ARTIFACT_READ_FAILED',
          ),
        );
      }
    } catch (_) {
      if (!mounted || !identical(session, _activeSession)) return;
      for (final mediaId in targetIds) {
        final current = _mediaPreviews[mediaId];
        if (current == null || current.cacheKey != event.cacheKey) continue;
        _updateMediaPreview(
          session,
          mediaId,
          ProjectMediaPreview(
            kind: current.kind,
            state: ProjectMediaArtifactRequestState.failed,
            cacheKey: current.cacheKey,
            jobId: current.jobId,
            errorCode: 'ARTIFACT_READ_FAILED',
          ),
        );
      }
    }
  }

  bool _matchesProject(ProjectMediaPage page, ProjectReadModel project) =>
      page.projectId == project.projectId &&
      page.projectInstanceId == project.projectInstanceId &&
      page.projectRevision == project.revision;

  Future<String?> _askProjectRename(String currentName) async {
    final request = await showDialog<_NewProjectRequest>(
      context: context,
      builder: (_) => _ProjectNameDialog(
        title: 'Rename Project',
        initialName: currentName,
        fieldKey: 'rename-project-name',
        confirmKey: 'confirm-rename-project',
        confirmLabel: 'Rename',
      ),
    );
    return request?.name;
  }

  Future<void> _closeProject() async {
    if (_busy) {
      _refuseWhileRunning();
      return;
    }
    try {
      if (await _leaveCurrentProject() && mounted) {
        setState(() => _destination = AppDestination.home);
      }
    } on ProjectGatewayException catch (error) {
      _showProjectError(error);
    } catch (_) {
      _showUnavailable('The project could not be closed. It remains open.');
    }
  }

  Future<AppExitResponse> _onExitRequested() async {
    final tabs = List<ProjectTab>.of(_tabs.tabs);
    if (tabs.isEmpty && _activeSession == null) {
      await _stopRemoteWebSurface();
      return AppExitResponse.exit;
    }
    try {
      // Flush the newest revision before the close prompt can end the process.
      await _autosave.request();
      if (_exports.values.any((flow) => flow.isActive)) {
        _showUnavailable(
          'Wait for the export to finish, or cancel it from the Export Status Queue, before '
          'closing the app.',
        );
        return AppExitResponse.cancel;
      }
      final dirtyTabs = <ProjectTab>[];
      for (final tab in tabs) {
        var dirty = tab.dirty;
        try {
          dirty = (await widget.projectGateway.summary(tab.session)).dirty;
        } catch (_) {
          // Keep the cached flag when the session cannot be asked.
        }
        if (dirty) dirtyTabs.add(tab);
      }
      var discard = false;
      if (dirtyTabs.isNotEmpty) {
        final choice = await _askDirtyProjectChoice();
        if (!mounted || choice == null || choice == _LeaveChoice.cancel) {
          return AppExitResponse.cancel;
        }
        if (choice == _LeaveChoice.save) {
          for (final tab in dirtyTabs) {
            final result = await widget.projectGateway.save(tab.session);
            if (!result.succeeded) {
              if (mounted) {
                _showProjectError(
                  ProjectGatewayException(result.errorCode, result.message),
                );
              }
              return AppExitResponse.cancel;
            }
          }
        } else {
          discard = true;
        }
      }
      for (final tab in tabs) {
        await _closeSessionOnPurpose(
          tab.session,
          discardUnsaved: discard,
          discardRecoveryCheckpoint: discard,
        );
      }
      if (mounted) {
        setState(() {
          _tabs = ProjectTabs.empty;
          _activeSession = null;
          _activeProject = null;
          _activeProjectPath = null;
          _destination = AppDestination.home;
        });
      }
      await _stopRemoteWebSurface();
      return AppExitResponse.exit;
    } catch (error) {
      if (mounted) {
        _showUnavailable(
          'The project remains open because it could not be safely closed.',
        );
      }
      return AppExitResponse.cancel;
    }
  }

  /// Points the shell's two event streams at one session.
  ///
  /// The shell holds one subscription pair, so switching tabs has to move them.
  /// A switch that did not would leave the previous project's events feeding this
  /// one's timeline — the exact cross-tab corruption the mission warns about.
  void _subscribeTo(ProjectSessionHandle session) {
    unawaited(_eventSubscription?.cancel());
    unawaited(_mediaArtifactSubscription?.cancel());
    _eventSubscription = widget.projectGateway
        .watch(session)
        .listen(
          (event) {
            _eventQueue = _eventQueue
                .then((_) => _handleProjectEvent(session, event))
                .catchError((Object _) {});
          },
          onError: (Object _) {
            if (mounted && identical(session, _activeSession)) {
              if (kIsWeb) {
                // A host that restarted (or moved to another project) ends this
                // stream. Reloading when its session answers again is the same
                // page, a working one, instead of a sentence asking for a
                // manual refresh.
                unawaited(reloadPageWhenSessionReady());
                return;
              }
              _showUnavailable(
                'Live project updates are unavailable. Refresh the project to continue.',
              );
            }
          },
        );
    _mediaArtifactSubscription = widget.projectGateway
        .watchMediaArtifacts(session)
        .listen(
          (event) => _handleMediaArtifactEvent(session, event),
          onError: (Object _) {},
        );
    _lastEventSequence = BigInt.zero;
    _lastMediaArtifactSequence = BigInt.zero;
  }

  /// Brings one tab to the front, opening its project if it is not the active one.
  ///
  /// Switching tabs is an **open**, not a swap: the previous tab stays open with
  /// its own session, so the editor's playhead, selection and unsaved changes for
  /// it are not discarded by looking at another project.
  Future<void> _activateTab(String id) async {
    final tab = _tabs.tabFor(id);
    if (tab == null) return;
    if (identical(tab.session, _activeSession)) {
      setState(() {
        _tabs = _tabs.activate(id);
        // Choosing the already-active tab from Home/Settings is a way back to
        // the editor without reopening or closing the project.
        if (_activeSession != null) {
          _destination = AppDestination.editorPreview;
        }
      });
      return;
    }
    // Capture where the tab going out of front was looking before its panel is
    // unmounted; the incoming tab's own position is put back after its refresh.
    final outgoingPath = _activeProjectPath;
    final outgoingView = _editorKey.currentState?.timelineView;
    final outgoingSelection = _editorKey.currentState?.selectedClipId;
    if (outgoingPath != null && outgoingView != null) {
      _timelineViews[outgoingPath] = (
        zoom: outgoingView.zoom,
        scrollPixels: outgoingView.scrollPixels,
      );
    }
    if (outgoingPath != null) {
      if (outgoingSelection != null && outgoingSelection.isNotEmpty) {
        _selectedClipsByPath[outgoingPath] = outgoingSelection;
      } else {
        _selectedClipsByPath.remove(outgoingPath);
      }
    }
    // The tab's session is already open, so this is a faster path than
    // `_startProject`: no file is read and no recovery prompt is offered for a
    // project that is already live.
    setState(() {
      _activeSession = tab.session;
      _activeProject = null;
      _activeProjectPath = tab.path;
      _tabs = _tabs.activate(id);
      _destination = AppDestination.editorPreview;
    });
    await _refreshAfterTabSwitch(tab.session);
    // Subscribe only after the host pointer has moved to this session: a browser
    // event stream follows the host's active project, and subscribing first opened
    // it against the tab that was leaving.
    _subscribeTo(tab.session);
    // A restored or re-selected tab is a project this window serves too, so the
    // preference is honoured here as well as in `_startProject`: the launch path
    // is restore -> openProject -> _activateTab, so a hook only in `_startProject`
    // left the surface off on exactly the launch it exists for.
    unawaited(_serveRemoteWebIfPreferred(tab.session));
    final remembered = _timelineViews[tab.path];
    if (remembered != null) {
      _applyRememberedTimelineView(
        RememberedView(
          zoomPerMille: (remembered.zoom * 1000).round(),
          scrollPixels: remembered.scrollPixels.round(),
        ),
      );
    }
    _applyRememberedSelection(tab.path);
    await _restoreTabPlayhead(_rememberedPlayheads[tab.path]);
  }

  /// Selects the clip a tab remembered once its timeline clips have loaded.
  ///
  /// Clip pages arrive asynchronously; the first frames after a tab switch
  /// therefore have tracks but no clips, and `selectClipById` answers false.
  /// Retrying on frames keeps a restored selection from silently disappearing
  /// on a slow project, while a clip that no longer exists gives up after the
  /// same 120-frame budget a remembered view uses.
  void _applyRememberedSelection(String path, {int attempt = 0}) {
    final clipId = _selectedClipsByPath[path];
    if (clipId == null || clipId.isEmpty) return;
    WidgetsBinding.instance.addPostFrameCallback((_) {
      if (!mounted || _activeProjectPath != path) return;
      final editor = _editorKey.currentState;
      if (editor == null) {
        if (attempt < _rememberedViewAttempts) {
          _applyRememberedSelection(path, attempt: attempt + 1);
        }
        return;
      }
      if (editor.selectClipById(clipId)) return;
      if (editor.selectedClipId != null) return;
      if (attempt < _rememberedViewAttempts) {
        _applyRememberedSelection(path, attempt: attempt + 1);
      }
    });
  }

  /// Closes one tab, asking about its own unsaved changes rather than the active
  /// project's.
  /// Makes a group and puts the tab in front into it.
  ///
  /// The tab in front goes in immediately: a group created next to the tabs it was
  /// made for, holding nothing, is a heading the person then has to fill by hand.
  /// The name is asked for rather than generated, because a group called "Group 1"
  /// is a label that says nothing about which projects belong in it.
  Future<void> _createTabGroup() async {
    final active = _tabs.activeId;
    final name = await _askTabGroupName();
    if (!mounted || name == null || name.trim().isEmpty) return;
    _rememberTabRow(() {
      final before = _tabs.groups.map((group) => group.id).toSet();
      var next = _tabs.createGroup(name);
      final created = next.groups
          .where((group) => !before.contains(group.id))
          .firstOrNull;
      if (created != null && active != null) {
        next = next.assignGroup(active, created.id);
      }
      return next;
    });
  }

  Future<String?> _askTabGroupName({String? initialName}) async {
    final name = await showDialog<String>(
      context: context,
      builder: (context) => _TabGroupNameDialog(
        initialName: initialName ?? '',
        title: initialName == null ? 'Name the group' : 'Rename group',
        confirmLabel: initialName == null ? 'Create' : 'Rename',
      ),
    );
    if (!mounted) return null;
    return name;
  }

  Future<void> _renameTabGroup(String groupId) async {
    final group = _tabs.groups.where((item) => item.id == groupId).firstOrNull;
    if (group == null) return;
    final name = await _askTabGroupName(initialName: group.name);
    if (!mounted || name == null || name.trim().isEmpty) return;
    _rememberTabRow(() => _tabs.renameGroup(groupId, name));
  }

  /// Opens the compact project switcher: tabs, groups and their actions in one
  /// bottom sheet a phone can reach with a thumb.
  Future<void> _openTabsSheet() async {
    await showModalBottomSheet<void>(
      context: context,
      isScrollControlled: true,
      backgroundColor: Theme.of(context).colorScheme.surfaceContainerHigh,
      shape: const RoundedRectangleBorder(
        borderRadius: BorderRadius.vertical(top: Radius.circular(14)),
      ),
      builder: (sheetContext) => StatefulBuilder(
        builder: (context, setSheetState) => ProjectTabsSheet(
          tabs: _tabs,
          onActivate: (id) {
            Navigator.of(sheetContext).pop();
            unawaited(_activateTab(id));
          },
          onClose: (id) async {
            await _closeTab(id);
            if (sheetContext.mounted) setSheetState(() {});
          },
          onToggleGroup: (groupId, collapsed) {
            _rememberTabRow(() => _tabs.setGroupCollapsed(groupId, collapsed));
            setSheetState(() {});
          },
          onDeleteGroup: (groupId) {
            _rememberTabRow(() => _tabs.deleteGroup(groupId));
            setSheetState(() {});
          },
          onRenameGroup: (groupId) async {
            await _renameTabGroup(groupId);
            if (sheetContext.mounted) setSheetState(() {});
          },
          onCreateGroup: () async {
            await _createTabGroup();
            if (sheetContext.mounted) setSheetState(() {});
          },
          onAssignGroup: (tabId, groupId) {
            _rememberTabRow(() => _tabs.assignGroup(tabId, groupId));
            setSheetState(() {});
          },
          onNewProject: () {
            Navigator.of(sheetContext).pop();
            unawaited(_createProject());
          },
          onOpenProject: () {
            Navigator.of(sheetContext).pop();
            unawaited(_openProject());
          },
        ),
      ),
    );
  }

  Future<void> _closeTab(String id) async {
    final tab = _tabs.tabFor(id);
    if (tab == null) return;
    if (identical(tab.session, _activeSession)) {
      // Closing the tab in front has to bring its neighbour forward. The model
      // chooses that neighbour, but the old path went through `_closeProject`,
      // which lands on Home and left the survivor open but unreachable: with two
      // tabs the strip then hid itself, so the other project became invisible.
      final neighbour = _tabs.close(id).activeId;
      await _closeProject();
      if (mounted && _activeSession == null && neighbour != null) {
        await _activateTab(neighbour);
      }
      return;
    }
    // A background project can be mid-export, and closing it would discard the
    // file without saying so. The editor refuses to close while an export runs;
    // a background tab has to refuse for the same reason, or the same action
    // silently loses different amounts of work depending on which tab is in
    // front.
    if (_exports[tab.session]?.isActive ?? false) {
      _showUnavailable(
        'That project is still exporting. Cancel it from the Export Status Queue after '
        'switching to it, or wait for it to finish.',
      );
      return;
    }
    // A background tab is not the editor's project, so it is closed through the
    // gateway directly. Its unsaved state is reported rather than silently
    // dropped, because closing a tab a person cannot see is the case where work
    // disappears with no visible cause. The tab's own flag is a cache: the
    // session is the truth, and asking it is the difference between a prompt and
    // discarding work the strip never saw an event for.
    var dirty = tab.dirty;
    try {
      dirty = (await widget.projectGateway.summary(tab.session)).dirty;
    } catch (_) {
      // Keep the cached answer when the session cannot be asked.
    }
    if (dirty) {
      final choice = await _askDirtyProjectChoice();
      if (choice == null || choice == _LeaveChoice.cancel) return;
      if (choice == _LeaveChoice.save) {
        final result = await widget.projectGateway.save(tab.session);
        if (!result.succeeded) {
          _showProjectError(
            ProjectGatewayException(result.errorCode, result.message),
          );
          return;
        }
      }
    }
    await _closeSessionOnPurpose(
      tab.session,
      discardUnsaved: true,
      discardRecoveryCheckpoint: true,
    );
    if (!mounted) return;
    // The exchange closed the session, so its flow can go: keeping it would hold
    // a handle to a project nobody can reach and a timer polling a dead job.
    _exports.remove(tab.session)?.dispose();
    _timelineViews.remove(tab.path);
    _rememberedPlayheads.remove(tab.path);
    _selectedClipsByPath.remove(tab.path);
    setState(() {
      _tabs = _tabs.close(id);
      _projectIdsByPath.remove(tab.path);
    });
    // The close may have run through the host, which can only keep one pointer
    // in front. Re-aim it at the tab this window is still showing.
    final active = _activeSession;
    if (active != null) {
      try {
        await widget.projectGateway.summary(active);
      } catch (_) {
        // The surviving tab reports its own failure through the editor.
      }
    }
    unawaited(_rememberSession());
  }

  /// Reloads the per-project state the editor keeps in the shell after a switch.
  ///
  /// The timeline, media page and previews all belong to the session that was in
  /// front; leaving them alone after a switch would show one project's clips over
  /// another project's file.
  Future<void> _refreshAfterTabSwitch(ProjectSessionHandle session) async {
    final refreshGeneration = ++_mediaRefreshGeneration;
    // The remembered filter belongs to the session that just went out of front.
    // Clearing it here as well as in `_startProject` is the whole point: two paths
    // install a session, and a rule written in one of them is a rule the other one
    // breaks — the shape this shell has now produced three times.
    _mediaSearchQuery = null;
    _mediaSearchDebounce?.cancel();
    _mediaSearchDebounce = null;
    _timelineTracks = null;
    _timelineClipPages.clear();
    _timelineMarkerPage = null;
    _timelineLoading = true;
    _timelineLoadError = null;
    _mediaPage = null;
    _mediaPreviews.clear();
    _mediaPreviewUpdates.value = const {};
    setState(() {
      _activeSession = session;
    });
    try {
      final view = await widget.projectGateway.summary(session);
      if (!mounted ||
          !identical(session, _activeSession) ||
          refreshGeneration != _mediaRefreshGeneration) {
        return;
      }
      setState(() {
        _activeProject = view;
        _tabs = _tabs.update(
          _activeProjectPath ?? view.name,
          (tab) => tab.copyWith(name: view.name, dirty: view.dirty),
        );
      });
      // Clearing the page and stopping at the summary left the panel empty with the
      // word "Import a video…" in it: the library of a project that plainly has one
      // was never read again. Reading only the summary was the defect — a tab switch
      // has to refill what the tab shows, not just its name.
      await _refreshProjectState(session, known: view);
    } on Object {
      if (!mounted || !identical(session, _activeSession)) return;
      _showUnavailable('The project could not be read after switching tabs.');
    }
  }

  void _clearActiveProject(ProjectSessionHandle session) {
    if (!identical(session, _activeSession)) return;
    final flow = _exports.remove(session);
    flow?.dispose();
    for (final tab in _tabs.tabs) {
      if (identical(tab.session, session)) {
        _tabs = _tabs.close(tab.id);
        break;
      }
    }
    _mediaRefreshGeneration++;
    _export?.detach();
    unawaited(_eventSubscription?.cancel());
    unawaited(_mediaArtifactSubscription?.cancel());
    _mediaPreviewQueue.reset();
    _mediaArtifactMailbox.reset();
    _lastMediaArtifactSequence = BigInt.zero;
    _motionInsertLog.clear();
    if (!mounted) return;
    setState(() {
      _eventSubscription = null;
      _activeSession = null;
      _activeProject = null;
      _mediaPage = null;
      _mediaPreviews.clear();
      _mediaPreviewUpdates.value = const {};
      _mediaLoading = false;
      _mediaLoadingMore = false;
      _mediaLoadError = null;
      _timelineTracks = null;
      _timelineClipPages.clear();
      _timelineMarkerPage = null;
      _timelineLoadingMoreTracks.clear();
      _timelineLoadingMoreMarkers = false;
      _timelineLoading = false;
      _timelineLoadError = null;
      _timelineRefreshGeneration++;
      _activeProjectPath = null;
      _projectNotice = null;
      _autosave.clear();
    });
    // The closed tab is gone from the row as well as from the screen; without
    // this write the next launch reopened the project the person had closed.
    unawaited(_rememberSession());
  }

  Future<void> _discardStaleRecovery() async {
    final path = _activeProjectPath;
    if (path == null) return;
    final result = await widget.projectGateway.discardRecovery(path);
    if (!mounted) return;
    if (!result.succeeded) {
      _showUnavailable(result.message);
    } else {
      setState(() => _projectNotice = null);
      if (result.changed) {
        _showUnavailable('Stale recovery checkpoint discarded.');
      }
    }
  }

  Future<void> _copyDescriptorPath() async {
    final path = _activeProject?.descriptorPath;
    if (path == null || path.isEmpty) return;
    await Clipboard.setData(ClipboardData(text: path));
    if (mounted) _showUnavailable('Local CLI descriptor path copied.');
  }

  void _showProjectError(ProjectGatewayException error) {
    _showUnavailable(projectErrorMessage(error));
  }

  /// Shows a statement in the editor's own row, for as long as a band would.
  ///
  /// The lifetime is the band's, not "until something else happens": a message
  /// that stays is a message about the past sitting where the present is.
  void _showEditorNotice(String message) {
    if (!mounted) return;
    _projectNoticeTimer?.cancel();
    setState(() => _projectNotice = message);
    _projectNoticeTimer = Timer(OrSnackBar.displayDuration, () {
      if (!mounted || _projectNotice != message) return;
      setState(() => _projectNotice = null);
    });
  }

  void _showUnavailable(String message) {
    if (!mounted) return;
    // Same rule as `_showNotice`: in the editor, the editor's row. Every
    // transient refusal funnels through here, so one branch decides for all of
    // them -- measured 2026-12-09, the band a refusal raised at `text_scale: 3.0`
    // was `0,635 1280x165` and the empty timeline's import button
    // `455,700 368x49`, i.e. on top of it (evidence §98, §156, §158).
    if (_editorOpen) {
      _showEditorNotice(message);
      return;
    }
    // The compact editor's tool dock occupies the bottom 58 px; a message that
    // covers it steals dock taps. Every transient message funnels through here,
    // so one inset fixes every caller.
    final compact = OrBreakpoints.isCompact(MediaQuery.sizeOf(context).width);
    final editor = _destination == AppDestination.editorPreview;
    OrSnackBar.show(
      context,
      message,
      bottomInset: compact && editor ? OrSpacing.topBarHeight : 0,
    );
  }
}

/// Asks for the sequence frame rate an export needs, before the export dialog.
///
/// The rate is a project setting, not an export option: it decides timecode,
/// playback and the encoder's frame timing, so it is stored on the sequence and
/// every later export reuses it. Defaulting to 30 fps matches the create dialog.
class _ExportFrameRateDialog extends StatefulWidget {
  const _ExportFrameRateDialog();

  @override
  State<_ExportFrameRateDialog> createState() => _ExportFrameRateDialogState();
}

class _ExportFrameRateDialogState extends State<_ExportFrameRateDialog> {
  String _choice = '30';

  @override
  Widget build(BuildContext context) => AlertDialog(
    // Two paragraphs and six rate chips: the reason the dialog exists is the
    // explanation, so it must not be the part that is clipped.
    scrollable: true,
    title: const Text('Set a frame rate to export'),
    content: SizedBox(
      width: 380,
      child: Column(
        mainAxisSize: MainAxisSize.min,
        crossAxisAlignment: CrossAxisAlignment.start,
        children: [
          Text(
            'This project has no sequence frame rate yet, so its frames have '
            'no timing to encode. Pick the rate to use for playback and export; '
            'it is saved with the project.',
            style: const TextStyle(color: OrColors.textSecondary),
          ),
          const SizedBox(height: OrSpacing.x3),
          Wrap(
            spacing: OrSpacing.x2,
            runSpacing: OrSpacing.x1,
            children: [
              for (final entry in _newProjectRateChoices.entries)
                ChoiceChip(
                  key: ValueKey('export-frame-rate-${entry.key}'),
                  label: Text('${entry.key} fps'),
                  selected: _choice == entry.key,
                  onSelected: (selected) {
                    if (selected) setState(() => _choice = entry.key);
                  },
                ),
            ],
          ),
        ],
      ),
    ),
    actions: [
      TextButton(
        onPressed: () => Navigator.of(context).pop(),
        child: const Text('Cancel'),
      ),
      FilledButton(
        key: const ValueKey('export-frame-rate-set'),
        onPressed: () =>
            Navigator.of(context).pop(_newProjectRateChoices[_choice]),
        child: const Text('Set rate and continue'),
      ),
    ],
  );
}

/// Result of the create-project dialog. A frame rate is optional so the
/// rename flow can keep returning just a name.
class _NewProjectRequest {
  const _NewProjectRequest({required this.name, this.frameRate});

  final String name;
  final ProjectRationalRate? frameRate;
}

const _newProjectRateChoices = <String, ProjectRationalRate>{
  '23.976': ProjectRationalRate(24000, 1001),
  '24': ProjectRationalRate(24, 1),
  '25': ProjectRationalRate(25, 1),
  '30': ProjectRationalRate(30, 1),
  '50': ProjectRationalRate(50, 1),
  '60': ProjectRationalRate(60, 1),
};

class _ProjectNameDialog extends StatefulWidget {
  const _ProjectNameDialog({
    required this.title,
    required this.initialName,
    required this.fieldKey,
    required this.confirmKey,
    required this.confirmLabel,
    this.showFrameRate = false,
  });

  final String title;
  final String initialName;
  final String fieldKey;
  final String confirmKey;
  final String confirmLabel;
  final bool showFrameRate;

  @override
  State<_ProjectNameDialog> createState() => _ProjectNameDialogState();
}

class _ProjectNameDialogState extends State<_ProjectNameDialog> {
  late final TextEditingController _controller = TextEditingController(
    text: widget.initialName,
  );
  String _frameRateChoice = '30';
  String? _validationMessage;

  @override
  void dispose() {
    _controller.dispose();
    super.dispose();
  }

  void _submit() {
    final value = _controller.text.trim();
    if (value.isEmpty) {
      setState(() => _validationMessage = 'Enter a project name.');
      return;
    }
    Navigator.of(context).pop(
      _NewProjectRequest(
        name: value,
        frameRate: widget.showFrameRate
            ? _newProjectRateChoices[_frameRateChoice]
            : null,
      ),
    );
  }

  @override
  Widget build(BuildContext context) => AlertDialog(
    // `scrollable`, because this is the first dialog a person meets and its two
    // rows (name, frame rate with a two-line helper) overflow a 440 px window at
    // 200 % text: measured `A RenderFlex overflowed by 22 pixels on the bottom`
    // with the frame-rate dropdown cut off. A name dialog has to survive the
    // display scale the OS was set to.
    scrollable: true,
    title: Text(widget.title),
    content: SizedBox(
      width: OrDialogSizes.width(context, 380),
      child: Column(
        mainAxisSize: MainAxisSize.min,
        crossAxisAlignment: CrossAxisAlignment.stretch,
        children: [
          TextField(
            key: ValueKey(widget.fieldKey),
            controller: _controller,
            autofocus: true,
            decoration: InputDecoration(
              labelText: 'Project name',
              errorText: _validationMessage,
            ),
            onSubmitted: (_) => _submit(),
          ),
          if (widget.showFrameRate) ...[
            const SizedBox(height: OrSpacing.x3),
            DropdownButtonFormField<String>(
              key: const ValueKey('new-project-frame-rate'),
              initialValue: _frameRateChoice,
              isExpanded: true,
              decoration: const InputDecoration(
                labelText: 'Frame rate',
                helperText: 'Used for playback timecode and export.',
                helperMaxLines: 2,
              ),
              items: [
                for (final entry in _newProjectRateChoices.entries)
                  DropdownMenuItem(
                    value: entry.key,
                    child: Text('${entry.key} fps'),
                  ),
              ],
              onChanged: (value) {
                if (value != null) setState(() => _frameRateChoice = value);
              },
            ),
          ],
        ],
      ),
    ),
    actions: [
      TextButton(
        onPressed: () => Navigator.of(context).pop(),
        child: const Text('Cancel'),
      ),
      FilledButton(
        key: ValueKey(widget.confirmKey),
        onPressed: _submit,
        child: Text(widget.confirmLabel),
      ),
    ],
  );
}

enum _LeaveChoice { save, discard, cancel }

bool _sameProjectIdentity(ProjectReadModel first, ProjectReadModel second) =>
    first.projectId == second.projectId &&
    first.projectInstanceId == second.projectInstanceId;

bool _matchesTimelineProject(
  ProjectTimelineTracks tracks,
  ProjectReadModel project,
) =>
    tracks.projectId == project.projectId &&
    tracks.projectInstanceId == project.projectInstanceId &&
    tracks.projectRevision == project.revision &&
    tracks.items.length <= 256;

bool _matchesTimelineClipPage(
  ProjectTimelineClipPage page,
  ProjectReadModel project, {
  required String trackId,
  required int offset,
  required int clipCount,
}) {
  final expectedItemCount = (clipCount - offset)
      .clamp(0, _timelineClipPageSize)
      .toInt();
  if (page.projectId != project.projectId ||
      page.projectInstanceId != project.projectInstanceId ||
      page.projectRevision != project.revision ||
      page.trackId != trackId ||
      page.offset != offset ||
      page.limit != _timelineClipPageSize ||
      page.totalCount != clipCount ||
      page.items.length != expectedItemCount) {
    return false;
  }
  final end = offset + page.items.length;
  return page.nextOffset == (end < clipCount ? end : null);
}

bool _matchesTimelineMarkerPage(
  ProjectTimelineMarkerPage page,
  ProjectReadModel project, {
  required int offset,
}) {
  final expectedItemCount = (page.totalCount - offset)
      .clamp(0, _timelineMarkerPageSize)
      .toInt();
  if (page.projectId != project.projectId ||
      page.projectInstanceId != project.projectInstanceId ||
      page.projectRevision != project.revision ||
      page.offset != offset ||
      page.limit != _timelineMarkerPageSize ||
      page.totalCount < offset ||
      page.items.length != expectedItemCount) {
    return false;
  }
  final end = offset + page.items.length;
  return page.nextOffset == (end < page.totalCount ? end : null);
}

/// A beginner-level reason to export, resolved into the ordinary profile,
/// quality and resolution the export contract already takes.
///
/// It is a shortcut over one model, not a second set of options: every value it
/// produces is one the advanced rows can also produce, and editing an advanced
/// row simply clears the intent.
enum _ExportIntent { share, smaller, best, lossless, audio, sequence }

extension on _ExportIntent {
  String title(ExportProfile platformDefault) => switch (this) {
    _ExportIntent.share => 'Share or upload',
    _ExportIntent.smaller => 'Smaller file',
    _ExportIntent.best => 'Highest quality',
    _ExportIntent.lossless => 'Keep every pixel',
    _ExportIntent.audio => 'Audio only',
    _ExportIntent.sequence => 'Image sequence',
  };

  /// The copy names the real container and the limitation a beginner will hit,
  /// rather than promising a format the machine may not encode.
  String detail(ExportProfile platformDefault) => switch (this) {
    _ExportIntent.share =>
      platformDefault == ExportProfile.mp4H264Aac
          ? 'MP4 at 1080p. Plays in every browser, phone and social app.'
          : 'WebM at 1080p, because this build has no H.264 encoder. Some apps cannot open it.',
    _ExportIntent.smaller =>
      'WebM at 1080p. Much smaller file; some players and TVs cannot open it.',
    _ExportIntent.best =>
      'MP4 at the project resolution. Largest widely playable file.',
    _ExportIntent.lossless =>
      'Matroska with lossless video. Very large; for archiving or re-editing.',
    _ExportIntent.audio => 'A WAV of the mix, 48 kHz stereo. No picture is rendered, so it takes a fraction of the time.',
    _ExportIntent.sequence => 'Numbered PNG frames in a folder, with alpha. For a compositor, a grade or a matte pass.',
  };
}

/// Parses an Export FPS entry: `60`, `29.97` or a `num/den` fraction.
ProjectRationalRate? _parseExportRate(String text) {
  final trimmed = text.trim();
  if (trimmed.isEmpty) return null;
  int? numerator;
  int? denominator;
  if (trimmed.contains('/')) {
    final parts = trimmed.split('/');
    if (parts.length != 2) return null;
    numerator = int.tryParse(parts[0].trim());
    denominator = int.tryParse(parts[1].trim());
  } else if (trimmed.contains('.')) {
    final parts = trimmed.split('.');
    if (parts.length != 2) return null;
    final whole = int.tryParse(parts[0].isEmpty ? '0' : parts[0]);
    final fraction = parts[1];
    if (whole == null || fraction.isEmpty) return null;
    final digits = fraction.length.clamp(1, 6);
    final padded = fraction.padRight(digits, '0').substring(0, digits);
    final frac = int.tryParse(padded);
    if (frac == null) return null;
    final scale = BigInt.from(10).pow(digits).toInt();
    numerator = whole * scale + frac;
    denominator = scale;
  } else {
    numerator = int.tryParse(trimmed);
    denominator = 1;
  }
  if (numerator == null || denominator == null) return null;
  if (numerator <= 0 || denominator <= 0) return null;
  final value = numerator / denominator;
  if (value < 1.0 || value > 240.0) return null;
  return ProjectRationalRate(numerator, denominator);
}

({ExportProfile profile, ExportQuality quality, int? shortSide}) _intentOptions(
  _ExportIntent intent,
  ExportProfile platformDefault,
) => switch (intent) {
  _ExportIntent.share => (
    profile: platformDefault,
    quality: ExportQuality.quality,
    shortSide: 1080,
  ),
  _ExportIntent.smaller => (
    profile: ExportProfile.webmVp9Opus,
    quality: ExportQuality.speed,
    shortSide: 1080,
  ),
  _ExportIntent.best => (
    profile: ExportProfile.mp4H264Aac,
    quality: ExportQuality.quality,
    shortSide: null,
  ),
  _ExportIntent.lossless => (
    profile: ExportProfile.matroskaFfv1PcmS16le,
    quality: ExportQuality.quality,
    shortSide: null,
  ),
  // A stem has no picture, so no resolution applies and the quality ladder is
  // not offered; the profile itself carries the whole choice.
  _ExportIntent.audio => (
    profile: ExportProfile.wavPcmS16le,
    quality: ExportQuality.quality,
    shortSide: null,
  ),
  // A sequence keeps the project resolution: a compositor wants the picture the
  // timeline describes, not a delivery size someone guessed.
  _ExportIntent.sequence => (
    profile: ExportProfile.pngSequence,
    quality: ExportQuality.quality,
    shortSide: null,
  ),
};

_ExportIntent? _intentFor(
  ExportProfile profile,
  ExportQuality quality,
  int? shortSide,
  ExportProfile platformDefault,
) {
  for (final intent in _ExportIntent.values) {
    final options = _intentOptions(intent, platformDefault);
    if (options.profile == profile &&
        options.quality == quality &&
        options.shortSide == shortSide) {
      return intent;
    }
  }
  return null;
}

/// What the row will actually produce, in one line. It says the container and
/// the codes rather than the marketing name, because a beginner's failure to
/// open a file is usually a container they did not expect.
String _exportSummary(
  ExportProfile profile,
  ExportQuality quality,
  int? shortSide,
) {
  // A stem states the one thing it is: asking for a resolution it will not
  // render, or calling a fixed PCM format "lossless", would be describing work
  // that does not happen.
  if (!profile.writesVideo) {
    return '${profile.label} · 48 kHz stereo · no picture rendered';
  }
  final size = shortSide == null ? 'project resolution' : '${shortSide}p';
  // A sequence is pictures alone, so it must not be described with the audio it
  // does not write, and "lossless" is the wrong word for frames that were never
  // compressed in the first place.
  if (!profile.carriesAudio) {
    return '${profile.label} · $size · one folder of frames, no audio';
  }
  final rate = profile.hasQualityChoice
      ? (quality == ExportQuality.quality
            ? 'cleaner picture'
            : 'quicker export')
      : 'lossless';
  return '${profile.label} · $size · $rate';
}

/// Reads a workspace through the bridge, the way the product does.
///
/// The scan runs after the load and its findings ride along rather than failing the
/// read: a workspace with one moved project is still a workspace worth drawing, and a
/// person should see the series they have while being told what is wrong with it.
///
/// Top level rather than a member so it can be the default for `AppShell.workspaceReader`
/// without the shell first needing an instance of itself.
Future<WorkspaceReadResult> readWorkspaceFromBridge(String root) async {
  final view = await rust.loadWorkspaceView(root: root);
  final findings = await rust.scanWorkspaceView(root: root);
  return WorkspaceReadResult(
    tree: workspaceTreeOf(view),
    findings: [for (final finding in findings) finding.message],
  );
}

/// Turns the bridge's flat records into the tree the panel draws.
///
/// A branch is drawn under the group it belongs to, not under its parent: the manifest
/// groups projects, and a lineage nesting would hide a branch of a branch behind a
/// project that may not even be open.
WorkspaceTree workspaceTreeOf(rust.WorkspaceView view) {
  final byGroup = <String, List<WorkspaceProjectItem>>{
    for (final group in view.groups) group.groupId: <WorkspaceProjectItem>[],
  };
  for (final project in view.projects) {
    (byGroup[project.groupId] ??= <WorkspaceProjectItem>[]).add(
      workspaceItemOf(project),
    );
  }
  return WorkspaceTree(
    name: view.name,
    root: view.root,
    groups: [
      for (final group in view.groups)
        WorkspaceGroupItem(
          groupId: group.groupId,
          name: group.name,
          path: group.path,
          tags: group.tags,
          projects: byGroup[group.groupId] ?? const [],
        ),
    ],
    loose: [for (final project in view.looseProjects) workspaceItemOf(project)],
  );
}

WorkspaceProjectItem workspaceItemOf(rust.WorkspaceProjectRecord project) =>
    WorkspaceProjectItem(
      projectId: project.projectId,
      path: project.path,
      name: WorkspaceProjectItem.fileName(project.path),
      parentId: project.forkedFrom.isEmpty ? null : project.forkedFrom,
      forkedAtRevision: project.forkedAtRevision.isEmpty
          ? null
          : project.forkedAtRevision,
    );

/// Asks for a group's name.
class _TabGroupNameDialog extends StatefulWidget {
  const _TabGroupNameDialog({
    this.initialName = '',
    this.title = 'Name the group',
    this.confirmLabel = 'Create',
  });

  final String initialName;
  final String title;
  final String confirmLabel;

  @override
  State<_TabGroupNameDialog> createState() => _TabGroupNameDialogState();
}

class _TabGroupNameDialogState extends State<_TabGroupNameDialog> {
  late final TextEditingController _name = TextEditingController(
    text: widget.initialName,
  );

  @override
  void dispose() {
    _name.dispose();
    super.dispose();
  }

  void _submit() {
    final text = _name.text.trim();
    if (text.isEmpty ||
        utf8.encode(text).length > ProjectTabs.maxGroupNameBytes) {
      return;
    }
    Navigator.of(context).pop(text);
  }

  @override
  Widget build(BuildContext context) {
    return AlertDialog(
      title: Text(widget.title),
      content: ValueListenableBuilder<TextEditingValue>(
        valueListenable: _name,
        builder: (context, value, child) {
          final text = value.text.trim();
          final tooLong =
              utf8.encode(text).length > ProjectTabs.maxGroupNameBytes;
          return TextField(
            key: const ValueKey('tab-group-name'),
            controller: _name,
            autofocus: true,
            decoration: InputDecoration(
              labelText: 'Group',
              hintText: 'Episode 01',
              helperText: 'Up to ${ProjectTabs.maxGroupNameBytes} bytes',
              errorText: tooLong ? 'That group name is too long.' : null,
            ),
            onSubmitted: (_) => _submit(),
          );
        },
      ),
      actions: [
        TextButton(
          key: const ValueKey('tab-group-cancel'),
          onPressed: () => Navigator.of(context).pop(),
          child: const Text('Cancel'),
        ),
        // Disabled rather than creating an unnamed group: a heading with no name
        // cannot be found later, and the model refuses it anyway. A button that is
        // enabled and then does nothing is worse than one that says why it cannot.
        ValueListenableBuilder<TextEditingValue>(
          valueListenable: _name,
          builder: (context, value, child) {
            final text = value.text.trim();
            final invalid =
                text.isEmpty ||
                utf8.encode(text).length > ProjectTabs.maxGroupNameBytes;
            return FilledButton(
              key: const ValueKey('tab-group-create'),
              onPressed: invalid ? null : _submit,
              child: Text(widget.confirmLabel),
            );
          },
        ),
      ],
    );
  }
}

/// Live progress for browser media uploads started from the Media Bin.
class _BrowserUploadProgressDialog extends StatelessWidget {
  const _BrowserUploadProgressDialog({
    required this.controller,
    required this.jobIds,
  });

  final WebUploadController controller;
  final List<String> jobIds;

  @override
  Widget build(BuildContext context) {
    return AlertDialog(
      key: const ValueKey('web-media-upload-dialog'),
      title: const Text('Uploading media to host'),
      content: SizedBox(
        width: 460,
        child: ListenableBuilder(
          listenable: controller,
          builder: (context, _) {
            final jobs = [for (final id in jobIds) ?controller.jobById(id)];
            final active = jobs.any(
              (job) =>
                  job.status == WebUploadStatus.queued ||
                  job.status == WebUploadStatus.starting ||
                  job.status == WebUploadStatus.uploading ||
                  job.status == WebUploadStatus.finishing,
            );
            return Column(
              mainAxisSize: MainAxisSize.min,
              crossAxisAlignment: CrossAxisAlignment.stretch,
              children: [
                if (jobs.isEmpty)
                  const Text('Nothing is uploading.')
                else
                  ConstrainedBox(
                    constraints: const BoxConstraints(maxHeight: 320),
                    child: ListView.separated(
                      shrinkWrap: true,
                      itemCount: jobs.length,
                      separatorBuilder: (_, _) => const Divider(height: 1),
                      itemBuilder: (context, index) {
                        final job = jobs[index];
                        final percent = (job.progress * 100).round();
                        final activeJob =
                            job.status == WebUploadStatus.queued ||
                            job.status == WebUploadStatus.starting ||
                            job.status == WebUploadStatus.uploading ||
                            job.status == WebUploadStatus.finishing;
                        final status = switch (job.status) {
                          WebUploadStatus.queued => 'Waiting',
                          WebUploadStatus.starting => 'Starting…',
                          WebUploadStatus.uploading => 'Uploading $percent%',
                          WebUploadStatus.finishing => 'Verifying on host…',
                          WebUploadStatus.done => 'Imported',
                          WebUploadStatus.cancelled => 'Cancelled',
                          WebUploadStatus.error =>
                            job.error.isEmpty ? 'Upload failed' : job.error,
                        };
                        return Padding(
                          key: ValueKey('web-media-upload-${job.id}'),
                          padding: const EdgeInsets.symmetric(vertical: 6),
                          child: Column(
                            crossAxisAlignment: CrossAxisAlignment.start,
                            children: [
                              Row(
                                children: [
                                  Expanded(
                                    child: Text(
                                      job.name,
                                      maxLines: 1,
                                      overflow: TextOverflow.ellipsis,
                                    ),
                                  ),
                                  const SizedBox(width: 8),
                                  if (activeJob)
                                    TextButton(
                                      key: ValueKey(
                                        'web-media-upload-cancel-${job.id}',
                                      ),
                                      onPressed: () =>
                                          unawaited(controller.cancel(job.id)),
                                      child: const Text('Cancel'),
                                    )
                                  else if (job.status ==
                                          WebUploadStatus.error ||
                                      job.status == WebUploadStatus.cancelled)
                                    TextButton(
                                      key: ValueKey(
                                        'web-media-upload-retry-${job.id}',
                                      ),
                                      onPressed: () => controller.retry(job.id),
                                      child: const Text('Retry'),
                                    ),
                                ],
                              ),
                              if (activeJob ||
                                  job.status == WebUploadStatus.done)
                                LinearProgressIndicator(
                                  value: job.status == WebUploadStatus.done
                                      ? 1
                                      : job.progress,
                                ),
                              const SizedBox(height: 2),
                              Text(
                                status,
                                style: const TextStyle(
                                  color: OrColors.textMuted,
                                  fontSize: 11,
                                ),
                              ),
                            ],
                          ),
                        );
                      },
                    ),
                  ),
                const SizedBox(height: 8),
                Text(
                  active
                      ? 'Uploads run in the background and appear in the Media Bin when done.'
                      : 'Uploads finished.',
                  style: const TextStyle(
                    color: OrColors.textMuted,
                    fontSize: 11,
                  ),
                ),
              ],
            );
          },
        ),
      ),
      actions: [
        TextButton(
          key: const ValueKey('web-media-upload-close'),
          onPressed: () => Navigator.of(context).pop(),
          child: const Text('Close'),
        ),
      ],
    );
  }
}
