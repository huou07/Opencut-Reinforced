import 'package:flutter/foundation.dart';

/// The remote preview audio tiers a browser may ask the host for.
///
/// `low` and `saver` use longer windows because 12 s at 24-48 kbps is smaller
/// than 6 s at 112 kbps, which halves window-boundary work and muxing calls.
enum RemoteAudioQuality { low, saver, standard, off }

extension RemoteAudioQualitySpec on RemoteAudioQuality {
  String get wireName => switch (this) {
    RemoteAudioQuality.low => 'low',
    RemoteAudioQuality.saver => 'saver',
    RemoteAudioQuality.standard => 'standard',
    RemoteAudioQuality.off => 'off',
  };

  String get label => switch (this) {
    RemoteAudioQuality.low => 'Low (24 kbps mono)',
    RemoteAudioQuality.saver => 'Saver (48 kbps stereo)',
    RemoteAudioQuality.standard => 'Standard (112 kbps stereo)',
    RemoteAudioQuality.off => 'Off (mute remote)',
  };

  String get summary => switch (this) {
    RemoteAudioQuality.low =>
      'Lightest stream; clear for speech and voice-over.',
    RemoteAudioQuality.saver => 'Recommended for 360p at 24 fps over VPN.',
    RemoteAudioQuality.standard => 'Balanced quality and data use.',
    RemoteAudioQuality.off => 'Download no audio while watching the picture.',
  };

  int get bitrateKbps => switch (this) {
    RemoteAudioQuality.low => 24,
    RemoteAudioQuality.saver => 48,
    RemoteAudioQuality.standard => 112,
    RemoteAudioQuality.off => 0,
  };

  int get channels => switch (this) {
    RemoteAudioQuality.low => 1,
    RemoteAudioQuality.saver => 2,
    RemoteAudioQuality.standard => 2,
    RemoteAudioQuality.off => 0,
  };

  int get sampleRate => switch (this) {
    RemoteAudioQuality.low => 48000,
    RemoteAudioQuality.saver => 48000,
    RemoteAudioQuality.standard => 48000,
    RemoteAudioQuality.off => 48000,
  };

  double get windowSeconds => switch (this) {
    RemoteAudioQuality.low => 12,
    RemoteAudioQuality.saver => 12,
    RemoteAudioQuality.standard => 6,
    RemoteAudioQuality.off => 0,
  };

  bool get enabled => this != RemoteAudioQuality.off;

  /// Approximate compressed audio per minute, excluding small WebM headers.
  int get estimatedKbPerMinute => (bitrateKbps * 60 / 8).round();

  String get estimateLabel => this == RemoteAudioQuality.off
      ? 'No audio data'
      : '~$estimatedKbPerMinute KB/min';
}

/// The browser's remote preview audio quality preference.
abstract class WebAudioQuality extends ChangeNotifier {
  RemoteAudioQuality get quality;

  Future<void> setQuality(RemoteAudioQuality value);
}
