import '../project/project_gateway.dart';

/// What the top bar says when a project command fails.
///
/// Codes that the user can act on get a sentence with the next step; anything
/// else falls back to the gateway's own message so a specific failure never
/// hides behind a generic one.
String projectErrorMessage(
  ProjectGatewayException error,
) => switch (error.code) {
  'DESTINATION_EXISTS' => 'A file already exists at that location. Choose another name or use Open Project.',
  // The longer of the two sentences this code used to have. The inline branch in
  // `_runProjectActionAtSnapshot` said "…to protect those changes" and this one
  // stopped at "…was blocked", so the same refusal read two ways depending on
  // which button produced it. The reason is the useful half.
  'PROJECT_FILE_CHANGED' => 'The project file changed outside OR. The save was blocked to protect those changes.',
  'DESTINATION_BUSY' =>
    'The project file stayed locked by another program for long enough that '
        'this save gave up. Close the other program, then save again.',
  'RECOVERY_REQUIRED' =>
    'This project needs explicit recovery handling before it can be opened.',
  'LOCAL_IPC_ERROR' =>
    'The local CLI session could not be started. The project remains on disk. ${error.message}',
  _ => error.message.isEmpty ? 'The project operation failed.' : error.message,
};
