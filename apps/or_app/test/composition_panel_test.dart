import 'dart:async';

import 'package:flutter/material.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:or_app/design/or_colors.dart';
import 'package:or_app/project/project_gateway.dart';
import 'package:or_app/screens/composition_panel.dart';

/// Wraps the panel the way the Levels tool mounts it: a scroll view inside a
/// raised column, so an overflow is a real failure rather than a widget the test
/// gave more room than the product does.
/// A job that has already finished, which is what a fake render answers now.
///
/// The panel watches a JOB rather than awaiting a blocking call, so a fake that returns
/// `ProjectCompositionRefresh` no longer compiles — and the interesting cases here are
/// what the row SAYS when a render ends, which a finished job carries in `detail`.
ProjectExportJob _finished({
  String state = 'succeeded',
  String detail = '',
  String message = '',
  String failureMessage = '',
  String errorCode = '',
}) => ProjectExportJob(
  succeeded: true,
  errorCode: errorCode,
  message: message,
  jobId: 'job-1',
  state: state,
  detail: detail.isEmpty ? null : detail,
  failureMessage: failureMessage.isEmpty ? null : failureMessage,
);

Widget _host(Widget child) => MaterialApp(
  home: Scaffold(
    backgroundColor: OrColors.background,
    body: SizedBox(
      width: 320,
      height: 480,
      child: ColoredBox(
        color: OrColors.backgroundRaised,
        child: SingleChildScrollView(child: child),
      ),
    ),
  ),
);

ProjectComposition _link({
  String id = 'link-1',
  String source = 'scene.json',
  String state = 'stale',
  String output = 'clip-1',
  String detail = '',
  String mediaId = 'media-1',
  int dependencies = 0,
}) => ProjectComposition(
  id: id,
  mediaId: mediaId,
  sourceKind: 'scene',
  source: source,
  output: output,
  state: state,
  detail: detail,
  dependencies: dependencies,
);

