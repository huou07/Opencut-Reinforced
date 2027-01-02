import 'dart:async';
import 'dart:convert';

import 'package:flutter/material.dart';
import 'package:flutter/services.dart';
import 'package:or_app_bridge/or_app_bridge.dart' as rust;

import '../design/or_colors.dart';
import '../design/or_spacing.dart';
import '../design/or_typography.dart';
import '../support/host_platform.dart';
import '../widgets/or_widgets.dart';
import 'companion_remote_stub.dart'
    if (dart.library.js_interop) 'companion_remote_web.dart'
    as companion_remote;
import 'companion_setup.dart';
import 'resource_center.dart';

/// One external program as this screen shows it.
///
/// The panel maps the bridge view into this small value type so a widget test
/// can describe a machine without a Rust process, and so a screen never reads
/// a generated class directly.
class CompanionTool {
  const CompanionTool({
    required this.id,
    required this.name,
    required this.category,
    required this.summary,
    required this.benefit,
    required this.license,
    required this.licenseNote,
    required this.homepage,
    required this.installPage,
    required this.installCommand,
    required this.installNote,
    required this.sizeHint,
    required this.runtime,
    required this.outputs,
    required this.projectScoped,
    required this.removeHint,
    required this.updateHint,
    required this.state,
    required this.version,
    required this.detail,
    required this.launchable,
    this.jobLabel,
    this.jobInputLabel,
    this.jobInputExtensions = const <String>[],
  });

  factory CompanionTool.fromBridge(rust.ExternalToolView view) {
    return CompanionTool(
      id: view.id,
      name: view.name,
      category: view.category,
      summary: view.summary,
      benefit: view.benefit,
      license: view.license,
      licenseNote: view.licenseNote,
      homepage: view.homepage,
      installPage: view.installPage,
      installCommand: view.installCommand,
      installNote: view.installNote,
      sizeHint: view.sizeHint,
      runtime: view.runtime,
      outputs: view.outputs,
      projectScoped: view.projectScoped,
      removeHint: view.removeHint,
      updateHint: view.updateHint,
      state: view.state,
      version: view.version,
      detail: view.detail,
      launchable: view.launchable,
      jobLabel: view.jobLabel,
      jobInputLabel: view.jobInputLabel,
      jobInputExtensions: view.jobInputExtensions,
    );
  }

  factory CompanionTool.fromJson(Map<String, Object?> json) {
    String text(String key) {
      final value = json[key];
      return value is String ? value : '';
    }

    String? optional(String key) {
      final value = json[key];
      return value is String && value.isNotEmpty ? value : null;
    }

    return CompanionTool(
      id: text('id'),
      name: text('name'),
      category: text('category'),
      summary: text('summary'),
      benefit: text('benefit'),
      license: text('license'),
      licenseNote: optional('license_note'),
      homepage: text('homepage'),
      installPage: text('install_page'),
      installCommand: optional('install_command'),
      installNote: optional('install_note'),
      sizeHint: text('size_hint'),
      runtime: text('runtime'),
      outputs: [
        if (json['outputs'] is List)
          for (final item in json['outputs']! as List)
            if (item is String) item,
      ],
      projectScoped: json['project_scoped'] == true,
      removeHint: text('remove_hint'),
      updateHint: text('update_hint'),
      state: text('state').isEmpty ? 'missing' : text('state'),
      version: optional('version'),
      detail: text('detail'),
      launchable: json['launchable'] == true,
      jobLabel: optional('job_label'),
      jobInputLabel: optional('job_input_label'),
      jobInputExtensions: [
        if (json['job_input_extensions'] is List)
          for (final item in json['job_input_extensions']! as List)
            if (item is String) item,
      ],
    );
  }

  final String id;
  final String name;
  final String category;
  final String summary;
  final String benefit;
  final String license;
  final String? licenseNote;
  final String homepage;
  final String installPage;
  final String? installCommand;
  final String? installNote;
  final String sizeHint;
  final String runtime;
  final List<String> outputs;
  final bool projectScoped;
  final String removeHint;
  final String updateHint;

  /// `ready`, `missing`, `failed` or `unsupported`.
  final String state;
  final String? version;
  final String detail;
  final bool launchable;

  /// The one-click job this tool offers, when it has one.
  final String? jobLabel;

  /// The file that job cannot start without, when it needs one.
  final String? jobInputLabel;

  /// Extensions the file dialog offers for that file; empty means any file.
  final List<String> jobInputExtensions;

  bool get ready => state == 'ready';

  /// True when starting this job has to ask for a file first.
  bool get jobNeedsInput => jobLabel != null && jobInputLabel != null;
}

/// Loads the catalog and its probe results.
typedef CompanionToolLoader = Future<List<CompanionTool>> Function();

/// Re-probes one tool.
typedef CompanionToolChecker = Future<CompanionTool> Function(String id);

/// Opens a companion window and returns what happened.
typedef CompanionToolLauncher = Future<String> Function(String id);

/// Opens an https page in the system browser.
typedef CompanionPageOpener = Future<void> Function(String url);

Future<List<CompanionTool>> loadCompanionTools() async {
  if (HostPlatform.current().isWeb) {
    final tools = await companion_remote.fetchCompanionTools();
    return tools.map(CompanionTool.fromJson).toList();
  }
  final tools = await rust.listExternalTools();
  return tools.map(CompanionTool.fromBridge).toList();
}

Future<CompanionTool> checkCompanionTool(String id) async {
  if (HostPlatform.current().isWeb) {
    return CompanionTool.fromJson(
      await companion_remote.checkCompanionTool(id),
    );
  }
  return CompanionTool.fromBridge(await rust.checkExternalTool(id: id));
}

Future<String> launchCompanionTool(String id) async {
  if (HostPlatform.current().isWeb) {
    final result = await companion_remote.launchCompanionTool(id);
    final detail = result['detail'];
    return detail is String ? detail : '';
  }
  final result = await rust.launchExternalTool(id: id);
  return result.detail;
}

/// One background run of a companion, as the panel shows it.
///
/// The record lives in Rust and both the panel and `or tools status` read it,
/// so this type is only the screen's copy: a job started from a terminal shows
/// up in the panel, and a job started here is visible to the CLI.
class CompanionRunState {
  const CompanionRunState({
    required this.running,
    required this.pid,
    required this.elapsedSeconds,
    required this.exitCode,
    required this.lastLine,
    required this.detail,
    this.output,
  });

