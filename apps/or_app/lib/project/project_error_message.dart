import 'project_gateway.dart';

/// What the top bar says when a project command fails.
///
/// Codes that the user can act on get a sentence with the next step; anything
/// else falls back to the gateway's own message so a specific failure never
/// hides behind a generic one.
String projectErrorMessage(
  ProjectGatewayException error,
) => switch (error.code) {
  // The commonest refusal in the engine, and the one nobody could read. It has no sentence
  // because it is the FALLBACK for a malformed envelope: the code is right for what it
  // describes and useless to a person, who sees "operation arguments are invalid" and is told
  // nothing about which of nine fields is wrong. Where a refusal CAN name its field it gets
  // its own code (a marker time, a clip start, a split point); this sentence is for the rest,
  // and it says the honest thing instead of borrowing the engine's phrasing.
  // The engine's own sentence is "expected project revision is stale", which names a
  // concept and not a cause. What a person needs to know is that the window and the project
  // have disagreed about how many edits have happened — which means something else saved
  // first — and that nothing they did was lost.
  // The engine's own sentence is "expected project revision is stale", which names a
  // concept and not a cause. What a person needs to know is that the window and the project
  // have disagreed about how many edits have happened — which means something else saved
  // first — and that nothing they did was lost.
  'REVISION_CONFLICT' =>
    'Something else changed this project while you were editing, so this change was not '
        'applied and nothing was lost. The window has refreshed; make the change again.',

  'INVALID_ARGUMENTS' =>
    'OR could not read that request. Nothing was changed. If it happens again, the editor '
        'is probably holding a stale view — reopen the panel and try once more.',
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
  // The project HOST's own refusals. A host that is going away, that lost a lock, or
  // that was replaced under an attachment is an ordinary event in a desktop app and
  // not a malfunction, so each sentence says whether the work survived and what to do
  // next. Before these, all six reached a person as the engine's fragment — "project
  // host is closing" beside a save button that had already been pressed.
  'PROJECT_HOST_UNAVAILABLE' => 'The part of OR that holds this project stopped responding. Save and reopen the project; nothing on disk was changed.',
  'PROJECT_CLOSING' => 'This project is closing, so that action did not run. Wait for the window to finish closing, then reopen it.',
  'PROJECT_UNAVAILABLE' => 'The project host is not answering right now. Close and reopen the project to reconnect.',
  'PROJECT_SESSION_MISMATCH' => 'That action was prepared for a project that is no longer open in this place. Reopen the project and try again.',
  'PROJECT_REVISION_CONFLICT' => 'The project changed while that action was being prepared. The current state is refreshed; try the action again.',
  'PROJECT_ID_MISMATCH' => 'That action belongs to a different project. Reopen this one and try again.',
  'PROJECT_INSTANCE_MISMATCH' => 'This project was reopened since that action was prepared. The current state is refreshed; try again.',
  // A timeline edit is refused because of a fact about the project the person
  // asked to change — a track is locked, a clip is not there any more — so the
  // engine's fragment ("clips overlap") is not an answer: each sentence names the
  // move that resolves it. These twenty codes are what `operation_error_code`
  // emits for a timeline or media command, and every one reaches this table
  // through the window's own action path.
  'TIMELINE_TRACK_LOCKED' => 'Clips cannot be dropped on that track because it is locked. Unlock it in the track header, then try again.',
  'TIMELINE_OVERLAP' => 'That clip overlaps another clip on the same track. Move it, or trim the clip it runs into.',
  'TIMELINE_MEDIA_INCOMPATIBLE' => 'That media has no stream this track can show. Put it on a track of its own kind.',
  'TIMELINE_CLIP_KIND_INCOMPATIBLE' => 'That clip cannot sit on that track. A title goes on a text track, a caption on a caption track, and a sequence clip on a video track.',
  'TIMELINE_LINK_NEEDS_ANOTHER_CLIP' => 'A link needs two clips or more. Select a second clip and link them together.',
  'TIMELINE_CLIP_NOT_FOUND' => 'That clip is no longer on the timeline. Refresh the project to see the current cut.',
  'TIMELINE_TRACK_NOT_FOUND' => 'That track is no longer in this project. Refresh the project to see its tracks.',
  'TIMELINE_TRACK_NOT_EMPTY' => 'That track still holds clips. Remove or move them before removing the track.',
  'TIMELINE_TRACK_ID_ALREADY_EXISTS' =>
    'The project already has a track with that ID. Try the edit again.',
  'TIMELINE_CLIP_ID_ALREADY_EXISTS' =>
    'A clip with that ID is already on the timeline. Try the edit again.',
  'TIMELINE_MARKER_NOT_FOUND' => 'That marker is no longer in this project. Refresh the project to see its markers.',
  'TIMELINE_MARKER_TIME_INVALID' => 'A marker cannot sit before the start of the timeline. Move it to a time inside the project.',
  'TIMELINE_CLIP_START_INVALID' =>
    'A clip cannot start before the timeline does. Move it to a positive time.',
  'TIMELINE_CLIP_DURATION_INVALID' =>
    'A clip needs a length. Drag either edge so it lasts longer than nothing.',
  'TIMELINE_MARKER_LABEL_INVALID' =>
    'A marker needs a label of 1 to 256 bytes.',
  'TIMELINE_SPLIT_POINT_OUTSIDE_CLIP' =>
    'A split has to land inside the clip, after its start and before its end.',
  'TIMELINE_SOURCE_RANGE_OUTSIDE_MEDIA' =>
    'The clip asks for more of its file than the file holds. Shorten it, or '
        'start it later in the recording.',

  // History and concurrency. These are the codes the shell already handles in its own
  // branches, and the table answers them too because a code path that reaches the banner
  // rather than the branch used to read as the engine's lowercase prose.
  'NOTHING_TO_UNDO' =>
    'There is nothing to undo: this project has no change behind it yet.',
  'NOTHING_TO_REDO' =>
    'There is nothing to redo: nothing has been undone since the last edit.',
  'HISTORY_CONFLICT' => 'The change behind this one was already undone, so this one cannot be undone on its own.',
  'HISTORY_STORAGE_FAILURE' =>
    'The edit could not be recorded in this project\'s history, so nothing was changed. '
        'Free some memory and try again.',
  'REVISION_OVERFLOW' => 'This project has been edited more times than one session can count. Save it, then open it again.',

  // Protocol mismatches. A person cannot act on these; they say the pieces disagree, which
  // is what a half-updated install looks like. Naming that is better than showing a bare
  // "unsupported command schema".
  'UNKNOWN_COMMAND' || 'UNSUPPORTED_COMMAND_SCHEMA' =>
    'This build does not know that edit, which usually means the app and its engine are '
        'different versions. Reinstall so both come from the same build.',
  'UNKNOWN_QUERY' || 'UNSUPPORTED_QUERY_SCHEMA' =>
    'This build does not know that question, which usually means the app and its engine are '
        'different versions. Reinstall so both come from the same build.',
  'UNSUPPORTED_TRANSACTION_SCHEMA' ||
  'COMMAND_NOT_ALLOWED_IN_TRANSACTION' ||
  'EMPTY_TRANSACTION' => 'That group of edits cannot be applied as one step. Make the edits one at a time.',

  // A job id that no longer exists: finished, cancelled, or from a session that has gone.
  'JOB_NOT_FOUND' => 'That job is no longer running. Its result, if it finished, is at its destination.',

  // Two long-running services a person can retry once the other one stops.
  'TRANSCRIPTION_BUSY' || 'MODEL_DOWNLOAD_BUSY' => 'Another transcription or download is already running. Wait for it to finish, then try again.',
  'TIMELINE_MARKER_ID_ALREADY_EXISTS' =>
    'A marker with that ID is already in this project. Try the edit again.',
  'TIMELINE_BUS_NOT_FOUND' => 'That group is no longer in this project. Refresh the project to see its groups.',
  'TIMELINE_BUS_IN_USE' => 'That group still has tracks feeding it. Point those tracks elsewhere before removing it.',
  'TIMELINE_SEQUENCE_NOT_FOUND' => 'That sequence is no longer in this project. Refresh the project to see its sequences.',
  'TIMELINE_SEQUENCE_IN_USE' => 'A clip still draws that sequence. Remove the clip, or point it at another sequence, before removing the sequence.',
  'TIMELINE_SEQUENCE_NAME_INVALID' => 'A sequence needs a name of 1 to 200 letters or digits. Give it one and try again.',
  'TIMELINE_SEQUENCE_LIMIT_EXCEEDED' => 'This project already holds as many sequences as it can. Remove one you no longer use before adding another.',
  'TIMELINE_SEQUENCE_ID_ALREADY_EXISTS' => 'A sequence with that id is already in this project. Create one with a new id instead of reusing an old one.',
  'TIMELINE_SEQUENCE_TOO_DEEP' =>
    'That sequence already contains this one. A sequence cannot reach itself.',
  'TIMELINE_SEQUENCE_COMMAND_NOT_ALLOWED' => 'That edit cannot be made inside a sequence. Open the sequence and use a timeline edit instead.',
  'SHADER_NOT_FOUND' => 'That shader is no longer in this project. Refresh the project to see the shaders it holds.',
  'SHADER_IN_USE' => 'A layer still draws that shader. Change the layer, or point it at another shader, before removing the shader.',

  'TIMELINE_LINKED_RIPPLE_UNSUPPORTED' => 'That clip is linked to another clip, and a ripple trim would move them out of step. Unlink them first.',
  'TIMELINE_NOTHING_TO_DUCK' => 'Ducking needs a voice clip that overlaps the music clip, and none does. Move them onto the same span first.',
  'TIMELINE_OVERWRITE_SPLIT_REQUIRES_CLIP_ID' => 'That drop lands inside an existing clip, so it needs the clip it splits. Try the drop again.',
  'TIMELINE_LIMIT_EXCEEDED' => 'The project has reached a limit this build sets. Remove something before adding more.',
  'MEDIA_NOT_FOUND' => 'That item is no longer in this project. Refresh the library to see what it holds.',
  'MEDIA_IN_USE' => 'That item is used by a clip on the timeline. Remove the clip first, or remove the media and the clip with it.',
  'MEDIA_ID_ALREADY_EXISTS' =>
    'That item is already in this project. Refresh the library to see it.',
  'MEDIA_SOURCE_ALREADY_EXISTS' => 'That file is already in this project under another entry. Use the existing row instead of importing it again.',
  _ => error.message.isEmpty ? 'The project operation failed.' : error.message,
};

