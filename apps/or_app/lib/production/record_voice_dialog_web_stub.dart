import 'package:flutter/widgets.dart';

import 'record_voice_dialog.dart';

/// Records a take with the browser microphone, on a host that has no browser.
///
/// The audio flow names this function on every platform and only calls it when
/// `kIsWeb` is true; reaching this arm is a programming error, not a user
/// failure.
Future<VoiceRecording?> showBrowserRecordVoiceDialog(BuildContext context) =>
    throw UnsupportedError('browser voice recording on a native host');
