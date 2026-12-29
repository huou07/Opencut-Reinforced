import 'host_process.dart';

/// A browser has no processes; the host does the work over its HTTP surface.
Future<HostProcessResult?> runHostProcess(
  String executable,
  List<String> arguments,
) async => null;
