/// What a platform needs to play the preview's programme sound beside the
/// picture.
///
/// A desktop window already has the host runtime playing into its own device,
/// so its implementation does nothing. A browser page is not the host: it plays
/// the mix window the host renders for it, or preview is silent.
abstract interface class PreviewAudioSink {
  /// Matches the sink to the transport state the viewer just accepted.
  void sync({
    required bool playing,
    required double positionSeconds,
    required double contentEndSeconds,
  });

  /// Master clock from the audio element while playing, or null when no
  /// audio clock is available (desktop/noop or before playback starts).
  double? get playbackSeconds;

  void dispose();
}