  factory CompanionRunState.fromBridge(rust.CompanionRunView view) {
    return CompanionRunState(
      running: view.running,
      pid: view.pid,
      elapsedSeconds: view.elapsedSeconds.toInt(),
      exitCode: view.exitCode,
      lastLine: view.lastLine,
      detail: view.detail,
      output: view.output,
    );
  }

  factory CompanionRunState.fromJson(Map<String, Object?> json) {
    String text(String key) {
      final value = json[key];
      return value is String ? value : '';
    }

    final seconds = json['elapsed_seconds'];
    final exitCode = json['exit_code'];
    final output = json['output'];
    return CompanionRunState(
      running: json['running'] == true,
      pid: json['pid'] is num ? (json['pid']! as num).toInt() : 0,
      elapsedSeconds: seconds is num ? seconds.toInt() : 0,
      exitCode: exitCode is num ? exitCode.toInt() : null,
      lastLine: text('last_line'),
      detail: text('detail'),
      output: output is String ? output : null,
    );
  }

  final bool running;
  final int pid;
  final int elapsedSeconds;
  final int? exitCode;
  final String lastLine;
  final String detail;
  final String? output;
}

/// Reads every recorded run, keyed by tool id.
typedef CompanionRunLoader = Future<Map<String, CompanionRunState>> Function();

/// Starts a tool's one-click job in the background.
typedef CompanionRunStarter = Future<CompanionRunState> Function(String id);

/// Starts a job that needs one file, with the file the person picked.
typedef CompanionJobWithInputStarter = Future<CompanionRunState> Function(
  String id,
  String inputPath,
);

/// Asks the person for the one file a job needs.
typedef CompanionInputPicker = Future<String?> Function(CompanionTool tool);

/// What a person chose about a file that holds more than one thing to draw.
///
/// A `.riv` can carry four artboards and, on each, both an animation and a state machine.
/// The panel asks; this says what the answer was. Empty fields mean "whatever the file
/// opens with", which is what the catalog's own arguments already do.
class CompanionJobChoice {
  const CompanionJobChoice({this.artboard, this.stateMachine, this.animation});

  final String? artboard;
  final String? stateMachine;
  final String? animation;

  bool get isDefault =>
      artboard == null && stateMachine == null && animation == null;
}

/// Expected to become `CompanionJobWithChoiceStarter`.
typedef CompanionJobWithChoiceStarter = Future<CompanionRunState> Function(
  String id,
  String inputPath,
  CompanionJobChoice choice,
);

/// Asks the tool what the chosen file holds, when the tool can say.
///
/// Injected like every other call so a lane can answer without a real helper, and
/// nullable so a panel with no channel still reports a job rather than failing to start
/// one.
typedef CompanionInputDescriber = Future<String?> Function(
  String id,
  String inputPath,
);

/// Stops whatever that tool is running.
typedef CompanionRunStopper = Future<CompanionRunState> Function(String id);

Future<Map<String, CompanionRunState>> loadCompanionRuns() async {
  if (HostPlatform.current().isWeb) {
    final runs = await companion_remote.fetchCompanionRuns();
    return {
      for (final run in runs)
        if (run['id'] is String && (run['id']! as String).isNotEmpty)
          run['id']! as String: CompanionRunState.fromJson(run),
    };
  }
  final runs = await rust.companionRuns();
  return {for (final run in runs) run.id: CompanionRunState.fromBridge(run)};
}

/// Asks the tool what the file it is about to render holds, when it can answer.
///
/// A format that carries several things to draw makes "start" ambiguous, and the answer
/// is shown before the job runs rather than after. `null` means the tool cannot describe
/// its input, which is not a failure.
Future<String?> describeCompanionInput(String id, String inputPath) async {
  if (HostPlatform.current().isWeb) {
    return companion_remote.describeCompanionInput(id, inputPath);
  }
  return rust.describeCompanionInput(id: id, inputPath: inputPath);
}

/// Starts a job with the file the person picked and what they chose about it.
Future<CompanionRunState> startCompanionJobWithChoices(
  String id,
  String inputPath,
  CompanionJobChoice choice,
) async {
  if (HostPlatform.current().isWeb) {
    return CompanionRunState.fromJson(
      await companion_remote.startCompanionJob(
        id,
        inputPath: inputPath,
        artboard: choice.artboard,
        stateMachine: choice.stateMachine,
        animation: choice.animation,
      ),
    );
  }
  return CompanionRunState.fromBridge(
    await rust.startCompanionJobWithChoices(
      id: id,
      inputPath: inputPath,
      artboard: choice.artboard,
      stateMachine: choice.stateMachine,
      animation: choice.animation,
    ),
  );
}

Future<CompanionRunState> startCompanionJob(String id) async {
  if (HostPlatform.current().isWeb) {
    return CompanionRunState.fromJson(
      await companion_remote.startCompanionJob(id),
    );
  }
  return CompanionRunState.fromBridge(await rust.startCompanionJob(id: id));
}

Future<CompanionRunState> startCompanionJobWithInput(
  String id,
  String inputPath,
) async {
  if (HostPlatform.current().isWeb) {
    return CompanionRunState.fromJson(
      await companion_remote.startCompanionJob(id, inputPath: inputPath),
    );
  }
  return CompanionRunState.fromBridge(
    await rust.startCompanionJobWithInput(id: id, inputPath: inputPath),
  );
}

Future<CompanionRunState> stopCompanionJob(String id) async {
  if (HostPlatform.current().isWeb) {
    return CompanionRunState.fromJson(
      await companion_remote.stopCompanionJob(id),
    );
  }
  return CompanionRunState.fromBridge(await rust.stopCompanionJob(id: id));
}

/// Settings surface for programs OR uses but does not own.
///
/// It answers four questions per tool before a person commits to anything:
/// what it is for, what it costs in space and licence, whether this machine
/// can actually run it, and how to remove it. Installing is never automatic:
/// the exact command and the official page are shown, and the person chooses.
class ExternalToolsPanel extends StatefulWidget {
  const ExternalToolsPanel({
    super.key,
    this.loader = loadCompanionTools,
    this.checker = checkCompanionTool,
    this.launcher = launchCompanionTool,
    this.opener,
    this.runLoader = loadCompanionRuns,
    this.runStarter = startCompanionJob,
    this.runStarterWithInput = startCompanionJobWithInput,
    this.runStarterWithChoice = startCompanionJobWithChoices,
    this.inputDescriber = describeCompanionInput,
    this.runStopper = stopCompanionJob,
    this.pickJobInput,
    this.onJobOutput,
  });

