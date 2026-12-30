import 'package:or_app_bridge/or_app_bridge.dart' as rust;

import 'project_gateway.dart';

/// What the top bar says when a project command fails.
///
/// Codes that the user can act on get a sentence with the next step; anything
/// else falls back to the gateway's own message so a specific failure never
/// hides behind a generic one.
String projectErrorMessage(
  ProjectGatewayException error,
) => switch (error.code) {
  'ASSISTANT_BUSY' =>
    'That assistant session is still answering a prompt. Stop it or wait for '
        'the turn to finish, then send again.',
  'ASSISTANT_SANDBOX_HOST_REQUIRED' =>
    'The Assistant cannot start an ACP harness inside the Flatpak sandbox: '
        'the harness needs the host\'s runtime, credentials and IPC bridge. Use '
        'the .deb build to run the Assistant.',
  'ASSISTANT_SESSION_UNKNOWN' =>
    'That assistant session is no longer open. Pick another session or create a '
        'new one.',
  'ASSISTANT_SESSION_NAME_INVALID' =>
    'A session name needs between 1 and 120 characters.',
  'ASSISTANT_PROMPT_TOO_LONG' =>
    'That prompt is longer than 16 000 characters. Trim it and send again.',
  'ASSISTANT_WORKSPACE_NOT_FOUND' => 'That workspace folder does not exist on the host. Pick an existing folder.',
  'ASSISTANT_WORKSPACE_REQUIRED' => 'Choose a workspace folder before saving.',
  'ASSISTANT_WORKSPACE_UNAVAILABLE' =>
    'Open a project before choosing its folder as the assistant workspace.',
  'ASSISTANT_WORKSPACE_MODE_INVALID' =>
    'That workspace choice is not available. Pick agent, project or a folder.',
  'ASSISTANT_WORKSPACE_UNWRITABLE' => 'The host could not save the workspace choice. Check its app support folder.',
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
  'PROJECT_ALREADY_OPEN' => 'Another OR window already owns this project. Close it there first, or use that window.',
  'SALVAGE_REQUIRED' => 'These unsaved edits cannot be saved because the project file changed. Save a salvage copy first, then close.',
  'DESTINATION_BUSY' =>
    'The project file stayed locked by another program for long enough that '
        'this save gave up. Close the other program, then save again.',
  'CAPTION_FORMAT_UNSUPPORTED' =>
    'Only SubRip (.srt) and WebVTT (.vtt) are supported.',
  'MEDIA_CLEANUP_DIRECTORY_UNAVAILABLE' =>
    'OR could not find the folder where cleaned audio is kept. The audio was not '
        'changed; check the app support folder and try again.',
  'MEDIA_CLEANUP_DIRECTORY_UNWRITABLE' =>
    'The cleaned audio could not be written to the app support folder. Check the '
        'folder and try again.',
  'MEDIA_FOLDER_UNREADABLE' => 'That folder could not be read. Check that it exists and is a folder, then try again.',
  'TRANSCRIPTION_REQUEST_INVALID' =>
    'OR could not read the speech request. Nothing was changed; close the speech panel '
        'and try again.',
  'PROJECT_SAVE_AS_FAILED' =>
    'The project could not be copied to that location. The original is still on disk; '
        'check that the folder exists and try again.',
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
  // The four a RENDER carries, not the link's own ledger. They arrive on the same
  // `ProjectExportJob` the export rows read, and until 2026-12-05 none of them had a
  // sentence anywhere — the composition row printed the engine's fragments ("the render
  // job is no longer available", "too many renders are already waiting") because it
  // formats `job.failureMessage` itself. They live in THIS table rather than in
  // `exportRefusalSentence` because the composition panel is a screen and screens reach
  // the project layer, not the shell's export flow.
  'COMPOSITION_QUEUE_FULL' =>
    'This window is already rendering as many scenes as it holds. Wait for one to '
        'finish, then render again.',
  'COMPOSITION_RUNTIME_UNAVAILABLE' =>
    'The render engine is shutting down as the window closes. Reopen the project '
        'and render again.',
  'COMPOSITION_JOB_UNAVAILABLE' =>
    'The render was queued but could not be watched, so how far it got is unknown. '
        'Render again.',
  'COMPOSITION_JOB_NOT_FOUND' =>
    'That render is no longer listed — it may have finished, or the app was '
        'restarted.',
  'ASSET_INVALID_FILE' => 'That file is not an asset this build can open.',
  'ASSET_UNKNOWN_KIND' =>
    'That asset is a kind this build does not know how to place.',
  // The scene editor's own edits (`MotionSceneEditError` in
  // `crates/or_motion/src/edit.rs`) and the saved-asset reader
  // (`MotionAssetError` in `crates/or_motion/src/asset.rs`). The scene editor reaches
  // fifteen of these through `_applyEdits`, so a drag that names a node the scene no
  // longer has read "no node with id title-2" — true, and addressed to whoever wrote the
  // scene rather than to whoever is dragging it.
  'MOTION_EDIT_TOO_LARGE' => 'That edit carries more data than one step holds. Make the change in smaller steps.',
  'MOTION_EDIT_INVALID_JSON' =>
    'The editor asked for a change this build does not have. Reopen the scene and try '
        'the change again.',
  'MOTION_EDIT_UNKNOWN_NODE' =>
    'That object is no longer in the scene, so the change was not applied. Reopen the '
        'scene and select it again.',
  'MOTION_EDIT_DUPLICATE_NODE' =>
    'The scene already has an object with that id. Choose another id.',
  'MOTION_EDIT_NOT_TEXT' => 'That object is not text, so it has no words to change. Select a text object.',
  'MOTION_EDIT_NOT_DRAWABLE' =>
    'That object draws nothing, so it has no fill or outline to change.',
  'MOTION_EDIT_NOT_RESIZABLE' => 'That object has no box to resize. Select a shape, an image or a text object.',
  'MOTION_EDIT_NOT_STROKEABLE' =>
    'That object cannot carry an outline. Select a shape or an image.',
  'MOTION_EDIT_NOT_SHAPE' =>
    'That object has no corners to round. Select a rectangle or an image.',
  'MOTION_EDIT_ANIMATED_SIZE' =>
    'That object\'s size is animated, so the track decides it. Remove the size '
        'keyframes first, then resize it.',
  'MOTION_EDIT_EMPTY_SELECTION' => 'Nothing is selected, so there was nothing to change. Select an object first.',
  'MOTION_EDIT_SELECTION_TOO_LARGE' => 'That change covers more objects than one step applies. Select fewer and repeat it.',
  'MOTION_EDIT_INVALID_VALUE' =>
    'One of those values is outside what the object allows. The reported field is the '
        'one to fix.',
  'MOTION_EDIT_INVALID_SCENE' =>
    'That change would leave the scene in a state it does not accept, so it was not '
        'applied. Undo the last step and try a smaller change.',
  'MOTION_ASSET_TOO_LARGE' =>
    'That saved look is larger than this build reads. Save it again from the scene it '
        'came from.',
  'MOTION_ASSET_INVALID' => 'That saved look does not pass its own rules. Reopen the library to see what is there.',
  'MOTION_ASSET_UNSUPPORTED_FORMAT' =>
    'That file is not a saved Motion look. Choose a .ormotion asset.',
  'MOTION_ASSET_UNSUPPORTED_SCHEMA_VERSION' =>
    'That saved look was written by a newer build than this one. Open it in the build '
        'that wrote it.',
  'MOTION_ASSET_NOT_INSTANTIABLE' => 'That saved look cannot become a scene as it stands — the reported part is what to fix.',
  'MOTION_ASSET_UNKNOWN_PARAMETER' =>
    'A value names a parameter that look does not have. Reopen the look and set its '
        'values again.',
  'MOTION_ASSET_NOT_SCENE' => 'Only a saved scene can be opened in the scene editor, and that asset is not one.',
  'MOTION_ASSET_EMPTY_SCENE' =>
    'The saved scene has no scene document in it, so there is nothing to open.',
  'MOTION_ASSET_INVALID_JSON' =>
    'The saved scene could not be read: it is not JSON this build understands.',
  'MOTION_ASSET_INVALID_VALUE' =>
    'The saved scene has a value its own parameter does not allow.',
  // The user asset library's own refusals. Six of the eight codes it can answer
  // reached a person as `engine sentence (ASSET_TOO_LARGE)` -- a wire identifier in
  // brackets beside a sentence that already said what happened -- because the
  // library panel is the one surface that prints `result.errorCode` itself
  // (`_addUserAssetFile` / `_removeUserAsset` in `apps/or_app/lib/shell/app_shell.dart`)
  // rather than going through this table. The two that DID have a sentence here
  // (`ASSET_INVALID_FILE`, `ASSET_UNKNOWN_KIND`) are the two a person meets least:
  // neither can be provoked from the panel's own dialog, which offers only .wav,
  // .png and the kinds the library holds. So the six that a person can actually
  // reach were the six with no sentence.
  'ASSET_INVALID_NAME' =>
    'An asset needs a name of letters, numbers, spaces, dashes or underscores, up to '
        '60 characters. Rename the entry and add it again.',
  'ASSET_UNREADABLE' =>
    'That file could not be read, so nothing was added. Check the file is not open in '
        'another program, then add it again.',
  'ASSET_TOO_LARGE' =>
    'That file is larger than the library takes (512 MB), so nothing was added. Use a '
        'smaller file.',
  'ASSET_LIBRARY_FULL' =>
    'The library holds as many entries as it can, so nothing was added. Remove an '
        'entry first, then add this one again.',
  'ASSET_UNREADABLE_ENTRY' =>
    'This file is not a library entry this version can read, so the library cannot '
        'list it. Remove it, or open the project in the build that wrote it.',
  'ASSET_STORAGE' =>
    'The asset library folder could not be written, so nothing was added. Check the '
        'disk has free space, then add the file again.',
  // The motion library: the panel that saves, opens and inserts a MotionScene asset
  // (`apps/or_app/lib/motion/motion_library_panel.dart`) printed the engine's own prose
  // for every refusal, because none of the library's own twelve codes had a sentence
  // here. Measured shapes of that prose: "the motion library catalog is invalid: …",
  // "no asset in the library has id 0b9d2f6e-5c1a-4f3b-9d8e-7a6b5c4d3e2f", "the path
  // leaves the library root: …". A person saving a scene was told which of their UUIDs
  // was missing and nothing about what to do.
  'MOTION_LIBRARY_IO' =>
    'The motion library folder could not be read or written. Check the folder still '
        'exists and free space is available, then try again.',
  'MOTION_LIBRARY_TOO_LARGE' =>
    'The motion library index is larger than this build reads. Remove scenes you no '
        'longer need, then reopen the library.',
  'MOTION_LIBRARY_INVALID_CATALOG' =>
    'The motion library index is not one this build understands. Restore '
        'catalog.json from a backup, or start a new library folder.',
  'MOTION_LIBRARY_INVALID_ASSET' => 'That scene does not pass its own rules — the field it names is the one to fix.',
  'MOTION_LIBRARY_UNSAFE_ASSET_ID' =>
    'That scene\'s id is not one this library can name a file after, so it was not '
        'saved. Save it again from the scene editor.',
  'MOTION_LIBRARY_NOT_FOUND' => 'That scene is no longer in the library. Reopen the library to see what is there.',
  'MOTION_LIBRARY_FULL' => 'The motion library is full. Remove a scene you no longer need, then save this one.',
  'MOTION_LIBRARY_UNSAFE_PATH' =>
    'A file in that scene points outside the library folder, so it was not loaded. '
        'Keep the images it uses beside the scene.',
  'MOTION_LIBRARY_IMAGE_TOO_LARGE' => 'That image is larger than the library takes. Scale it down, then import it again.',
  'MOTION_LIBRARY_INVALID_IMAGE' => 'That file is not a PNG this build imports. Save it as a PNG and import it again.',
  'MOTION_LIBRARY_INVALID_SEQUENCE' =>
    'That sequence description does not pass its own rules — its frame pattern, rate '
        'or length is the part to fix.',
  'MOTION_LIBRARY_MISSING_IMAGE' =>
    'An image the scene uses is not in the library, so it was not drawn. Import the '
        'image again, then reopen the scene.',
  'MOTION_LIBRARY_INVALID_CATEGORY' =>
    'That category is not one the library has. Choose one from the list.',
  'MOTION_SCENE_NOT_FOUND' =>
    'The scene file is no longer where it was. Reopen it from the library.',
  'MOTION_SCENE_NOT_FILE' =>
    'That path is a folder, not a scene file. Choose a .ormotion.json file.',
  'MOTION_SCENE_UNWRITABLE' =>
    'The scene could not be written. Check the folder is writable and has free '
        'space, then save again.',
  'MOTION_SVG_UNREADABLE' =>
    'That drawing could not be read as SVG. Open it in another program to check it '
        'saved completely, then import it again.',
  'MOTION_LOTTIE_UNREADABLE' =>
    'That Lottie file could not be read. Check it is a .json or .lottie animation and '
        'import it again.',
  'MOTION_COMPOSE_MISMATCH' =>
    'That composition does not match the scene it was made from, so it was not '
        'applied. Reopen the scene and compose again.',
  'MOTION_INVALID_DURATION' =>
    'That length is not usable. Enter a duration in seconds greater than zero.',
  'MOTION_INVALID_TIME' => 'That time is outside the scene. Pick a time between the start and the end.',
  // Noise reduction over a media file (`crates/or_core/src/audio_cleanup.rs`). The
  // bridge wrote its own sentence for every one of these —
  // `format!("noise reduction failed: {}", error.code().as_str())` — so a person who
  // pressed "Clean up audio" on a silent recording read
  // "noise reduction failed: CLEANUP_SILENT_SOURCE", which names neither what happened
  // nor what to do about it. `CLEANUP_BACKEND_UNAVAILABLE` and `INVALID_ARGUMENTS` are
  // the two that can also come straight out of `measure_noise_floor`.
  'CLEANUP_BACKEND_UNAVAILABLE' =>
    'The bundled audio tool is missing, so nothing could be cleaned. Reinstall the app '
        'to restore it.',
  'CLEANUP_GENERATION_FAILED' =>
    'The audio tool ran but produced nothing usable, so the original was left as it was. '
        'Try again, or use a recording with a clearer noise floor.',
  'CLEANUP_TIMED_OUT' =>
    'Cleaning that recording took longer than this build allows, so it was stopped and '
        'the original was left as it was. Clean a shorter section.',
  'CLEANUP_SILENT_SOURCE' =>
    'That file has no measurable sound, so there is no noise to remove. Nothing was '
        'changed.',
  // Turning a code sample into a video: the dialog that does it (`_submit` in
  // `apps/or_app/lib/shell/motion_materialize_dialog.dart`) printed
  // `${outcome.errorCode}: ${outcome.message}` into its status line, and for the codes
  // the bridge forwards from the rasteriser and the encoder the message IS the code —
  // `crates/or_app_bridge/src/api/motion.rs` answers `failure(error.code(),
  // error.code().to_owned(), …)` — so a scene with a stray key reached a person as
  // "MOTION_INVALID_SCENE: MOTION_INVALID_SCENE". Every code this path can answer now
  // has a sentence, and the dialog asks this table instead of printing the identifier.
  'MOTION_SCENE_UNREADABLE' =>
    'The scene file could not be read, so nothing was rendered. Check the file is '
        'still there, then choose it again.',
  'MOTION_SOURCE_UNREADABLE' =>
    'The code file could not be read, so nothing was rendered. Check the file is '
        'still there, then choose it again.',
  'MOTION_INVALID_SCENE' =>
    'That scene is not one this build can draw: a node, a property or a value in it '
        'is not allowed. Fix the reported field and render again.',
  'MOTION_INVALID_JSON' =>
    'That scene file is not JSON this build understands. Open it in the Motion '
        'surface, save it again, then render.',
  'MOTION_UNSUPPORTED_FORMAT' =>
    'That file is not a MotionScene. Save the scene from the Motion surface and '
        'render that instead.',
  'MOTION_UNSUPPORTED_SCHEMA_VERSION' =>
    'That scene was written by a newer build than this one. Open it in the build '
        'that wrote it, or render it there.',
  'MOTION_SCENE_TOO_LARGE' =>
    'That scene is larger than this build accepts. Open it in the Motion surface and '
        'split it into two scenes.',
  'MOTION_EMPTY_SEQUENCE' =>
    'The scene has no frames at its frame rate, so there is nothing to render. Give '
        'the scene a duration and render again.',
  'MOTION_SEQUENCE_TOO_LONG' =>
    'That scene runs longer than one render is allowed to. Shorten it, or render it '
        'in two parts.',
  'MOTION_SEQUENCE_TOO_LARGE' =>
    'That scene asks for more frames than one render holds. Shorten it, or lower the '
        'frame rate.',
  'MOTION_INVALID_FRAME_RATE' =>
    'That frame rate is not usable. Use a whole number of frames per second, such as '
        '24, 30 or 60.',
  'MOTION_CANCELLED' => 'The render was stopped, so nothing was written.',
  'MOTION_TIME_OUT_OF_RANGE' =>
    'A frame was asked for outside the scene\'s own length, so the render stopped. '
        'Give the scene a whole number of frames and render again.',
  'MOTION_INVALID_CANVAS' =>
    'The canvas is empty or larger than the rasteriser draws. Use a width and height '
        'between 1 and 4096.',
  'MOTION_INVALID_TEXT_SIZE' =>
    'Text in that scene asks for a size the rasteriser cannot draw. Use a font size '
        'between 1 and the bundled limit.',
  'MOTION_UNRENDERABLE_TEXT' =>
    'Text in that scene cannot be drawn as it stands — its font size, colour or '
        'spacing is outside what the rasteriser accepts. Adjust the text node and '
        'render again.',
  'MOTION_ENCODER_UNAVAILABLE' =>
    'This build has no software encoder for the video, so nothing was rendered. '
        'Render from the Motion surface, which writes the frames itself.',
  'MOTION_ENCODER_FAILED' =>
    'The encoder stopped while writing the video, so the file is incomplete. Check '
        'the destination folder has free space, then render again.',
  'MOTION_IMAGE_TOO_LARGE' =>
    'An image in that scene is larger than this version accepts. Scale it down and '
        'save the scene again.',
  'MOTION_IMAGE_INVALID_PNG' =>
    'An image in that scene is not a PNG this version decodes. Re-save it as a PNG '
        'and render again.',
  'MOTION_IMAGE_INVALID_DIMENSIONS' =>
    'An image in that scene has no usable size. Re-save it with a width and height '
        'and render again.',
  'MOTION_IMAGE_TOO_MANY_PIXELS' =>
    'An image in that scene is larger than the pixel bound. Scale it down and save '
        'the scene again.',
  'MOTION_IMAGE_UNSAFE_PATH' =>
    'An image in that scene is stored outside the scene\'s own folder, so it was '
        'not loaded. Move it beside the scene and render again.',
  'MOTION_IMAGE_MISSING_ASSET' =>
    'An image the scene refers to is not in its folder, so it could not be drawn. '
        'Put the file back beside the scene and render again.',
  'MOTION_IMAGE_UNREADABLE' =>
    'An image in that scene could not be read. Check the file is not open in another '
        'program, then render again.',
  'CODE_INVALID_UTF8' =>
    'That code file is not text this build can read. Save it as UTF-8 and render '
        'again.',
  'CODE_SOURCE_TOO_LARGE' =>
    'That code file is longer than one illustration takes. Show fewer lines and '
        'render again.',
  'CODE_TOO_MANY_LINES' =>
    'That code file has more lines than one illustration holds. Show fewer lines and '
        'render again.',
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
  'TIMELINE_SLIDE_NEEDS_BOTH_NEIGHBOURS' =>
    'A slide borrows time from the clips on either side, so it needs a clip on '
        'both sides of this one. Add a clip before or after it first.',
  'TIMELINE_SLIDE_NEIGHBOURS_MUST_TOUCH' =>
    'A slide borrows from the edges this clip shares with its neighbours, so both '
        'have to touch it exactly. Close the gap or remove the overlap first.',
  'TIMELINE_SLIDE_WOULD_EMPTY_NEIGHBOUR' => 'Sliding this far would leave a neighbour with no time left. Slide by less.',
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

  // Read-only host facts on the Web surface. The page shows these when the
  // host route cannot answer; they are host/contract failures, not edits.
  'WEB_MACHINE_PROFILE_UNREADABLE' =>
    'The host could not describe this machine. Reopen Settings and try again.',
  'WEB_EXPORT_CAPABILITIES_UNREADABLE' => 'The host could not describe its export encoders. Exports still use the default for the file type.',
  'WEB_AUDIO_ENCODE_FAILED' => 'The page could not encode preview audio. Press play again, or choose another audio output.',
  'WEB_PERFORMANCE_UNREADABLE' => 'The host could not answer the performance report. Reopen Settings and try again.',
  'WEB_GRAPHICS_PREFERENCE_REFUSED' => 'The host does not have that graphics backend. Choose another one and try again.',
  // Companion (Blender-class) renderers started from the Web surface.
  'WEB_COMPANION_UNKNOWN' => 'This build does not know that companion renderer. Check the list in Settings and try again.',
  'WEB_COMPANION_UNREADABLE' => 'The companion renderer list could not be read from the host. Reload the page and try again.',
  'WEB_COMPANION_JOB_FAILED' => 'The companion renderer could not start. Check that the tool is installed and try again.',
  'WEB_COMPANION_LAUNCH_FAILED' => 'The companion renderer could not be launched on the host. Check the tool setup and try again.',
  'WEB_COMPANION_SETUP_FAILED' => 'The companion renderer setup could not be completed. Try again, or install it by hand on the host.',
  'WEB_COMPANION_DESCRIBE_FAILED' => 'The companion renderer could not read that file. Check the path and try again.',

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
  // The import and probe path (`crates/or_core/src/media_import.rs`, `media_probe.rs`,
  // `media_artifacts.rs`). Every one of these is what a person reads after choosing a
  // file in the picker, and every one of them used to arrive as the engine's own
  // lowercase fragment under the import summary:
  // `Imported 0 of 1 selected files. 1 could not be imported. the media container is
  // not in the import matrix`. The two codes whose engine message already IS a
  // sentence are deliberately absent — `DECODE_UNAVAILABLE` ("This machine cannot
  // decode av1 video (…). Import the file as H.264 or VP9 instead.") and
  // `VECTOR_IMPORT_FAILED` — because a second copy of an actionable sentence drifts.
  'UNSUPPORTED_CONTAINER' =>
    'That file is not a video, audio or image this build imports. Export it as MP4 '
        '(H.264) or WebM (VP9), or choose a PNG, JPEG or WebP still.',
  'UNSUPPORTED_CODEC' =>
    'That file holds a codec this build cannot decode. Export it as H.264 video, or '
        'AAC or MP3 audio, and import the result.',
  'PROBE_TIMEOUT' =>
    'Reading that file took longer than the import allows, so it was not added. If it '
        'sits on a slow or removable drive, copy it to this machine first.',
  'PROBE_OUTPUT_TOO_LARGE' => 'That file describes more streams than this build reads. Choose a simpler export of it.',
  'PROBE_FAILED' =>
    'That file could not be inspected, so it was not added. It may still be copying or '
        'partly written; finish writing it and import again.',
  'INVALID_PROBE_OUTPUT' =>
    'That file describes itself in a way this build cannot read, so it was not added. '
        'Re-export it from the app that made it.',
  'MEDIA_NOT_REGULAR_FILE' => 'That is a folder or a special file, not a media file. Choose the file itself.',
  // The same words the shell used to write inline for this code, moved here so every
  // surface that shows it reads the same thing.
  'SOURCE_NOT_FOUND' => 'The selected media file could not be found. Check that the source still exists.',
  'SOURCE_UNAVAILABLE' => 'That file could not be opened. Check that it still exists and that this app may read it.',
  'INVALID_SOURCE_URI' => 'That file is somewhere this build cannot read: only files on this machine can be imported.',
  'SOURCE_URI_TOO_LONG' => 'That file is at a path longer than this build records. Move it somewhere with a shorter path and import it again.',
  'SOURCE_NOT_REGULAR_FILE' =>
    'The preview needs a single file on disk, and that path is not one.',
  'SOURCE_METADATA_FAILURE' => 'The details of that file could not be read, so its preview is not available.',
  'SOURCE_READ_FAILURE' => 'That file could not be read through, so its preview is not available. Check that it is not being written.',
  'PROBE_BACKEND_UNAVAILABLE' => 'The packaged media inspector could not start. Check the app installation and try again.',
  // The clip-settings surface (~`crates/or_app_bridge/src/api/project_clip_settings.rs`).
  // These are the refusals a person meets while dragging in the VIEWER — a corner pin
  // pulled past its limit, a mask shape the build does not know, a curve point out of
  // range — and each one used to arrive as the bridge's lowercase fragment under the
  // gesture: `the four corners must form a convex quad inside ten layer widths` is true
  // and does not say what to do about the corner in hand.
  'INVALID_CORNER_PIN' => 'The four corners have to stay in order, forming a shape that is not folded over itself, and inside about ten layer widths. Drag the one you moved back towards the picture.',
  'INVALID_MASK_SHAPE' => 'That mask shape is not one this build draws. Choose rectangle, ellipse or none.',
  'INVALID_BLEND_MODE' =>
    'That blend mode is not one this build draws. Pick another from the list.',
  'INVALID_CURVE' => 'One of these curve points is outside what the curve can hold. Put it back between 0 and 100 % at a point that is not shared with another.',
  'INVALID_LUT' => 'The table intensity has to stay between 0 and 100 %.',
  'LUT_STORAGE' => 'This project has no file on disk yet, so it has no lookup-table folder to read. Save the project, then import the table.',
  // The library's own wrapper code, for the paths that name no parser refusal — a file
  // read at apply time rather than at import, for instance. The import path unwraps to
  // the parser's sentence, which is the one that names the line to look at.
  'LUT_INVALID' => 'That table could not be read as a .cube. Re-export it, and check that it starts with a LUT_1D_SIZE or LUT_3D_SIZE line.',
  'LUT_INVALID_NAME' => 'That file\'s name cannot be a table name: use letters, numbers, spaces, dashes, underscores or dots, up to 60 characters, and no leading dot.',
  'LUT_MISSING' => 'This project holds no table under that name. Add the .cube from the inspector, or pick another table.',
  'LUT_TOO_LARGE' => 'That .cube is larger than the 8 MB a lookup table may be. A 65-point table is about 1.7 MB, so the file may not be a table at all.',
  // The parser's own refusals. A `.cube` is a text format people edit by hand and
  // write from other tools, so these are the sentences a grade that "did nothing"
  // actually needs — each names the line of the file to look at.
  'LUT_NO_HEADER' => 'That file is not a lookup table: a .cube needs a LUT_1D_SIZE or LUT_3D_SIZE line before its values. Check that the file was not saved as a photograph or a video by mistake.',
  'LUT_SIZE_OUT_OF_RANGE' => 'That table declares a size outside the 2 to 65 points a side this build reads. Re-export it at a size in that range.',
  'LUT_BAD_VALUE' => 'One of the values in that table is not a number between 0 and 1. A .cube holds one red, green and blue value per line — check for a blank line or a stray header among them.',
  'LUT_COUNT_MISMATCH' => 'That table declares one size and holds another number of values, so part of it would be ignored. Re-export it, and check that the size line matches the values.',
  'LUT_AMBIGUOUS_KIND' => 'That file declares both a 1D and a 3D size, so which one to read is anyone\'s guess. Keep one of the two size lines and import again.',
  'LUT_BAD_DOMAIN' => 'That table declares a value range other than 0 to 1, which this build does not rescale. Export it in the 0 to 1 domain, which is what Resolve and ffmpeg write by default.',
  'INVALID_SHADER_REFERENCE' => "This shader's intensity has to stay between 0 and 100 %, and every value it reads has to be inside the range it declares.",
  'INVALID_KEYFRAME_EASING' => 'That easing is not one this build knows. Choose linear, ease in, ease out, ease in and out, or a spring.',
  'INVALID_PLAYBACK_RATE' => 'That speed cannot be written exactly: a clip’s rate has to be a whole-number ratio. Pick a speed from the list instead of typing one.',
  'INVALID_PREVIEW_SPEED' =>
    'Preview speed has to be 0.25x, 0.5x, 0.75x, 1x, 1.5x or 2x.',
  // The mixer's groups and the tab strip's playhead (~`timeline.rs`,
  // `workspace_session.rs`). These are the refusals that arrive when the thing a row
  // names was removed between the read and the write, which happens in a window whose
  // project changed underneath it — so each sentence says to look again rather than
  // repeating the internal id the bridge was holding.
  'TRACK_NOT_FOUND' => 'That track is no longer in this project. Refresh the project to see the tracks it has.',
  'BUS_NOT_FOUND' => 'That group is no longer in this project. Refresh the project to see the groups it has.',
  'INVALID_BUS_STATE' => 'That group state cannot be applied. Set a level between silence and full, and try again.',
  'INVALID_PLAYHEAD' => 'That playhead position cannot be read: it has to be a plain fraction of a second, such as 3/2.',
  'INVALID_PROJECT_ID' => 'This window is holding a project identity the engine does not recognise. Reopen the project.',
  'INVALID_PERFORMANCE_PROFILE' => 'That performance setting is not one this build knows. Pick Automatic, Quality or Speed.',
  // A workspace manifest is a file a person edits by hand, and its refusals arrive
  // straight from the bridge (`loadWorkspaceView`/`scanWorkspaceView` answer
  // `Result<_, ProjectBridgeError>` only because the reader has no view to return.
  'WORKSPACE_UNREADABLE' =>
    'That series folder could not be read. Its workspace file is written by hand, so '
        'check it for a typo, a version this build does not know, or a path that leaves '
        'the folder.',
  // Following or steadying a picture (~`crates/or_app_bridge/src/api/project_tracking.rs`).
  // The panel showed the engine's fragment for these, which is written for a log:
  // `the tracked patch is too small to measure`, `the search radius leaves no part of
  // the patch inside the frame`. Each sentence says which knob resolves it.
  'CLIP_TOO_SHORT' => 'This clip is too short to follow: it needs at least two frames. Trim it longer, or follow a longer clip.',
  'NO_SEQUENCE_RATE' => 'This sequence has no frame rate, so the walk cannot sample it. Set a frame rate in the sequence settings.',
  'NOT_A_MEDIA_CLIP' =>
    'Only a clip with a picture can be followed. Select a video or image clip.',
  'NO_VIDEO_STREAM' =>
    "This clip's file has no picture in it, so there is nothing to follow.",
  'MEDIA_UNREADABLE' => "This clip's file could not be read, so nothing could be measured. Relink or replace the clip.",
  'TRACKING_FAILED' => 'The picture moved further than this panel can measure between frames. Shorten the clip, or pick a steadier passage, and try again.',
  'TRACKING_UNAVAILABLE' => 'Following a picture needs the video decoder, which this build does not have.',
  // The refusals the BRIDGE writes itself (~`crates/or_app_bridge/src/api/*.rs`): `code: "…"`
  // beside a message copied from an error's `Display`. Ten of those codes were answered by no
  // table and the copies start lowercase, so a person read the fragment under the button they
  // had just pressed:
  //
  //     INVALID_JOB_ID            invalid length: expected length 8, found 3
  //     INVALID_MEDIA_ID          invalid character: expected an optional prefix of `urn:uuid:`
  //     TRANSCRIPTION_UNAVAILABLE Another transcription is still running.
  //     SESSION_UNREADABLE        the session file could not be read: …
  //
  // `every_inline_bridge_refusal_words_itself_or_has_a_sentence_in_the_app_table` in
  // `crates/or_app_bridge/tests/refusal_sentences.rs` reads every inline code out of the
  // bridge and asks this question of each one, so the eleventh cannot slip through. Codes
  // whose own message is already a sentence (`INVALID_CLIP_IDS` says "Select at least one
  // clip to move.") are deliberately NOT repeated here: the fallback is the right answer
  // for them, and a copy would drift.
  'EVENT_SUBSCRIPTION_FAILED' =>
    'The window could not start listening for finished renders, so a preview may stay '
        'stale. Refresh the project to pick up the render.',
  'INVALID_CACHE_KEY' =>
    'This window asked for a rendered picture under a name the preview cache does not use, '
        'so nothing was read. Refresh the project; if it repeats, reopen it.',
  'INVALID_MEDIA_ID' =>
    'This window is holding a media identifier the project does not recognise, so nothing '
        'was changed. Refresh the project and pick the item again.',
  'INVALID_MEDIA_METADATA' =>
    'That file carries metadata this project cannot store, so it was not recorded. Choose a '
        'different file, or point the clip at the original.',
  'INVALID_ASSET' =>
    'That recording was to be credited to a catalogue entry this build cannot use, so the '
        'file was not recorded against it. Import the file again without naming an entry.',
  'INVALID_JOB_ID' =>
    'This window is holding a caption job the engine no longer recognises, so nothing was '
        'changed. Start the caption run again.',
  'TRANSCRIPTION_UNAVAILABLE' =>
    'The local caption engine refused that request, so no captions were written. Check that '
        'the speech runtime is installed, then start the run again.',
  'SESSION_UNREADABLE' =>
    'The last session could not be read, so the window opened without restoring your '
        'projects, playheads and tab order. No project file was touched.',
  'TRANSITION_PREVIEW_FAILED' =>
    'This device could not draw that transition preview. The transition can still be '
        'applied — export the range to see it.',
  'INVALID_BUS_ID' =>
    'That group is not one this project has, so its state was not changed. Refresh the '
        'project to see the groups it has.',
  // The same shape in `crates/or_app_bridge/src/api/project.rs`, which writes its codes for
  // the sequence and clip settings the inspector sends. Each of these reached a person as
  // `invalid character: expected an optional prefix of \`urn:uuid:\`` — the uuid crate's
  // advice, addressed to whoever wrote the caller.
  'INVALID_CLIP_ID' =>
    'This window is holding a clip identifier the project does not recognise, so the '
        'setting was not applied. Refresh the project and select the clip again.',
  'INVALID_TRACK_ID' =>
    'This window is holding a track identifier the project does not recognise, so nothing '
        'was changed. Refresh the project and try again.',
  'INVALID_SEQUENCE_ID' =>
    'This window is holding a sequence identifier the project does not recognise. Reopen '
        'the sequence from the timeline and try again.',
  'INVALID_PROJECT_INSTANCE_ID' =>
    'This window is holding an identity for a project that has since been reopened, so '
        'nothing was changed. Reopen the project window.',
  'INVALID_SEQUENCE_CANVAS' =>
    'That canvas cannot be used: both sides are needed, each even, between 16 and 7680 '
        'pixels, and no side more than four times the other.',
  'INVALID_SEQUENCE_FRAME_RATE' =>
    'That frame rate cannot be used. Pick one from the list, or type a whole-number rate '
        'like 30000/1001.',
  'INVALID_SEQUENCE_SHUTTER' =>
    'That shutter is longer than three frames at this rate, which this build does not '
        'sample. Shorten it, or raise the frame rate.',
  'INVALID_MASTER' =>
    'That master level is outside the range this build accepts: the gain and the ceiling '
        'both have to sit inside it. Raise the ceiling or lower the gain.',
  'UNSUPPORTED_CLIP_SETTINGS' =>
    'Those settings do not apply to this kind of clip: transform, effects and transitions '
        'need a picture, and gain, pan and fades need sound. Select a clip of that kind.',
  'CACHE_UNAVAILABLE' =>
    'The preview cache is not available in this window, so the picture was not stored. '
        'Preview still works; reopen the project if this keeps happening.',
  // The remote (web) row's refusals. They arrive through the same gateway as every
  // other command, so they belong in the same table rather than in the panel: the
  // panel's port sentence adds the number a person typed on top of this one.
  'WEB_IMPORT_UNAVAILABLE' => 'This page could not reach the project to keep the file. Open the page again and retry.',
  'WEB_IMPORT_FAILED' => 'The project could not keep the file the browser read. Try the import again.',
  'WEB_IMPORT_NO_PROJECT' => 'This project has no file on the host, so there is nothing to keep the upload beside. Save the project first.',
  'WEB_IMPORT_UNWRITABLE' => 'The project folder could not accept the upload. Check that it is writable and try again.',
  'WEB_BIND_FAILED' => 'That port is already in use on this machine. Choose another one and try again.',
  'WEB_INVALID_ADDRESS' => 'That address cannot be served from. Use a host this machine has, or leave it as the default.',
  'WEB_STATE_UNAVAILABLE' =>
    'The web surface is not running any more. Turn it on again from this row.',
  'WEB_PREVIEW_NOT_READY' => 'The viewer has not drawn a frame at that position yet. Move the playhead and try again.',
  'WEB_NO_PROJECT' =>
    'No project is open on this host. Open or create a project first.',
  'WEB_INVALID_TIME' => 'The playhead is at a time this build cannot ask for. Move it and try again.',
  'INVALID_BACKGROUND_REMOVAL' =>
    'Background removal needs u2netp or isnet-general, an edge shift between -50% and 50%, '
        'and a feather between 0% and 100%. Adjust the values and try again.',
  'INVALID_SCENE3D' => 'That 3D scene could not be read. Check its model file and values, then try again.',
  'INVALID_SCENE3D_SIZE' => 'A 3D preview must be between 1 and 4096 pixels on each side. Choose a smaller size.',
  'THREE_D_MODEL_MISSING' => 'The 3D model file is not in the project folder. Put it beside the project and try again.',
  'THREE_D_SCENE_WRITE_FAILED' =>
    'The 3D scene file could not be written beside the project. Check the folder is writable '
        'and has free space.',
  'THREE_D_NO_JOB' =>
    'That 3D render is no longer listed. Start the render again.',
  'THREE_D_RENDER_FAILED' => 'The 3D scene could not be rendered. Check the model and scene settings, then try again.',
  'SCENE3D_PNG_FAILED' => 'The 3D preview image could not be encoded. Try rendering again at a smaller size.',
  'SCENE3D_RENDERER_UNAVAILABLE' =>
    'The 3D renderer is not available in this build. Use a desktop or host build with '
        'graphics support.',
  'SCENE3D_RENDER_FAILED' =>
    'The 3D scene could not be rendered. Check its model and scene settings.',
  'WEB_INVALID_BODY' =>
    'The page sent a 3D request OR could not read. Choose a generated scene or a model path '
        'and try again.',
  'MOTION_ROOT_REQUIRED' => 'The Motion library folder is missing. Choose or create a Motion library folder in Settings.',
  'MOTION_LIBRARY_UNWRITABLE' => 'The Motion library folder cannot be written. Check free space and permissions, then try again.',
  'MOTION_LIBRARY_ROOT_UNAVAILABLE' => 'This host has no app support folder for Motion assets. Check the data folder and try again.',
  'MOTION_OPERATION_UNKNOWN' => 'That Motion editor action is not recognised by this build. Reopen the panel and try again.',
  'MOTION_OUTPUT_UNWRITABLE' => 'The output folder could not be created. Check the destination is writable and has free space.',
  'MOTION_RESPONSE_INVALID' => 'The Motion service returned an answer this build could not read. Try again or reopen the panel.',
  'MEDIA_STORAGE_FAILURE' => 'The media file could not be stored inside the project. Check the project folder is writable and has free space.',
  'PORTABLE_DATA_INVALID' => 'The project\'s portable authoring data is damaged or from a newer build. Reopen the project or restore it from a backup.',
  'AUTHORING_SOURCE_NOT_FOUND' => 'That authored source is not in the project bundle. Check the source list and try again.',
  'ASSISTANT_SESSION_NOT_FOUND' => 'That Assistant session is no longer open. Start a new conversation or pick another saved session.',
  'INVALID_AI_GENERATION_SETTINGS' => 'Those generated-video settings are outside what this build accepts. Choose a smaller canvas or a supported frame rate.',
  'INVALID_GENERATION_KIND' => 'That generated-asset kind is not recognised by this build. Choose a motion scene or code source.',
  'DIAGNOSTICS_ENCODE_FAILED' =>
    'The project diagnostics could not be written. Try the check again.',
  'INVALID_BUS_GAIN' => 'The group fader must be between -24 dB and +12 dB.',
  'INVALID_BUS_PAN' =>
    'The group pan must be between full left and full right.',
  'INVALID_BUS_LEVEL' => 'That group level is not valid for this project. Reopen the mixer and set it again.',
  'GIF_UNREADABLE' =>
    'The GIF could not be read. Check the file is still there and try again.',
  'GIF_INVALID' => 'That file is not a readable GIF. Choose another GIF or import it as a normal image.',
  'GIF_FORMAT_INVALID' => 'That GIF output format is not recognised. Choose Automatic, MP4, WebM or Matroska.',
  'GIF_ALPHA_UNSUPPORTED' => 'This build cannot store transparency in that format. Choose MP4 with a background, or a supported alpha format.',
  'GIF_OUTPUT_UNWRITABLE' => 'The converted GIF could not be written into the project media folder. Check the project folder is writable.',
  'GIF_CONVERT_FAILED' => 'The GIF could not be converted to video. Try again with a different resolution or frame rate.',
  'GIF_SOURCE_OUTSIDE_PROJECT' => 'A browser can convert only GIF files uploaded to the open project. Upload the GIF through Import Media.',
  _ => error.message.isEmpty ? 'The project operation failed.' : error.message,
};

