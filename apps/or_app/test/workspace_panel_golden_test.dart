@Tags(['golden'])
library;

import 'dart:io';

import 'package:flutter/material.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:or_app/design/or_colors.dart';
import 'package:or_app/screens/workspace_panel.dart';

/// A rendered copy of the workspace panel, so a person can LOOK at it.
///
/// Every other lane in this file asserts widgets and text. That is what let a panel
/// crash through a clean `flutter analyze` earlier in this mission: the keys were
/// missing and only a lane that built the widget found out. A golden is the other
/// half — it fails when the thing is BUILT but unreadable, overlapping or clipped.
///
/// Run it to see the panel:
///   flutter test --update-goldens test/workspace_panel_golden_test.dart
/// The PNG lands beside this file in `goldens/`.
///
/// macOS ONLY, and that is a measured decision rather than a convenience: the same PNG
/// compared on Debian fails with `2.29%, 8298px diff detected` because the two hosts
/// rasterise text with different hinting. A golden shared across hosts is a gate that
/// fails for a reason nobody is looking at — the same lesson as the Windows performance
/// ceiling — so the picture is recorded for the host that draws it and the layout is
/// held down everywhere by the overflow lane, which asserts no exception rather than
/// pixels.
void main() {
  final drawsPixels = Platform.isMacOS;
  const master = WorkspaceProjectItem(
    projectId: 'a1',
    path: 'groups/geometry/projects/master/master.orproj',
    name: 'Master 16:9',
  );
  const portrait = WorkspaceProjectItem(
    projectId: 'a2',
    path: 'groups/geometry/projects/portrait/portrait.orproj',
    name: 'Portrait cut',
    parentId: 'a1',
    forkedAtRevision: '3',
  );
  const episode = WorkspaceProjectItem(
    projectId: 'a3',
    path: 'groups/geometry/projects/episode-01/episode-01.orproj',
    name: 'Episode 01',
    parentId: 'a1',
    forkedAtRevision: '3',
  );
  const loose = WorkspaceProjectItem(
    projectId: 'b1',
    path: 'scratch.orproj',
    name: 'scratch.orproj',
  );
  const tree = WorkspaceTree(
    name: 'Geometry series',
    root: '/Users/someone/OR-Workspace',
    groups: [
      WorkspaceGroupItem(
        groupId: 'g1',
        name: 'geometry-series',
        path: 'groups/geometry-series',
        tags: ['series', 'geometry'],
        projects: [master, portrait, episode],
      ),
      WorkspaceGroupItem(
        groupId: 'g2',
        name: 'product-campaign',
        path: 'groups/product-campaign',
        tags: ['campaign'],
      ),
    ],
    loose: [loose],
  );

  /// A long group name, a long branch tag and a deep path must not overflow.
  ///
  /// The golden proves what the panel LOOKS like at one size. This proves it survives
  /// the sizes a person actually has: a narrow window is where a row of chips and a
  /// project name fight for the same line, and a RenderFlex overflow is an exception in
  /// a test rather than a warning.
  testWidgets('the panel survives the narrowest window without overflowing', (
    tester,
  ) async {
    const long = WorkspaceTree(
      name: 'A geometry series whose name is quite a lot longer than usual',
      root: '/Users/someone/OR-Workspace',
      groups: [
        WorkspaceGroupItem(
          groupId: 'g1',
          name: 'geometry-series-with-a-long-name',
          path: 'groups/geometry-series-with-a-long-name',
          tags: ['series', 'geometry', 'campaign', 'archive'],
          projects: [
            WorkspaceProjectItem(
              projectId: 'a1',
              path: 'groups/geometry/projects/master/master.orproj',
              name: 'Master 16:9',
              parentId: 'a0',
              forkedAtRevision: '128',
            ),
          ],
        ),
      ],
    );
    for (final width in <double>[320, 420, 600]) {
      tester.view.physicalSize = Size(width, 480);
      tester.view.devicePixelRatio = 1.0;
      addTearDown(tester.view.resetPhysicalSize);
      addTearDown(tester.view.resetDevicePixelRatio);
      await tester.pumpWidget(buildGoldenApp(WorkspacePanel(tree: long)));
      await tester.pumpAndSettle();
      expect(
        tester.takeException(),
        isNull,
        reason: 'the panel overflowed at ${width.toInt()} px',
      );
    }
  });

  testWidgets('the workspace panel renders as a person would read it', (
    tester,
  ) async {
    tester.view.physicalSize = const Size(720, 520);
    tester.view.devicePixelRatio = 1.0;
    addTearDown(tester.view.resetPhysicalSize);
    addTearDown(tester.view.resetDevicePixelRatio);

    await tester.pumpWidget(
      buildGoldenApp(
        // A fixed box, so the golden's size is the picture's size: capturing the
        // widget directly makes the image as tall as the content, which means a
        // change in the number of rows reads as "the images are different sizes"
        // rather than as a visible difference.
        SizedBox(
          width: 696,
          height: 480,
          child: Align(
            alignment: Alignment.topLeft,
            child: WorkspacePanel(
              tree: tree,
              findings: const ['groups/product-campaign is missing'],
              onOpenProject: (_) {},
            ),
          ),
        ),
      ),
    );
    await tester.pumpAndSettle();
    await expectLater(
      find.byType(SizedBox).first,
      matchesGoldenFile('goldens/workspace_panel.png'),
    );
  }, skip: !drawsPixels);
}

/// A material app on the product's own dark surface, so the golden is readable.
///
/// Scrollable, because the product puts the panel inside `OrPageLayout`, which scrolls.
/// A vertical Column in a fixed-height body is a container the product never uses, and
/// a lane that used it would be measuring its own harness.
Widget buildGoldenApp(Widget child) => MaterialApp(
  debugShowCheckedModeBanner: false,
  home: Scaffold(
    backgroundColor: OrColors.background,
    body: SingleChildScrollView(
      child: Padding(padding: const EdgeInsets.all(12), child: child),
    ),
  ),
);