  /// Called once when a job started here finishes and wrote a file.
  ///
  /// The 3D and motion workflows need the result beside the project rather than
  /// only named as a path in this panel, so the surrounding window can import
  /// it and place it on the timeline.
  final Future<void> Function(String path)? onJobOutput;

  final CompanionToolLoader loader;
  final CompanionToolChecker checker;
  final CompanionToolLauncher launcher;
  final CompanionPageOpener? opener;
  final CompanionRunLoader runLoader;
  final CompanionRunStarter runStarter;
  final CompanionJobWithInputStarter runStarterWithInput;

  /// Starts a job that needs a file AND a choice about it.
  final CompanionJobWithChoiceStarter? runStarterWithChoice;

  /// Asks the tool what the picked file holds; null when this window cannot ask.
  final CompanionInputDescriber? inputDescriber;
  final CompanionRunStopper runStopper;

  /// The file dialog for a job that cannot run without one. Null when the
  /// surrounding screen has no picker, and then the row says so instead of
  /// offering a button that cannot finish.
  final CompanionInputPicker? pickJobInput;

  @override
  State<ExternalToolsPanel> createState() => _ExternalToolsPanelState();
}

class _ExternalToolsPanelState extends State<ExternalToolsPanel> {
  late Future<List<CompanionTool>> _tools;
  final Set<String> _checking = <String>{};
  final Set<String> _settingUp = <String>{};
  final Map<String, List<String>> _setupOutput = <String, List<String>>{};
  String? _expanded;
  String? _error;
  Map<String, CompanionRunState> _runs = <String, CompanionRunState>{};
  final Set<String> _runBusy = <String>{};
  final Set<String> _startedHere = <String>{};
  final Map<String, String> _importedOutputs = <String, String>{};

  /// What the last file chosen for a tool held, by tool id.
  final Map<String, String> _described = <String, String>{};
  Timer? _poll;

  @override
  void initState() {
    super.initState();
    _tools = widget.loader();
    _refreshRuns();
  }

  @override
  void dispose() {
    _poll?.cancel();
    super.dispose();
  }

  /// Reads the recorded runs and keeps a slow clock on them while one is live.
  ///
  /// The record is Rust's, not the panel's: a job started by `or tools start`
  /// appears here, and a panel that is closed does not stop the job.
  Future<void> _refreshRuns() async {
    try {
      final runs = await widget.runLoader();
      if (!mounted) return;
      setState(() => _runs = runs);
      _notifyOutputs(runs);
      _watchForRunning(runs.values.any((run) => run.running));
    } catch (_) {
      // A run record that cannot be read is not a reason to hide the catalog:
      // the rows still show install state, which is what the screen is for.
      _watchForRunning(false);
    }
  }

  void _notifyOutputs(Map<String, CompanionRunState> runs) {
    final onOutput = widget.onJobOutput;
    if (onOutput == null) return;
    for (final entry in runs.entries) {
      if (!_startedHere.contains(entry.key)) continue;
      final run = entry.value;
      final output = run.output;
      if (run.running || output == null || output.isEmpty) continue;
      if (_importedOutputs[entry.key] == output) continue;
      _importedOutputs[entry.key] = output;
      unawaited(onOutput(output).catchError((Object _) {}));
    }
  }

  void _watchForRunning(bool running) {
    if (running) {
      _poll ??= Timer.periodic(
        const Duration(seconds: 1),
        (_) => _refreshRuns(),
      );
    } else {
      _poll?.cancel();
      _poll = null;
    }
  }

  /// What a described file offers, read as the helper prints it.
  ///
  /// The shape is the program's own JSON, so this reads the two arrays it needs and
  /// treats anything else as "nothing to choose". Parsing it here rather than in Rust
  /// keeps the choice in the layer that asks the person: a program that grows a field
  /// must not require a change to the engine.
  static List<String> _names(dynamic value) {
    if (value is! List) return const <String>[];
    return [
      for (final entry in value)
        if (entry is String && entry.isNotEmpty) entry,
    ];
  }

  /// Asks which artboard, and which way to advance it, when the file offers a choice.
  ///
  /// A file with ONE artboard and nothing else to pick is started without a dialog, so
  /// the common case does not grow a step. `null` means the person backed out.
  Future<CompanionJobChoice?> _askChoice(
    CompanionTool tool,
    String described,
    String inputPath,
  ) async {
    dynamic parsed;
    try {
      parsed = jsonDecode(described);
    } on FormatException {
      return const CompanionJobChoice();
    }
    final artboards = parsed is Map ? parsed['artboards'] : null;
    if (artboards is! List || artboards.isEmpty) {
      return const CompanionJobChoice();
    }
    // One artboard is not a choice; a file with several is.
    final first = artboards.first;
    if (artboards.length == 1 && first is Map) {
      final names = _names(first['state_machines']);
      if (names.length <= 1) return const CompanionJobChoice();
    }
    if (!mounted) return null;
    return showDialog<CompanionJobChoice>(
      context: context,
      builder: (context) => _JobChoiceDialog(
        tool: tool,
        artboards: artboards,
        inputPath: inputPath,
      ),
    );
  }

