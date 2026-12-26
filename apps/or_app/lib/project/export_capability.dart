import 'package:or_app_bridge/or_app_bridge.dart' as rust;

import 'export_profile.dart';

/// Which export profiles this build can actually deliver, measured by the
/// linked encoder.
///
/// The engine decides; this type only carries the answer, so the Export dialog
/// and the Settings panel cannot claim a format the writer would refuse. A
/// hardware encoder that is present but cannot open on this machine is reported
/// by the export itself, not guessed at here.
class ExportCapability {
  const ExportCapability({
    this.h264Encoder,
    this.h264Hardware = false,
    this.mp4Available = false,
    this.webmAvailable = false,
    this.losslessAvailable = false,
    this.proresAvailable = false,
    this.preferredProfile = ExportProfile.mp4H264Aac,
    this.h265Encoder,
    this.h265Available = false,
    this.av1Encoder,
    this.av1Available = false,
    this.webmAv1Available = false,
    this.mp4Av1Available = false,
    this.h264MaxDimension = 0,
    this.h265MaxDimension = 0,
    this.h26410Bit = false,
    this.h26510Bit = false,
    this.h26410BitHardware = false,
    this.h26510BitHardware = false,
    this.vp910Bit = false,
    this.av110Bit = false,
    this.aacAvailable = true,
    this.opusAvailable = true,
    this.flacAvailable = true,
    this.alacAvailable = false,
    this.pcm24Available = true,
    this.pcmF32Available = true,
    this.aacMaxBitrateBps = 512000,
    this.opusMaxBitrateBps = 256000,
    this.aacMaxSampleRate = 96000,
    this.opusMaxSampleRate = 48000,
  });

  /// What the app assumes when the engine cannot be asked (a unit test, or a
  /// build whose bridge is not loaded): the platform default it shipped with.
  factory ExportCapability.assumed() => ExportCapability(
    preferredProfile: ExportProfile.defaultForPlatform,
    mp4Available: ExportProfile.defaultForPlatform == ExportProfile.mp4H264Aac,
    webmAvailable: true,
    losslessAvailable: true,
    proresAvailable: true,
    h265Available: true,
    h265Encoder: 'hevc_vaapi',
    h264MaxDimension: 4096,
    h265MaxDimension: 8192,
    h26410Bit: true,
    h26510Bit: true,
    h26410BitHardware: true,
    h26510BitHardware: true,
    flacAvailable: true,
    pcm24Available: true,
    pcmF32Available: true,
  );

  factory ExportCapability.fromRust(rust.ExportCapabilityView view) =>
      ExportCapability(
        h264Encoder: view.h264Encoder,
        h264Hardware: view.h264Hardware,
        mp4Available: view.mp4Available,
        webmAvailable: view.webmAvailable,
        losslessAvailable: view.losslessAvailable,
        proresAvailable: view.proresAvailable,
        preferredProfile: _profileFromWire(view.preferredProfile),
        h265Encoder: view.h265Encoder,
        h265Available: view.h265Available,
        av1Encoder: view.av1Encoder,
        av1Available: view.av1Available,
        webmAv1Available: view.webmAv1Available,
        mp4Av1Available: view.mp4Av1Available,
        h264MaxDimension: view.h264MaxDimension,
        h265MaxDimension: view.h265MaxDimension,
        h26410Bit: view.h26410Bit,
        h26510Bit: view.h26510Bit,
        h26410BitHardware: view.h26410BitHardware,
        h26510BitHardware: view.h26510BitHardware,
        vp910Bit: view.vp910Bit,
        av110Bit: view.av110Bit,
        aacAvailable: view.aacAvailable,
        opusAvailable: view.opusAvailable,
        flacAvailable: view.flacAvailable,
        alacAvailable: view.alacAvailable,
        pcm24Available: view.pcm24Available,
        pcmF32Available: view.pcmF32Available,
        aacMaxBitrateBps: view.aacMaxBitrateBps,
        opusMaxBitrateBps: view.opusMaxBitrateBps,
        aacMaxSampleRate: view.aacMaxSampleRate,
        opusMaxSampleRate: view.opusMaxSampleRate,
      );

  final String? h264Encoder;
  final bool h264Hardware;
  final bool mp4Available;
  final bool webmAvailable;
  final bool losslessAvailable;
  final bool proresAvailable;
  final ExportProfile preferredProfile;
  final String? h265Encoder;
  final bool h265Available;
  final String? av1Encoder;
  final bool av1Available;
  final bool webmAv1Available;
  final bool mp4Av1Available;
  final int h264MaxDimension;
  final int h265MaxDimension;
  final bool h26410Bit;
  final bool h26510Bit;