/// What a viewer banner says about a frame the engine could not draw.
///
/// The banner used to show `state.errorMessage` verbatim, which is the engine's
/// own sentence — and for a clip whose file had been deleted that sentence was
/// `FFmpeg operation failed: No such file or directory`, naming the tool that
/// noticed the problem instead of the file that has one. The code decides here
/// and the message is only a fallback, so a new code with no sentence yet still
/// shows something true rather than nothing.
///
/// Returns null when there is nothing to say: a superseded request and a stale
/// generation are ordinary events during a scrub, not failures, and a banner that
/// flickered on every drag would train a person to ignore it.
String? previewErrorMessage(String? code, String? message) {
  if (message == null || message.isEmpty) return null;
  return switch (code) {
    'MEDIA_SOURCE_MISSING' => "This clip's file is not where the project says it is. Relink the source to point at it again.",
    'MEDIA_DECODE_FAILED' => "This clip's file could not be read. Replace the clip or choose the file again.",
    'AUDIO_SOURCE_UNREADABLE' => "A clip's audio could not be read. Relink or replace the clip to hear it again.",
    'AUDIO_OUTPUT_UNAVAILABLE' => 'The audio output device stopped. Choose another output in Settings, then play again.',
    'AUDIO_STARTUP_TIMEOUT' =>
      'The audio device did not start in time, so the preview plays silently.',
    'FFMPEG_UNAVAILABLE' =>
      'The video decoder could not be loaded, so the picture cannot be drawn.',
    'SHUTTER_FRAME_RATE_REQUIRED' =>
      'Set the sequence frame rate before exporting with a shutter.',
    'TEXT_RENDER_LIMIT' => 'There is more text on this frame than one draw can hold. Reduce the text or split the clip.',
    'VISUAL_PROCESS_LIMIT' =>
      'The effects on this frame need more memory than the renderer allows.',
    'RENDER_UNAVAILABLE' => 'The picture could not be drawn on this device.',
    // The picture could not be drawn for a reason the VIEWER can act on. The engine's own
    // message for most of these is a Rust debug line — `negative time`, `clock overflow` —
    // which is why the banner's fallback (the engine's prose) is the wrong answer here: a
    // person dragging the playhead was shown sentences about clocks and generations.
    'NEGATIVE_PREVIEW_TIME' =>
      'The playhead is before the start of this sequence. Move it forward.',
    'INVALID_PREVIEW_TIME' => 'The picture cannot be drawn at that time. Move the playhead and try again.',
    'SEQUENCE_FRAME_RATE_REQUIRED' => 'This sequence has no frame rate, so a time cannot be turned into a frame. Set one in the sequence settings.',
    'PREVIEW_GENERATION_OVERFLOW' || 'PREVIEW_CLOCK_OVERFLOW' => 'The preview lost track of its own position. Reopen the project to reset it.',
    'INVALID_RENDER_SIZE' =>
      'The preview window is too small to draw into. Resize the panel.',
    'INVALID_TIMELINE_NUMBER' => 'One of the numbers this edit runs on cannot be computed: a rate or a span of zero, or a time too large to hold. Check the clip rate and the times you entered.',
    'INVALID_TIMELINE_TIME' => 'The edit lands outside the timeline. Move it to a time inside the project.',
    'PREVIEW_QUERY_FAILED' => 'The project could not be read for this frame. Refresh the project and try again.',
    'SHUTTER_NESTING_TOO_COSTLY' =>
      'This frame needs a motion blur inside a motion blur, which is more work than the '
          'preview allows. Close one of the two shutters, or narrow one.',
    'SHUTTER_SAMPLES_EMPTY' || 'SHUTTER_SAMPLE_SIZE_MISMATCH' => 'The shutter produced no frame to draw. Close the shutter or move the playhead.',
    'MEDIA_SOURCE_BUDGET_EXCEEDED' => 'This project asks for more decoded video at once than the preview allows. Close some clips or lower the preview size.',
    'PREVIEW_SEQUENCE_TOO_DEEP' => 'A sequence inside a sequence nests deeper than this build draws. Open the inner sequence and place it one level up.',
    'INVALID_TRANSITION_DURATION' => 'That transition is longer than the clips it joins. Shorten it or lengthen a clip.',
    'STALE_PREVIEW_SNAPSHOT' => 'The picture on screen is out of date. It will refresh on the next change.',
    'PREVIEW_UNAVAILABLE' =>
      'The preview is not available on this device. Export to see the picture.',
    'RENDER_FAILED' => 'The picture could not be drawn. If it keeps happening, close the project and open it again.',
    'VISUAL_PROCESS_FAILED' => 'An effect on this frame could not be applied. Try removing the effects one at a time.',
    'TEXT_RENDER_FAILED' => 'The text on this frame could not be drawn. Shorten it or change the font.',
    'AUDIO_CLOCK_FAILED' || 'AUDIO_PLAYBACK_FAILED' => 'The audio lost the picture and stopped. Press play again to restart it in step.',
    'AUDIO_SYNC_FAILED' || 'AUDIO_WORKER_FAILED' => 'The audio engine stopped. Press play again; if it keeps stopping, choose another output device.',
    // Ordinary during a drag: the request was replaced by a newer one.
    'PREVIEW_CANCELLED' ||
    'PREVIEW_GENERATION_STALE' ||
    'STALE_PREVIEW_REQUEST' => null,
    _ => message,
  };
}