  Future<void> _startJob(CompanionTool tool) async {
    if (_runBusy.contains(tool.id)) return;
    // A renderer needs the animation it should render: the dialog is part of
    // starting the job, so the button is the whole flow and no path is typed.
    String? inputPath;
    CompanionJobChoice? chosen;
    if (tool.jobNeedsInput) {
      final pick = widget.pickJobInput;
      if (pick == null) {
        setState(
          () => _error =
              '${tool.name} needs a ${tool.jobInputLabel} file, and this '
              'window has no file dialog to ask for one.',
        );
        return;
      }
      inputPath = await pick(tool);
      // A cancelled dialog is not an error: nothing was asked to happen.
      if (inputPath == null || inputPath.isEmpty || !mounted) return;
      // What the file HOLDS, before the render rather than after it. A format that
      // carries several artboards, or both an animation and a state machine, cannot be
      // rendered "as the default" without choosing one on the person's behalf.
      final describe = widget.inputDescriber;
      if (describe != null) {
        try {
          final described = await describe(tool.id, inputPath);
          if (described != null && described.isNotEmpty && mounted) {
            setState(() => _described[tool.id] = described);
            final choice = await _askChoice(tool, described, inputPath);
            if (choice == null) return;
            chosen = choice;
          }
        } catch (error) {
          // A tool that cannot answer is not a tool that cannot render; the job still
          // runs, and the panel says why it has nothing to show.
          if (mounted) {
            setState(() => _described[tool.id] = 'could not be read: $error');
          }
        }
      }
    }
    setState(() => _runBusy.add(tool.id));
    try {
      final starter = widget.runStarterWithChoice;
      final run = inputPath == null
          ? await widget.runStarter(tool.id)
          : starter != null && chosen != null
          ? await starter(tool.id, inputPath, chosen)
          : await widget.runStarterWithInput(tool.id, inputPath);
      if (!mounted) return;
      _startedHere.add(tool.id);
      setState(() => _runs = {..._runs, tool.id: run});
      _notify('${tool.name}: ${run.detail}');
      _watchForRunning(true);
    } catch (error) {
      if (mounted) {
        setState(() => _error = '${tool.name} could not start: $error');
      }
    } finally {
      if (mounted) setState(() => _runBusy.remove(tool.id));
    }
  }

  Future<void> _stopJob(CompanionTool tool) async {
    if (_runBusy.contains(tool.id)) return;
    setState(() => _runBusy.add(tool.id));
    try {
      final run = await widget.runStopper(tool.id);
      if (!mounted) return;
      setState(() => _runs = {..._runs, tool.id: run});
      _notify('${tool.name}: ${run.detail}');
      _watchForRunning(run.running);
    } catch (error) {
      if (mounted) {
        setState(() => _error = '${tool.name} could not stop: $error');
      }
    } finally {
      if (mounted) setState(() => _runBusy.remove(tool.id));
    }
  }

  void _reload() {
    setState(() {
      _error = null;
      _tools = widget.loader();
    });
  }

  Future<void> _check(CompanionTool tool) async {
    if (_checking.contains(tool.id)) return;
    setState(() => _checking.add(tool.id));
    try {
      final updated = await widget.checker(tool.id);
      if (!mounted) return;
      setState(() {
        _tools = _replace(updated);
      });
    } catch (error) {
      if (mounted) {
        setState(() => _error = 'That check could not finish: $error');
      }
    } finally {
      if (mounted) setState(() => _checking.remove(tool.id));
    }
  }

  /// Runs the tool's own setup (or removal) command in the app.
  ///
  /// The command is the one the panel shows, so what runs here and what the
  /// instructions say cannot drift apart. Output is streamed into the row and
  /// a successful run re-checks the tool, so the state on screen is the state
  /// the probe found rather than an assumption that it worked.
  Future<void> _runSetup(CompanionTool tool, {required bool remove}) async {
    if (_settingUp.contains(tool.id)) return;
    if (HostPlatform.current().isWeb) {
      setState(() {
        _settingUp.add(tool.id);
        _setupOutput[tool.id] = <String>[];
      });
      try {
        final result = await companion_remote.runCompanionSetup(
          tool.id,
          remove: remove,
        );
        if (!mounted) return;
        final output = result['output'];
        setState(() {
          if (output is String && output.isNotEmpty) {
            _setupOutput[tool.id] = output.split('\n');
          }
        });
        final summary = result['summary'];
        _notify(
          summary is String && summary.isNotEmpty ? summary : 'Setup finished.',
        );
        if (result['succeeded'] == true) await _check(tool);
      } catch (error) {
        if (mounted) _notify('Setup failed: $error');
      } finally {
        if (mounted) setState(() => _settingUp.remove(tool.id));
      }
      return;
    }
    final directory = tool.projectScoped
        ? (await CompanionSetup.companionDirectory(tool.id)).path
        : null;
    final command = remove
        ? CompanionSetup.removalFor(
            tool.installCommand,
            projectScoped: tool.projectScoped,
            directory: directory,
          )
        : tool.projectScoped
        ? CompanionSetup.projectScopedInstall(tool.installCommand, directory!)
        : tool.installCommand;
    if (command == null) return;
    setState(() {
      _settingUp.add(tool.id);
      _setupOutput[tool.id] = <String>[];
    });
    final result = await const CompanionSetup().run(
      command,
      onLine: (line) {
        if (!mounted) return;
        setState(() => (_setupOutput[tool.id] ??= <String>[]).add(line));
      },
    );
    if (!mounted) return;
    setState(() => _settingUp.remove(tool.id));
    _notify(result.summary);
    // npm takes the package out but leaves the folder it was told to use, and
    // that folder belongs to this app alone: removing it is what makes the
    // row's "Uninstall removes that folder install" true instead of tidy-sounding.
    if (remove && tool.projectScoped && directory != null && result.succeeded) {
      try {
        await CompanionSetup.removeCompanionDirectory(directory);
      } on Object {
        // npm already removed what it installed; a leftover empty folder is a
        // smaller problem than a failed removal reported as a failure.
      }
    }
    if (result.succeeded) await _check(tool);
  }

  Future<List<CompanionTool>> _replace(CompanionTool updated) async {
    final current = await _tools;
    return [
      for (final tool in current)
        if (tool.id == updated.id) updated else tool,
    ];
  }

  Future<void> _launch(CompanionTool tool) async {
    try {
      final detail = await widget.launcher(tool.id);
      if (!mounted) return;
      _notify(detail);
    } catch (error) {
      if (mounted) _notify('$error');
    }
  }

  Future<void> _openPage(String url) async {
    try {
      final opener = widget.opener;
      if (opener != null) {
        await opener(url);
      } else {
        await const ResourceCenterService().openUrl(url);
      }
    } catch (error) {
      if (mounted) _notify('The page could not be opened: $error');
    }
  }

  Future<void> _copy(String text, String what) async {
    await Clipboard.setData(ClipboardData(text: text));
    if (mounted) _notify('$what copied.');
  }

  void _notify(String message) {
    if (!mounted) return;
    OrSnackBar.show(context, message);
  }

