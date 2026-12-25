import 'preview_audio_sink_base.dart';
import 'preview_audio_sink_noop.dart'
    if (dart.library.js_interop) 'preview_audio_sink_web.dart'
    as implementation;

export 'preview_audio_sink_base.dart' show PreviewAudioConfig, PreviewAudioSink;

PreviewAudioSink createPreviewAudioSink() =>
    implementation.createPreviewAudioSink();