/// What a caught failure reads as, whatever threw it.
///
/// `ProjectBridgeError` is generated and has no `toString`, so interpolating one gives
/// `Instance of 'ProjectBridgeError'` — the code, the message and the act of throwing all
/// vanish at once. A surface that catches around a `rust.…` call therefore cannot print the
/// error it caught; this is the one place that turns it back into a sentence, and it is a
/// function rather than a `toString` because the bridge file is generated and must not be
/// edited by hand.
///
/// Anything else keeps its own `toString`: a `FileSystemException` or a `TimeoutException`
/// carries a sentence already, and the sentence tables only answer for codes.
String failureSentence(Object error) => switch (error) {
  rust.ProjectBridgeError(:final code, :final message) => projectErrorMessage(
    ProjectGatewayException(code, message),
  ),
  ProjectGatewayException gateway => projectErrorMessage(gateway),
  _ => '$error',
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
    'AUDIO_MIX_FAILED' => 'The audio could not be mixed for this frame. Check the audio clips and try playing again.',
    'MATTING_INFERENCE_FAILED' => 'Background removal could not finish on this frame. Try the other model or a smaller frame.',
    'MATTING_MODEL_INVALID' => 'The installed background-removal model is not valid. Reinstall it from Settings → Background removal & beat models.',
    'MATTING_MODEL_MISSING' =>
      'The selected background-removal model is not installed. Install it in '
          'Settings → Background removal & beat models, then choose the model '
          'again.',
    'BEAT_MODEL_MISSING' =>
      'The Beat This! model is not installed. Install it in Settings → '
          'Background removal & beat models, then detect beats again.',
    'MODEL_NOT_DOWNLOADABLE' =>
      'This model has no direct download link in the catalog. Download it from '
          'its page and use Install from file… in Settings → Background removal '
          '& beat models.',
    'MODEL_DOWNLOAD_FAILED' =>
      'The model could not be downloaded. Check the connection and try again.',
    'MODEL_DOWNLOAD_CHECKSUM' =>
      'The downloaded model did not match the catalog checksum, so it was not '
          'installed. Try the download again.',
    'MODEL_DOWNLOAD_UNTRUSTED' =>
      'The model download URL is not a trusted GitHub address, so nothing was '
          'downloaded.',
    'MODEL_CATALOG_INCOMPLETE' =>
      'The catalog entry has no size or checksum, so the download cannot be '
          'verified.',
    'MATTING_MODEL_UNKNOWN' => 'That background-removal model is not one this build knows. Choose u2netp or isnet-general.',
    'SCENE3D_RENDER_FAILED' =>
      'The 3D scene could not be rendered. Check its model and scene settings.',
    'WEB_INVALID_TIME' => 'The page asked for a preview at a time OR could not read. Move the playhead and try again.',
    // Codec names the preview/export paths embed in refusal text; the banner
    // keeps a human sentence if one of these names ever reaches it as a code.
    'AV1' =>
      'The AV1 path could not prepare this frame. Try another codec or export.',
    'FFV1' => 'The FFV1 path could not prepare this frame. Try another codec or export.',
    'HEVC' => 'The HEVC path could not prepare this frame. Try another codec or export.',
    'PCM' => 'The PCM path could not prepare this frame. Try another audio format or export.',
    'PNG' => 'The PNG path could not prepare this frame. Try another format or export.',
    'VP9' =>
      'The VP9 path could not prepare this frame. Try another codec or export.',
    _ => message,
  };
}
