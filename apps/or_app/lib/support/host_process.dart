import 'host_process_stub.dart'
    if (dart.library.js_interop) 'host_process_web.dart'
    as implementation;

/// Result of running one host command, narrowed to the fields the app uses.
typedef HostProcessResult = ({int exitCode, String stdout, String stderr});

/// Runs a host command when this build has a process (always null on the web).
Future<HostProcessResult?> runHostProcess(
  String executable,
  List<String> arguments,
) => implementation.runHostProcess(executable, arguments);