  @override
  Widget build(BuildContext context) {
    return OrPanel(
      key: const ValueKey('settings-companion-tools'),
      title: 'Companion tools',
      trailing: const OrBadge('Optional'),
      child: FutureBuilder<List<CompanionTool>>(
        future: _tools,
        builder: (context, snapshot) {
          if (snapshot.connectionState != ConnectionState.done) {
            return const _Loading();
          }
          if (snapshot.hasError) {
            return _Failure(message: '${snapshot.error}', onRetry: _reload);
          }
          final tools = snapshot.data ?? const <CompanionTool>[];
          if (tools.isEmpty) {
            return const Text(
              'This build has no companion catalog.',
              style: TextStyle(color: OrColors.textMuted),
            );
          }
          final ready = tools.where((tool) => tool.ready).length;
          return Column(
            crossAxisAlignment: CrossAxisAlignment.stretch,
            children: [
              Text(
                'OR runs these as separate programs: it calls them, it does not '
                'copy them in. Nothing is downloaded or installed from this '
                'screen. Each row shows what the tool is for, its licence and '
                'the exact command, so you decide.',
                style: const TextStyle(
                  color: OrColors.textSecondary,
                  fontSize: OrType.metadataSize,
                  height: 1.4,
                ),
              ),
              const SizedBox(height: OrSpacing.x3),
              // The summary is a sentence and the button beside it has a label
              // of its own: measured 2026-12-07 at a 320-wide window with a 200 %
              // text setting this row drew `A RenderFlex overflowed by 731 pixels
              // on the right.`, and a `Flexible` around the count still left 2.9
              // px over, because the button cannot shrink. Below 460 px the button
              // goes UNDER the sentence: the count is what the panel is FOR.
              LayoutBuilder(
                builder: (context, rowConstraints) {
                  final summary = Text(
                    '$ready of ${tools.length} ready on this machine',
                    key: const ValueKey('companion-tools-summary'),
                    style: const TextStyle(
                      color: OrColors.textMuted,
                      fontSize: OrType.metadataCompactSize,
                    ),
                  );
                  final action = TextButton.icon(
                    key: const ValueKey('companion-tools-refresh'),
                    onPressed: _reload,
                    icon: const Icon(Icons.refresh, size: 16),
                    label: const Text('Check all'),
                  );
                  if (rowConstraints.maxWidth < 460) {
                    return Column(
                      crossAxisAlignment: CrossAxisAlignment.start,
                      children: [
                        summary,
                        const SizedBox(height: OrSpacing.x1),
                        action,
                      ],
                    );
                  }
                  return Row(
                    children: [
                      Expanded(child: summary),
                      const SizedBox(width: OrSpacing.x2),
                      action,
                    ],
                  );
                },
              ),
              if (_error != null) ...[
                const SizedBox(height: OrSpacing.x2),
                Text(
                  _error!,
                  key: const ValueKey('companion-tools-error'),
                  style: const TextStyle(
                    color: OrColors.warning,
                    fontSize: OrType.metadataCompactSize,
                  ),
                ),
              ],
              const SizedBox(height: OrSpacing.x2),
              for (final tool in tools) ...[
                _ToolRow(
                  tool: tool,
                  expanded: _expanded == tool.id,
                  checking: _checking.contains(tool.id),
                  settingUp: _settingUp.contains(tool.id),
                  setupOutput: _setupOutput[tool.id] ?? const <String>[],
                  // One action that applies, never two that contradict: set
                  // up while it is missing, uninstall while it is there.
                  onSetup: tool.installCommand == null || tool.ready
                      ? null
                      : () => _runSetup(tool, remove: false),
                  onRemove:
                      tool.ready &&
                          CompanionSetup.canRemove(
                            tool.installCommand,
                            projectScoped: tool.projectScoped,
                          )
                      ? () => _runSetup(tool, remove: true)
                      : null,
                  onToggle: () => setState(
                    () => _expanded = _expanded == tool.id ? null : tool.id,
                  ),
                  onCheck: () => _check(tool),
                  onLaunch: () => _launch(tool),
                  onInstall: () => _openPage(tool.installPage),
                  onHome: () => _openPage(tool.homepage),
                  onCopyInstall: tool.installCommand == null
                      ? null
                      : () => _copy(tool.installCommand!, 'Install command'),
                  onCopyRemove: () => _copy(tool.removeHint, 'Removal note'),
                  run: _runs[tool.id],
                  runBusy: _runBusy.contains(tool.id),
                  onStartJob: () => _startJob(tool),
                  described: _described[tool.id],
                  onStopJob: () => _stopJob(tool),
                ),
                if (tool != tools.last)
                  const Divider(height: 1, color: OrColors.border),
              ],
            ],
          );
        },
      ),
    );
  }
}

class _Loading extends StatelessWidget {
  const _Loading();

  @override
  Widget build(BuildContext context) {
    return const Row(
      children: [
        SizedBox.square(
          dimension: 16,
          child: CircularProgressIndicator(strokeWidth: 2),
        ),
        SizedBox(width: OrSpacing.x3),
        // Unbounded in a Row: at a 320-wide window with a 200 % text setting this
        // one sentence is wider than the panel, and the row said so with a stripe.
        Flexible(child: Text('Checking what this machine can run…')),
      ],
    );
  }
}

class _Failure extends StatelessWidget {
  const _Failure({required this.message, required this.onRetry});

  final String message;
  final VoidCallback onRetry;

  @override
  Widget build(BuildContext context) {
    return Column(
      crossAxisAlignment: CrossAxisAlignment.start,
      children: [
        Text(
          'The companion catalog could not be read.',
          style: const TextStyle(color: OrColors.text),
        ),
        const SizedBox(height: OrSpacing.x1),
        Text(
          message,
          style: const TextStyle(
            color: OrColors.textMuted,
            fontSize: OrType.metadataCompactSize,
          ),
        ),
        const SizedBox(height: OrSpacing.x2),
        OutlinedButton(onPressed: onRetry, child: const Text('Try again')),
      ],
    );
  }
}

/// Asks which artboard to draw and which way to advance it.
///
/// Deliberately two dropdowns and a Start: a file with four artboards is a question with
/// four answers, and the alternative — rendering the first one and saying nothing — is
/// how a person ends up exporting the wrong artboard and reading their own name in the
/// footer.
class _JobChoiceDialog extends StatefulWidget {
  const _JobChoiceDialog({
    required this.tool,
    required this.artboards,
    required this.inputPath,
  });

