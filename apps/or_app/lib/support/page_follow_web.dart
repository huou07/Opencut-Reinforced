import 'dart:async';
import 'dart:convert';
import 'dart:js_interop';

import 'package:web/web.dart' as web;

var _watching = false;

/// Checks the host every few seconds so a restart is noticed at all.
///
/// The event stream a page reads ends without an error when the host process
/// goes away: the socket simply stops delivering, and a page that waited on an
/// `onError` callback sat on a dead project for a minute without one (measured
/// 2026-12-14, restarting the window under an open page). A slow heartbeat asks
/// the same question the page boots with, and a failed answer starts the reload
/// loop above.
///
/// One slow VPN moment is not a dead host: three consecutive failures are
/// required before the reload loop starts, so a brief WireGuard handshake or a
/// tunnel rekey does not wipe the page's editor state.
void startPageSessionWatch() {
  if (_watching) return;
  _watching = true;
  var failures = 0;
  Timer.periodic(const Duration(seconds: 5), (timer) async {
    try {
      await _sessionAnswered();
      failures = 0;
    } catch (_) {
      failures += 1;
      if (failures < 3) return;
      timer.cancel();
      _watching = false;
      await reloadPageWhenSessionReady();
    }
  });
}

Future<void> _sessionAnswered() async {
  final response = await web.window
      .fetch('/api/session'.toJS)
      .toDart
      .timeout(const Duration(seconds: 3));
  if (!response.ok) {
    throw StateError('the host answered ${response.status}');
  }
  final body = (await response.text().toDart).toDart;
  final decoded = jsonDecode(body);
  // A host with no project open is still healthy. It answers with null
  // identifiers, and that is Home, not a reason to reload the page.
  if (decoded is! Map<String, dynamic>) {
    throw StateError('the host did not describe itself');
  }
}

/// Reloads the page once the host answers `/api/session` again.
///
/// A page is a view of whatever project the window has open: when the window
/// closes that project (a `session_closing` event), restarts, or attaches a
/// different one, the page's stream ends and it would otherwise sit on a dead
/// project until someone refreshed it by hand. Polling the same route the page
/// boots with makes the reload happen exactly when the host can serve it, rather
/// than on a guessed delay.
///
/// It gives up after two minutes and leaves the shell's "updates are unavailable"
/// notice in place: a reload that loops on a host that is not coming back would
/// replace a sentence with a blank page. Two minutes is the measured cost of a
/// window restart on this host — the surface answered `/api/session` about 50
/// seconds after the process started (2026-12-14), so the first 40-second bound
/// expired before the host could answer.
Future<void> reloadPageWhenSessionReady() async {
  for (var attempt = 0; attempt < 240; attempt++) {
    await Future<void>.delayed(const Duration(milliseconds: 500));
    try {
      final response = await web.window.fetch('/api/session'.toJS).toDart;
      if (!response.ok) continue;
      final body = (await response.text().toDart).toDart;
      final decoded = jsonDecode(body);
      // Any healthy answer means the host is back. Reloading on a project-less
      // answer too is important: a host restarted at Home used to leave the
      // page waiting for a project that it was already showing itself.
      if (decoded is Map<String, dynamic>) {
        web.window.location.reload();
        return;
      }
    } catch (_) {
      // Still closing or restarting: keep waiting for the session to answer.
    }
  }
}
