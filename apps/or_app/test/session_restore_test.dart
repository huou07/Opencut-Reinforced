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
}

/// A session handle placeholder.
///
/// [ProjectTab] carries a live handle but the tab model never calls into it, so a
/// restore lane can describe a row of tabs without a project behind each one.
class _FakeSession implements ProjectSessionHandle {}
