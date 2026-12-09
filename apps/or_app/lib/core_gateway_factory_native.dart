import 'core_gateway.dart';
import 'rust_core_gateway.dart';

/// The core gateway a native target uses.
CoreGateway createCoreGateway() => RustCoreGateway();
