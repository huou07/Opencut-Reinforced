import '../project/project_gateway.dart';

/// The artifact a library item previews with, or null when it has none.
///
/// The kind is derived from the probed media details: a video item previews
/// with a thumbnail, an audio-only item with a waveform, and anything else
/// (a still with no audio stream, an unprobed item) with nothing at all.
ProjectMediaArtifactKind? mediaPreviewKind(ProjectMediaItem item) {
  // Stream kinds first: a browser has the probe's streams but not the window's
  // formatted sentences, and a page whose tiles never asked for a picture
  // because the detail text was null was the shape of that gap.
  if (item.hasVideoStream ?? (item.videoDetails != null)) {
    return ProjectMediaArtifactKind.thumbnail;
  }
  if (item.hasAudioStream ?? (item.audioDetails != null)) {
    return ProjectMediaArtifactKind.waveform;
  }
  return null;
}

/// What the preview tile says when a preview could not be produced.
///
/// One sentence per reason, because the four reasons are four different facts: a
/// request that threw before it produced anything, a read that reached the store
/// and got nothing, an answer that came back unreadable, and an artifact that was
/// never written. All four are worth a second attempt — the whole tile is the
/// button — but "Preview unavailable" said the same nothing four times while the
/// reason sat on the preview, unread, in `ProjectMediaPreview.errorCode`.
///
/// A code this build does not know keeps the general sentence, which is still
/// true: something is missing and pressing again is the only thing on offer.
String mediaPreviewFailureLabel(String? code) => switch (code) {
  'ARTIFACT_NOT_FOUND' =>
    'No preview was made for this file. Retry to ask again.',
  'ARTIFACT_READ_FAILED' =>
    'The preview could not be read. Retry to ask again.',
  'INVALID_ARTIFACT_RESPONSE' =>
    'The preview came back unreadable. Retry to ask for another.',
  'PREVIEW_UNAVAILABLE' =>
    'The preview request failed, so nothing came back. Retry to ask again.',
  _ => 'Preview unavailable. Retry.',
};

/// The key that pairs an artifact event with the request that started it.
///
/// The event stream names the artifact by kind and cache key, and the request
/// also carries its job id, so the composite keeps two concurrent requests for
/// the same media apart.
String mediaArtifactEventKey(
  ProjectMediaArtifactKind kind,
  String cacheKey,
  String jobId,
) => '${kind.name}\u0000$cacheKey\u0000$jobId';

/// One outstanding artifact request the library is waiting on.
///
/// A ticket is only recorded once the request returns a cache key and job id;
/// it exists so an event that arrives before the request response can be
/// matched back to the media it belongs to.
class MediaPreviewTicket {
  const MediaPreviewTicket({
    required this.mediaId,
    required this.kind,
    required this.cacheKey,
    required this.jobId,
  });

  final String mediaId;
  final ProjectMediaArtifactKind kind;
  final String cacheKey;
  final String jobId;
}
