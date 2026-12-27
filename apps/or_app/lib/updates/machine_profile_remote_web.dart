import '../project/web_surface_transport.dart';
import 'machine_profile.dart';

/// One transport for the page: the host is the same origin that served it.
final WebSurfaceTransport _transport = WebSurfaceTransport();

/// Reads the host's frozen machine profile from the read-only HTTP route.
Future<Map<String, Object?>> fetchMachineProfileJson() async {
  try {
    return await _transport.get('/api/machine/profile');
  } catch (error) {
    throw MachineProfileRequestFailure('$error');
  }
}
