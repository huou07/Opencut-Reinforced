import 'dart:io';

import 'package:flutter/material.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:or_app/screens/workspace_panel.dart';

/// The workspace panel's contract: it draws groups and the branches inside them, and
/// says what it cannot show rather than drawing an empty tree.
///
/// The tree arithmetic is asserted directly because it is the part a person reads at a
/// glance — "3 projects · 2 branches" is the answer to the first question a series lead
/// asks, and a wrong count there is worse than no count.
void main() {
  const master = WorkspaceProjectItem(
    projectId: 'aaaaaaaa-1111-4111-8111-111111111111',
    path: '/ws/groups/geometry/master.orproj',
    name: 'Master 16:9',
  );
  const portrait = WorkspaceProjectItem(
    projectId: 'bbbbbbbb-2222-4222-8222-222222222222',
    path: '/ws/groups/geometry/portrait.orproj',
    name: 'Portrait cut',
    parentId: 'aaaaaaaa-1111-4111-8111-111111111111',
    forkedAtRevision: '0',
  );
  const loose = WorkspaceProjectItem(
    projectId: 'cccccccc-3333-4333-8333-333333333333',
    path: '/ws/scratch.orproj',
    name: 'Scratch',
  );
  const tree = WorkspaceTree(
    name: 'Series A',
    root: '/ws',
    groups: [
      WorkspaceGroupItem(
        groupId: 'g1',
        name: 'geometry',
        path: 'groups/geometry',
        tags: ['series'],
        projects: [master, portrait],
      ),
      WorkspaceGroupItem(groupId: 'g2', name: 'shorts', path: 'groups/shorts'),
    ],
    loose: [loose],
  );

  group('workspace discovery', workspaceDiscoveryTests);

  group('workspace tree', () {
    test('counts every project and only the branches', () {
      expect(tree.projectCount, 3);
      expect(
        tree.branchCount,
        1,
        reason: 'a fork is a branch; a master and a loose project are not',
      );
    });

    test('a file name is the last path part, on either separator', () {
      expect(WorkspaceProjectItem.fileName('/a/b/c.orproj'), 'c.orproj');
      expect(
        WorkspaceProjectItem.fileName(r'C:\a\b\c.orproj'),
        'c.orproj',
        reason: 'a path can arrive with either separator',
      );
    });

    test('an empty workspace says so', () {
      expect(WorkspaceTree.empty.isEmpty, isTrue);
      expect(WorkspaceTree.empty.projectCount, 0);
    });
  });

  group('workspace panel', () {
    testWidgets('draws every group and every project inside them', (
      tester,
    ) async {
      await tester.pumpWidget(
        const MaterialApp(
          home: Scaffold(body: WorkspacePanel(tree: tree)),
        ),
      );
      expect(find.byKey(const ValueKey('workspace-tree')), findsOneWidget);
      expect(
        find.byKey(const ValueKey('workspace-group-geometry')),
        findsOneWidget,
      );
      expect(
        find.byKey(const ValueKey('workspace-group-shorts')),
        findsOneWidget,
      );
      expect(find.text('geometry'), findsOneWidget);
      expect(find.text('shorts'), findsOneWidget);
      expect(find.text('Master 16:9'), findsOneWidget);
      expect(find.text('Portrait cut'), findsOneWidget);
      expect(
        find.text('3 projects · 1 branch'),
        findsOneWidget,
        reason: 'the summary is the first thing a person reads',
      );
      // A group with nothing in it says so rather than looking broken.
      expect(find.text('No projects yet'), findsOneWidget);
      // And a project in no group still appears.
      expect(find.byKey(const ValueKey('workspace-loose')), findsOneWidget);
      expect(find.text('Scratch'), findsOneWidget);
    });

    testWidgets('a branch is marked, and by which revision it parted at', (
      tester,
    ) async {
      await tester.pumpWidget(
        const MaterialApp(
          home: Scaffold(body: WorkspacePanel(tree: tree)),
        ),
      );
      expect(find.text('branch from r0'), findsOneWidget);
    });

    testWidgets('tapping a project opens it', (tester) async {
      WorkspaceProjectItem? opened;
      await tester.pumpWidget(
        MaterialApp(
          home: Scaffold(
            body: WorkspacePanel(
              tree: tree,
              onOpenProject: (item) => opened = item,
            ),
          ),
        ),
      );
      await tester.tap(
        find.byKey(
          const ValueKey(
            'workspace-project-aaaaaaaa-1111-4111-8111-111111111111',
          ),
        ),
      );
      await tester.pumpAndSettle();
      expect(opened?.name, 'Master 16:9');
    });

    testWidgets('the reading line fits a phone at 200 % text', (tester) async {
      // This is the sentence a person watches while the Projects list scans a
      // folder, and it was a bare `Text` in a `Row` beside the spinner. Measured
      // 2026-12-07 at 320 wide with a 200 % text setting: `A RenderFlex
      // overflowed by 224 pixels on the right.` from `workspace_panel.dart:131`.
      tester.view.devicePixelRatio = 1;
      tester.view.physicalSize = const Size(320, 640);
      addTearDown(tester.view.reset);
      tester.platformDispatcher.textScaleFactorTestValue = 2;
      addTearDown(tester.platformDispatcher.clearTextScaleFactorTestValue);
      await tester.pumpWidget(
        const MaterialApp(
          home: Scaffold(
            body: SingleChildScrollView(
              child: WorkspacePanel(
                tree: WorkspaceTree(name: 'Series A', root: '/ws'),
                loading: true,
              ),
            ),
          ),
        ),
      );
      await tester.pump();
      expect(tester.takeException(), isNull);
      expect(find.text('Reading the workspace…'), findsOneWidget);
      expect(find.byKey(const ValueKey('workspace-loading')), findsOneWidget);
    });

    testWidgets('a workspace that could not be read says why', (tester) async {
      await tester.pumpWidget(
        const MaterialApp(
          home: Scaffold(
            body: WorkspacePanel(
              tree: WorkspaceTree.empty,
              error: 'the workspace file could not be reached',
            ),
          ),
        ),
      );
      expect(find.byKey(const ValueKey('workspace-error')), findsOneWidget);
      expect(find.textContaining('could not be reached'), findsOneWidget);
      expect(find.byKey(const ValueKey('workspace-tree')), findsNothing);
    });

    testWidgets('an empty workspace with nothing to report draws nothing', (
      tester,
    ) async {
      await tester.pumpWidget(
        const MaterialApp(
          home: Scaffold(body: WorkspacePanel(tree: WorkspaceTree.empty)),
        ),
      );
      expect(find.byKey(const ValueKey('workspace-tree')), findsNothing);
      expect(find.byKey(const ValueKey('workspace-error')), findsNothing);
    });

    testWidgets('findings are shown beside the tree rather than hiding it', (
      tester,
    ) async {
      await tester.pumpWidget(
        const MaterialApp(
          home: Scaffold(
            body: WorkspacePanel(
              tree: tree,
              findings: ['groups/shorts is missing'],
            ),
          ),
        ),
      );
      expect(find.byKey(const ValueKey('workspace-findings')), findsOneWidget);
      expect(find.text('groups/shorts is missing'), findsOneWidget);
      expect(
        find.byKey(const ValueKey('workspace-group-geometry')),
        findsOneWidget,
        reason: 'a broken group must not hide the working ones',
      );
    });
  });
}

