// What the browser reports about the host it is talking to.
//
// The answers here are the shapes `crates/or_web/src/server.rs` produces, which its
// own `tests/server.rs` asserts against `or_core::app_info()` and
// `or_core::capabilities()`. The lane exists so the page cannot drift from the
// route: two answers to "which build is this" is one too many.
import 'package:flutter_test/flutter_test.dart';
import 'package:or_app/core_gateway_web.dart';
import 'package:or_app/project/project_gateway.dart';
import 'package:or_app/project/remote_project_gateway.dart';

class _Answers implements RemoteProjectTransport {
  _Answers(this.values);

  final Map<String, Map<String, Object?>> values;
  final List<String> paths = [];

  @override
  Future<Map<String, Object?>> get(String path) async {
    paths.add(path);
    return values[path] ?? const {};
  }

  @override
  Future<Map<String, Object?>> post(
    String path,
    Map<String, Object?> body,
  ) async => const {};
  @override
  Stream<Map<String, Object?>> events() =>
      const Stream<Map<String, Object?>>.empty();
}

void main() {
  test('the version a page shows is the host\'s', () async {
    final transport = _Answers({
      '/api/app-info': {
        'name': 'Opencut Reinforced',
        'version': '0.1.32',
        'core_api_version': 3,
        'license': 'AGPL-3.0-only',
      },
    });
    final info = await WebCoreGateway(transport).appInfo();
    expect(info.name, 'Opencut Reinforced');
    expect(info.version, '0.1.32');
    expect(info.coreApiVersion, 3);
    expect(transport.paths, ['/api/app-info']);
  });

  test('the catalogue a page shows is the host\'s, entry for entry', () async {
    final transport = _Answers({
      '/api/assets': {
        'assets': [
          {
            'id': 'or-sfx-click',
            'label': 'Click',
            'kind': 'sound_effect',
            'summary': 'A short tick, for a cut.',
            'tags': ['ui', 'short'],
            'licence': 'CC0-1.0',
            'needs_credit': false,
            'commercial_use': true,
            'derivatives': true,
            'share_alike': false,
            'attribution': '',
            'origin': 'generated',
            'author': 'OR',
            'sha256': 'abc123',
            'bytes': 3884,
            'generated': true,
          },
        ],
      },
    });
    final entries = await WebCoreGateway(transport).searchAssets();
    expect(transport.paths, ['/api/assets']);
    expect(entries.single.id, 'or-sfx-click');
    expect(entries.single.kind, 'sound_effect');
    expect(entries.single.tags, ['ui', 'short']);
    expect(entries.single.commercialUse, isTrue);
    expect(entries.single.needsCredit, isFalse);
    expect(entries.single.bytes, 3884);
    expect(entries.single.hasFile, isTrue);
  });

  test('a search asks the host to narrow it, not the page', () async {
    final transport = _Answers(const {
      '/api/assets?query=clap+ping&kind=sound_effect&commercial_only=1': {
        'assets': <Object?>[],
      },
    });
    await WebCoreGateway(transport).searchAssets(
      query: 'clap ping',
      kind: 'sound_effect',
      commercialOnly: true,
    );
    expect(transport.paths, [
      '/api/assets?query=clap+ping&kind=sound_effect&commercial_only=1',
    ]);
  });

  test('a host that answers no list is refused by name', () async {
    final transport = _Answers(const {});
    await expectLater(
      () => WebCoreGateway(transport).searchAssets(),
      throwsA(
        isA<ProjectGatewayException>().having(
          (error) => error.code,
          'code',
          'WEB_ASSETS_UNREADABLE',
        ),
      ),
    );
  });

  test('capabilities are the host\'s list, in its order', () async {
    final transport = _Answers({
      '/api/capabilities': {
        'capabilities': [
          {'id': 'timeline', 'version': 2},
          {'id': 'export', 'version': 1},
        ],
      },
    });
    final capabilities = await WebCoreGateway(transport).capabilities();
    expect(capabilities.map((capability) => capability.id), [
      'timeline',
      'export',
    ]);
    expect(capabilities.map((capability) => capability.version), [2, 1]);
  });

  test(
    'a host that does not answer in the expected shape is refused',
    () async {
      final transport = _Answers({
        '/api/app-info': {'status': 'ok'},
      });
      await expectLater(
        WebCoreGateway(transport).appInfo(),
        throwsA(
          isA<ProjectGatewayException>().having(
            (e) => e.code,
            'code',
            'WEB_FIELD_MISSING',
          ),
        ),
      );
    },
  );

  test('the machine-level members read the host report and refuse an incomplete one', () async {
    // The host publishes the Performance report (`/api/performance/report`,
    // Round 1 of the 2026-12-28 audit: the page used to refuse these with
    // `remote-web-shares-the-window`). A host that answers without the
    // required fields must still be refused rather than guessed at.
    final gateway = WebCoreGateway(_Answers(const {}));
    await expectLater(
      gateway.performanceReport(),
      throwsA(
        isA<ProjectGatewayException>().having(
          (e) => e.code,
          'code',
          'WEB_FIELD_MISSING',
        ),
      ),
    );
    await expectLater(
      gateway.encodingPlan(profile: 'automatic'),
      throwsA(isA<ProjectGatewayException>()),
    );
  });
}
