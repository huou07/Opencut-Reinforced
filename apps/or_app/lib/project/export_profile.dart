import 'dart:io';

import 'package:flutter/foundation.dart' show kIsWeb;

enum ExportProfile {
  mp4H264Aac(
    wireName: 'mp4_h264_aac',
    extension: 'mp4',
    mimeType: 'video/mp4',
    label: 'MP4 video',
    description: 'H.264 video and AAC audio for broad compatibility.',
  ),
  webmVp9Opus(
    wireName: 'webm_vp9_opus',
    extension: 'webm',
    mimeType: 'video/webm',
    label: 'WebM video',
    description:
        'Smaller file for sharing, with lossy VP9 video and Opus audio.',
  ),
  matroskaFfv1PcmS16le(
    wireName: 'matroska_ffv1_pcm_s16le',
    extension: 'mkv',
    mimeType: 'video/x-matroska',
    label: 'Matroska lossless',
    description:
        'Lossless video and uncompressed audio. Files are much larger.',
  ),
  proresMovPcmS16le(
    wireName: 'prores_mov_pcm_s16le',
    extension: 'mov',
    mimeType: 'video/quicktime',
    label: 'ProRes (QuickTime)',
    description:
        'ProRes 422 for handing a project to another editor or a grade. '
        'Intra-only frames; files are larger than a delivery MP4.',
  ),
  wavPcmS16le(
    wireName: 'wav_pcm_s16le',
    extension: 'wav',
    mimeType: 'audio/wav',
    label: 'WAV audio',
    description:
        'The sound on its own: 48 kHz stereo, no picture rendered at all.',
  ),
  pngSequence(
    wireName: 'png_sequence',
    extension: 'png',
    mimeType: 'image/png',
    label: 'PNG sequence',
    description:
        'One numbered PNG per frame, with alpha. For a compositor or a grade.',
  ),
  mp4H265Aac(
    wireName: 'mp4_h265_aac',
    extension: 'mp4',
    mimeType: 'video/mp4',
    label: 'MP4 (H.265 / HEVC)',
    description:
        'HEVC/H.265 video with AAC audio. Best choice for 5K, 6K and 8K.',
  ),
  webmAv1Opus(
    wireName: 'webm_av1_opus',
    extension: 'webm',
    mimeType: 'video/webm',
    label: 'WebM (AV1 / Opus)',
    description:
        'AV1 video with Opus audio: small files when this host can encode AV1.',
  ),
  mp4Av1Aac(
    wireName: 'mp4_av1_aac',
    extension: 'mp4',
    mimeType: 'video/mp4',
    label: 'MP4 (AV1 / AAC)',
    description: 'AV1 video in MP4 with AAC audio.',
  );

  const ExportProfile({
    required this.wireName,
    required this.extension,
    required this.mimeType,
    required this.label,
    required this.description,
  });

  final String wireName;
  final String extension;
  final String mimeType;
  final String label;
  final String description;

  /// Whether the profile has a rate control the quality preference can trade.
  ///
  /// A lossless profile has none, and neither does a PNG: it is lossless by
  /// construction, so offering a quality ladder would promise a trade the
  /// writer cannot make.
  bool get hasQualityChoice =>
      this == ExportProfile.mp4H264Aac ||
      this == ExportProfile.webmVp9Opus ||
      this == ExportProfile.mp4H265Aac ||
      this == ExportProfile.webmAv1Opus ||
      this == ExportProfile.mp4Av1Aac;

  /// Whether this profile writes a FOLDER rather than one file.
  ///
  /// The picker and the publication step both have to know: a save panel that
  /// asks for a file name cannot express a sequence, and publishing a sequence
  /// is a folder rename rather than a file rename.
  bool get writesDirectory => this == ExportProfile.pngSequence;

  /// Whether this profile writes a picture.
  ///
  /// A stem renders no frames, so a dialog that asks for a resolution and a
  /// frame rate is asking about work this profile will not do.
  bool get writesVideo => this != ExportProfile.wavPcmS16le;

