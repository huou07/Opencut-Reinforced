import 'package:flutter_test/flutter_test.dart';
import 'package:or_app/project/project_gateway.dart';
import 'package:or_app/shell/project_tabs.dart';

class _FakeSession implements ProjectSessionHandle {
  const _FakeSession(this.id);

  final String id;
}

ProjectTab tab(String id, {bool dirty = false}) {
  return ProjectTab(
    id: id,
    path: '/projects/$id.orproj',
    session: _FakeSession(id),
    name: id,
    dirty: dirty,
  );
}

ProjectTabs threeTabs() =>
    ProjectTabs.empty.open(tab('a')).open(tab('b')).open(tab('c'));

void main() {
  test('deleting a group leaves its tabs open and ungrouped', () {
    var tabs = threeTabs().createGroup('Episode 01');
    final id = tabs.groups.single.id;
    tabs = tabs.assignGroup('a', id).assignGroup('b', id);
    tabs = tabs.deleteGroup(id);
    // The gesture was "tidy the strip". Closing a project is a different gesture,
    // and a delete that closed two of them would discard unsaved work.
    expect(tabs.tabs.length, 3);
    expect(tabs.tabs.map((tab) => tab.groupId), everyElement(isNull));
    expect(tabs.groups, isEmpty);
    expect(tabs.activeId, 'c');
  });

  test('a group rename keeps every tab pointing at it', () {
    var tabs = threeTabs().createGroup('untitled');
    final id = tabs.groups.single.id;
    tabs = tabs.assignGroup('a', id).renameGroup(id, '  Episode 01  ');
    // The tab stores the ID, so a rename cannot strand it. Storing the name would.
    expect(tabs.tabFor('a')!.groupId, id);
    expect(tabs.groupFor('a')!.name, 'Episode 01');
  });

  test('collapsing a group hides its tabs without closing them', () {
    var tabs = threeTabs().createGroup('Episode 01');
    final id = tabs.groups.single.id;
    tabs = tabs.assignGroup('a', id).assignGroup('b', id);
    tabs = tabs.setGroupCollapsed(id, true);
    expect(tabs.tabs.length, 3, reason: 'collapsing must not close a tab');
    // The active tab stays visible: a strip that hides the tab in front shows nothing
    // while an editor is open behind it.
    expect(tabs.visible.map((tab) => tab.id), ['c']);
    expect(tabs.setGroupCollapsed(id, false).visible.length, 3);
  });

  test('the active tab is drawn even when its group is collapsed', () {
    var tabs = threeTabs().createGroup('Episode 01');
    final id = tabs.groups.single.id;
    // BOTH tabs are in the group, so collapsing genuinely hides one of them.
    tabs = tabs.assignGroup('a', id).assignGroup('b', id).activate('a');
    tabs = tabs.setGroupCollapsed(id, true);
    // 'a' is active and drawn; 'b' is in the same collapsed group and hidden; 'c' was
    // never grouped.
    expect(tabs.visible.map((tab) => tab.id), ['a', 'c']);
  });

  test('a tab cannot be put in a group that is not there', () {
    final tabs = threeTabs().assignGroup('a', 'no-such-group');
    expect(tabs.tabFor('a')!.groupId, isNull);
  });

  test('a blank group name makes nothing', () {
    final tabs = threeTabs().createGroup('   ');
    expect(tabs.groups, isEmpty);
  });

  test('a group name over the shared byte bound is refused', () {
    final tabs = threeTabs().createGroup('a' * 49);
    expect(tabs.groups, isEmpty);
    final ok = threeTabs().createGroup('a' * 48);
    expect(ok.groups, hasLength(1));
    expect(
      ok.renameGroup(ok.groups.single.id, 'b' * 49).groups.single.name,
      'a' * 48,
    );
  });

  test('a group can hold at most thirty-two labels', () {
    var tabs = ProjectTabs.empty;
    for (var index = 0; index < ProjectTabs.maxGroups + 1; index++) {
      tabs = tabs.createGroup('Group $index');
    }
    expect(tabs.groups, hasLength(ProjectTabs.maxGroups));
  });

  test(
    'assigning a tab joins the existing group run without duplicate headings',
    () {
      var tabs = threeTabs().createGroup('Episode 01');
      final groupId = tabs.groups.single.id;
      // Group the first and last tabs, leaving the middle one ungrouped.
      tabs = tabs.assignGroup('a', groupId).assignGroup('c', groupId);
      expect(tabs.tabs.map((tab) => tab.id), ['a', 'c', 'b']);
      final entries = tabs.stripEntries;
      expect(
        entries.where((entry) => entry.isHeading).length,
        1,
        reason: 'one group has one heading, even when tabs were assigned out of order',
      );
    },
  );

  test('an empty group keeps its heading so it remains manageable', () {
    var tabs = threeTabs().createGroup('Episode 01');
    final groupId = tabs.groups.single.id;
    tabs = tabs.assignGroup('a', groupId).close('a');
    final headings = tabs.stripEntries
        .where((entry) => entry.isHeading)
        .toList();
    expect(headings, hasLength(1));
    expect(headings.single.group?.id, groupId);
  });

  test('two groups may share a name and keep distinct ids', () {
    final tabs = threeTabs().createGroup('Episode').createGroup('episode');
    expect(tabs.groups.length, 2);
    expect(tabs.groups[0].id, isNot(tabs.groups[1].id));
    expect(tabs.groups[0].name, 'Episode');
  });

  test('a closed tab leaves no group membership behind', () {
    var tabs = threeTabs().createGroup('Episode 01');
    final id = tabs.groups.single.id;
    tabs = tabs.assignGroup('a', id).close('a');
    expect(tabs.groupFor('a'), isNull);
    expect(tabs.groups.length, 1, reason: 'the empty group is still a group');
  });

  group('moving in a strip that hides rows', () {
    ProjectTabs grouped({required bool collapsed}) {
      var tabs = threeTabs().createGroup('Episode 01');
      final id = tabs.groups.single.id;
      tabs = tabs.assignGroup('a', id).assignGroup('b', id);
      return collapsed ? tabs.setGroupCollapsed(id, true) : tabs;
    }

    test('a drag between two visible slots lands in the full order', () {
      final tabs = grouped(collapsed: true);
      // 'a' and 'b' are hidden, so the strip shows ['c'] by itself. Expand to get a
      // visible pair and prove a drag moves the tab among the HIDDEN ones correctly.
      final expanded = grouped(collapsed: false);
      expect(expanded.visible.map((tab) => tab.id), ['a', 'b', 'c']);
      final moved = expanded.moveWithinVisible('c', 0);
      expect(moved.tabs.map((tab) => tab.id), ['c', 'a', 'b']);
      expect(moved.tabs.map((tab) => tab.groupId).toList(), [
        null,
        expanded.groups.single.id,
        expanded.groups.single.id,
      ], reason: 'a drag must move the tab, not take it out of its group');
      expect(tabs.tabs.length, 3);
    });

    test('a drag with a hidden group keeps every tab and its group', () {
      var tabs = grouped(collapsed: true)
          .setGroupCollapsed(grouped(collapsed: true).groups.single.id, true);
      final id = tabs.groups.single.id;
      tabs = tabs.activate('c');
      final moved = tabs.moveWithinVisible('c', 0);
      // 'c' was the only visible row and is already in front, so nothing should move
      // and nothing should be lost.
      expect(moved.tabs.length, 3);
      expect(moved.groupFor('a')?.id, id);
      expect(moved.groupFor('b')?.id, id);
    });
  });
}
