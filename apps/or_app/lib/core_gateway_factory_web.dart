import 'core_gateway.dart';
import 'core_gateway_web.dart';
import 'project/web_surface_transport.dart';

/// The core gateway a browser uses: the host's answers over `fetch`.
CoreGateway createCoreGateway() => WebCoreGateway(WebSurfaceTransport());
