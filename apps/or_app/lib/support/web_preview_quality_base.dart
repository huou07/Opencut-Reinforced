import 'package:flutter/foundation.dart';

/// The remote preview resolution presets, in descending data cost.
///
/// The preset is a per-browser preference: it is sent with each frame request
/// and changes only the encoded proxy sent to this client. The desktop viewer,
/// project data and export quality never read it.
enum RemotePreviewPreset { p144, p360, p720, p1080 }

extension RemotePreviewPresetSpec on RemotePreviewPreset {
  String get wireName => switch (this) {
    RemotePreviewPreset.p144 => '144p',
    RemotePreviewPreset.p360 => '360p',
    RemotePreviewPreset.p720 => '720p',
    RemotePreviewPreset.p1080 => '1080p',
  };

  String get label => wireName;

  int get shortSide => switch (this) {
    RemotePreviewPreset.p144 => 144,
    RemotePreviewPreset.p360 => 360,
    RemotePreviewPreset.p720 => 720,
    RemotePreviewPreset.p1080 => 1080,
  };

  int get maxFps => switch (this) {
    RemotePreviewPreset.p144 => 12,
    RemotePreviewPreset.p360 => 15,
    RemotePreviewPreset.p720 => 24,
    RemotePreviewPreset.p1080 => 24,
  };

  String get summary => switch (this) {
    RemotePreviewPreset.p144 => '144p — maximum data saving',
    RemotePreviewPreset.p360 => '360p — suited to mobile networks',
    RemotePreviewPreset.p720 => '720p — balanced quality',
    RemotePreviewPreset.p1080 => '1080p — high quality',
  };
}

/// The explicit remote preview frame rates a client may request.
const List<int> kRemotePreviewFpsChoices = [10, 15, 24, 30, 60];

/// The browser's remote preview quality preference.
abstract class WebPreviewQuality extends ChangeNotifier {
  RemotePreviewPreset get preset;

  Future<void> setPreset(RemotePreviewPreset value);

  /// An explicit frame-rate cap for this browser, or null to follow [preset].
  int? get fpsOverride;

  Future<void> setFpsOverride(int? value);

  /// The frame rate actually requested for this browser.
  int effectiveFps(int presetMax) {
    final chosen = fpsOverride;
    if (chosen == null || chosen <= 0) return presetMax;
    return chosen.clamp(1, 120);
  }
}
