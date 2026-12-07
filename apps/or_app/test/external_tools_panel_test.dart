import 'package:flutter/material.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:or_app/updates/external_tools_panel.dart';

CompanionTool _tool({
  String id = 'blender',
  String state = 'missing',
  String? version,
  bool launchable = false,
  bool projectScoped = false,
  String? installCommand = 'sudo apt install blender',
  String? jobLabel,
  String? jobInputLabel,
  List<String> jobInputExtensions = const <String>[],
  String summary = 'Build a 3D scene and render frames for the timeline.',
}) {
  return CompanionTool(
    id: id,
    name: 'Blender',
    category: '3D',
    summary: summary,
    benefit: '3D motion graphics without OR growing a renderer.',
    license: 'GPL-3.0-or-later',
    licenseNote: 'Run as a separate program; OR does not link GPL code.',
    homepage: 'https://www.blender.org',
    installPage: 'https://www.blender.org/download/',
    installCommand: installCommand,
    installNote: 'Large download.',
    sizeHint: 'about 350 MB',
    runtime: 'Native executable',
    outputs: const ['image sequence', 'video'],
    projectScoped: projectScoped,
    removeHint: 'sudo apt remove blender',
    updateHint: 'sudo apt upgrade blender',
    state: state,
    version: version,
    detail: 'blender: command not found',
    launchable: launchable,
    jobLabel: jobLabel,
    jobInputLabel: jobInputLabel,
    jobInputExtensions: jobInputExtensions,
  );
}

Widget _host({
  required List<CompanionTool> tools,
  Future<List<CompanionTool>> Function()? loader,
  Future<CompanionTool> Function(String)? checker,
  Future<String> Function(String)? launcher,
  Future<void> Function(String)? opener,
  CompanionRunLoader? runLoader,
  CompanionRunStarter? runStarter,
  CompanionJobWithInputStarter? runStarterWithInput,
  CompanionRunStopper? runStopper,
  CompanionInputPicker? pickJobInput,
  CompanionInputDescriber? inputDescriber,
  CompanionJobWithChoiceStarter? runStarterWithChoice,
}) {
  return MaterialApp(
    home: Scaffold(
      body: SingleChildScrollView(
        child: ExternalToolsPanel(
          loader: loader ?? () async => tools,
          checker: checker ?? (id) async => _tool(id: id),
          launcher: launcher ?? (id) async => 'opened',
          opener: opener ?? (url) async {},
          runLoader:
              runLoader ?? () async => const <String, CompanionRunState>{},
          runStarter:
              runStarter ??
              (id) async => const CompanionRunState(
                running: true,
                pid: 42,
                elapsedSeconds: 0,
                exitCode: null,
                lastLine: '',
                detail: 'Running for 0s as process 42.',
                output: null,
              ),
          runStarterWithInput:
              runStarterWithInput ??
              (id, inputPath) async => const CompanionRunState(
                running: true,
                pid: 43,
                elapsedSeconds: 0,
                exitCode: null,
                lastLine: '',
                detail: 'Running for 0s as process 43.',
                output: null,
              ),
          pickJobInput: pickJobInput,
          inputDescriber: inputDescriber,
          runStarterWithChoice: runStarterWithChoice,
          runStopper:
              runStopper ??
              (id) async => const CompanionRunState(
                running: false,
                pid: 42,
                elapsedSeconds: 3,
                exitCode: 255,
                lastLine: '',
                detail: 'Stopped after 3s.',
                output: null,
              ),
        ),
      ),
    ),
  );
}

