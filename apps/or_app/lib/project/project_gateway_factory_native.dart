import 'project_gateway.dart';
import 'rust_project_gateway.dart';

/// The gateway a native target uses: the core in this process.
ProjectGateway createProjectGateway() => const RustProjectGateway();