  final CompanionTool tool;
  final List<dynamic> artboards;
  final String inputPath;

  @override
  State<_JobChoiceDialog> createState() => _JobChoiceDialogState();
}

class _JobChoiceDialogState extends State<_JobChoiceDialog> {
  String? _artboard;
  String? _stateMachine;
  String? _animation;

  Map<String, dynamic> get _chosen {
    final name = _artboard;
    for (final entry in widget.artboards) {
      // Braces because the body is longer than the condition: the lint exists for the
      // case where a second statement is added under it and silently runs every time.
      if (entry is Map && entry['name'] == name) {
        return entry.cast<String, dynamic>();
      }
    }
    final first = widget.artboards.first;
    return first is Map ? first.cast<String, dynamic>() : <String, dynamic>{};
  }

  @override
  Widget build(BuildContext context) {
    final names = <String>[
      for (final entry in widget.artboards)
        if (entry is Map && entry['name'] is String) entry['name'] as String,
    ];
    final chosen = _chosen;
    final machines = _ExternalToolsPanelState._names(chosen['state_machines']);
    final animations = _ExternalToolsPanelState._names(chosen['animations']);
    return AlertDialog(
      scrollable: true,
      key: const ValueKey('job-choice-dialog'),
      title: Text('What should ${widget.tool.name} draw?'),
      content: Column(
        mainAxisSize: MainAxisSize.min,
        crossAxisAlignment: CrossAxisAlignment.stretch,
        children: [
          if (names.length > 1) ...[
            const Text('Artboard'),
            DropdownButton<String>(
              key: const ValueKey('job-choice-artboard'),
              value: _artboard ?? names.first,
              isExpanded: true,
              items: [
                for (final name in names)
                  DropdownMenuItem(value: name, child: Text(name)),
              ],
              onChanged: (value) => setState(() {
                _artboard = value;
                // The machines and animations belong to the artboard, so a new artboard
                // starts from ITS own defaults rather than from the old one's.
                _stateMachine = null;
                _animation = null;
              }),
            ),
          ],
          if (machines.length > 1) ...[
            const SizedBox(height: OrSpacing.x2),
            const Text('State machine'),
            DropdownButton<String>(
              key: const ValueKey('job-choice-state-machine'),
              value: _stateMachine ?? machines.first,
              isExpanded: true,
              items: [
                for (final name in machines)
                  DropdownMenuItem(value: name, child: Text(name)),
              ],
              onChanged: (value) => setState(() => _stateMachine = value),
            ),
          ],
          // A file that draws the same thing either way is not a question. The dialog
          // only offers what the file actually has.
          if (animations.isNotEmpty && machines.isEmpty) ...[
            const SizedBox(height: OrSpacing.x2),
            const Text('Animation'),
            DropdownButton<String>(
              key: const ValueKey('job-choice-animation'),
              value: _animation ?? animations.first,
              isExpanded: true,
              items: [
                for (final name in animations)
                  DropdownMenuItem(value: name, child: Text(name)),
              ],
              onChanged: (value) => setState(() => _animation = value),
            ),
          ],
        ],
      ),
      actions: [
        TextButton(
          key: const ValueKey('job-choice-cancel'),
          onPressed: () => Navigator.of(context).pop(),
          child: const Text('Cancel'),
        ),
        FilledButton(
          key: const ValueKey('job-choice-start'),
          onPressed: () => Navigator.of(context).pop(
            CompanionJobChoice(
              // Only send what was actually chosen: an unset field means "whatever the
              // file opens with", which is what the program already does.
              artboard: names.length > 1 ? (_artboard ?? names.first) : null,
              stateMachine: machines.length > 1
                  ? (_stateMachine ?? machines.first)
                  : null,
              animation: animations.isNotEmpty && machines.isEmpty
                  ? (_animation ?? animations.first)
                  : null,
            ),
          ),
          child: const Text('Render'),
        ),
      ],
    );
  }
}

class _ToolRow extends StatelessWidget {
  const _ToolRow({
    required this.tool,
    required this.expanded,
    required this.checking,
    required this.settingUp,
    required this.setupOutput,
    required this.onSetup,
    required this.onRemove,
    required this.onToggle,
    required this.onCheck,
    required this.onLaunch,
    required this.onInstall,
    required this.onHome,
    required this.onCopyInstall,
    required this.onCopyRemove,
    required this.run,
    required this.runBusy,
    required this.onStartJob,
    required this.onStopJob,
    required this.described,
  });

  final CompanionTool tool;
  final bool expanded;
  final bool checking;
  final bool settingUp;
  final List<String> setupOutput;
  final VoidCallback? onSetup;
  final VoidCallback? onRemove;
  final VoidCallback onToggle;
  final VoidCallback onCheck;
  final VoidCallback onLaunch;
  final VoidCallback onInstall;
  final VoidCallback onHome;
  final VoidCallback? onCopyInstall;
  final VoidCallback onCopyRemove;
  final CompanionRunState? run;
  final bool runBusy;

  /// What the last file chosen for this tool held, when the tool could say.
  final String? described;
  final VoidCallback onStartJob;
  final VoidCallback onStopJob;

  Color get _stateColor => switch (tool.state) {
    'ready' => OrColors.success,
    'failed' => OrColors.warning,
    _ => OrColors.textMuted,
  };

  String get _stateLabel => switch (tool.state) {
    // A tool in OR's own folder was installed by this app, so the label says
    // that and the version; "Ready" would suggest something on PATH.
    'ready' when tool.projectScoped =>
      tool.version == null ? 'Installed' : 'Installed · ${tool.version}',
    'ready' => tool.version == null ? 'Ready' : 'Ready · ${tool.version}',
    'failed' => 'Needs attention',
    'unsupported' => 'Not on this platform',
    'project_scoped' => 'Installed inside a project',
    _ => 'Not installed',
  };

