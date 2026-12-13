import 'dart:io';

import 'package:flutter_test/flutter_test.dart';
import 'package:integration_test/integration_test.dart';
import 'package:or_app/project/project_gateway.dart';
import 'package:or_app/project/rust_project_gateway.dart';
import 'package:or_app_bridge/or_app_bridge.dart' show RustLib;

void main() {
  IntegrationTestWidgetsFlutterBinding.ensureInitialized();
  setUpAll(RustLib.init);

  testWidgets('the demo project serves a browser on the restored path', (tester) async {
    final gateway = RustProjectGateway();
    final session = await gateway.openProject('/home/huou07/or-demo/demo.orproj');
    // ignore: avoid_print
    print('OPENED');
    Object? failure;
    try {
      final state = await gateway.startWebSurface(session, host: '0.0.0.0', port: 8738);
      // ignore: avoid_print
      print('STARTED ${state.running} ${state.address}');
      final client = HttpClient();
      final request = await client.getUrl(Uri.parse('http://127.0.0.1:8738/api/session'));
      final response = await request.close();
      final text = await response.transform(const SystemEncoding().decoder).join();
      // ignore: avoid_print
      print('HTTP ${response.statusCode} $text');
      client.close(force: true);
      expect(response.statusCode, 200);
    } on ProjectGatewayException catch (error) {
      failure = '${error.code}: ${error.message}';
      // ignore: avoid_print
      print('REFUSED $failure');
    }
    expect(failure, isNull, reason: '$failure');
  });
}
