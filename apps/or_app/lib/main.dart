// Kept for the `Directory` type in the injectable seams below, not for stdio: writing
// to a stdio stream is what a browser cannot do, and nothing here may.
import 'dart:async';
import 'dart:io';
import 'dart:ui' show PlatformDispatcher;

import 'package:flutter/foundation.dart' show kIsWeb;
import 'package:flutter/semantics.dart' show SemanticsBinding;
import 'package:flutter/material.dart';
import 'package:or_app_bridge/or_app_bridge.dart' as rust;

import 'core_gateway.dart';
import 'dev/pacing_recorder.dart';
import 'design/or_theme.dart';
import 'project/project_file_picker.dart';
import 'project/project_gateway.dart';
import 'project/recent_projects.dart';
import 'project/recent_projects_factory.dart';
import 'project/project_gateway_factory.dart';
import 'updates/resource_center.dart';
import 'core_gateway_factory.dart';
import 'production/delivery_memory.dart';
import 'production/editor_settings.dart';
import 'production/editor_settings_factory.dart';
import 'project/export_capability.dart';
import 'screens/workspace_panel.dart';
import 'library/catalogue_bytes.dart';
import 'assistant/agent_workspace.dart';
import 'assistant/assistant_controller.dart';
import 'shell/app_shell.dart';
import 'shell/session_restore.dart';
import 'support/macos_rust_library.dart';
import 'support/web_keyboard_inset.dart';
import 'support/web_viewport_debug.dart';

/// Appends a crash trace where a packaged launch can be diagnosed after the
/// process is gone. Best-effort only: a read-only temp directory must never
/// replace the original failure.
void _recordAppError(String kind, Object error, StackTrace stack) {
  debugPrint('$kind: $error\n$stack');
  if (kIsWeb) return;
  try {
    final file = File(
      '${Directory.systemTemp.path}${Platform.pathSeparator}'
      'opencut-reinforced-errors.log',
    );
    file.writeAsStringSync(
      '${DateTime.now().toIso8601String()} [$kind] $error\n$stack\n',
      mode: FileMode.append,
      flush: true,
    );
  } catch (_) {}
}

Future<void> main(List<String> args) async {
  if (kIsWeb) {
    await _startApp();
    return;
  }
  if (args.contains('--headless-web')) {
    await runZonedGuarded(_startHeadlessWeb, (error, stack) {
      _recordAppError('Headless', error, stack);
    });
    return;
  }
  await runZonedGuarded(_startApp, (error, stack) {
    _recordAppError('Uncaught', error, stack);
  });
}

/// Runs the Desktop-owned Web Remote without opening the editor UI.
///
/// The same `or_app` binary, Rust core, storage and assistant service as the
/// desktop window; it only starts the embedded surface and stays alive so the
/// host's relay can point a phone at it.
Future<void> _startHeadlessWeb() async {
  WidgetsFlutterBinding.ensureInitialized();
  try {
    await rust.RustLib.init(externalLibrary: bundledMacosRustLibrary());
  } catch (error, stack) {
    debugPrint('Opencut Reinforced could not start its Rust bridge: $error');
    debugPrint('$stack');
    stderr.writeln('or_app --headless-web: Rust bridge failed: $error');
    exit(1);
  }
  // One-time macOS data-root migration: the app process owns it (never a
  // read-only CLI verb); skipped when OR_DATA_ROOT names an isolated folder.
  try {
    rust.runStartupMigration();
  } catch (error) {
    debugPrint('Startup migration failed: $error');
  }
  // The headless host runs no Dart AssistantController, so install the agent
  // workspace here: the Assistant connects to the Rust service directly and
  // needs AGENTS.md / tools/or / project.json under the application-support
  // folder (not $HOME) before the harness starts.
  try {
    await installAgentWorkspaceInAppSupport();
  } catch (error) {
    debugPrint('Could not install the agent workspace: $error');
  }
  final envHost = Platform.environment['OR_WEB_BIND']?.trim() ?? '';
  final host = envHost.isEmpty ? '127.0.0.1' : envHost;
  final port =
      int.tryParse(Platform.environment['OR_WEB_PORT']?.trim() ?? '') ?? 8737;
  try {
    final state = await rust.startWebSurfaceDetached(host: host, port: port);
    stdout.writeln(
      'OR headless web listening on ${state.address ?? '$host:${state.port}'}',
    );
  } catch (error) {
    stderr.writeln(
      'or_app --headless-web: could not listen on $host:$port: $error',
    );
    exit(1);
  }
  await Completer<void>().future;
}