  @override
  Widget build(BuildContext context) {
    return Column(
      crossAxisAlignment: CrossAxisAlignment.stretch,
      children: [
        InkWell(
          key: ValueKey('companion-tool-${tool.id}'),
          onTap: onToggle,
          borderRadius: BorderRadius.circular(OrRadii.control),
          child: ConstrainedBox(
            constraints: const BoxConstraints(minHeight: 52),
            child: Padding(
              padding: const EdgeInsets.symmetric(
                horizontal: OrSpacing.x2,
                vertical: OrSpacing.x2,
              ),
              child: Row(
                children: [
                  Container(
                    width: 8,
                    height: 8,
                    decoration: BoxDecoration(
                      color: _stateColor,
                      shape: BoxShape.circle,
                    ),
                  ),
                  const SizedBox(width: OrSpacing.x3),
                  Expanded(
                    child: Column(
                      crossAxisAlignment: CrossAxisAlignment.start,
                      children: [
                        // The name and the state word are two sentences on one
                        // line, and at a 200 % text setting the state alone is
                        // 77 px wider than the 176 px the row was given (measured
                        // 2026-12-07 at a 320-wide window). `Wrap` puts the state
                        // under the name when it does not fit, and both keep their
                        // whole word rather than being cut to an ellipsis.
                        Wrap(
                          spacing: OrSpacing.x2,
                          runSpacing: 2,
                          crossAxisAlignment: WrapCrossAlignment.center,
                          children: [
                            Text(tool.name, style: OrType.control),
                            Text(
                              _stateLabel,
                              key: ValueKey('companion-tool-${tool.id}-state'),
                              style: TextStyle(
                                color: _stateColor,
                                fontSize: OrType.tinySize,
                              ),
                            ),
                          ],
                        ),
                        const SizedBox(height: 2),
                        Text(
                          tool.summary,
                          maxLines: expanded ? 3 : 1,
                          overflow: TextOverflow.ellipsis,
                          style: const TextStyle(
                            color: OrColors.textSecondary,
                            fontSize: OrType.metadataCompactSize,
                          ),
                        ),
                      ],
                    ),
                  ),
                  const SizedBox(width: OrSpacing.x2),
                  if (checking)
                    const SizedBox.square(
                      dimension: 16,
                      child: CircularProgressIndicator(strokeWidth: 2),
                    )
                  // Per-row "check again" is a convenience: the panel's own
                  // "Check all" does the same thing for every row. Measured
                  // 2026-12-07 at a 320-wide window with a 200 % text setting the
                  // row still drew `A RenderFlex overflowed by 8.6 pixels on the
                  // right.` with the action button present, and this icon beside
                  // that button was what did not fit.
                  else if (MediaQuery.sizeOf(context).width >= 560)
                    IconButton(
                      key: ValueKey('companion-tool-${tool.id}-check'),
                      tooltip: 'Check again',
                      onPressed: onCheck,
                      icon: const Icon(Icons.refresh, size: 16),
                    ),
                  if (tool.launchable)
                    TextButton(
                      key: ValueKey('companion-tool-${tool.id}-open'),
                      onPressed: onLaunch,
                      child: const Text('Open'),
                    )
                  else if (!tool.ready)
                    TextButton(
                      key: ValueKey('companion-tool-${tool.id}-install'),
                      onPressed: onInstall,
                      child: const Text('Get it'),
                    ),
                  Icon(
                    expanded ? Icons.expand_less : Icons.expand_more,
                    size: 18,
                    color: OrColors.textMuted,
                  ),
                ],
              ),
            ),
          ),
        ),
        if (expanded) _details(context),
      ],
    );
  }

