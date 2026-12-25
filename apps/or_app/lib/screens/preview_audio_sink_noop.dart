import 'preview_audio_sink_base.dart';

PreviewAudioSink createPreviewAudioSink() => _NoopPreviewAudioSink();

/// The host already plays the programme on this platform.
class _NoopPreviewAudioSink implements PreviewAudioSink {
  @override
  void configure(PreviewAudioConfig config) {}

  @override
  void unlock() {}

  @override
  void setBuffering(bool buffering) {}

  @override
  void reset() {}

  @override
  void sync({
    required bool playing,
    required double positionSeconds,
    required double contentEndSeconds,
  }) {}

  @override
  double? get playbackSeconds => null;

  @override
  void dispose() {}
}
