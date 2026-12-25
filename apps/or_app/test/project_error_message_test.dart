import 'dart:io';

import 'package:flutter_test/flutter_test.dart';

import 'package:or_app_bridge/or_app_bridge.dart' as rust;
import 'package:or_app/project/project_gateway.dart';
import 'package:or_app/project/project_error_message.dart';

ProjectGatewayException _error(String code, [String message = '']) =>
    ProjectGatewayException(code, message);

void main() {
  test('known codes name the next step', () {
    expect(
      projectErrorMessage(_error('DESTINATION_EXISTS')),
      contains('Choose another name'),
    );
    expect(
      projectErrorMessage(_error('PROJECT_FILE_CHANGED')),
      contains('save was blocked'),
    );
    expect(
      projectErrorMessage(_error('RECOVERY_REQUIRED')),
      contains('explicit recovery'),
    );
    // The save now outlasts a locked destination for seconds, so the sentence
    // has to name the lock and the next step rather than "access is denied".
    final busy = projectErrorMessage(_error('DESTINATION_BUSY'));
    expect(busy, contains('locked by another program'));
    expect(busy, contains('save again'));
    expect(
      projectErrorMessage(_error('LOCAL_IPC_ERROR', 'bridge exited')),
      contains('bridge exited'),
    );
  });

  test('every timeline refusal a command can return reads as a sentence', () {
    // The codes `operation_error_code` emits for a timeline or media command, which
    // is what the window's action path puts in front of a person. Each one is a
    // fact about the project they asked to change, so the engine's fragment ("clips
    // overlap") is not an answer: the sentence has to name the move.
    const codes = <String, String>{
      'REVISION_CONFLICT': 'changed this project while you were editing',
      'INVALID_ARGUMENTS': 'could not read that request',
      'TIMELINE_TRACK_LOCKED': 'it is locked',
      'TIMELINE_OVERLAP': 'overlaps another clip',
      'TIMELINE_MEDIA_INCOMPATIBLE': 'no stream this track can show',
      'TIMELINE_CLIP_KIND_INCOMPATIBLE': 'cannot sit on that track',
      'TIMELINE_LINK_NEEDS_ANOTHER_CLIP': 'needs two clips or more',
      'TIMELINE_CLIP_NOT_FOUND': 'no longer on the timeline',
      'TIMELINE_TRACK_NOT_FOUND': 'no longer in this project',
      'TIMELINE_TRACK_NOT_EMPTY': 'still holds clips',
      'TIMELINE_TRACK_ID_ALREADY_EXISTS': 'already has a track',
      'TIMELINE_CLIP_ID_ALREADY_EXISTS': 'already on the timeline',
      'TIMELINE_MARKER_NOT_FOUND': 'no longer in this project',
      'TIMELINE_MARKER_TIME_INVALID': 'before the start of the timeline',
      'TIMELINE_CLIP_START_INVALID': 'cannot start before the timeline',
      'TIMELINE_CLIP_DURATION_INVALID': 'needs a length',
      'TIMELINE_MARKER_LABEL_INVALID': '1 to 256 bytes',
      'TIMELINE_SPLIT_POINT_OUTSIDE_CLIP': 'inside the clip',
      'TIMELINE_SOURCE_RANGE_OUTSIDE_MEDIA':
          'more of its file than the file holds',
      'TIMELINE_MARKER_ID_ALREADY_EXISTS': 'already in this project',
      'TIMELINE_BUS_NOT_FOUND': 'no longer in this project',
      'TIMELINE_BUS_IN_USE': 'still has tracks feeding it',
      'TIMELINE_SEQUENCE_NOT_FOUND': 'no longer in this project',
      'TIMELINE_SEQUENCE_IN_USE': 'still draws that sequence',
      'TIMELINE_SEQUENCE_NAME_INVALID': 'needs a name of 1 to 200',
      'TIMELINE_SEQUENCE_LIMIT_EXCEEDED': 'as many sequences as it can',
      'TIMELINE_SEQUENCE_ID_ALREADY_EXISTS':
          'with that id is already in this project',
      'TIMELINE_SEQUENCE_TOO_DEEP': 'cannot reach itself',
      'TIMELINE_SEQUENCE_COMMAND_NOT_ALLOWED':
          'cannot be made inside a sequence',
      'SHADER_NOT_FOUND': 'no longer in this project',
      'SHADER_IN_USE': 'still draws that shader',
      'TIMELINE_LINKED_RIPPLE_UNSUPPORTED': 'linked to another clip',
      'TIMELINE_NOTHING_TO_DUCK': 'Ducking needs a voice clip',
      'TIMELINE_OVERWRITE_SPLIT_REQUIRES_CLIP_ID': 'needs the clip it splits',
      'TIMELINE_LIMIT_EXCEEDED': 'reached a limit',
      'MEDIA_NOT_FOUND': 'no longer in this project',
      'MEDIA_IN_USE': 'used by a clip',
      'MEDIA_ID_ALREADY_EXISTS': 'already in this project',
      'MEDIA_SOURCE_ALREADY_EXISTS': 'already in this project',
    };
    for (final entry in codes.entries) {
      final sentence = projectErrorMessage(
        ProjectGatewayException(entry.key, 'the engine fragment'),
      );
      expect(
        sentence,
        contains(entry.value),
        reason: '${entry.key} must read as a sentence a person can act on',
      );
      expect(
        sentence,
        isNot(contains('the engine fragment')),
        reason: '${entry.key} must not fall back to the engine text',
      );
    }
  });

  test('one code has one sentence, whoever asks', () {
    // `PROJECT_FILE_CHANGED` used to read "…was blocked" here and "…was blocked
    // to protect those changes" in the shell's own branch, so the same refusal
    // said two things depending on which button produced it. Pinning the reason
    // is what keeps the longer, more useful sentence the one that ships.
    final changed = projectErrorMessage(_error('PROJECT_FILE_CHANGED'));
    expect(changed, contains('to protect those changes'));
    expect(
      changed,
      isNot(endsWith('The save was blocked.')),
      reason: 'the shorter wording must not come back',
    );
  });

  test('an unknown code keeps the gateway message', () {
    expect(
      projectErrorMessage(_error('SOMETHING_ELSE', 'The media probe failed.')),
      'The media probe failed.',
    );
  });

  test('a composition refusal names the move, not the file it could not reach', () {
    // Every code the bridge can answer a composition call with. The failure this
    // pins: the panel dropped the exception entirely, so all five reached nobody;
    // now each must read as a step a person can take, and none may fall through to
    // the engine's own wording (which names paths and internal states).
    const codes = [
      'COMPOSITION_NOT_FOUND',
      'COMPOSITION_LEDGER_UNREADABLE',
      'COMPOSITION_LEDGER_UNWRITABLE',
      'COMPOSITION_RENDER_FAILED',
      'COMPOSITION_SOURCE_UNREADABLE',
    ];
    for (final code in codes) {
      final sentence = projectErrorMessage(_error(code, 'engine text'));
      expect(
        sentence,
        isNot(contains('engine text')),
        reason: '$code must have a sentence of its own, not the engine\'s',
      );
      expect(
        sentence,
        anyOf(
          contains('again'),
          contains('timeline'),
          contains('clip'),
          contains('render'),
          contains('project'),
        ),
        reason:
            '$code must name what the person can do next, and it reads: $sentence',
      );
    }
  });

  test('an asset refusal names what the file is not', () {
    // The eight library codes and the six motion codes the window can be handed. Same rule: a person
    // who opened a file must be told what is wrong with it in words, not handed a
    // wire identifier or a path.
    // Six library codes were added the day `_addUserAssetFile` stopped printing
    // `${result.message} (${result.errorCode})`: the panel is the one surface that
    // formatted its own wire code, so the table was never consulted and the six codes
    // a person can actually reach were the six without a sentence. The two that had
    // one cannot be provoked from the dialog, which offers only the extensions the
    // library takes.
    const codes = [
      'ASSET_INVALID_FILE',
      'ASSET_UNKNOWN_KIND',
      'ASSET_INVALID_NAME',
      'ASSET_UNREADABLE',
      'ASSET_TOO_LARGE',
      'ASSET_LIBRARY_FULL',
      'ASSET_UNREADABLE_ENTRY',
      'ASSET_STORAGE',
      'MOTION_ASSET_NOT_SCENE',
      'MOTION_ASSET_EMPTY_SCENE',
      'MOTION_ASSET_INVALID_JSON',
      'MOTION_ASSET_INVALID_VALUE',
      // The scene editor's own edit refusals and the saved-asset reader's, added the day
      // `motion_library_controller.dart` stopped preferring the engine's prose: a drag
      // that named a node the scene no longer had read "no node with id title-2".
      'MOTION_EDIT_UNKNOWN_NODE',
      'MOTION_EDIT_NOT_RESIZABLE',
      'MOTION_EDIT_ANIMATED_SIZE',
      'MOTION_EDIT_EMPTY_SELECTION',
      'MOTION_ASSET_INVALID',
      'MOTION_ASSET_NOT_INSTANTIABLE',
    ];
    for (final code in codes) {
      final sentence = projectErrorMessage(_error(code, 'engine text'));
      expect(
        sentence,
        isNot(contains('engine text')),
        reason: '$code must have a sentence of its own, not the engine\'s',
      );
      expect(
        sentence.length,
        greaterThan(20),
        reason: '$code reads: $sentence',
      );
    }
  });

  test(
    'a preview failure reads as a sentence, and a superseded one says nothing',
    () {
      expect(
        previewErrorMessage(
          'MEDIA_SOURCE_MISSING',
          'FFmpeg operation failed: No such file or directory',
        ),
        contains('Relink'),
      );
      expect(
        previewErrorMessage('MEDIA_DECODE_FAILED', 'engine text'),
        contains('could not be read'),
      );
      // Ordinary while dragging: the request was replaced by a newer one.
      for (final code in [
        'PREVIEW_CANCELLED',
        'PREVIEW_GENERATION_STALE',
        'STALE_PREVIEW_REQUEST',
      ]) {
        expect(
          previewErrorMessage(code, 'preview request was superseded'),
          isNull,
        );
      }
      expect(previewErrorMessage(null, null), isNull);
      expect(previewErrorMessage(null, ''), isNull);
    },
  );

  test('an audio failure names the device or the clip, never the mixer', () {
    for (final code in [
      'AUDIO_SOURCE_UNREADABLE',
      'AUDIO_OUTPUT_UNAVAILABLE',
      'AUDIO_STARTUP_TIMEOUT',
    ]) {
      // The audio codes reach the VIEWER banner, not the project-action mapper:
      // they arrive on `state.errorCode`, which is what `previewErrorMessage`
      // reads. Asking the project mapper for them would test a path they never
      // take.
      final sentence = previewErrorMessage(code, 'audio output failed')!;
      expect(
        sentence,
        isNot(contains('audio output failed')),
        reason: '$code must not repeat the mixer\'s own words',
      );
      expect(
        sentence.length,
        greaterThan(20),
        reason: '$code reads: $sentence',
      );
    }
  });

  test('a cleanup refusal says what happened to the recording', () {
    // The bridge's own line for every one of these is
    // `noise reduction failed: <CODE>`, so the engine text is a stand-in for that shape.
    for (final code in const [
      'CLEANUP_BACKEND_UNAVAILABLE',
      'CLEANUP_GENERATION_FAILED',
      'CLEANUP_TIMED_OUT',
      'CLEANUP_SILENT_SOURCE',
    ]) {
      final sentence = projectErrorMessage(
        _error(code, 'noise reduction failed: $code'),
      );
      expect(
        sentence,
        isNot(contains('noise reduction failed')),
        reason: '$code must read as a sentence, not as the bridge apologising',
      );
      expect(
        sentence,
        isNot(contains('CLEANUP_')),
        reason: '$code is a wire identifier and nothing a person can act on',
      );
    }
  });

  // The bridge's own exception is GENERATED (`views.dart`), has no `toString`, and is
  // therefore interpolated as `Instance of 'ProjectBridgeError'`. Measured in this tree:
  // a probe printing one produced exactly that, with the code and the message both gone.
  // Every surface that catches around a `rust.…` call has to go through this translator
  // or it cannot show what was thrown.
  test('a caught bridge refusal reads as a sentence, not as a type name', () {
    const thrown = rust.ProjectBridgeError(
      code: 'WORKSPACE_UNREADABLE',
      message: 'the workspace file is not valid JSON',
    );
    final sentence = failureSentence(thrown);
    expect(sentence, isNot(contains('Instance of')));
    expect(sentence, isNot(contains('WORKSPACE_UNREADABLE')));
    expect(sentence, isNot(contains('is not valid JSON')));
    expect(sentence, contains('workspace file is written by hand'));
  });

  test('a bridge code with no sentence still shows the engine message', () {
    const thrown = rust.ProjectBridgeError(
      code: 'SOMETHING_THE_TABLE_HAS_NOT_LEARNED',
      message: 'the engine said this in its own words',
    );
    expect(failureSentence(thrown), 'the engine said this in its own words');
  });

  test('a gateway exception keeps its own table', () {
    expect(
      failureSentence(_error('DESTINATION_EXISTS')),
      projectErrorMessage(_error('DESTINATION_EXISTS')),
    );
  });

  test('anything else keeps the sentence it already carries', () {
    expect(
      failureSentence(const FileSystemException('Cannot open file', '/tmp/a')),
      contains('Cannot open file'),
    );
    expect(
      failureSentence(StateError('a plain state error')),
      contains('a plain state error'),
    );
  });

  test('an empty message still says something', () {
    expect(projectErrorMessage(_error('SOMETHING_ELSE')), isNotEmpty);
  });

  test('a refused import names the file, not the import matrix', () {
    // `ProjectActionResult` copies the engine's `to_string()` into `message`, and
    // `importSummary` prints that under `Imported 0 of 1 selected files.`, so an
    // unsentenced code reached a person as "the media container is not in the import
    // matrix". These are the codes the import, probe and fingerprint paths answer.
    final sentences = <String, String>{
      'UNSUPPORTED_CONTAINER': 'not a video, audio or image this build imports',
      'UNSUPPORTED_CODEC': 'holds a codec this build cannot decode',
      'PROBE_TIMEOUT': 'took longer than the import allows',
      'PROBE_OUTPUT_TOO_LARGE': 'describes more streams than this build reads',
      'PROBE_FAILED': 'could not be inspected',
      'INVALID_PROBE_OUTPUT':
          'describes itself in a way this build cannot read',
      'MEDIA_NOT_REGULAR_FILE': 'is a folder or a special file',
      'SOURCE_NOT_FOUND': 'could not be found',
      'SOURCE_UNAVAILABLE': 'could not be opened',
      'INVALID_SOURCE_URI': 'only files on this machine can be imported',
      'SOURCE_URI_TOO_LONG': 'longer than this build records',
      'SOURCE_NOT_REGULAR_FILE': 'not one',
      'SOURCE_METADATA_FAILURE': 'could not be read, so its preview',
      'SOURCE_READ_FAILURE': 'could not be read through',
      'PROBE_BACKEND_UNAVAILABLE': 'packaged media inspector could not start',
    };
    for (final MapEntry(key: code, value: phrase) in sentences.entries) {
      final sentence = projectErrorMessage(_error(code, 'engine text'));
      expect(sentence, contains(phrase), reason: code);
      expect(sentence, isNot(contains('engine text')), reason: code);
    }
    // The two codes the engine already writes as a sentence keep it: the decode
    // refusal names the codec, and the vector refusal names the source app.
    expect(
      projectErrorMessage(
        _error(
          'DECODE_UNAVAILABLE',
          'This machine cannot decode av1 video (no decoder). '
              'Import the file as H.264 or VP9 instead.',
        ),
      ),
      contains('cannot decode av1 video'),
    );
    expect(
      projectErrorMessage(_error('VECTOR_IMPORT_FAILED', 'This vector file …')),
      contains('This vector file'),
    );
  });

  test('a composition render refusal names the next move', () {
    // These five arrive on the same `ProjectExportJob` the export rows read, so a
    // render that could not be queued used to put the engine's fragment on the row
    // ("too many renders are already waiting"). The Rust lane that keeps this table
    // honest is `every_composition_render_refusal_has_a_sentence_in_the_app_table`.
    const codes = <String, String>{
      'COMPOSITION_QUEUE_FULL': 'already rendering as many scenes',
      'COMPOSITION_RUNTIME_UNAVAILABLE': 'shutting down as the window closes',
      'COMPOSITION_JOB_UNAVAILABLE': 'could not be watched',
      'COMPOSITION_JOB_NOT_FOUND': 'no longer listed',
      'COMPOSITION_LEDGER_UNREADABLE': 'could not be read',
    };
    codes.forEach((code, phrase) {
      final sentence = projectErrorMessage(_error(code, 'engine text'));
      expect(sentence, contains(phrase), reason: code);
      expect(sentence, isNot(contains('engine text')), reason: code);
    });
  });
}