  /// Whether this profile's encoder keeps the picture's alpha channel.
  ///
  /// The lossless Matroska profile stores BGRA and keeps it; the PNG sequence
  /// stores RGBA and keeps it. H.264 and VP9 are YUV with no alpha plane, so a
  /// frame composited over transparency and handed to one of them arrives black
  /// where it should have arrived absent.
  bool get storesAlpha =>
      this == ExportProfile.pngSequence ||
      this == ExportProfile.matroskaFfv1PcmS16le;

  /// Whether frames composite over transparency when nobody says otherwise.
  ///
  /// A sequence is a matte pass — the one format whose purpose is to be laid
  /// over something — so it defaults to transparent. Everything else defaults to
  /// the opaque background it has always had: an export is a finished picture,
  /// and a hole in it is a defect rather than an option.
  bool get defaultsToTransparent => storesAlpha && writesDirectory;

  /// Whether this profile carries the timeline's audio.
  ///
  /// A sequence is pictures alone, so a dialog that offers an audio codec for it
  /// would offer a stream the writer does not create.
  bool get carriesAudio => this != ExportProfile.pngSequence;

  /// Whether this profile writes a video stream whose codec has a bit-depth choice.
  bool get hasBitDepthChoice =>
      hasQualityChoice || this == ExportProfile.proresMovPcmS16le;

  /// The containers/formats whose audio can be chosen.
  bool get isMp4 =>
      this == ExportProfile.mp4H264Aac ||
      this == ExportProfile.mp4H265Aac ||
      this == ExportProfile.mp4Av1Aac;

  bool get isWebm =>
      this == ExportProfile.webmVp9Opus || this == ExportProfile.webmAv1Opus;

  bool get isMatroska => this == ExportProfile.matroskaFfv1PcmS16le;

  bool get isProres => this == ExportProfile.proresMovPcmS16le;

  bool get isWav => this == ExportProfile.wavPcmS16le;

  /// Every profile is offered on every desktop platform.
  ///
  /// MP4 used to disappear outside macOS because the encoder named the Apple
  /// VideoToolbox encoder directly. The core now picks whichever H.264 encoder
  /// the build carries on this host (VideoToolbox on macOS, Media Foundation on
  /// Windows), so hiding the format would remove a feature the product can
  /// deliver.
  static List<ExportProfile> get available => values;

  /// The profiles a person picks from: everything the build can write.
  ///
  /// WAV is always offered because the packaged FFmpeg always carries
  /// `pcm_s16le` — there is no hardware dependency and no rate control, so it
  /// has nothing that can fail to open.
  static List<ExportProfile> get offered => values;

  /// The profile a new export starts on.
  ///
  /// MP4 is the format people expect from a video editor. Linux keeps WebM as
  /// the default until that package carries a system H.264 encoder, so the
  /// first export there does not fail on a machine with no vendor encoder.
  static ExportProfile get defaultForPlatform {
    // A browser is not running on the host that will write the file, and
    // `Platform` throws there. MP4 is the format the host's own dialog offers
    // first; the export itself is refused or accepted by the host's encoder,
    // never by this guess.
    if (kIsWeb) return mp4H264Aac;
    return Platform.isLinux ? webmVp9Opus : mp4H264Aac;
  }

  /// The name a new export starts on.
  ///
  /// A sequence's `suggestedName` is the FOLDER name the frames go into, which
  /// is why it does not end in `.png`: a folder called `episode.png` reads like
  /// a file to everyone who sees it.
  String suggestedName(String projectName) {
    final base = projectName.replaceAll(RegExp(r'[\\/:*?"<>|]'), '_').trim();
    final stem = base.isEmpty ? 'Untitled' : base;
    return writesDirectory ? '$stem-frames' : '$stem.$extension';
  }
}

