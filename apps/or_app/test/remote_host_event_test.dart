// What the host announces, parsed from the frame its event stream writes.
//
// The bodies here are the ones `crates/or_web/src/server.rs:783` builds:
// `{"sequence":N,"kind":"project_changed"|"project_saved"|"session_closing",
//  "project_revision":M,"dirty":bool}`. The wiring itself (`EventSource`) is a browser
// object and is proven by the hosted page; what can be wrong in Dart is the reading,
// and that is what these lanes hold.
import 'package:flutter_test/flutter_test.dart';
import 'package:or_app/project/remote_project_gateway.dart';

void main() {
  test('a change names the revision it left behind', () {
    final event = RemoteHostEvent.tryParse(
      '{"sequence":12,"kind":"project_changed","project_revision":7,"dirty":true}',
    );
    expect(event, isNotNull);
    expect(event!.sequence, 12);
    expect(event.kind, 'project_changed');
    expect(event.projectRevision, 7);
    expect(event.dirty, isTrue);
    expect(event.keepsSession, isTrue);
  });

  test('a save says the project is no longer dirty', () {
    final event = RemoteHostEvent.tryParse({
      'sequence': 13,
      'kind': 'project_saved',
      'project_revision': 8,
      'dirty': false,
    });
    expect(event?.kind, 'project_saved');
    expect(event?.dirty, isFalse);
    expect(event?.keepsSession, isTrue);
  });

  test('the closing announcement ends the stream', () {
    final event = RemoteHostEvent.tryParse(
      '{"sequence":14,"kind":"session_closing","project_revision":8,"dirty":false}',
    );
    expect(event?.keepsSession, isFalse);
  });

  test('a frame this build does not understand is skipped, not fatal', () {
    // A newer host saying something new is not a reason to stop listening.
    expect(RemoteHostEvent.tryParse('not json'), isNull);
    expect(RemoteHostEvent.tryParse('{"kind":"project_changed"}'), isNull);
    expect(RemoteHostEvent.tryParse('[]'), isNull);
    expect(RemoteHostEvent.tryParse(null), isNull);
    expect(
      RemoteHostEvent.tryParse(
        '{"sequence":1,"kind":"future_kind","project_revision":1}',
      )?.kind,
      'future_kind',
      reason:
          'an unknown kind is carried, only its session lifetime is unknown',
    );
  });
}