/// The panel is reachable from a project: the workspace a series belongs to is found
/// by looking up from the project's own file, because nothing else tells the app where
/// the series root is.
void workspaceDiscoveryTests() {
  final scratch = Directory.systemTemp.createTempSync('or-ws-lookup');
  tearDownAll(() {
    if (scratch.existsSync()) scratch.deleteSync(recursive: true);
  });

  /// Lays out `groups/geometry/projects/master/project.orproj` under `root`.
  String plant(String root, {bool manifest = true}) {
    final group = Directory(
      '$root${Platform.pathSeparator}groups'
      '${Platform.pathSeparator}geometry${Platform.pathSeparator}projects'
      '${Platform.pathSeparator}master',
    )..createSync(recursive: true);
    if (manifest) {
      File('$root${Platform.pathSeparator}workspace.json')
          .writeAsStringSync('{}');
    }
    final project = File('${group.path}${Platform.pathSeparator}project.orproj')
      ..writeAsStringSync('{}');
    return project.path;
  }

  test(
    'a project inside a workspace finds the folder holding the manifest',
    () {
      final root = '${scratch.path}${Platform.pathSeparator}series-a';
      Directory(root).createSync();
      final project = plant(root);
      expect(workspaceRootFor(project), root);
    },
  );

  test('a project kept on its own has no workspace', () {
    final root = '${scratch.path}${Platform.pathSeparator}alone';
    Directory(root).createSync();
    final project = plant(root, manifest: false);
    expect(workspaceRootFor(project), isNull);
  });

  test('the nearest manifest wins, so a nested workspace is found first', () {
    final outer = '${scratch.path}${Platform.pathSeparator}outer';
    Directory(outer).createSync();
    plant(outer);
    final inner = '$outer${Platform.pathSeparator}inner';
    Directory(inner).createSync();
    final project = plant(inner);
    expect(
      workspaceRootFor(project),
      inner,
      reason: 'a workspace inside a workspace belongs to the inner one',
    );
  });
}