void main() {
  testWidgets('a project whose renders are current says nothing at all', (
    tester,
  ) async {
    await tester.pumpWidget(
      _host(
        CompositionPanel(
          compositions: [_link(state: 'current')],
          onRefresh: () {},
        ),
      ),
    );
    // A panel that reports "all fine" every time teaches people to stop reading
    // it, and the one time it matters they have already stopped.
    expect(find.byKey(const ValueKey('composition-explain')), findsNothing);
    expect(find.byKey(const ValueKey('composition-link-1')), findsNothing);
    expect(find.byType(CompositionPanel), findsOneWidget);
  });

  testWidgets('a stale render is named with the source that moved on', (
    tester,
  ) async {
    await tester.pumpWidget(
      _host(CompositionPanel(compositions: [_link()], onRefresh: () {})),
    );
    expect(find.byKey(const ValueKey('composition-link-1')), findsOneWidget);
    expect(find.text('scene.json'), findsOneWidget);
    expect(find.textContaining('Stale'), findsOneWidget);
    // The header counts what needs attention, not everything it was handed.
    expect(find.textContaining('Renders (1)'), findsOneWidget);
  });

  testWidgets('a missing source is not reported as a changed one', (
    tester,
  ) async {
    await tester.pumpWidget(
      _host(
        CompositionPanel(
          compositions: [_link(state: 'missing')],
          onRefresh: () {},
        ),
      ),
    );
    // The two want different actions: find the file, or render again. One word
    // for both sends the person to the wrong one.
    expect(find.textContaining('Missing'), findsOneWidget);
    expect(find.textContaining('Stale'), findsNothing);
    // Colour is decoration; the glyph is the signal a colour-blind person reads,
    // and the two states ask for different actions.
    expect(find.byIcon(Icons.help_outline), findsOneWidget);
    expect(find.byIcon(Icons.update), findsNothing);
  });

  testWidgets(
    'a render whose clip is gone is not reported as a changed source',
    (tester) async {
      await tester.pumpWidget(
        _host(
          CompositionPanel(
            compositions: [_link(state: 'detached', detail: 'media-1 is gone')],
            onRefresh: () {},
          ),
        ),
      );
      // A detached render and a stale one ask for different actions, and re-rendering a
      // detached link is the wrong one: the source is fine and the result would land
      // nowhere. One word for both sends the person to re-render a scene that needs no
      // re-rendering.
      expect(find.textContaining('Detached'), findsOneWidget);
      expect(find.textContaining('Stale'), findsNothing);
      expect(find.byIcon(Icons.link_off), findsOneWidget);
      expect(find.byIcon(Icons.update), findsNothing);
    },
  );

  testWidgets('a row opens the clip its render went into', (tester) async {
    final opened = <String>[];
    await tester.pumpWidget(
      _host(
        CompositionPanel(
          compositions: [_link(id: 'link-1', mediaId: 'media-42')],
          onRefresh: () {},
          onSelect: opened.add,
        ),
      ),
    );
    await tester.tap(find.byKey(const ValueKey('composition-link-1')));
    await tester.pumpAndSettle();
    // The MEDIA item, not the link id and not the output path: the host resolves a
    // media id to whichever clip currently holds it, and two clips can hold the same
    // file, so an output path would be a guess.
    expect(opened, ['media-42']);
  });

  testWidgets('a row that cannot open anything is not drawn as openable', (
    tester,
  ) async {
    var taps = 0;
    await tester.pumpWidget(
      _host(
        CompositionPanel(
          compositions: [_link()],
          onRefresh: () {},
          onSelect: (_) => taps++,
        ),
      ),
    );
    expect(taps, 0, reason: 'nothing is opened without a tap');

    // Without a handler the row is not tappable at all, rather than tappable and
    // inert: a row that looks openable and does nothing teaches people not to
    // trust the list.
    await tester.pumpWidget(
      _host(CompositionPanel(compositions: [_link()], onRefresh: () {})),
    );
    await tester.tap(find.byKey(const ValueKey('composition-link-1')));
    await tester.pumpAndSettle();
    expect(taps, 0);
  });

  testWidgets(
    'a detached render is counted with the ones that need attention',
    (tester) async {
      await tester.pumpWidget(
        _host(
          CompositionPanel(
            compositions: [
              _link(id: 'link-ok', state: 'current'),
              _link(id: 'link-off', state: 'detached'),
            ],
            onRefresh: () {},
          ),
        ),
      );
      expect(find.byKey(const ValueKey('composition-link-ok')), findsNothing);
      expect(
        find.byKey(const ValueKey('composition-link-off')),
        findsOneWidget,
      );
      expect(
        find.textContaining('Renders (1)'),
        findsOneWidget,
        reason:
            'a detached render is a render whose clip cannot be seen, so it is exactly '
            'what this panel is for',
      );
    },
  );

  testWidgets('only the renders that need attention are listed', (
    tester,
  ) async {
    await tester.pumpWidget(
      _host(
        CompositionPanel(
          compositions: [
            _link(id: 'link-ok', state: 'current'),
            _link(id: 'link-old', state: 'stale'),
            _link(id: 'link-gone', state: 'missing', source: 'gone.scene'),
          ],
          onRefresh: () {},
        ),
      ),
    );
    expect(find.byKey(const ValueKey('composition-link-ok')), findsNothing);
    expect(find.byKey(const ValueKey('composition-link-old')), findsOneWidget);
    expect(find.byKey(const ValueKey('composition-link-gone')), findsOneWidget);
    expect(find.textContaining('Renders (2)'), findsOneWidget);
  });

  testWidgets('refresh is absent rather than inert without a session', (
    tester,
  ) async {
    await tester.pumpWidget(_host(CompositionPanel(compositions: [_link()])));
    // A Refresh that cannot refresh is the control this panel exists to avoid:
    // it looks like the answer can be re-asked when it cannot.
    expect(find.byKey(const ValueKey('composition-refresh')), findsNothing);
  });

  testWidgets('refresh re-asks the engine', (tester) async {
    var reloads = 0;
    await tester.pumpWidget(
      _host(
        CompositionPanel(compositions: [_link()], onRefresh: () => reloads++),
      ),
    );
    await tester.tap(find.byKey(const ValueKey('composition-refresh')));
    await tester.pumpAndSettle();
    expect(reloads, 1);
  });

  testWidgets('two scenes sharing a name in different folders read apart', (
    tester,
  ) async {
    // The row used to draw the whole stored path with an ellipsis, which truncates
    // from the END: a long path lost exactly the file name a person recognises, so
    // these two rows rendered as the same string.
    await tester.pumpWidget(
      _host(
        CompositionPanel(
          compositions: [
            _link(
              id: 'link-ep1',
              source: 'scenes/episode-01/shared/intro.scene.json',
            ),
            _link(
              id: 'link-ep2',
              source: 'scenes/episode-02/shared/intro.scene.json',
            ),
          ],
          onRefresh: () {},
        ),
      ),
    );
    // The NAME is what the eye reads first, and it is drawn on its own line.
    expect(
      tester
          .widget<Text>(find.byKey(const ValueKey('composition-name-link-ep1')))
          .data,
      'intro.scene.json',
    );
    expect(
      tester
          .widget<Text>(find.byKey(const ValueKey('composition-name-link-ep2')))
          .data,
      'intro.scene.json',
    );
    // ...and the FOLDER is what tells them apart, so both are drawn.
    expect(
      tester
          .widget<Text>(
            find.byKey(const ValueKey('composition-folder-link-ep1')),
          )
          .data,
      'scenes/episode-01/shared',
    );
    expect(
      tester
          .widget<Text>(
            find.byKey(const ValueKey('composition-folder-link-ep2')),
          )
          .data,
      'scenes/episode-02/shared',
    );
    // And the sentence names the file, not the path, so it reads as prose.
    expect(
      find.textContaining('Stale — intro.scene.json changed'),
      findsNWidgets(2),
    );
  });

  testWidgets('a row says how many files its render read', (tester) async {
    await tester.pumpWidget(
      _host(
        CompositionPanel(
          compositions: [
            _link(id: 'link-two', dependencies: 2),
            _link(id: 'link-none'),
            _link(id: 'link-one', dependencies: 1),
          ],
          onRefresh: () {},
        ),
      ),
    );
    expect(
      tester
          .widget<Text>(
            find.byKey(const ValueKey('composition-watched-link-two')),
          )
          .data,
      'Reads 2 files beside the source',
      reason: 'a scene that reads two images says so, in the plural',
    );
    expect(
      tester
          .widget<Text>(
            find.byKey(const ValueKey('composition-watched-link-one')),
          )
          .data,
      'Reads 1 file beside the source',
      reason: 'one file is not "1 files"',
    );
    expect(
      find.byKey(const ValueKey('composition-watched-link-none')),
      findsNothing,
      reason: 'a code render reads nothing but itself, and a line saying so is noise',
    );
  });

  testWidgets('a stale row names the file that moved, not only the source', (
    tester,
  ) async {
    await tester.pumpWidget(
      _host(
        CompositionPanel(
          compositions: [
            // What the engine answers when an IMAGE changed and the scene did not:
            // the detail names the image, and the source is still the scene.
            _link(
              id: 'link-image',
              source: 'scenes/title.ormotion.json',
              detail: 'images/logo.png changed since this was rendered',
              dependencies: 1,
            ),
          ],
          onRefresh: () {},
        ),
      ),
    );
    expect(
      tester
          .widget<Text>(
            find.byKey(const ValueKey('composition-label-link-image')),
          )
          .data,
      'Stale — images/logo.png changed since this was rendered',
      reason:
          'the row must name the file a person has to look at, or it sends them to '
          'the scene, which did not change',
    );
  });

  testWidgets('a row lists the files it read when somebody asks', (
    tester,
  ) async {
    var asked = 0;
    await tester.pumpWidget(
      _host(
        CompositionPanel(
          compositions: [_link(id: 'link-files', dependencies: 2)],
          onRefresh: () {},
          onLoadDependencies: (id) async {
            asked += 1;
            expect(
              id,
              'link-files',
              reason: 'the list is asked for by link id',
            );
            return const [
              ProjectCompositionDependency(
                path: 'images/logo.png',
                digest: 'aaaa',
                changed: true,
              ),
              ProjectCompositionDependency(
                path: 'images/backdrop.png',
                digest: 'bbbb',
                missing: true,
              ),
            ];
          },
        ),
      ),
    );
    expect(asked, 0, reason: 'nothing is read until somebody asks');
    expect(
      find.byKey(const ValueKey('composition-file-link-files-images/logo.png')),
      findsNothing,
    );

    await tester.tap(
      find.byKey(const ValueKey('composition-files-link-files')),
    );
    await tester.pumpAndSettle();

    expect(asked, 1);
    expect(
      find.text('images/logo.png — changed'),
      findsOneWidget,
      reason: 'an edited image is named as changed',
    );
    expect(
      find.text('images/backdrop.png — gone'),
      findsOneWidget,
      reason: 'a deleted image is gone, which is a different answer',
    );
  });

  testWidgets('a render that reads nothing offers no list to open', (
    tester,
  ) async {
    await tester.pumpWidget(
      _host(
        CompositionPanel(
          compositions: [_link(id: 'link-code')],
          onRefresh: () {},
          onLoadDependencies: (id) async => const [],
        ),
      ),
    );
    expect(
      find.byKey(const ValueKey('composition-files-link-code')),
      findsNothing,
      reason:
          'a code render reads only itself, so a control that opened an empty list '
          'would teach people it does nothing',
    );
  });

  testWidgets('a bare file name is not repeated twice in one row', (
    tester,
  ) async {
    await tester.pumpWidget(
      _host(
        CompositionPanel(
          compositions: [_link(source: 'scene.json')],
          onRefresh: () {},
        ),
      ),
    );
    expect(
      tester
          .widget<Text>(find.byKey(const ValueKey('composition-name-link-1')))
          .data,
      'scene.json',
    );
    // No folder line for a stored name that has no folder: a row that says
    // `scene.json` above `scene.json` is noise dressed as detail.
    expect(
      find.byKey(const ValueKey('composition-folder-link-1')),
      findsNothing,
      reason: 'a bare name has no folder to name',
    );
    expect(find.text('scene.json'), findsOneWidget);
  });

  testWidgets('a long source name does not push the row out of the panel', (
    tester,
  ) async {
    // Real scene paths are long; an unbounded Text in a 320 px column is an
    // overflow, and an overflow in a side panel is invisible until it happens.
    await tester.pumpWidget(
      _host(
        CompositionPanel(
          compositions: [
            _link(
              source: 'scenes/episode-01/intro/camera-push-in-with-a-very-long-name.scene',
            ),
          ],
          onRefresh: () {},
        ),
      ),
    );
    expect(tester.takeException(), isNull);
    // The row still HAS to be there: an absence assertion would pass with the
    // whole panel deleted, which is the failure mode this lane exists to catch.
    expect(find.byKey(const ValueKey('composition-link-1')), findsOneWidget);
    expect(find.textContaining('Stale'), findsOneWidget);
  });

  testWidgets('a stale row offers to render again, and asks once', (
    tester,
  ) async {
    final asked = <String>[];
    await tester.pumpWidget(
      _host(
        CompositionPanel(
          compositions: [_link(id: 'link-render', state: 'stale')],
          onRefresh: () {},
          onRender: (id) async {
            asked.add(id);
            return _finished(detail: 'wrote 30 frame(s)');
          },
          onRenderStatus: (jobId) async =>
              _finished(detail: 'wrote 30 frame(s)'),
        ),
      ),
    );
    await tester.tap(
      find.byKey(const ValueKey('composition-render-link-render')),
    );
    await tester.pumpAndSettle();
    expect(asked, ['link-render']);
  });

  testWidgets('a row that needs no render does not offer one', (tester) async {
    // Only a stale link asks for a render: a missing source wants its file found and a
    // detached render wants its clip back, and a button in either case is one that
    // either fails or lands nowhere — the failure the verb itself refuses.
    for (final state in ['current', 'missing', 'detached']) {
      await tester.pumpWidget(
        _host(
          CompositionPanel(
            compositions: [_link(id: 'link-$state', state: state)],
            onRefresh: () {},
            onRender: (id) async => _finished(),
          ),
        ),
      );
      expect(
        find.byKey(ValueKey('composition-render-link-$state')),
        findsNothing,
        reason: 'a $state row must not offer a render',
      );
    }
  });

  testWidgets('a render in flight says so and cannot be started twice', (
    tester,
  ) async {
    var calls = 0;
    final gate = Completer<void>();
    await tester.pumpWidget(
      _host(
        CompositionPanel(
          compositions: [_link(id: 'link-busy', state: 'stale')],
          onRefresh: () {},
          onRender: (id) async {
            calls += 1;
            await gate.future;
            return _finished(detail: 'wrote 12 frame(s)');
          },
          // The row stays "in flight" while the gate is shut and settles once it opens.
          // A status that NEVER settles would leave the watcher polling for ever, and
          // `pumpAndSettle` would time out — which is a lane that hangs rather than one
          // that fails, and it hid the once-only claim behind a timeout.
          onRenderStatus: (jobId) async => gate.isCompleted
              ? _finished(detail: 'wrote 12 frame(s)')
              : const ProjectExportJob(
                  succeeded: true,
                  errorCode: '',
                  message: '',
                  jobId: 'job-1',
                  state: 'running',
                ),
        ),
      ),
    );
    await tester.tap(
      find.byKey(const ValueKey('composition-render-link-busy')),
    );
    await tester.pump();
    // A second tap while the first render is running would queue a second job for the
    // The button is DISABLED while the first render runs, which is the whole once-only
    // guarantee: a second tap would otherwise queue a second job for the same file.
    final button = tester.widget<IconButton>(
      find.byKey(const ValueKey('composition-render-link-busy')),
    );
    expect(
      button.onPressed,
      isNull,
      reason: 'a render in flight must not be able to be started again',
    );
    expect(find.text('Rendering again…'), findsOneWidget);
    await tester.tap(
      find.byKey(const ValueKey('composition-render-link-busy')),
    );
    await tester.pump();
    gate.complete();
    await tester.pumpAndSettle();
    expect(calls, 1, reason: 'a render must be started once, not once per tap');
  });

  testWidgets('a render that failed leaves the row saying what it said', (
    tester,
  ) async {
    await tester.pumpWidget(
      _host(
        CompositionPanel(
          compositions: [_link(id: 'link-broken', state: 'stale')],
          onRefresh: () {},
          onRender: (id) async => throw StateError('the engine refused'),
        ),
      ),
    );
    await tester.tap(
      find.byKey(const ValueKey('composition-render-link-broken')),
    );
    await tester.pumpAndSettle();
    // The row is still there and still stale: a failed render is not a state change.
    expect(find.textContaining('Stale'), findsOneWidget);
    expect(tester.takeException(), isNull);
    expect(find.text('Rendering again…'), findsNothing);
    // The reference to "the engine's own message is where the reason is reported" was
    // a claim about a surface that did not exist: this row dropped the exception, so
    // the reason reached nobody. A failure this build does not recognise still says so.
    expect(
      find.textContaining('The render did not finish'),
      findsOneWidget,
      reason:
          'an unrecognised failure must still reach the person who pressed it',
    );
  });

  testWidgets('a refused render says what the engine said', (tester) async {
    // The defect this lane exists for: `_render` awaited the answer and threw it
    // away, so a refusal and a success looked the same — the spinner stopped and the
    // row went on saying what it said before. A person pressing the button learned
    // nothing, which reads as a button that does nothing.
    await tester.pumpWidget(
      _host(
        CompositionPanel(
          compositions: [_link(id: 'link-refused', state: 'stale')],
          onRefresh: () {},
          onRender: (id) async => throw const ProjectGatewayException(
            'COMPOSITION_RENDER_FAILED',
            'the scene did not validate',
          ),
        ),
      ),
    );
    await tester.tap(
      find.byKey(const ValueKey('composition-render-link-refused')),
    );
    await tester.pumpAndSettle();
    expect(
      find.textContaining('The render did not finish'),
      findsOneWidget,
      reason: 'a refusal must read as a sentence, not as a stopped spinner',
    );
    expect(
      find.textContaining('the scene did not validate'),
      findsNothing,
      reason: 'the engine text must not be the sentence the row shows',
    );
  });

  testWidgets(
    'a running render says how far it has got and offers its own stop',
    (tester) async {
      // The row's gap was that a render was a call with no percentage and no cancel. A job
      // makes both possible, and this is what a person sees: the count climbing and a stop
      // beside the spinner.
      final cancelled = <String>[];
      final shutdown = Completer<void>();
      await tester.pumpWidget(
        _host(
          CompositionPanel(
            compositions: [_link(id: 'link-progress', state: 'stale')],
            onRefresh: () {},
            onRender: (id) async => const ProjectExportJob(
              succeeded: true,
              errorCode: '',
              message: 'Render queued.',
              jobId: 'job-9',
              state: 'queued',
            ),
            onRenderStatus: (jobId) async => shutdown.isCompleted
                ? _finished(state: 'cancelled')
                : ProjectExportJob(
                    succeeded: true,
                    errorCode: '',
                    message: 'Render status.',
                    jobId: 'job-9',
                    state: 'running',
                    progressCompleted: BigInt.from(74),
                    progressTotal: BigInt.from(96),
                  ),
            onCancelRender: (jobId) async {
              cancelled.add(jobId);
              shutdown.complete();
              return _finished(state: 'cancelled');
            },
          ),
        ),
      );
      await tester.tap(
        find.byKey(const ValueKey('composition-render-link-progress')),
      );
      await tester.pump();
      await tester.pump(const Duration(milliseconds: 300));
      expect(
        find.textContaining('74 of 96'),
        findsOneWidget,
        reason: 'a running render must say how far it has got',
      );
      await tester.tap(
        find.byKey(const ValueKey('composition-stop-link-progress')),
      );
      await tester.pump();
      await tester.pump(const Duration(milliseconds: 300));
      expect(cancelled, [
        'job-9',
      ], reason: 'the stop must reach the job it names');
      expect(
        find.textContaining('Stopped'),
        findsOneWidget,
        reason: 'a stopped render must say it was stopped',
      );
      // The stop control is gone once nothing is running: a control that is always drawn is
      // usually a lie.
      expect(
        find.byKey(const ValueKey('composition-stop-link-progress')),
        findsNothing,
      );
    },
  );

  testWidgets('a row with no render running offers no stop', (tester) async {
    await tester.pumpWidget(
      _host(
        CompositionPanel(
          compositions: [_link(id: 'link-idle', state: 'stale')],
          onRefresh: () {},
          onRender: (id) async => _finished(),
          onRenderStatus: (jobId) async => _finished(),
          onCancelRender: (jobId) async => _finished(state: 'cancelled'),
        ),
      ),
    );
    expect(
      find.byKey(const ValueKey('composition-stop-link-idle')),
      findsNothing,
      reason: 'a stop with nothing to stop is a button that does nothing',
    );
  });

  testWidgets('a render with nothing to do says so on the row', (tester) async {
    // The other answer that changes no ledger state: the link is stale by digest but
    // the render declines. `ProjectCompositionRefresh.label` already carries the
    // sentence, and the row used to drop it.
    await tester.pumpWidget(
      _host(
        CompositionPanel(
          compositions: [_link(id: 'link-current', state: 'stale')],
          onRefresh: () {},
          onRender: (id) async => _finished(),
          // The engine's own sentence for a declined render, carried on the job: the
          // refusal is what the row must say, not a generic "done".
          onRenderStatus: (jobId) async =>
              _finished(detail: 'Left alone — it has moved on.'),
        ),
      ),
    );
    await tester.tap(
      find.byKey(const ValueKey('composition-render-link-current')),
    );
    await tester.pumpAndSettle();
    expect(
      find.textContaining('Left alone'),
      findsOneWidget,
      reason: 'a declined render must say why it declined',
    );
  });

  testWidgets('a render refused because the queue is full says so in words', (
    tester,
  ) async {
    // The five COMPOSITION_* refusals arrive on the same `ProjectExportJob` the export
    // rows read, and none of them had a sentence: pressing Render on a busy window put
    // "The render could not start: too many renders are already waiting" on the row,
    // which is the engine talking. The table answers it now.
    await tester.pumpWidget(
      _host(
        CompositionPanel(
          compositions: [_link(id: 'link-busy', state: 'stale')],
          onRefresh: () {},
          onRender: (id) async => const ProjectExportJob(
            succeeded: false,
            errorCode: 'COMPOSITION_QUEUE_FULL',
            message: 'too many renders are already waiting',
            jobId: '',
            state: '',
          ),
        ),
      ),
    );
    await tester.tap(
      find.byKey(const ValueKey('composition-render-link-busy')),
    );
    await tester.pumpAndSettle();
    expect(
      find.textContaining('already rendering as many scenes'),
      findsOneWidget,
      reason: 'a refusal the table knows must read as a sentence',
    );
    expect(
      find.textContaining('too many renders are already waiting'),
      findsNothing,
      reason: "the engine's own fragment must not be what the row shows",
    );
  });

  testWidgets('a render that failed on a known code reads as a sentence', (
    tester,
  ) async {
    // The watcher's failure branch printed `job.failureMessage` verbatim, so a job that
    // lost its record said "the render job is no longer available".
    await tester.pumpWidget(
      _host(
        CompositionPanel(
          compositions: [_link(id: 'link-lost', state: 'stale')],
          onRefresh: () {},
          onRender: (id) async => const ProjectExportJob(
            succeeded: true,
            errorCode: '',
            message: 'Render queued.',
            jobId: 'job-7',
            state: 'queued',
          ),
          onRenderStatus: (jobId) async => _finished(
            state: 'failed',
            errorCode: 'COMPOSITION_JOB_NOT_FOUND',
            failureMessage: 'the render job is no longer available',
          ),
        ),
      ),
    );
    await tester.tap(
      find.byKey(const ValueKey('composition-render-link-lost')),
    );
    await tester.pump();
    await tester.pump(const Duration(milliseconds: 300));
    expect(
      find.textContaining('no longer listed'),
      findsOneWidget,
      reason: 'a failed job with a known code must read as a sentence',
    );
    expect(
      find.textContaining('the render job is no longer available'),
      findsNothing,
      reason: "the engine's own fragment must not be what the row shows",
    );
  });

  testWidgets('a queued render with no frame count says it is waiting', (
    tester,
  ) async {
    // The bridge answers a status request with the message "Render status." — that is
    // what it says about the QUESTION, not about the work. The row printed it verbatim
    // while a job had no frame count yet, so the first second of every render read
    // "Render status." under the spinner.
    final queued = Completer<void>();
    await tester.pumpWidget(
      _host(
        CompositionPanel(
          compositions: [_link(id: 'link-waiting', state: 'stale')],
          onRefresh: () {},
          onRender: (id) async => const ProjectExportJob(
            succeeded: true,
            errorCode: '',
            message: 'Render queued.',
            jobId: 'job-waiting',
            state: 'queued',
          ),
          onRenderStatus: (jobId) async {
            if (queued.isCompleted) return _finished();
            return const ProjectExportJob(
              succeeded: true,
              errorCode: '',
              message: 'Render status.',
              jobId: 'job-waiting',
              state: 'queued',
            );
          },
        ),
      ),
    );
    await tester.tap(
      find.byKey(const ValueKey('composition-render-link-waiting')),
    );
    await tester.pump();
    await tester.pump(const Duration(milliseconds: 300));
    expect(
      find.textContaining('Waiting to render'),
      findsOneWidget,
      reason: 'a queued job must say it is waiting, not answer the question',
    );
    expect(
      find.textContaining('Render status.'),
      findsNothing,
      reason: "the bridge's answer to the question is not progress",
    );
    queued.complete();
    await tester.pumpAndSettle();
  });
}
