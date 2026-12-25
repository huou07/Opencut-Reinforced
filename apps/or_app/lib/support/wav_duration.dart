/// Parses the exact duration of a canonical 16-bit PCM WAV.
///
/// Two workflows read the WAV they just produced to know how long a taken line
/// is: the local narrator (`say` on macOS, a local server elsewhere) and the
/// cloud voice providers. Each carried its own copy of this parser — byte for
/// byte the same walk over the RIFF chunks, differing only in which exception it
/// threw — so a fix to one (a `data` chunk shorter than its declared size, a
/// `fmt ` chunk with a longer body, an odd-sized chunk needing its pad byte) would
/// have left the other reading a wrong duration from the same file.
///
/// The parser reports WHY it refused rather than throwing a workflow's own type,
/// because the two callers name the failure differently to the person: the
/// narrator says the system voice wrote something unexpected, the cloud provider
/// says the provider did.
enum WavFormatProblem {
  /// Not `RIFF`/`WAVE` at all — usually an error document, not audio.
  notRiffWave,

  /// No `fmt ` or `data` chunk was found before the bytes ran out.
  noPcmFormat,

  /// A format chunk that is not 16-bit PCM, which is what the timeline and the
  /// clip placement both assume.
  not16BitPcm,
}

class WavFormatException implements Exception {
  const WavFormatException(this.problem);

  final WavFormatProblem problem;

  @override
  String toString() => 'WavFormatException(${problem.name})';
}

/// The duration of [bytes] in milliseconds, or a [WavFormatException].
///
/// Kept pure so a widget test can check the timing without invoking a system
/// voice or a network provider.
int wavDurationMsOfPcm(List<int> bytes) {
  if (bytes.length < 44 ||
      String.fromCharCodes(bytes.sublist(0, 4)) != 'RIFF' ||
      String.fromCharCodes(bytes.sublist(8, 12)) != 'WAVE') {
    throw const WavFormatException(WavFormatProblem.notRiffWave);
  }
  var offset = 12;
  int? channels;
  int? sampleRate;
  int? bits;
  int? dataBytes;
  while (offset + 8 <= bytes.length) {
    final id = String.fromCharCodes(bytes.sublist(offset, offset + 4));
    final size =
        bytes[offset + 4] |
        (bytes[offset + 5] << 8) |
        (bytes[offset + 6] << 16) |
        (bytes[offset + 7] << 24);
    final body = offset + 8;
    if (id == 'fmt ' && size >= 16 && body + 16 <= bytes.length) {
      channels = bytes[body + 2] | (bytes[body + 3] << 8);
      sampleRate =
          bytes[body + 4] |
          (bytes[body + 5] << 8) |
          (bytes[body + 6] << 16) |
          (bytes[body + 7] << 24);
      bits = bytes[body + 14] | (bytes[body + 15] << 8);
    } else if (id == 'data') {
      // A `data` size larger than what is left is a truncated download or a
      // file still being written; the bytes that ARE there are the truth.
      dataBytes = size < bytes.length - body ? size : bytes.length - body;
      break;
    }
    offset = body + size + (size & 1);
  }
  if (channels == null ||
      sampleRate == null ||
      bits == null ||
      dataBytes == null) {
    throw const WavFormatException(WavFormatProblem.noPcmFormat);
  }
  if (bits != 16 || channels < 1 || sampleRate < 1) {
    throw const WavFormatException(WavFormatProblem.not16BitPcm);
  }
  final frames = dataBytes ~/ (channels * 2);
  return (frames * 1000) ~/ sampleRate;
}
