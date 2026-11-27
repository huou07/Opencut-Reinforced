import 'project_gateway.dart';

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
  // A composition link is the record that a clip came from code or a scene. Every
  // one of these refusals leaves that record saying something the person can act
  // on, so each names the move rather than the file the engine could not reach.
  'COMPOSITION_NOT_FOUND' =>
    'That link is no longer in the project. Close the panel and open it again.',
  'COMPOSITION_LEDGER_UNREADABLE' =>
    'The record of which clips came from code or a scene could not be read. '
        'The links it held cannot be listed until it is repaired.',
  'COMPOSITION_LEDGER_UNWRITABLE' =>
    'The render finished, but the record of what it was made from could not be '
        'written, so this link will still read as out of date.',
  'COMPOSITION_RENDER_FAILED' =>
    'The render did not finish. The link still points at the file it rendered '
        'before, so nothing on the timeline changed.',
  'COMPOSITION_SOURCE_UNREADABLE' =>
    'The source was rendered but could not be read back to record what it '
        'contains, so this link will still read as out of date.',
  'ASSET_INVALID_FILE' => 'That file is not an asset this build can open.',
  'ASSET_UNKNOWN_KIND' =>
    'That asset is a kind this build does not know how to place.',
  'MOTION_ASSET_NOT_SCENE' => 'Only a saved scene can be opened in the scene editor, and that asset is not one.',
  'MOTION_ASSET_EMPTY_SCENE' =>
    'The saved scene has no scene document in it, so there is nothing to open.',
  'MOTION_ASSET_INVALID_JSON' =>
    'The saved scene could not be read: it is not JSON this build understands.',
  'MOTION_ASSET_INVALID_VALUE' =>
    'The saved scene has a value its own parameter does not allow.',
  _ => error.message.isEmpty ? 'The project operation failed.' : error.message,
};
