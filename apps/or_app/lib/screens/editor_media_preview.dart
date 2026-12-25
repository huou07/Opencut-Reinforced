import 'package:flutter/material.dart';

import '../design/or_colors.dart';
import '../design/or_spacing.dart';
import '../project/project_gateway.dart';
import '../production/media_preview_kinds.dart';
import '../support/file_name.dart';
import 'media_decode.dart';

/// The small square that shows what an item is: a thumbnail for visual media, a
/// waveform for audio, the retry control after a failed request, and a plain
/// kind glyph while nothing is known yet.
///
/// It lives beside the library panel rather than inside it so the panel keeps
/// owning layout while this owns one preview's three states.
class EditorMediaItemPreview extends StatelessWidget {
  const EditorMediaItemPreview({
    super.key,
    required this.item,
    required this.preview,
    this.onRetry,
  });

  final ProjectMediaItem item;
  final ProjectMediaPreview? preview;
  final VoidCallback? onRetry;

  @override
  Widget build(BuildContext context) {
    final hasVideo = item.hasVideo;
    final kind = hasVideo
        ? ProjectMediaArtifactKind.thumbnail
        : item.hasAudio
        ? ProjectMediaArtifactKind.waveform
        : null;
    final failed = preview?.state == ProjectMediaArtifactRequestState.failed;
    final generating =
        preview?.kind == kind &&
        (preview?.state == ProjectMediaArtifactRequestState.running ||
            preview?.state == ProjectMediaArtifactRequestState.queued);
    final bytes = preview?.kind == kind && !failed ? preview?.bytes : null;
    final label = kind == ProjectMediaArtifactKind.thumbnail
        ? 'Thumbnail preview for ${mediaDisplayName(item.sourceUri)}'
        : 'Waveform preview for ${mediaDisplayName(item.sourceUri)}';
    // Why the tile failed, in the words the reason asks for. The code was already
    // on the preview and was never read, so four reasons shared one sentence — and
    // two of them ("this machine cannot draw a preview") are not worth a retry.
    final failure = mediaPreviewFailureLabel(preview?.errorCode);
    return SizedBox(
      key: ValueKey('media-preview-${item.mediaId}'),
      width: 52,
      height: 36,
      child: failed
          ? Tooltip(
              message: failure,
              child: Semantics(
                button: true,
                label: failure,
                child: MouseRegion(
                  cursor: onRetry == null
                      ? MouseCursor.defer
                      : SystemMouseCursors.click,
                  child: GestureDetector(
                    key: ValueKey('media-preview-retry-${item.mediaId}'),
                    behavior: HitTestBehavior.opaque,
                    onTap: onRetry,
                    child: const Center(
                      child: Icon(
                        Icons.refresh,
                        size: 16,
                        color: OrColors.textMuted,
                      ),
                    ),
                  ),
                ),
              ),
            )
          : bytes == null
          ? generating
                ? Center(
                    key: ValueKey('media-preview-progress-${item.mediaId}'),
                    child: Semantics(
                      label:
                          'Generating preview for '
                          '${mediaDisplayName(item.sourceUri)}',
                      child: const Icon(
                        Icons.hourglass_top,
                        size: 14,
                        color: OrColors.textMuted,
                      ),
                    ),
                  )
                : Center(
                    child: Icon(
                      hasVideo
                          ? Icons.movie_outlined
                          : kind == ProjectMediaArtifactKind.waveform
                          ? Icons.graphic_eq
                          : Icons.perm_media_outlined,
                      size: 16,
                      color: OrColors.textMuted,
                    ),
                  )
          : ClipRRect(
              borderRadius: BorderRadius.circular(OrRadii.small),
              child: Image(
                image: previewImageProvider(
                  bytes,
                  logicalWidth: 52,
                  logicalHeight: 36,
                  devicePixelRatio: MediaQuery.devicePixelRatioOf(context),
                ),
                key: ValueKey('media-preview-image-${item.mediaId}'),
                fit: BoxFit.contain,
                semanticLabel: label,
                errorBuilder: (context, error, stackTrace) => const Center(
                  child: Icon(
                    Icons.perm_media_outlined,
                    size: 16,
                    color: OrColors.textMuted,
                  ),
                ),
              ),
            ),
    );
  }
}

String mediaDisplayName(String sourceUri) {
  if (sourceUri == 'or-scene3d://') return '3D scene';
  final uri = Uri.tryParse(sourceUri);
  if (uri != null && uri.pathSegments.isNotEmpty) {
    return _stripProjectMediaPrefix(uri.pathSegments.last);
  }
  return _stripProjectMediaPrefix(fileNameOf(sourceUri));
}

/// Project-owned audio is stored as `<media-id>_<original-name>` beside the
/// project so two imports of the same file cannot collide. The id is useful on
/// disk and noise in a library row, so the name a person reads drops only that
/// generated prefix.
String _stripProjectMediaPrefix(String name) {
  final match = RegExp(
    r'^[0-9a-fA-F]{8}-[0-9a-fA-F]{4}-[0-9a-fA-F]{4}-[0-9a-fA-F]{4}-[0-9a-fA-F]{12}_(.+)$',
  ).firstMatch(name);
  return match?.group(1) ?? name;
}