void main() {
  testWidgets('a phone at 200 % text keeps the panel summary on screen', (
    tester,
  ) async {
    // The summary line is a sentence with a button beside it, and a `Text` in a
    // `Row` is unbounded. Measured 2026-12-07 at a 320-wide window with a 200 %
    // text setting: `A RenderFlex overflowed by 731 pixels on the right.` from
    // `external_tools_panel.dart:664` in a 286 px box — the count of what this
    // machine can run was drawn seven hundred pixels off its own panel, and
    // "Check all" went with it.
    tester.view.devicePixelRatio = 1;
    tester.view.physicalSize = const Size(320, 640);
    addTearDown(tester.view.reset);
    tester.platformDispatcher.textScaleFactorTestValue = 2;
    addTearDown(tester.platformDispatcher.clearTextScaleFactorTestValue);
    await tester.pumpWidget(
      _host(
        tools: [
          _tool(),
          _tool(id: 'ffmpeg', state: 'ready', version: '8.1'),
        ],
      ),
    );
    await tester.pumpAndSettle();
    expect(tester.takeException(), isNull);
    expect(
      find.byKey(const ValueKey('companion-tools-summary')),
      findsOneWidget,
    );
    expect(find.textContaining('ready on this machine'), findsOneWidget);
    expect(
      find.byKey(const ValueKey('companion-tools-refresh')),
      findsOneWidget,
    );
  });

  /// A COMPILED companion is a row like any other, and its job asks for its own file.
  ///
  /// The panel is data-driven: it lists whatever the catalog returns, so a sixth
  /// companion needs no screen change. What it does need is for the job flow to be
  /// reachable — a job that declares an input must open the picker with THAT job's
  /// extensions, not with an empty filter and not with another tool's. The Rive helper
  /// is the first companion whose program is a compiled binary rather than `node`, and
  /// the first whose file extension (`riv`) is unlike any other entry's, so it is the
  /// one that would expose a hard-coded list.
  testWidgets('a compiled companion asks for its own file before it renders', (
    tester,
  ) async {
    final rive = _tool(
      id: 'rive',
      state: 'ready',
      version: '0.1.830',
      projectScoped: true,
      installCommand: null,
      jobLabel: 'Render a Rive file to a WebM clip',
      jobInputLabel: 'Rive file',
      jobInputExtensions: const <String>['riv'],
      summary:
          'Draw a Rive artboard or state machine with the official runtime.',
    );
    final started = <String>[];
    final asked = <String>[];
    await tester.pumpWidget(
      _host(
        tools: <CompanionTool>[rive],
        pickJobInput: (tool) async {
          asked.add(tool.jobInputExtensions.join(','));
          return '/tmp/logo.riv';
        },
        runStarterWithInput: (id, path) async {
          started.add('$id:$path');
          return const CompanionRunState(
            running: true,
            pid: 44,
            elapsedSeconds: 0,
            exitCode: null,
            lastLine: '',
            detail: 'Running for 0s as process 44.',
            output: null,
          );
        },
      ),
    );
    await tester.pumpAndSettle();

    // The job controls are inside the expanded row.
    await tester.tap(find.byKey(const ValueKey('companion-tool-rive')));
    await tester.pumpAndSettle();
    final start = find.byKey(const ValueKey('companion-tool-rive-job-start'));
    await tester.ensureVisible(start);
    await tester.pump();
    await tester.tap(start);
    // The run polls once a second, so never settle while it is live.
    await tester.pump();
    await tester.pump(const Duration(milliseconds: 100));

    expect(
      asked,
      <String>['riv'],
      reason:
          'the dialog offers the file the CATALOG states, not a general one',
    );
    expect(started, <String>[
      'rive:/tmp/logo.riv',
    ], reason: 'the file the person picked is the file the job is given');
  });

  /// A file that holds more than one thing to draw is a CHOICE, and the panel says what
  /// the file holds before the job runs.
  ///
  /// A `.riv` can carry several artboards and, on each, both an animation and a state
  /// machine. Starting the job without saying so renders one of several answers on the
  /// person's behalf; the answer appears in the row, and it stays after the run so it
  /// outlives the button.
  testWidgets('a file that holds several things says what it holds', (
    tester,
  ) async {
    final rive = _tool(
      id: 'rive',
      state: 'ready',
      jobLabel: 'Render a Rive file to a WebM clip',
      jobInputLabel: 'Rive file',
      jobInputExtensions: const <String>['riv'],
    );
    String? askedFor;
    await tester.pumpWidget(
      _host(
        tools: <CompanionTool>[rive],
        pickJobInput: (_) async => '/media/logo.riv',
        inputDescriber: (id, path) async {
          askedFor = '$id:$path';
          return '{"artboards": [{"name": "Artboard 1"}]}';
        },
      ),
    );
    await tester.pumpAndSettle();
    await tester.tap(find.byKey(const ValueKey('companion-tool-rive')));
    await tester.pumpAndSettle();
    final start = find.byKey(const ValueKey('companion-tool-rive-job-start'));
    await tester.ensureVisible(start);
    await tester.pump();
    await tester.tap(start);
    await tester.pump();
    await tester.pump(const Duration(milliseconds: 100));

    expect(
      askedFor,
      'rive:/media/logo.riv',
      reason: 'the tool is asked about the file the person actually picked',
    );
    final shown = find.byKey(const ValueKey('companion-tool-rive-described'));
    expect(shown, findsOneWidget);
    expect(
      (tester.widget<Text>(shown)).data,
      contains('Artboard 1'),
      reason:
          'the row must show what the file holds, not merely that it was asked',
    );
  });

  /// A tool that cannot answer is not a tool that cannot render.
  ///
  /// The description is an extra fact, not a precondition: a helper that fails to
  /// describe its input still runs, and the row says why there is nothing to show
  /// instead of refusing to start.
  testWidgets('a tool that cannot describe its file still runs', (
    tester,
  ) async {
    final rive = _tool(
      id: 'rive',
      state: 'ready',
      jobLabel: 'Render a Rive file to a WebM clip',
      jobInputLabel: 'Rive file',
      jobInputExtensions: const <String>['riv'],
    );
    var started = 0;
    await tester.pumpWidget(
      _host(
        tools: <CompanionTool>[rive],
        pickJobInput: (_) async => '/media/logo.riv',
        inputDescriber: (id, path) async => throw StateError('cannot read'),
        runStarterWithInput: (id, path) async {
          started += 1;
          return const CompanionRunState(
            running: true,
            pid: 46,
            elapsedSeconds: 0,
            exitCode: null,
            lastLine: '',
            detail: 'Running for 0s as process 46.',
            output: null,
          );
        },
      ),
    );
    await tester.pumpAndSettle();
    await tester.tap(find.byKey(const ValueKey('companion-tool-rive')));
    await tester.pumpAndSettle();
    final start = find.byKey(const ValueKey('companion-tool-rive-job-start'));
    await tester.ensureVisible(start);
    await tester.pump();
    await tester.tap(start);
    await tester.pump();
    await tester.pump(const Duration(milliseconds: 100));

    expect(started, 1, reason: 'a failed description must not stop the job');
    final shown = find.byKey(const ValueKey('companion-tool-rive-described'));
    expect(shown, findsOneWidget);
    expect(
      (tester.widget<Text>(shown)).data,
      contains('could not be read'),
      reason: 'the person is told why there is nothing to show',
    );
  });

  /// A file with four artboards is a question with four answers, and the panel asks it.
  ///
  /// Rendering the first artboard and saying nothing is how a person exports the wrong
  /// one and only finds out in the output. The answer travels to the starter as a
  /// CHOICE, not as extra words on a command line.
  testWidgets('a file with several artboards is a choice, not a default', (
    tester,
  ) async {
    final rive = _tool(
      id: 'rive',
      state: 'ready',
      jobLabel: 'Render a Rive file to a WebM clip',
      jobInputLabel: 'Rive file',
      jobInputExtensions: const <String>['riv'],
    );
    CompanionJobChoice? chosen;
    await tester.pumpWidget(
      _host(
        tools: <CompanionTool>[rive],
        pickJobInput: (_) async => '/media/logo.riv',
        inputDescriber: (id, path) async =>
            '{"artboards": ['
            '{"name": "Artboard 3", "animations": ["Timeline 1"], '
            '"state_machines": ["State Machine 1"]},'
            '{"name": "base", "animations": ["Timeline 1"], '
            '"state_machines": ["State Machine 1"]}]}',
        runStarterWithChoice: (id, path, choice) async {
          chosen = choice;
          return const CompanionRunState(
            running: true,
            pid: 47,
            elapsedSeconds: 0,
            exitCode: null,
            lastLine: '',
            detail: 'Running for 0s as process 47.',
            output: null,
          );
        },
      ),
    );
    await tester.pumpAndSettle();
    await tester.tap(find.byKey(const ValueKey('companion-tool-rive')));
    await tester.pumpAndSettle();
    final start = find.byKey(const ValueKey('companion-tool-rive-job-start'));
    await tester.ensureVisible(start);
    await tester.pump();
    await tester.tap(start);
    await tester.pumpAndSettle();

    // The dialog appears because the file offers a choice.
    expect(find.byKey(const ValueKey('job-choice-dialog')), findsOneWidget);
    await tester.tap(find.byKey(const ValueKey('job-choice-artboard')));
    await tester.pumpAndSettle();
    await tester.tap(find.text('base').last);
    await tester.pumpAndSettle();
    await tester.tap(find.byKey(const ValueKey('job-choice-start')));
    await tester.pump();
    await tester.pump(const Duration(milliseconds: 100));

    expect(
      chosen?.artboard,
      'base',
      reason:
          'the artboard the person picked is the one the job is told to draw',
    );
  });

  /// Backing out of the choice starts nothing, and is not an error.
  testWidgets('backing out of the choice starts nothing', (tester) async {
    final rive = _tool(
      id: 'rive',
      state: 'ready',
      jobLabel: 'Render a Rive file to a WebM clip',
      jobInputLabel: 'Rive file',
      jobInputExtensions: const <String>['riv'],
    );
    var started = 0;
    await tester.pumpWidget(
      _host(
        tools: <CompanionTool>[rive],
        pickJobInput: (_) async => '/media/logo.riv',
        inputDescriber: (id, path) async =>
            '{"artboards": [{"name": "a"}, {"name": "b"}]}',
        runStarterWithChoice: (id, path, choice) async {
          started += 1;
          return const CompanionRunState(
            running: true,
            pid: 48,
            elapsedSeconds: 0,
            exitCode: null,
            lastLine: '',
            detail: 'Running for 0s as process 48.',
            output: null,
          );
        },
      ),
    );
    await tester.pumpAndSettle();
    await tester.tap(find.byKey(const ValueKey('companion-tool-rive')));
    await tester.pumpAndSettle();
    final start = find.byKey(const ValueKey('companion-tool-rive-job-start'));
    await tester.ensureVisible(start);
    await tester.pump();
    await tester.tap(start);
    await tester.pumpAndSettle();
    await tester.tap(find.byKey(const ValueKey('job-choice-cancel')));
    await tester.pumpAndSettle();
    expect(started, 0, reason: 'a cancelled choice is not a start');
  });

  testWidgets('a cancelled file dialog starts nothing and says nothing', (
    tester,
  ) async {
    final rive = _tool(
      id: 'rive',
      state: 'ready',
      jobLabel: 'Render a Rive file to a WebM clip',
      jobInputLabel: 'Rive file',
      jobInputExtensions: const <String>['riv'],
    );
    var started = 0;
    await tester.pumpWidget(
      _host(
        tools: <CompanionTool>[rive],
        pickJobInput: (_) async => null,
        runStarterWithInput: (id, path) async {
          started += 1;
          return const CompanionRunState(
            running: true,
            pid: 45,
            elapsedSeconds: 0,
            exitCode: null,
            lastLine: '',
            detail: 'Running for 0s as process 45.',
            output: null,
          );
        },
      ),
    );
    await tester.pumpAndSettle();
    await tester.tap(find.byKey(const ValueKey('companion-tool-rive')));
    await tester.pumpAndSettle();
    await tester.tap(
      find.byKey(const ValueKey('companion-tool-rive-job-start')),
    );
    await tester.pumpAndSettle();
    expect(started, 0, reason: 'backing out of the dialog is not a start');
  });

  testWidgets('a missing tool says so and shows what it is for', (
    tester,
  ) async {
    await tester.pumpWidget(_host(tools: [_tool()]));
    await tester.pumpAndSettle();

    expect(find.text('Blender'), findsOneWidget);
    expect(find.text('Not installed'), findsOneWidget);
    expect(find.text('0 of 1 ready on this machine'), findsOneWidget);
    expect(find.textContaining('Build a 3D scene'), findsOneWidget);
  });

  testWidgets('a ready tool offers Open and shows its version', (tester) async {
    await tester.pumpWidget(
      _host(
        tools: [_tool(state: 'ready', version: '4.3.2', launchable: true)],
      ),
    );
    await tester.pumpAndSettle();

    expect(find.text('Ready · 4.3.2'), findsOneWidget);
    expect(
      find.byKey(const ValueKey('companion-tool-blender-open')),
      findsOneWidget,
    );
  });

  testWidgets('expanding shows licence, install command and removal steps', (
    tester,
  ) async {
    await tester.pumpWidget(_host(tools: [_tool()]));
    await tester.pumpAndSettle();

    await tester.tap(find.byKey(const ValueKey('companion-tool-blender')));
    await tester.pumpAndSettle();

    expect(find.textContaining('GPL-3.0-or-later'), findsOneWidget);
    expect(find.text('sudo apt install blender'), findsOneWidget);
    expect(
      find.textContaining('Remove: sudo apt remove blender'),
      findsOneWidget,
    );
    expect(
      find.textContaining('Update: sudo apt upgrade blender'),
      findsOneWidget,
    );
  });

  testWidgets('Get it opens the official page instead of installing', (
    tester,
  ) async {
    final opened = <String>[];
    await tester.pumpWidget(
      _host(tools: [_tool()], opener: (url) async => opened.add(url)),
    );
    await tester.pumpAndSettle();

    await tester.tap(
      find.byKey(const ValueKey('companion-tool-blender-install')),
    );
    await tester.pumpAndSettle();

    expect(opened, ['https://www.blender.org/download/']);
  });

  testWidgets('checking a tool replaces only that row', (tester) async {
    await tester.pumpWidget(
      _host(
        tools: [_tool()],
        checker: (id) async =>
            _tool(id: id, state: 'ready', version: '4.3.2', launchable: true),
      ),
    );
    await tester.pumpAndSettle();

    await tester.tap(
      find.byKey(const ValueKey('companion-tool-blender-check')),
    );
    await tester.pumpAndSettle();

    expect(find.text('Ready · 4.3.2'), findsOneWidget);
    expect(find.text('1 of 1 ready on this machine'), findsOneWidget);
  });

  testWidgets('opening a companion reports what happened', (tester) async {
    await tester.pumpWidget(
      _host(
        tools: [_tool(state: 'ready', version: '4.3.2', launchable: true)],
        launcher: (id) async => 'Blender opened (process 42).',
      ),
    );
    await tester.pumpAndSettle();

    await tester.tap(find.byKey(const ValueKey('companion-tool-blender-open')));
    await tester.pumpAndSettle();

    expect(find.text('Blender opened (process 42).'), findsOneWidget);
  });

  testWidgets('a load failure is explained and retryable', (tester) async {
    var attempts = 0;
    await tester.pumpWidget(
      _host(
        tools: [_tool()],
        loader: () async {
          attempts++;
          if (attempts == 1) throw StateError('bridge unavailable');
          return [_tool(state: 'ready', version: '4.3.2')];
        },
      ),
    );
    await tester.pumpAndSettle();

    expect(find.textContaining('could not be read'), findsOneWidget);
    await tester.tap(find.text('Try again'));
    await tester.pumpAndSettle();

    expect(find.text('Ready · 4.3.2'), findsOneWidget);
  });

  testWidgets('a tool with a setup command can be set up from the panel', (
    tester,
  ) async {
    await tester.pumpWidget(
      _host(
        tools: [
          _tool(id: 'lottie', installCommand: 'npm install puppeteer-lottie'),
        ],
      ),
    );
    await tester.pumpAndSettle();
    await tester.tap(find.byKey(const ValueKey('companion-tool-lottie')));
    await tester.pumpAndSettle();

    expect(
      find.byKey(const ValueKey('companion-tool-lottie-setup')),
      findsOneWidget,
    );
    expect(find.text('Set up here'), findsOneWidget);
    // npm-global pairs get an uninstall; a per-project installer does not.
    expect(
      find.byKey(const ValueKey('companion-tool-lottie-remove')),
      findsNothing,
    );
  });

  testWidgets('an npm-global tool offers its own uninstall', (tester) async {
    await tester.pumpWidget(
      _host(
        tools: [
          _tool(
            id: 'gltf',
            state: 'ready',
            version: '0.170.0',
            installCommand: 'npm install -g three',
          ),
        ],
      ),
    );
    await tester.pumpAndSettle();
    await tester.tap(find.byKey(const ValueKey('companion-tool-gltf')));
    await tester.pumpAndSettle();

    expect(
      find.byKey(const ValueKey('companion-tool-gltf-remove')),
      findsOneWidget,
    );
    expect(find.text('Uninstall'), findsOneWidget);
  });

  testWidgets(
    'a tool set up in OR\'s folder says where it is and can go again',
    (tester) async {
      await tester.pumpWidget(
        _host(
          tools: [
            _tool(
              id: 'lottie',
              state: 'ready',
              version: '1.2.3',
              projectScoped: true,
              installCommand: 'npm install puppeteer-lottie',
              summary: 'Renders Lottie animations into video clips.',
            ),
          ],
        ),
      );
      await tester.pumpAndSettle();
      await tester.tap(find.byKey(const ValueKey('companion-tool-lottie')));
      await tester.pumpAndSettle();

      // The row still says what the tool is for after it is installed, and the
      // detail names the folder, so "installed" is a fact and not a badge.
      expect(find.text('Installed · 1.2.3'), findsOneWidget);
      expect(find.textContaining('Renders Lottie animations'), findsOneWidget);
      expect(find.textContaining('OR\'s own folder'), findsOneWidget);
      expect(
        find.byKey(const ValueKey('companion-tool-lottie-remove')),
        findsOneWidget,
      );
    },
  );

  testWidgets('a background run starts, is watched and stops from the row', (
    tester,
  ) async {
    var stopped = false;
    await tester.pumpWidget(
      _host(
        tools: [
          _tool(
            state: 'ready',
            version: '9.0.1',
            jobLabel: 'Encode a test pattern',
          ),
        ],
        runStopper: (id) async {
          stopped = true;
          return const CompanionRunState(
            running: false,
            pid: 42,
            elapsedSeconds: 3,
            exitCode: 255,
            lastLine: 'Exiting normally, received signal 15.',
            detail: 'Stopped after 3s.',
            output: '/tmp/out.mp4',
          );
        },
      ),
    );
    await tester.pumpAndSettle();
    await tester.tap(find.byKey(const ValueKey('companion-tool-blender')));
    await tester.pumpAndSettle();

    expect(
      find.byKey(const ValueKey('companion-tool-blender-job-label')),
      findsOneWidget,
    );
    final start = find.byKey(
      const ValueKey('companion-tool-blender-job-start'),
    );
    await tester.ensureVisible(start);
    await tester.pump();
    await tester.tap(start);
    // A live run polls once a second, so pump a frame instead of settling.
    await tester.pump();
    await tester.pump(const Duration(milliseconds: 100));
    expect(find.text('Running for 0s as process 42.'), findsOneWidget);
    expect(
      find.byKey(const ValueKey('companion-tool-blender-job-stop')),
      findsOneWidget,
    );

    final stop = find.byKey(const ValueKey('companion-tool-blender-job-stop'));
    await tester.ensureVisible(stop);
    await tester.pump();
    await tester.tap(stop);
    await tester.pump();
    await tester.pump(const Duration(milliseconds: 100));
    expect(stopped, isTrue);
    expect(find.text('Stopped after 3s.'), findsOneWidget);
    expect(
      find.byKey(const ValueKey('companion-tool-blender-job-start')),
      findsOneWidget,
    );
  });

  testWidgets('a job that needs a file asks for it before it runs', (
    tester,
  ) async {
    String? asked;
    (String, String)? started;
    await tester.pumpWidget(
      _host(
        tools: [
          _tool(
            id: 'lottie',
            state: 'ready',
            version: '1.2.3',
            jobLabel: 'Render a Lottie animation to MP4',
            jobInputLabel: 'Lottie animation',
            jobInputExtensions: const ['json'],
          ),
        ],
        pickJobInput: (tool) async {
          asked = tool.jobInputLabel;
          return '/media/badge.json';
        },
        runStarterWithInput: (id, inputPath) async {
          started = (id, inputPath);
          return const CompanionRunState(
            running: true,
            pid: 43,
            elapsedSeconds: 0,
            exitCode: null,
            lastLine: '',
            detail: 'Running for 0s as process 43.',
            output: '/Users/me/.or/companions/lottie/out/lottie-1.mp4',
          );
        },
      ),
    );
    await tester.pumpAndSettle();

    await tester.tap(find.byKey(const ValueKey('companion-tool-lottie')));
    await tester.pumpAndSettle();
    expect(
      find.byKey(const ValueKey('companion-tool-lottie-job-start')),
      findsOneWidget,
    );
    // The ellipsis is the whole promise: a dialog comes first.
    expect(find.text('Choose a file and run…'), findsOneWidget);
    expect(
      find.textContaining('Starting asks for the Lottie animation file'),
      findsOneWidget,
    );

    final start = find.byKey(const ValueKey('companion-tool-lottie-job-start'));
    await tester.ensureVisible(start);
    await tester.pump();
    await tester.tap(start);
    // The run polls once a second, so never settle while it is live.
    await tester.pump();
    await tester.pump(const Duration(milliseconds: 100));

    expect(asked, 'Lottie animation');
    expect(started, ('lottie', '/media/badge.json'));
    expect(find.text('Running for 0s as process 43.'), findsOneWidget);
  });
}
