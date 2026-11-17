import 'package:flutter/material.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:or_app/project/project_gateway.dart';
import 'package:or_app/shell/project_tab_strip.dart';
import 'package:or_app/shell/project_tabs.dart';

class _FakeSession implements ProjectSessionHandle {
  const _FakeSession(this.id);

  final String id;
}

ProjectTab tab(String id, {bool dirty = false, String? activity}) {
  return ProjectTab(
    id: id,
    path: '/projects/$id.orproj',
    session: _FakeSession(id),
    name: id,
    dirty: dirty,
    activity: activity,
  );
}

Future<void> pumpStrip(
  WidgetTester tester,
  ProjectTabs tabs, {
  void Function(String id)? onActivate,
  void Function(String id)? onClose,
  void Function(String id, int to)? onMove,
}) async {
  await tester.pumpWidget(
    MaterialApp(
      home: Scaffold(
        body: ProjectTabStrip(
          tabs: tabs,
          onActivate: onActivate ?? (_) {},
          onClose: onClose ?? (_) {},
          onMove: onMove ?? (_, _) {},
        ),
      ),
    ),
  );
}

void main() {
  testWidgets('the strip shows every open project and marks the active one', (
    tester,
  ) async {
    final tabs = ProjectTabs.empty
        .open(tab('alpha'))
        .open(tab('beta'))
        .activate('alpha');
    await pumpStrip(tester, tabs);
    expect(find.text('alpha'), findsOneWidget);
    expect(find.text('beta'), findsOneWidget);

    final activeChip = tester.widget<Material>(
      find
          .ancestor(
            of: find.byKey(const ValueKey<String>('project-tab-alpha')),
            matching: find.byType(Material),
          )
          .first,
    );
    final inactiveChip = tester.widget<Material>(
      find
          .ancestor(
            of: find.byKey(const ValueKey<String>('project-tab-beta')),
            matching: find.byType(Material),
          )
          .first,
    );
    expect(
      activeChip.color,
      isNot(inactiveChip.color),
      reason: 'the tab in front must look different from the ones behind it',
    );
  });

  testWidgets('an empty strip draws nothing at all', (tester) async {
    await pumpStrip(tester, ProjectTabs.empty);
    expect(find.byType(Material), findsWidgets);
    expect(
      find.byKey(const ValueKey<String>('project-tab-alpha')),
      findsNothing,
    );
  });

  testWidgets(
    'tapping a tab reports the activation and closing reports the id',
    (tester) async {
      String? activated;
      String? closed;
      final tabs = ProjectTabs.empty.open(tab('alpha')).open(tab('beta'));
      await pumpStrip(
        tester,
        tabs,
        onActivate: (id) => activated = id,
        onClose: (id) => closed = id,
      );
      await tester.tap(find.byKey(const ValueKey<String>('project-tab-alpha')));
      expect(activated, 'alpha');
      await tester.tap(
        find.byKey(const ValueKey<String>('project-tab-close-beta')),
      );
      expect(closed, 'beta');
    },
  );

  testWidgets('an unsaved tab shows its dot and a busy one shows a spinner', (
    tester,
  ) async {
    final tabs = ProjectTabs.empty
        .open(tab('dirty', dirty: true))
        .open(tab('busy', activity: 'Exporting'));
    await pumpStrip(tester, tabs);
    expect(
      find.byKey(const ValueKey<String>('project-tab-dirty-dirty')),
      findsOneWidget,
    );
    expect(
      find.byKey(const ValueKey<String>('project-tab-activity')),
      findsOneWidget,
    );
    expect(
      find.byKey(const ValueKey<String>('project-tab-dirty-busy')),
      findsNothing,
      reason: 'a busy tab is not necessarily unsaved',
    );
  });

  testWidgets('a drag reports the destination the model expects', (
    tester,
  ) async {
    (String, int)? moved;
    final tabs = ProjectTabs.empty
        .open(tab('alpha'))
        .open(tab('beta'))
        .open(tab('gamma'));
    await pumpStrip(tester, tabs, onMove: (id, to) => moved = (id, to));

    // Drag the first tab past the second. The listener owns the whole chip, so
    // the drag starts on the chip's own surface.
    final first = find.byKey(const ValueKey<String>('alpha'));
    final target = find.byKey(const ValueKey<String>('gamma'));
    final gesture = await tester.startGesture(tester.getCenter(first));
    await tester.pump(const Duration(milliseconds: 200));
    await gesture.moveTo(tester.getCenter(target));
    await tester.pump(const Duration(milliseconds: 200));
    await gesture.up();
    await tester.pumpAndSettle();
    expect(
      moved,
      isNotNull,
      reason: 'a completed drag must report a destination',
    );
    expect(moved!.$1, 'alpha');
    // The destination is what the framework already adjusted for the removal, so
    // it is the index the model should insert at — not the pre-removal index the
    // older callback reported. Asserting it is what stops this lane passing while
    // the strip asks the model to move a tab one place too far.
    expect(
      moved!.$2,
      1,
      reason: 'dragging the first tab past the second lands it at index 1',
    );
  });
}