/// How much a lossy export may spend on the picture.
///
/// The lossless profile has no rate control, so the choice only applies to WebM
/// and MP4. Quality is the default: an export is usually the last thing a project
/// does, and the local encoder is faster than the renderer at delivery sizes.
enum ExportQuality {
  speed(
    wireName: 'speed',
    label: 'Faster',
    description: 'Quickest encode, smallest file, softer picture.',
  ),
  balanced(
    wireName: 'balanced',
    label: 'Balanced',
    description: 'A middle setting between Faster and Quality.',
  ),
  quality(
    wireName: 'quality',
    label: 'Quality',
    description: 'Slower encode, cleaner picture, larger file.',
  ),
  high(
    wireName: 'high',
    label: 'High',
    description: 'A cleaner, larger delivery for review and archive.',
  ),
  master(
    wireName: 'master',
    label: 'Master (near-lossless)',
    description: 'Very high bitrate and quality; large files and slow encode.',
  );

  const ExportQuality({
    required this.wireName,
    required this.label,
    required this.description,
  });

  final String wireName;
  final String label;
  final String description;

  static ExportQuality get defaultChoice => ExportQuality.quality;
}

/// Per-job extended export settings shared by the dialog, queue and bridge.
class ExportSettings {
  const ExportSettings({
    this.exportFrameRateNumerator,
    this.exportFrameRateDenominator,
    this.customWidth,
    this.customHeight,
    this.videoBitDepth = 8,
    this.videoBitrateBps,
    this.videoCrf,
    this.encodePreset,
    this.proresProfile,
    this.audioCodec,
    this.audioBitrateBps,
    this.audioSampleRate = 48000,
    this.audioBitDepth = '16',
    this.audioChannels = 2,
  });

  final int? exportFrameRateNumerator;
  final int? exportFrameRateDenominator;
  final int? customWidth;
  final int? customHeight;
  final int videoBitDepth;
  final int? videoBitrateBps;
  final int? videoCrf;
  final String? encodePreset;
  final String? proresProfile;
  final String? audioCodec;
  final int? audioBitrateBps;
  final int audioSampleRate;
  final String audioBitDepth;
  final int audioChannels;

  static const defaults = ExportSettings();

  ExportSettings copyWith({
    int? exportFrameRateNumerator,
    int? exportFrameRateDenominator,
    bool clearExportFrameRate = false,
    int? customWidth,
    int? customHeight,
    bool clearCustomSize = false,
    int? videoBitDepth,
    int? videoBitrateBps,
    bool clearVideoBitrate = false,
    int? videoCrf,
    bool clearVideoCrf = false,
    String? encodePreset,
    bool clearEncodePreset = false,
    String? proresProfile,
    bool clearProresProfile = false,
    String? audioCodec,
    bool clearAudioCodec = false,
    int? audioBitrateBps,
    bool clearAudioBitrate = false,
    int? audioSampleRate,
    String? audioBitDepth,
    int? audioChannels,
  }) => ExportSettings(
    exportFrameRateNumerator: clearExportFrameRate
        ? null
        : exportFrameRateNumerator ?? this.exportFrameRateNumerator,
    exportFrameRateDenominator: clearExportFrameRate
        ? null
        : exportFrameRateDenominator ?? this.exportFrameRateDenominator,
    customWidth: clearCustomSize ? null : customWidth ?? this.customWidth,
    customHeight: clearCustomSize ? null : customHeight ?? this.customHeight,
    videoBitDepth: videoBitDepth ?? this.videoBitDepth,
    videoBitrateBps: clearVideoBitrate
        ? null
        : videoBitrateBps ?? this.videoBitrateBps,
    videoCrf: clearVideoCrf ? null : videoCrf ?? this.videoCrf,
    encodePreset: clearEncodePreset ? null : encodePreset ?? this.encodePreset,
    proresProfile: clearProresProfile
        ? null
        : proresProfile ?? this.proresProfile,
    audioCodec: clearAudioCodec ? null : audioCodec ?? this.audioCodec,
    audioBitrateBps: clearAudioBitrate
        ? null
        : audioBitrateBps ?? this.audioBitrateBps,
    audioSampleRate: audioSampleRate ?? this.audioSampleRate,
    audioBitDepth: audioBitDepth ?? this.audioBitDepth,
    audioChannels: audioChannels ?? this.audioChannels,
  );
}
