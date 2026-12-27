import 'machine_profile.dart';

/// Native builds call the Rust bridge; this stub exists for the conditional
/// import and is never reached on a non-web target.
Future<Map<String, Object?>> fetchMachineProfileJson() => Future.error(
  const MachineProfileRequestFailure(
    'machine profile is read through the Rust bridge natively',
  ),
);