Future<void> _startApp() async {
  WidgetsFlutterBinding.ensureInitialized();
  ErrorWidget.builder = (details) {
    return Material(
      color: const Color(0xFF161616),
      child: Padding(
        padding: const EdgeInsets.all(12),
        child: Text(
          'This panel could not be displayed.\n${details.exceptionAsString()}',
          style: const TextStyle(
            color: Color(0xFFF5F5F5),
            fontSize: 12,
            height: 1.4,
          ),
        ),
      ),
    );
  };
  if (kIsWeb) startWebKeyboardInsetService();
  if (!kIsWeb) {
    final previous = FlutterError.onError;
    FlutterError.onError = (details) {
      _recordAppError(
        'FlutterError',
        details.exception,
        details.stack ?? StackTrace.current,
      );
      previous?.call(details);
    };
    PlatformDispatcher.instance.onError = (error, stack) {
      _recordAppError('Platform', error, stack);
      return false;
    };
  }
  // Flutter web builds its semantics tree only after something asks for it; a
  // browser-driven edit session needs it, or a remote operator (and any screen
  // reader) sees painted text with no targets. Asking here is idempotent and
  // costs nothing on desktop, where the tree is already on.
  if (kIsWeb) {
    SemanticsBinding.instance.ensureSemantics();
  }
  // A bridge that refuses to start used to leave a black window: the process was
  // alive, nothing was painted, and the only clue was one stderr line. Paint the
  // reason instead, so a packaged build can be diagnosed from its own window.
  try {
    // A browser has no core of its own; it drives the host's (see
    // docs/architecture/remote-web-shares-the-window.md).
    if (!kIsWeb) {
      await rust.RustLib.init(externalLibrary: bundledMacosRustLibrary());
      // One-time macOS data-root migration: only the application startup runs
      // it, never the `or` CLI. Skipped when OR_DATA_ROOT is set.
      try {
        rust.runStartupMigration();
      } catch (error) {
        debugPrint('Startup migration failed: $error');
      }
    }
  } catch (error, stack) {
    // `debugPrint`, not `stderr`: a browser has no stdio stream, and writing to one
    // threw `Unsupported operation: StdIOUtils._getStdioOutputStream` inside this very
    // catch block — which turned "the bridge did not start" into an uncaught error with
    // an empty message. Measured with scripts/run_browser_boot.sh on 2026-12-09.
    debugPrint('Opencut Reinforced could not start its Rust bridge: $error');
    debugPrint('$stack');
    runApp(OrStartupFailure(message: '$error'));
    return;
  }
  // The render device is opened once per process, so the stored backend
  // preference must reach Rust before the first preview. Failure is not fatal:
  // automatic selection still opens a device.
  try {
    final settings = await defaultEditorSettingsStore().load();
    // A browser has no render device to open and no backend to prefer, so it is not
    // asked: `setGraphicsPreference` describes this machine, and the page is not
    // running on it. Asking anyway threw, and the catch below then wrote to a stdio
    // stream a browser does not have.
    if (!kIsWeb) {
      await createCoreGateway().setGraphicsPreference(settings.graphicsBackend);
    }
  } catch (error) {
    debugPrint('Could not apply the graphics backend preference: $error');
  }
  runApp(OrApp(gateway: createCoreGateway()));
  PacingRecorder.install();
}

/// Shown when the native bridge cannot load, instead of an empty window.
class OrStartupFailure extends StatelessWidget {
  const OrStartupFailure({super.key, required this.message});

  final String message;

  @override
  Widget build(BuildContext context) {
    return MaterialApp(
      title: 'Opencut Reinforced',
      debugShowCheckedModeBanner: false,
      theme: OrTheme.dark,
      home: Scaffold(
        body: Padding(
          padding: const EdgeInsets.all(32),
          child: Column(
            crossAxisAlignment: CrossAxisAlignment.start,
            mainAxisAlignment: MainAxisAlignment.center,
            children: [
              const Text(
                'Opencut Reinforced could not start',
                key: ValueKey('startup-failure-title'),
                style: TextStyle(fontSize: 20, fontWeight: FontWeight.w600),
              ),
              const SizedBox(height: 12),
              const Text(
                'Its native editing engine did not load, so no project can be '
                'opened safely. The reason is below.',
              ),
              const SizedBox(height: 16),
              SelectableText(
                message,
                key: const ValueKey('startup-failure-message'),
                style: const TextStyle(fontFamily: 'monospace', fontSize: 12),
              ),
            ],
          ),
        ),
      ),
    );
  }
}

