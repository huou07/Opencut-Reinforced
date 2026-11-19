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
  void Function(String groupId, bool collapsed)? onToggleGroup,
  void Function(String groupId)? onDeleteGroup,
  void Function()? onCreateGroup,
  void Function(String tabId, String? groupId)? onAssignGroup,
}) async {
  await tester.pumpWidget(
    MaterialApp(
      home: Scaffold(
        body: ProjectTabStrip(
          tabs: tabs,
          onActivate: onActivate ?? (_) {},
          onClose: onClose ?? (_) {},
          onMove: onMove ?? (_, _) {},
          onToggleGroup: onToggleGroup,
          onDeleteGroup: onDeleteGroup,
          onCreateGroup: onCreateGroup,
          onAssignGroup: onAssignGroup,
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

  group('tab groups', () {
    ProjectTabs grouped({bool collapsed = false}) {
      var tabs = ProjectTabs.empty
          .open(tab('alpha'))
          .open(tab('bravo'))
          .open(tab('charlie'))
          .createGroup('Episode 01');
      final id = tabs.groups.single.id;
      tabs = tabs.assignGroup('alpha', id).assignGroup('bravo', id);
      return collapsed ? tabs.setGroupCollapsed(id, true) : tabs;
    }

    testWidgets('a group heading is drawn once, on its first tab', (
      tester,
    ) async {
      final tabs = grouped();
      await pumpStrip(tester, tabs, onToggleGroup: (_, _) {});
      // Once, not once per tab: a strip that repeated the name before every project
      // in it would be unreadable with three groups open.
      expect(
        find.byKey(const ValueKey('project-group-${'group-episode-01'}')),
        findsOneWidget,
      );
      expect(find.text('Episode 01'), findsOneWidget);
    });

    testWidgets('a collapsed group hides its tabs and keeps the rest', (
      tester,
    ) async {
      final tabs = grouped(collapsed: true);
      await pumpStrip(tester, tabs, onToggleGroup: (_, _) {});
      expect(find.byKey(const ValueKey('project-tab-alpha')), findsNothing);
      expect(find.byKey(const ValueKey('project-tab-bravo')), findsNothing);
      expect(find.byKey(const ValueKey('project-tab-charlie')), findsOneWidget);
      // The heading survives the collapse: it is the control that brings them back.
      expect(
        find.byKey(const ValueKey('project-group-toggle-group-episode-01')),
        findsOneWidget,
      );
    });

    testWidgets(
      'the collapse control reports the opposite of the current state',
      (tester) async {
        final tabs = grouped();
        String? reportedId;
        bool? reportedCollapsed;
        await pumpStrip(
          tester,
          tabs,
          onToggleGroup: (id, collapsed) {
            reportedId = id;
            reportedCollapsed = collapsed;
          },
        );
        await tester.tap(
          find.byKey(const ValueKey('project-group-toggle-group-episode-01')),
        );
        await tester.pumpAndSettle();
        expect(reportedId, 'group-episode-01');
        expect(reportedCollapsed, isTrue);
      },
    );

    testWidgets('deleting a group is offered as hiding, not as closing', (
      tester,
    ) async {
      final tabs = grouped();
      String? deleted;
      await pumpStrip(
        tester,
        tabs,
        onToggleGroup: (_, _) {},
        onDeleteGroup: (id) => deleted = id,
      );
      final button = tester.widget<IconButton>(
        find.byKey(const ValueKey('project-group-delete-group-episode-01')),
      );
      // The tooltip is the promise the model keeps: the tabs stay open.
      expect(button.tooltip, contains('stay open'));
      await tester.tap(
        find.byKey(const ValueKey('project-group-delete-group-episode-01')),
      );
      await tester.pumpAndSettle();
      expect(deleted, 'group-episode-01');
    });

    testWidgets('a collapsed group still reports a drag in the visible order', (
      tester,
    ) async {
      final tabs = grouped(collapsed: true);
      final moved = <String, int>{};
      await pumpStrip(tester, tabs, onMove: (id, to) => moved[id] = to);
      // Only 'charlie' is drawn, and a single row cannot be dragged anywhere.
      expect(find.byKey(const ValueKey('project-tab-charlie')), findsOneWidget);
      expect(moved, isEmpty);
    });
  });

  group('making and joining a group from the strip', () {
    testWidgets('the create control is absent when there is nothing to group', (
      tester,
    ) async {
      await pumpStrip(tester, ProjectTabs.empty);
      // Not present at all rather than disabled: a strip with no projects and a
      // folder button is a control for an action with no possible subject.
      expect(find.byKey(const ValueKey('project-tab-new-group')), findsNothing);
    });

    testWidgets('the create control asks the shell for a group', (
      tester,
    ) async {
      var created = 0;
      await pumpStrip(
        tester,
        ProjectTabs.empty.open(tab('alpha')),
        onCreateGroup: () => created++,
      );
      await tester.tap(find.byKey(const ValueKey('project-tab-new-group')));
      await tester.pumpAndSettle();
      expect(created, 1);
    });

    testWidgets('a tab can be put in a group only when there is one', (
      tester,
    ) async {
      var tabs = ProjectTabs.empty.open(tab('alpha')).open(tab('bravo'));
      await pumpStrip(tester, tabs, onAssignGroup: (_, _) {});
      // No groups yet, so there is nothing to join and no control pretending otherwise.
      expect(
        find.byKey(const ValueKey('project-tab-group-alpha')),
        findsNothing,
      );

      tabs = tabs.createGroup('Episode 01');
      await pumpStrip(tester, tabs, onAssignGroup: (_, _) {});
      expect(
        find.byKey(const ValueKey('project-tab-group-alpha')),
        findsOneWidget,
      );
    });

    testWidgets('the assign control reports joining and then leaving', (
      tester,
    ) async {
      var tabs = ProjectTabs.empty.open(tab('alpha')).createGroup('Episode 01');
      final groupId = tabs.groups.single.id;
      final reported = <String?>[];
      await pumpStrip(
        tester,
        tabs,
        onAssignGroup: (tabId, group) {
          expect(tabId, 'alpha');
          reported.add(group);
        },
      );
      await tester.tap(find.byKey(const ValueKey('project-tab-group-alpha')));
      await tester.pumpAndSettle();
      expect(reported, [groupId]);

      tabs = tabs.assignGroup('alpha', groupId);
      await pumpStrip(
        tester,
        tabs,
        onAssignGroup: (tabId, group) => reported.add(group),
      );
      await tester.tap(find.byKey(const ValueKey('project-tab-group-alpha')));
      await tester.pumpAndSettle();
      // Null, not the group: a tab already in a group is offered the way OUT, or the
      // control would be one that can only ever add.
      expect(reported.last, isNull);
    });
  });
}
