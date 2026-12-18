import '../project/web_surface_transport.dart';
import 'motion_insert_log.dart';
import 'motion_library_controller.dart';
import 'remote_motion_library_gateway.dart';

MotionLibraryController createMotionLibraryController({
  MotionInsertLog? insertLog,
}) {
  final gateway = RemoteMotionLibraryGateway(transport: WebSurfaceTransport());
  return MotionLibraryController(
    gateway: gateway,
    rootLoader: gateway.rootPath,
    insertLog: insertLog,
  );
}