class OrApp extends StatelessWidget {
  const OrApp({
    super.key,
    required this.gateway,
    this.projectGateway,
    this.projectFilePicker,
    this.recentProjectStore,
    this.audioCleanupDirectory,
    this.editorSettingsStore,
    this.exportCapabilityCache,
    this.sessionStore,
    this.deliveryMemoryStore,
    this.deliveryProbe = deliveryLooksReusable,
    this.workspaceRoot,
    this.workspaceReader,
    this.catalogueLookup = catalogueEntryForFile,
    this.assistantController,
    this.resourceCenterService = const ResourceCenterService(),
  });

  /// Installs the speech runtime from the caption dialog when missing; see
  /// [AppShell.resourceCenterService]. Injectable for widget lanes.
  final ResourceCenterService resourceCenterService;

  /// The assistant the editor rail offers, when the caller owns one.
  ///
  /// Null means the shell builds its own, which is what the app does. A lane
  /// passes a controller whose conversation it ended itself, because whether the
  /// Inspector tab is offered depends on the assistant's state and a lane cannot
  /// wait for a real harness to start.
  final AssistantController? assistantController;

  /// Asks which catalogue entry a file's bytes are. See [AppShell.catalogueLookup].
  final Future<CatalogueMatch?> Function(String path) catalogueLookup;

  /// Finds the workspace folder a project belongs to. Null uses the real lookup.
  final String? Function(String projectPath)? workspaceRoot;

  /// Reads a workspace folder. Null uses the bridge.
  final Future<WorkspaceReadResult> Function(String root)? workspaceReader;

  final CoreGateway gateway;
  final ProjectGateway? projectGateway;
  final ProjectFilePicker? projectFilePicker;
  final RecentProjectStore? recentProjectStore;

  /// Where cleaned audio is written. Injectable so a test does not need a plugin.
  final Future<Directory> Function()? audioCleanupDirectory;

  /// Where editor preferences live. Injectable so a test controls which mode
  /// the export dialog and the editor open in.
  final EditorSettingsStore? editorSettingsStore;

  /// What this build can export. Injectable so a test can describe a package
  /// with no H.264 encoder without a real engine.
  final ExportCapabilityCache? exportCapabilityCache;

  /// Where the window remembers its open tabs. Injectable so a test restores a
  /// workspace without a plugin.
  final SessionStore? sessionStore;

  /// Where a project's last delivered sequence folder is remembered. Injectable so
  /// a test does not read the developer's own support directory.
  final DeliveryMemoryStore? deliveryMemoryStore;

  /// Whether a remembered delivery folder still looks like one. Injectable for the
  /// same reason as the store.
  final Future<bool> Function(String path) deliveryProbe;

  @override
  Widget build(BuildContext context) {
    return MaterialApp(
      title: 'Opencut Reinforced',
      debugShowCheckedModeBanner: false,
      theme: OrTheme.dark,
      builder: (context, child) =>
          WebViewportDebugOverlay(child: child ?? const SizedBox.shrink()),
      home: AppShell(
        gateway: gateway,
        projectGateway: projectGateway ?? createProjectGateway(),
        projectFilePicker:
            projectFilePicker ?? createDefaultProjectFilePicker(),
        recentProjectStore: recentProjectStore ?? defaultRecentProjectStore(),
        audioCleanupDirectory: audioCleanupDirectory,
        editorSettingsStore: editorSettingsStore,
        exportCapabilityCache: exportCapabilityCache,
        sessionStore: sessionStore,
        deliveryMemoryStore: deliveryMemoryStore,
        deliveryProbe: deliveryProbe,
        workspaceRoot: workspaceRoot ?? workspaceForProjectPath,
        workspaceReader: workspaceReader ?? readWorkspaceFromBridge,
        // A host started by hand (a headless test host, an agent run) names the
        // project on the command line instead of depending on whatever the
        // window last had. A browser has no environment and no core of its own.
        initialProjectPath: kIsWeb
            ? null
            : Platform.environment['OR_OPEN_PROJECT'],
        catalogueLookup: catalogueLookup,
        assistantController: assistantController,
        resourceCenterService: resourceCenterService,
      ),
    );
  }
}