  Widget _details(BuildContext context) {
    return Container(
      margin: const EdgeInsets.only(left: OrSpacing.x5, bottom: OrSpacing.x3),
      padding: const EdgeInsets.all(OrSpacing.x3),
      decoration: BoxDecoration(
        color: OrColors.surface,
        borderRadius: BorderRadius.circular(OrRadii.card),
        border: Border.all(color: OrColors.border),
      ),
      child: Column(
        crossAxisAlignment: CrossAxisAlignment.start,
        children: [
          Text(
            tool.benefit,
            style: const TextStyle(
              color: OrColors.textSecondary,
              fontSize: OrType.metadataSize,
              height: 1.4,
            ),
          ),
          const SizedBox(height: OrSpacing.x3),
          Wrap(
            spacing: OrSpacing.x2,
            runSpacing: OrSpacing.x2,
            children: [
              OrBadge(tool.category),
              OrBadge('Licence: ${tool.license}'),
              OrBadge(tool.sizeHint),
              OrBadge(tool.runtime),
              if (tool.outputs.isNotEmpty)
                OrBadge('Gives back: ${tool.outputs.join(', ')}'),
            ],
          ),
          if (tool.licenseNote != null) ...[
            const SizedBox(height: OrSpacing.x2),
            Text(
              tool.licenseNote!,
              style: const TextStyle(
                color: OrColors.textMuted,
                fontSize: OrType.metadataCompactSize,
              ),
            ),
          ],
          if (tool.detail.isNotEmpty) ...[
            const SizedBox(height: OrSpacing.x3),
            Text(
              tool.detail,
              key: ValueKey('companion-tool-${tool.id}-detail'),
              style: const TextStyle(
                color: OrColors.textMuted,
                fontSize: OrType.metadataCompactSize,
              ),
            ),
          ],
          if (tool.installCommand != null) ...[
            const SizedBox(height: OrSpacing.x3),
            const Text('Install', style: OrType.control),
            const SizedBox(height: OrSpacing.x1),
            Row(
              children: [
                Expanded(
                  child: SelectableText(
                    tool.installCommand!,
                    style: const TextStyle(
                      fontFamily: 'monospace',
                      fontSize: OrType.metadataCompactSize,
                      color: OrColors.textSecondary,
                    ),
                  ),
                ),
                if (onCopyInstall != null)
                  IconButton(
                    tooltip: 'Copy install command',
                    onPressed: onCopyInstall,
                    icon: const Icon(Icons.copy, size: 16),
                  ),
              ],
            ),
            if (tool.installNote != null)
              Text(
                tool.installNote!,
                style: const TextStyle(
                  color: OrColors.textMuted,
                  fontSize: OrType.tinySize,
                ),
              ),
          ],
          if (tool.projectScoped) ...[
            const SizedBox(height: OrSpacing.x2),
            const Text(
              "Lives in OR's own folder rather than on PATH, so it is set up "
              'once and every project can use it. Uninstall removes that folder '
              'install; nothing else on this machine changes.',
              style: TextStyle(
                color: OrColors.textMuted,
                fontSize: OrType.tinySize,
              ),
            ),
          ],
          const SizedBox(height: OrSpacing.x3),
          Row(
            children: [
              if (onSetup != null)
                FilledButton(
                  key: ValueKey('companion-tool-${tool.id}-setup'),
                  onPressed: settingUp ? null : onSetup,
                  child: Text(
                    settingUp
                        ? 'Setting up…'
                        : tool.ready
                        ? 'Run setup again'
                        : 'Set up here',
                  ),
                ),
              if (onSetup != null) const SizedBox(width: OrSpacing.x2),
              if (settingUp)
                const SizedBox.square(
                  dimension: 16,
                  child: CircularProgressIndicator(strokeWidth: 2),
                )
              else if (onRemove != null)
                TextButton(
                  key: ValueKey('companion-tool-${tool.id}-remove'),
                  onPressed: onRemove,
                  child: const Text('Uninstall'),
                ),
            ],
          ),
          if (settingUp || setupOutput.isNotEmpty) ...[
            const SizedBox(height: OrSpacing.x2),
            Container(
              key: ValueKey('companion-tool-${tool.id}-setup-output'),
              width: double.infinity,
              padding: const EdgeInsets.all(OrSpacing.x2),
              constraints: const BoxConstraints(maxHeight: 120),
              decoration: BoxDecoration(
                color: OrColors.surface,
                borderRadius: BorderRadius.circular(OrRadii.control),
                border: Border.all(color: OrColors.border),
              ),
              child: SingleChildScrollView(
                child: SelectableText(
                  setupOutput.isEmpty
                      ? 'Running ${tool.installCommand ?? ''}…'
                      : setupOutput.join('\n'),
                  style: const TextStyle(
                    fontFamily: 'monospace',
                    fontSize: OrType.tinySize,
                    color: OrColors.textSecondary,
                  ),
                ),
              ),
            ),
          ],
          if (tool.jobLabel != null || run != null) ...[
            const SizedBox(height: OrSpacing.x3),
            const Text('Background run', style: OrType.control),
            const SizedBox(height: OrSpacing.x1),
            if (tool.jobLabel != null)
              Text(
                '${tool.jobLabel!}. It runs outside the window, keeps going when '
                'this panel closes, and stops when you ask it to.'
                '${tool.jobNeedsInput ? ' Starting asks for the ${tool.jobInputLabel} file it should use, and uses that file where it is.' : ''}',
                key: ValueKey('companion-tool-${tool.id}-job-label'),
                style: const TextStyle(
                  color: OrColors.textSecondary,
                  fontSize: OrType.metadataCompactSize,
                  height: 1.4,
                ),
              ),
            const SizedBox(height: OrSpacing.x2),
            Row(
              children: [
                if (run?.running ?? false)
                  OutlinedButton(
                    key: ValueKey('companion-tool-${tool.id}-job-stop'),
                    onPressed: runBusy ? null : onStopJob,
                    child: const Text('Stop'),
                  )
                else if (tool.ready && tool.jobLabel != null)
                  FilledButton(
                    key: ValueKey('companion-tool-${tool.id}-job-start'),
                    onPressed: runBusy ? null : onStartJob,
                    // The ellipsis is the promise that a dialog follows before
                    // anything runs; without it the button looks instant.
                    child: Text(
                      tool.jobNeedsInput
                          ? 'Choose a file and run…'
                          : 'Run in the background',
                    ),
                  ),
                if (runBusy) ...[
                  const SizedBox(width: OrSpacing.x2),
                  const SizedBox.square(
                    dimension: 16,
                    child: CircularProgressIndicator(strokeWidth: 2),
                  ),
                ],
              ],
            ),
            // What the last chosen file held. Shown whether or not the run has started,
            // because it is what tells a person whether the job would draw the artboard
            // they meant — and it stays after the run so the answer outlives the button.
            if (described != null) ...[
              const SizedBox(height: OrSpacing.x2),
              Text(
                described!,
                key: ValueKey('companion-tool-${tool.id}-described'),
                style: const TextStyle(
                  fontFamily: 'monospace',
                  fontSize: 11,
                  height: 1.4,
                ),
              ),
            ],
            if (run != null) ...[
              const SizedBox(height: OrSpacing.x2),
              Text(
                run!.detail,
                key: ValueKey('companion-tool-${tool.id}-job-state'),
                style: TextStyle(
                  color: run!.running ? OrColors.success : OrColors.textMuted,
                  fontSize: OrType.metadataCompactSize,
                ),
              ),
              if (run!.lastLine.isNotEmpty)
                Text(
                  'Last line: ${run!.lastLine}',
                  key: ValueKey('companion-tool-${tool.id}-job-last-line'),
                  maxLines: 2,
                  overflow: TextOverflow.ellipsis,
                  style: const TextStyle(
                    fontFamily: 'monospace',
                    fontSize: OrType.tinySize,
                    color: OrColors.textMuted,
                  ),
                ),
              if (run!.output != null)
                Text(
                  'Writes: ${run!.output}',
                  key: ValueKey('companion-tool-${tool.id}-job-output'),
                  style: const TextStyle(
                    fontFamily: 'monospace',
                    fontSize: OrType.tinySize,
                    color: OrColors.textMuted,
                  ),
                ),
            ],
          ],
          const SizedBox(height: OrSpacing.x2),
          Wrap(
            spacing: OrSpacing.x2,
            runSpacing: OrSpacing.x2,
            children: [
              OutlinedButton(
                key: ValueKey('companion-tool-${tool.id}-page'),
                onPressed: onInstall,
                child: const Text('Official download page'),
              ),
              OutlinedButton(
                key: ValueKey('companion-tool-${tool.id}-home'),
                onPressed: onHome,
                child: const Text('Project home'),
              ),
              OutlinedButton(
                onPressed: onCopyRemove,
                child: const Text('Copy removal steps'),
              ),
            ],
          ),
          const SizedBox(height: OrSpacing.x2),
          Text(
            'Update: ${tool.updateHint}',
            style: const TextStyle(
              color: OrColors.textMuted,
              fontSize: OrType.tinySize,
            ),
          ),
          Text(
            'Remove: ${tool.removeHint}',
            style: const TextStyle(
              color: OrColors.textMuted,
              fontSize: OrType.tinySize,
            ),
          ),
        ],
      ),
    );
  }
}
