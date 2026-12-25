import 'project_gateway.dart';

/// Metadata read from a GIF before conversion.
class GifInfo {
  const GifInfo({
    required this.width,
    required this.height,
    required this.frames,
    required this.durationMs,
    required this.loopCount,
    required this.loopInfinite,
    required this.hasTransparency,
    required this.webmAlphaSupported,
    required this.matroskaAlphaSupported,
  });

  final int width;
  final int height;
  final int frames;
  final int durationMs;
  final int loopCount;
  final bool loopInfinite;
  final bool hasTransparency;
  final bool webmAlphaSupported;
  final bool matroskaAlphaSupported;

  double get durationSeconds => durationMs / 1000;
}

enum GifOutputFormat { auto, mp4, webm, matroska }

extension GifOutputFormatLabel on GifOutputFormat {
  String get wireName => name;
  String get label => switch (this) {
    GifOutputFormat.auto => 'Automatic',
    GifOutputFormat.mp4 => 'MP4 (opaque video)',
    GifOutputFormat.webm => 'WebM (alpha video)',
    GifOutputFormat.matroska => 'Matroska lossless (alpha)',
  };
}

class GifConvertOptions {
  const GifConvertOptions({
    this.width,
    this.height,
    this.fps,
    this.loops = 1,
    this.format = GifOutputFormat.auto,
    this.backgroundRgb = const [0, 0, 0],
    this.quality,
  });

  final int? width;
  final int? height;
  final int? fps;

  /// Number of plays; 0 honours the GIF's own loop metadata (infinite -> once).
  final int loops;
  final GifOutputFormat format;
  final List<int> backgroundRgb;
  final String? quality;
}

class GifConversionOutcome {
  const GifConversionOutcome({
    required this.succeeded,
    this.errorCode = '',
    this.message = '',
    this.destination = '',
    this.width = 0,
    this.height = 0,
    this.fps = 0,
    this.frames = 0,
    this.durationMs = 0,
    this.plays = 0,
    this.hasTransparency = false,
    this.transparencyPreserved = false,
    this.format = '',
  });

  final bool succeeded;
  final String errorCode;
  final String message;
  final String destination;
  final int width;
  final int height;
  final int fps;
  final int frames;
  final int durationMs;
  final int plays;
  final bool hasTransparency;
  final bool transparencyPreserved;
  final String format;
}

/// A gateway that can turn a GIF into ordinary project-owned video.
///
/// Separate from [ProjectGateway] so a stub or a host without GIF conversion
/// keeps compiling and the import flow can show a clear refusal instead of
/// assuming the capability exists everywhere.
abstract interface class GifConversionGateway {
  Future<GifInfo> inspectGif(ProjectSessionHandle session, String source);
  Future<GifConversionOutcome> convertGif(
    ProjectSessionHandle session,
    String source,
    GifConvertOptions options,
  );
}