  /// Whether the hardware encoder itself takes 10-bit, not only a software
  /// fallback such as libx264. `h26410Bit` can be true while this is false:
  /// that is the case a 10-bit H.264 export renders on the CPU at about 1.5x
  /// the wall time of 8-bit, which the export dialog names instead of leaving
  /// a person to discover it from a finished file.
  final bool h26410BitHardware;
  final bool h26510BitHardware;
  final bool vp910Bit;
  final bool av110Bit;
  final bool aacAvailable;
  final bool opusAvailable;
  final bool flacAvailable;
  final bool alacAvailable;
  final bool pcm24Available;
  final bool pcmF32Available;
  final int aacMaxBitrateBps;
  final int opusMaxBitrateBps;
  final int aacMaxSampleRate;
  final int opusMaxSampleRate;

  bool supports(ExportProfile profile) => switch (profile) {
    ExportProfile.mp4H264Aac => mp4Available,
    ExportProfile.webmVp9Opus => webmAvailable,
    ExportProfile.matroskaFfv1PcmS16le => losslessAvailable,
    ExportProfile.proresMovPcmS16le => proresAvailable,
    ExportProfile.wavPcmS16le => true,
    ExportProfile.pngSequence => true,
    ExportProfile.mp4H265Aac => h265Available,
    ExportProfile.webmAv1Opus => webmAv1Available && opusAvailable,
    ExportProfile.mp4Av1Aac => mp4Av1Available && aacAvailable,
  };

  bool supports10Bit(ExportProfile profile) => switch (profile) {
    ExportProfile.mp4H264Aac => h26410Bit,
    ExportProfile.mp4H265Aac => h26510Bit,
    ExportProfile.webmVp9Opus => vp910Bit,
    ExportProfile.webmAv1Opus || ExportProfile.mp4Av1Aac => av110Bit,
    ExportProfile.proresMovPcmS16le => true,
    ExportProfile.matroskaFfv1PcmS16le ||
    ExportProfile.wavPcmS16le ||
    ExportProfile.pngSequence => false,
  };

  /// True when the build has no lossy delivery format and only lossless works.
  bool get deliveryIsLimited =>
      !mp4Available && !webmAvailable && losslessAvailable;

  /// A one-line statement of what an export will use, for Settings.
  ///
  /// It names the encoder rather than the profile when the profile is MP4,
  /// because "H.264 via VideoToolbox" and "H.264 via libx264" are different
  /// answers to "why is my export slow".
  String get summary {
    if (!mp4Available && !webmAvailable && !losslessAvailable) {
      return 'No export encoder in this build. Reinstall the application package.';
    }
    final parts = <String>[
      if (mp4Available) 'MP4 (${_h264Label()})',
      if (webmAvailable) 'WebM (VP9)',
      if (losslessAvailable) 'Lossless (FFV1)',
      if (h265Available) 'MP4 (HEVC)',
      if (av1Available) 'AV1',
      if (proresAvailable) 'ProRes (QuickTime)',
    ];
    return 'This build exports ${parts.join(', ')}.';
  }

  /// What a beginner should be told when the build cannot deliver the format
  /// they expect.
  String get caveat {
    if (deliveryIsLimited) {
      return 'This build has no H.264 or VP9 encoder, so exports are lossless '
          'and large. Use a packaged build to export MP4.';
    }
    if (!mp4Available) {
      return 'This build has no H.264 encoder, so MP4 is unavailable and new '
          'exports start on WebM.';
    }
    return '';
  }

  String _h264Label() {
    final encoder = h264Encoder;
    if (encoder == null) return 'H.264';
    final name = switch (encoder) {
      'h264_videotoolbox' => 'VideoToolbox',
      'h264_nvenc' => 'NVENC',
      'h264_mf' => 'Media Foundation',
      'h264_vaapi' => 'VAAPI',
      'h264_open' => 'OpenH264',
      'libx264' => 'x264',
      _ => encoder,
    };
    return h264Hardware ? '$name, hardware' : '$name, software';
  }

  static ExportProfile _profileFromWire(String wire) => switch (wire) {
    'webm_vp9_opus' => ExportProfile.webmVp9Opus,
    'matroska_ffv1_pcm_s16le' => ExportProfile.matroskaFfv1PcmS16le,
    'prores_mov_pcm_s16le' => ExportProfile.proresMovPcmS16le,
    'wav_pcm_s16le' => ExportProfile.wavPcmS16le,
    'png_sequence' => ExportProfile.pngSequence,
    'mp4_h265_aac' => ExportProfile.mp4H265Aac,
    'webm_av1_opus' => ExportProfile.webmAv1Opus,
    'mp4_av1_aac' => ExportProfile.mp4Av1Aac,
    _ => ExportProfile.mp4H264Aac,
  };
}

/// Asks the engine what this build carries, once per launch.
class ExportCapabilityCache {
  ExportCapabilityCache({ExportCapability? measured}) : _value = measured;

  ExportCapability? _value;

  /// The measured capability, or the platform assumption when the engine
  /// cannot answer. Never throws: an unavailable bridge must not stop an export.
  Future<ExportCapability> load() async {
    final cached = _value;
    if (cached != null) return cached;
    try {
      final measured = ExportCapability.fromRust(
        await rust.exportCapabilities(),
      );
      _value = measured;
      return measured;
    } catch (_) {
      return ExportCapability.assumed();
    }
  }
}
