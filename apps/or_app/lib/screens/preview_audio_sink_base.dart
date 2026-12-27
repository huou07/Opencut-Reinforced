import 'dart:async';

import '../support/web_preview_cache.dart';

/// Loads one aligned audio window through the browser gateway's cache-aware
/// source. The returned payload may be a decoded-buffer hit, a compressed RAM
/// hit, an IndexedDB hit or a fresh network response.
typedef PreviewAudioWindowLoader = Future<PreviewAudioPayload> Function(
  PreviewAudioWindowRequest request,
);

/// Scope and cache hooks a browser audio sink needs from the viewer.
class PreviewAudioConfig {
  const PreviewAudioConfig({
    required this.projectKey,
    required this.revision,
    required this.loadWindow,
    required this.storeDecodedBuffer,
  });

  final String projectKey;
  final int revision;
  final PreviewAudioWindowLoader loadWindow;
  final void Function(String key, Object? buffer) storeDecodedBuffer;
}

/// What a platform needs to play the preview's programme sound beside the
/// picture.
///
/// A desktop window already has the host runtime playing into its own device,
/// so its implementation does nothing. A browser page is not the host: it plays
/// the mix window the host renders for it, or preview is silent.
abstract interface class PreviewAudioSink {
  /// Points the sink at the current project/cache. Called when the viewer opens
  /// or changes project/revision.
  void configure(PreviewAudioConfig config);

  /// Unlocks audio playback inside a user's Play gesture. A browser without a
  /// gesture gate can ignore it.
  void unlock();

  /// Temporarily pauses/mutes audio while video is buffering after a stall.
  void setBuffering(bool buffering);

  /// Stops the current audio session immediately (seek, scrub, stop, cache/reset).
  void reset();

  /// Matches the sink to the transport state the viewer just accepted.
  void sync({
    required bool playing,
    required double positionSeconds,
    required double contentEndSeconds,
  });

  /// Master clock from the audio backend while playing, or null when no
  /// audio clock is available (desktop/noop or before playback starts).
  double? get playbackSeconds;

  void dispose();
}
