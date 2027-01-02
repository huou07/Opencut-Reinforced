import 'dart:io';

import 'package:flutter_test/flutter_test.dart';
import 'package:or_app/project/project_gateway.dart';
import 'package:or_app/shell/project_tabs.dart';
import 'package:or_app/shell/session_restore.dart';

/// The rules that decide whether closing the app loses the tab row.
///
/// Every one of these is a rule rather than a rendering, which is why they are
/// asserted on the model: a restore that silently forgets a tab is the defect this
/// whole slice exists to prevent, and a widget test would only see the pixels it
/// happens to draw.
void main() {
  final tabs = ProjectTabs.empty
      .open(ProjectTab(id: 'a', path: '/a.orproj', session: _FakeSession()))
      .open(ProjectTab(id: 'b', path: '/b.orproj', session: _FakeSession()));

  group('remembering a tab row', () {
    test('every tab with a known id is remembered, in order', () {
      final remembered = rememberedFrom(
        tabs,
        projectIdFor: (path) => switch (path) {
          '/a.orproj' => '11111111-1111-4111-8111-111111111111',
          '/b.orproj' => '22222222-2222-4222-8222-222222222222',
          _ => null,
        },
      );
      expect(remembered.tabs.length, 2);
      expect(remembered.tabs[0].path, '/a.orproj');
      expect(remembered.tabs[1].path, '/b.orproj');
    });

    test('a tab with no known id is skipped rather than guessed', () {
      final remembered = rememberedFrom(
        tabs,
        projectIdFor: (path) =>
            path == '/b.orproj' ? '22222222-2222-4222-8222-222222222222' : null,
      );
      expect(
        remembered.tabs.length,
        1,
        reason: 'a path is not an id, and a restored tab must name a project',
      );
      expect(remembered.tabs.single.path, '/b.orproj');
    });

    test('the active tab is remembered by project id, not by tab id', () {
      final remembered = rememberedFrom(
        tabs,
        projectIdFor: (path) => path == '/a.orproj'
            ? '11111111-1111-4111-8111-111111111111'
            : '22222222-2222-4222-8222-222222222222',
      );
      expect(
        remembered.activeProjectId,
        '22222222-2222-4222-8222-222222222222',
        reason: 'the second tab was opened last, so it is in front',
      );
    });

    test('an empty row is remembered as nothing', () {
      final remembered = rememberedFrom(
        ProjectTabs.empty,
        projectIdFor: (_) => '11111111-1111-4111-8111-111111111111',
      );
      expect(remembered.isEmpty, isTrue);
      expect(remembered.activeProjectId, isNull);
    });
  });

  group('a remembered playhead', () {
    test('survives as an exact fraction, not as a rounded number', () {
      const tab = RememberedTab(
        projectId: 'id',
        path: '/a.orproj',
        playhead: '7/3',
      );
      final time = tab.playheadTime;
      expect(time, isNotNull);
      expect(time!.numerator, BigInt.from(7));
      // The denominator is an int by type: it is bounded to a u32 by the parser, so
      // only the numerator can need a wider type.
      expect(time.denominator, 3);
      expect(time.canonical, '7/3');
    });

    test('is absent when the tab stored none', () {
      const tab = RememberedTab(projectId: 'id', path: '/a.orproj');
      expect(tab.playheadTime, isNull);
      expect(RememberedTab.encodePlayhead(null), '');
    });

    test('is unreadable rather than fatal when the text is malformed', () {
      const tab = RememberedTab(
        projectId: 'id',
        path: '/a.orproj',
        playhead: 'seven',
      );
      expect(
        tab.playheadTime,
        isNull,
        reason: 'a broken playhead must not stop the tab from restoring',
      );
    });

    test('a zero denominator is refused rather than divided by', () {
      const tab = RememberedTab(
        projectId: 'id',
        path: '/a.orproj',
        playhead: '1/0',
      );
      expect(tab.playheadTime, isNull);
    });
  });

  group('a remembered view', () {
    test('carries the playhead and the place, not the selection alone', () {
      const tab = RememberedTab(
        projectId: 'id',
        path: '/a.orproj',
        playhead: '7/3',
        selectedClipId: 'clip',
        selectedTrackId: 'track',
      );
      final view = tab.view;
      expect(view.isEmpty, isFalse);
      expect(view.playhead?.canonical, '7/3');
      expect(view.selectedClipId, 'clip');
      expect(view.selectedTrackId, 'track');
    });

    test('is empty when the tab remembered nothing', () {
      const tab = RememberedTab(projectId: 'id', path: '/a.orproj');
      expect(tab.view.isEmpty, isTrue);
    });

    test('a malformed playhead leaves the view empty rather than fatal', () {
      const tab = RememberedTab(
        projectId: 'id',
        path: '/a.orproj',
        playhead: 'seven',
      );
      expect(
        tab.view.isEmpty,
        isTrue,
        reason: 'a broken playhead must not stop the tab from restoring',
      );
    });
  });

  group('memory store', () {
    test('a saved row is the row that loads', () async {
      final store = MemorySessionStore();
      const saved = RememberedSession(
        tabs: [RememberedTab(projectId: 'id', path: '/a.orproj')],
        activeProjectId: 'id',
      );
      await store.save(saved);
      final loaded = await store.load();
      expect(loaded.tabs.single.path, '/a.orproj');
      expect(loaded.activeProjectId, 'id');
      expect(store.saves, 1);
    });
  });

  group('watching the canonical tab file', () {
    test('the memory store has no watch, so the shell keeps its fallback', () {
      expect(MemorySessionStore().watch(), isNull);
    });

    test('an atomic temp+rename of tabs.json emits a change', () async {
      // The browser writes the canonical workspace atomically (temp file +
      // rename), which replaces the inode; watching the FILE loses the event,
      // so the store watches the support directory and filters on tabs.json.
      // This lane pins that an atomic replacement is reported (the fix for the
      // 1.5 s polling timer in the 2026-12-28 audit).
      final directory = await Directory.systemTemp.createTemp('or-tabs-watch-');
      addTearDown(() => directory.delete(recursive: true));
      final store = PersistentSessionStore(
        supportDirectory: () async => directory,
      );
      final stream = store.watch();
      expect(stream, isNotNull);
      final changes = <int>[];
      final subscription = stream!.listen((_) => changes.add(changes.length));
      addTearDown(subscription.cancel);
      // Give the directory watch a moment to arm.
      await Future<void>.delayed(const Duration(milliseconds: 200));
      final tabs = File(
        '${directory.path}${Platform.pathSeparator}${PersistentSessionStore.fileName}',
      );
      final temp = File('${tabs.path}.tmp-test');
      await temp.writeAsString('{"tabs": []}');
      await temp.rename(tabs.path);
      final deadline = DateTime.now().add(const Duration(seconds: 4));
      while (changes.isEmpty && DateTime.now().isBefore(deadline)) {
        await Future<void>.delayed(const Duration(milliseconds: 50));
      }
      expect(
        changes,
        isNotEmpty,
        reason: 'an atomic rename of tabs.json must wake the workspace sync',
      );
    });
  });

  group('groups are remembered', () {
    ProjectTab tabOf(String id) => ProjectTab(
      id: id,
      path: '/projects/$id.orproj',
      session: _FakeSession(),
      name: id,
    );

    test('a group and the tabs in it survive the round trip', () {
      var tabs = ProjectTabs.empty
          .open(tabOf('a'))
          .open(tabOf('b'))
          .createGroup('Episode 01');
      final groupId = tabs.groups.single.id;
      tabs = tabs.assignGroup('a', groupId).setGroupCollapsed(groupId, true);
      final remembered = rememberedFrom(
        tabs,
        projectIdFor: (path) => 'project-${path.split('/').last}',
      );
      expect(remembered.groups.length, 1);
      expect(remembered.groups.single.name, 'Episode 01');
      expect(remembered.groups.single.collapsed, isTrue);
      expect(
        remembered.tabs
            .firstWhere((tab) => tab.path.endsWith('a.orproj'))
            .groupId,
        groupId,
      );
      expect(
        remembered.tabs
            .firstWhere((tab) => tab.path.endsWith('b.orproj'))
            .groupId,
        isNull,
      );
    });

    test('a group whose every tab was skipped is not remembered', () {
      var tabs = ProjectTabs.empty
          .open(tabOf('a'))
          .open(tabOf('b'))
          .createGroup('Episode 01');
      final groupId = tabs.groups.single.id;
      // ONLY 'b' is in the group, and only 'a' keeps a known id — so the group has no
      // remembered tab left at all.
      tabs = tabs.assignGroup('b', groupId);
      final remembered = rememberedFrom(
        tabs,
        // A project moved away: its tab is skipped, which is the whole reason the ids
        // are looked up rather than stored on the tab.
        projectIdFor: (path) => path.contains('a.orproj') ? 'project-a' : null,
      );
      expect(remembered.tabs.length, 1);
      // Remembering it would restore an EMPTY heading: a group in the strip with no
      // way to put anything in it, left over from a project that is gone.
      expect(remembered.groups, isEmpty);
    });

    test('an ungrouped session remembers no groups at all', () {
      final tabs = ProjectTabs.empty.open(tabOf('a'));
      final remembered = rememberedFrom(
        tabs,
        projectIdFor: (path) => 'project-${path.split('/').last}',
      );
      expect(remembered.groups, isEmpty);
    });

    test('the memory store keeps the groups it was given', () async {
      final store = MemorySessionStore();
      const remembered = RememberedSession(
        tabs: [
          RememberedTab(projectId: 'p', path: '/p.orproj', groupId: 'g-1'),
        ],
        groups: [
          RememberedGroup(id: 'g-1', name: 'Episode 01', collapsed: true),
        ],
      );
      await store.save(remembered);
      final loaded = await store.load();
      expect(loaded.groups.single.name, 'Episode 01');
      expect(loaded.groups.single.collapsed, isTrue);
      expect(loaded.tabs.single.groupId, 'g-1');
    });
  });
}

/// A session handle placeholder.
///
/// [ProjectTab] carries a live handle but the tab model never calls into it, so a
/// restore lane can describe a row of tabs without a project behind each one.
class _FakeSession implements ProjectSessionHandle {}
