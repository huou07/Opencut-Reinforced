// The settings row that describes the surface serving this page.
//
// On the page there is no separate surface to ask the host about: the socket that delivered the
// document IS the one the row calls "Remote (web)". So the answer is read off the document's own
// origin, and the two verbs that would bind or release a socket are refused by name.
import 'package:flutter_test/flutter_test.dart';
import 'package:or_app/project/project_gateway.dart'
    show ProjectGatewayException;
import 'package:or_app/project/remote_project_gateway.dart';
import 'package:or_app/support/web_surface_origin.dart';

class _Host implements RemoteProjectTransport {
  @override
  Future<Map<String, Object?>> get(String path) async => const {
    'project_id': 'a7f1',
    'project_instance_id': 'b8e2',
    'project_revision': 7,
    'name': 'Fixture',
    'dirty': false,
  };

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
  test('an origin names its host, port and address', () {
    expect(webSurfaceOriginOf(Uri.parse('http://127.0.0.1:8737/#/apps')), (
      host: '127.0.0.1',
      port: 8737,
      address: 'http://127.0.0.1:8737',
    ));
    expect(webSurfaceOriginOf(Uri.parse('https://turtle.example/window')), (
      host: 'turtle.example',
      port: 443,
      address: 'https://turtle.example',
    ));
    expect(webSurfaceOriginOf(Uri.parse('http://10.8.0.1')), (
      host: '10.8.0.1',
      port: 80,
      address: 'http://10.8.0.1',
    ));
    expect(
      webSurfaceOriginOf(Uri.parse('file:///home/u/window.html')),
      isNull,
      reason: 'a document that did not arrive over HTTP is not a surface',
    );
  });

  test(
    'a page that did not arrive over HTTP reports the stopped state',
    () async {
      // A `flutter test` harness runs on `file://`, which is exactly the case the guard is for.
      final gateway = RemoteProjectGateway(transport: _Host());
      final session = await gateway.openProject('');

      final state = await gateway.webSurfaceState(session);

      expect(state.running, isFalse);
      expect(state.address, isNull);
      expect(
        state.host,
        'auto',
        reason: 'the same safe defaults the core would use',
      );
      expect(state.port, 8737);
    },
  );

  test('binding and releasing the socket are refused by name', () async {
    final gateway = RemoteProjectGateway(transport: _Host());
    final session = await gateway.openProject('');

    await expectLater(
      () => gateway.startWebSurface(session, host: '0.0.0.0', port: 9000),
      throwsA(
        isA<ProjectGatewayException>().having(
          (error) => error.code,
          'code',
          'WEB_SURFACE_IS_THIS_PAGE',
        ),
      ),
    );
    await expectLater(
      () => gateway.stopWebSurface(session),
      throwsA(
        isA<ProjectGatewayException>().having(
          (error) => error.code,
          'code',
          'WEB_SURFACE_IS_THIS_PAGE',
        ),
      ),
    );
  });
}
