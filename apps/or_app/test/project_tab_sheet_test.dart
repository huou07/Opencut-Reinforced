import 'package:flutter/material.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:or_app/project/project_gateway.dart';
import 'package:or_app/shell/project_tab_strip.dart';
import 'package:or_app/shell/project_tabs.dart';

class _FakeSession implements ProjectSessionHandle {
  const _FakeSession(this.id);
  final String id;
}

ProjectTab tab(String id) => ProjectTab(
  id: id,
  path: '/projects/$id.orproj',
  session: _FakeSession(id),
  name: id,
);

ProjectTabs groupedTabs() {
  var tabs = ProjectTabs.empty
      .open(tab('alpha'))
      .open(tab('bravo'))
      .open(tab('charlie'))
      .createGroup('Episode 01')
      .createGroup('Episode 02');
  final first = tabs.groups[0].id;
  final second = tabs.groups[1].id;
  tabs = tabs
      .assignGroup('alpha', first)
      .assignGroup('bravo', first)
      .assignGroup('charlie', second)
      .activate('alpha');
  return tabs;
}

void main() {
  testWidgets('a group heading reports its rename control', (tester) async {
    final tabs = groupedTabs();
    String? renamed;
    await tester.pumpWidget(
      MaterialApp(
        home: Scaffold(
          body: ProjectTabStrip(
            tabs: tabs,
            onActivate: (_) {},
            onClose: (_) {},
            onMove: (_, _) {},
            onRenameGroup: (id) => renamed = id,
          ),
        ),
      ),
    );
    final first = tabs.groups.first.id;
    await tester.tap(find.byKey(ValueKey('project-group-rename-$first')));
    await tester.pumpAndSettle();
    expect(renamed, first);
  });

  testWidgets('a tab with two groups chooses which group to join', (
    tester,
  ) async {
    final tabs = groupedTabs();
    String? assignedTo;
    await tester.pumpWidget(
      MaterialApp(
        home: Scaffold(
          body: ProjectTabStrip(
            tabs: tabs,
            onActivate: (_) {},
            onClose: (_) {},
            onMove: (_, _) {},
            onAssignGroup: (tabId, groupId) {
              expect(tabId, 'alpha');
              assignedTo = groupId;
            },
          ),
        ),
      ),
    );
    await tester.tap(find.byKey(const ValueKey('project-tab-group-alpha')));
    await tester.pumpAndSettle();
    expect(find.text('Episode 02'), findsWidgets);
    await tester.tap(find.text('Episode 02').last);
    await tester.pumpAndSettle();
    expect(assignedTo, tabs.groups[1].id);
  });

  testWidgets('the compact sheet shows grouped tabs and reports actions', (
    tester,
  ) async {
    final tabs = groupedTabs();
    final activated = <String>[];
    final toggled = <String>[];
    final closed = <String>[];
    var newProject = 0;
    var newGroup = 0;
    await tester.pumpWidget(
      MaterialApp(
        home: Scaffold(
          body: ProjectTabsSheet(
            tabs: tabs,
            onActivate: activated.add,
            onClose: closed.add,
            onToggleGroup: (id, collapsed) {
              expect(collapsed, isTrue);
              toggled.add(id);
            },
            onDeleteGroup: (_) {},
            onRenameGroup: (_) {},
            onCreateGroup: () => newGroup++,
            onAssignGroup: (_, _) {},
            onNewProject: () => newProject++,
            onOpenProject: () {},
          ),
        ),
      ),
    );
    expect(find.byKey(const ValueKey('project-tabs-sheet')), findsOneWidget);
    expect(find.text('Episode 01 · 2'), findsOneWidget);
    expect(find.text('Episode 02 · 1'), findsOneWidget);
    expect(find.byKey(const ValueKey('tabs-sheet-tab-alpha')), findsOneWidget);

    await tester.tap(find.byKey(const ValueKey('tabs-sheet-tab-bravo')));
    expect(activated, ['bravo']);
    await tester.tap(
      find.byKey(const ValueKey('tabs-sheet-close-tab-charlie')),
    );
    expect(closed, ['charlie']);
    await tester.tap(
      find.byKey(ValueKey('tabs-sheet-toggle-${tabs.groups[0].id}')),
    );
    expect(toggled, [tabs.groups[0].id]);
    await tester.tap(find.byKey(const ValueKey('tabs-sheet-new-project')));
    await tester.tap(find.byKey(const ValueKey('tabs-sheet-new-group')));
    expect(newProject, 1);
    expect(newGroup, 1);
  });
}
