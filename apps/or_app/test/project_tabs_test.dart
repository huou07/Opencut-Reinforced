import 'package:flutter_test/flutter_test.dart';
import 'package:or_app/project/project_gateway.dart';
import 'package:or_app/shell/project_tabs.dart';

class _FakeSession implements ProjectSessionHandle {
  const _FakeSession(this.id);

  final String id;
}

ProjectTab tab(String id, {String? path, bool dirty = false}) {
  return ProjectTab(
    id: id,
    path: path ?? '/projects/$id.orproj',
    session: _FakeSession(id),
    name: id,
    dirty: dirty,
  );
}

void main() {
  test('a project is never open in two tabs', () {
    final tabs = ProjectTabs.empty.open(tab('a')).open(tab('b')).open(tab('a'));
    expect(tabs.tabs.length, 2);
    expect(tabs.activeId, 'a');
  });

  test('the same path cannot be opened twice under another id', () {
    final tabs = ProjectTabs.empty
        .open(tab('a', path: '/p/one.orproj'))
        .open(tab('b', path: '/p/one.orproj'));
    expect(tabs.tabs.length, 1);
    expect(tabs.activeId, 'a');
  });

  test('closing the active tab activates its neighbour', () {
    final tabs = ProjectTabs.empty
        .open(tab('a'))
        .open(tab('b'))
        .open(tab('c'))
        .activate('b');
    final afterMiddle = tabs.close('b');
    expect(
      afterMiddle.activeId,
      'c',
      reason: 'a middle tab falls to its right',
    );

    final afterLast = afterMiddle.close('c');
    expect(afterLast.activeId, 'a', reason: 'the last tab falls to its left');

    final afterAll = afterLast.close('a');
    expect(afterAll.activeId, isNull);
    expect(afterAll.isEmpty, isTrue);
  });

  test('closing an inactive tab keeps the active one', () {
    final tabs = ProjectTabs.empty.open(tab('a')).open(tab('b')).activate('a');
    final after = tabs.close('b');
    expect(after.activeId, 'a');
    expect(after.tabs.length, 1);
  });

  test('moving a tab does not change which one is in front', () {
    final tabs = ProjectTabs.empty
        .open(tab('a'))
        .open(tab('b'))
        .open(tab('c'))
        .activate('a');
    final moved = tabs.move('a', 2);
    expect(moved.tabs.map((tab) => tab.id).toList(), ['b', 'c', 'a']);
    expect(moved.activeId, 'a');
  });

  test('a move past the end clamps instead of throwing', () {
    final tabs = ProjectTabs.empty.open(tab('a')).open(tab('b'));
    final moved = tabs.move('a', 99);
    expect(moved.tabs.map((tab) => tab.id).toList(), ['b', 'a']);
  });

  test('activating a tab that is not open changes nothing', () {
    final tabs = ProjectTabs.empty.open(tab('a'));
    expect(tabs.activate('nope').activeId, 'a');
  });

  test('the unsaved question has one answer', () {
    final tabs = ProjectTabs.empty
        .open(tab('a', dirty: true))
        .open(tab('b'))
        .open(tab('c', dirty: true));
    expect(tabs.dirtyCount, 2);
    expect(tabs.unsaved.map((tab) => tab.id).toList(), ['a', 'c']);
  });

  test('an update keeps the tab in place and its session', () {
    final tabs = ProjectTabs.empty.open(tab('a')).open(tab('b'));
    final updated = tabs.update(
      'a',
      (tab) => tab.copyWith(name: 'Renamed', dirty: true),
    );
    expect(updated.tabs.first.name, 'Renamed');
    expect(updated.tabs.first.dirty, isTrue);
    expect(updated.tabs.first.session, same(tabs.tabs.first.session));
    expect(updated.activeId, tabs.activeId);
  });

  test(
    'a tab with no name falls back to its file name, on either separator',
    () {
      // Both shapes appear in practice: a path is whatever the picker produced, and
      // a project copied between hosts keeps its own separators. Splitting on
      // `Platform.pathSeparator` alone showed the whole path on Windows for a
      // `/`-separated one, which is how this lane came to exist.
      const posix = ProjectTab(
        id: 'x',
        path: '/projects/some episode.orproj',
        session: _FakeSession('x'),
      );
      expect(posix.title, 'some episode.orproj');

      const windows = ProjectTab(
        id: 'y',
        path: r'C:\Users\hp\projects\another project.orproj',
        session: _FakeSession('y'),
      );
      expect(windows.title, 'another project.orproj');

      // A drive root is a legal path with no separator to split at.
      const root = ProjectTab(
        id: 'z',
        path: 'plain.orproj',
        session: _FakeSession('z'),
      );
      expect(root.title, 'plain.orproj');
    },
  );
}
