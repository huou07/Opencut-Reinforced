// The browser's transport, driven through a real `fetch`.
//
// A `data:` URL is a URL a browser can fetch with no server behind it, which is
// what makes this lane possible inside `flutter test --platform chrome`: the
// transport's own code — request, response, `text()`, `jsonDecode` — runs exactly
// as it will against the desktop window, and only the address differs.
@TestOn('browser')
library;

import 'dart:convert';

import 'package:flutter_test/flutter_test.dart';
import 'package:or_app/project/project_gateway.dart';
import 'package:or_app/project/web_surface_transport.dart';

String _dataUrl(Object? body) =>
    'data:application/json,${Uri.encodeComponent(jsonEncode(body))}';

void main() {
  test('a fetched object comes back as a map', () async {
    final transport = WebSurfaceTransport(
      origin: _dataUrl({
        'project_id': 'fa7f6d7a-0000-4000-8000-000000000001',
        'project_instance_id': '2c8b9d68-0000-4000-8000-000000000002',
        'project_revision': 11,
        'name': 'Demo',
      }),
    );

    final session = await transport.get('');
    expect(session['name'], 'Demo');
    expect(session['project_revision'], 11);
  });

  test('an answer that is not an object is refused by name', () async {
    final transport = WebSurfaceTransport(
      origin: 'data:application/json,${Uri.encodeComponent('[1,2,3]')}',
    );
    await expectLater(
      transport.get(''),
      throwsA(
        isA<ProjectGatewayException>().having(
          (e) => e.code,
          'code',
          'WEB_BAD_ANSWER',
        ),
      ),
    );
  });
}
