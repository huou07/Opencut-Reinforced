import 'web_surface_transport.dart';

/// One transport for the page: the host is the same origin that served it.
final WebSurfaceTransport _transport = WebSurfaceTransport();

/// Reads the host's measured export capability from the read-only HTTP route.
///
/// The page is served by the desktop window, so the encoders it can actually
/// open are that host's, not a compiled-in platform guess.
Future<Map<String, Object?>> fetchExportCapabilityJson() =>
    _transport.get('/api/export/capabilities');
