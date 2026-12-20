import 'package:flutter/material.dart';

import '../design/or_colors.dart';
import '../design/or_spacing.dart';
import '../design/or_typography.dart';
import '../support/browser_download_stub.dart'
    if (dart.library.js_interop) '../support/browser_download_web.dart';
import '../support/byte_size.dart';
import '../support/web_download.dart';

Future<void> showWebDownloadDialog(
  BuildContext context, {
  required String url,
  required String name,
  required int size,
  bool lowData = false,
}) {
  return showDialog<void>(
    context: context,
    builder: (_) =>
        _WebDownloadDialog(url: url, name: name, size: size, lowData: lowData),
  );
}

class _WebDownloadDialog extends StatefulWidget {
  const _WebDownloadDialog({
    required this.url,
    required this.name,
    required this.size,
    required this.lowData,
  });

  final String url;
  final String name;
  final int size;
  final bool lowData;

  @override
  State<_WebDownloadDialog> createState() => _WebDownloadDialogState();
}

class _WebDownloadDialogState extends State<_WebDownloadDialog> {
  late final WebDownloadTask _task;

  @override
  void initState() {
    super.initState();
    _task = createWebDownloadTask(
      url: widget.url,
      name: widget.name,
      size: widget.size,
      lowData: widget.lowData,
    );
    WidgetsBinding.instance.addPostFrameCallback((_) {
      if (mounted) _task.start();
    });
  }

  @override
  void dispose() {
    _task.dispose();
    super.dispose();
  }

  @override
  Widget build(BuildContext context) {
    return AlertDialog(
      key: const ValueKey('web-download-dialog'),
      scrollable: true,
      title: const Text('Download to this device'),
      content: SizedBox(
        width: OrDialogSizes.width(context, 420),
        child: ValueListenableBuilder<WebDownloadProgress>(
          valueListenable: _task.progress,
          builder: (context, progress, _) {
            final total = progress.total;
            final percent = total > 0
                ? '${(progress.fraction * 100).round()}%'
                : '';
            final status = switch (progress.status) {
              WebDownloadStatus.idle => 'Ready',
              WebDownloadStatus.downloading =>
                'Downloading $percent${progress.resumed ? ' · resumed with Range' : ''}…',
              WebDownloadStatus.done => 'Downloaded to this device',
              WebDownloadStatus.cancelled => 'Cancelled',
              WebDownloadStatus.error => progress.error,
            };
            return Column(
              mainAxisSize: MainAxisSize.min,
              crossAxisAlignment: CrossAxisAlignment.start,
              children: [
                const Text(
                  'Host storage → This device',
                  style: TextStyle(
                    color: OrColors.textMuted,
                    fontSize: OrType.tinySize,
                    fontWeight: FontWeight.w600,
                    letterSpacing: 0.7,
                  ),
                ),
                const SizedBox(height: OrSpacing.x2),
                Text(
                  '${widget.name} is stored on the host. Downloading copies it to this device.',
                  style: const TextStyle(
                    color: OrColors.textSecondary,
                    fontSize: OrType.metadataSize,
                  ),
                ),
                const SizedBox(height: OrSpacing.x4),
                LinearProgressIndicator(
                  key: const ValueKey('web-download-progress'),
                  value: progress.status == WebDownloadStatus.done
                      ? 1
                      : (total > 0 ? progress.fraction : null),
                ),
                const SizedBox(height: OrSpacing.x2),
                Row(
                  children: [
                    Expanded(
                      child: Text(
                        status,
                        key: const ValueKey('web-download-status'),
                        style: TextStyle(
                          color: progress.status == WebDownloadStatus.error
                              ? OrColors.danger
                              : OrColors.textSecondary,
                          fontSize: OrType.metadataSize,
                        ),
                      ),
                    ),
                    const SizedBox(width: OrSpacing.x2),
                    Text(
                      total > 0
                          ? '${byteSizeLabel(progress.received)} / ${byteSizeLabel(total)}'
                          : byteSizeLabel(progress.received),
                      style: const TextStyle(
                        color: OrColors.textMuted,
                        fontSize: OrType.tinySize,
                      ),
                    ),
                  ],
                ),
                const SizedBox(height: OrSpacing.x3),
                Text(
                  progress.status == WebDownloadStatus.error
                      ? 'Press Retry to resume from the received byte with an HTTP Range request.'
                      : 'Streams in ranges with progress. Files only leave the host when it permits the path.',
                  style: const TextStyle(
                    color: OrColors.textMuted,
                    fontSize: OrType.tinySize,
                  ),
                ),
              ],
            );
          },
        ),
      ),
      actions: [
        TextButton(
          key: const ValueKey('web-download-fallback'),
          onPressed: () => downloadFromBrowser(widget.url),
          child: const Text('Direct browser download'),
        ),
        TextButton(
          key: const ValueKey('web-download-close'),
          onPressed: () => Navigator.of(context).pop(),
          child: const Text('Close'),
        ),
        ValueListenableBuilder<WebDownloadProgress>(
          valueListenable: _task.progress,
          builder: (context, progress, _) {
            final running = progress.status == WebDownloadStatus.downloading;
            final done = progress.status == WebDownloadStatus.done;
            if (done) return const SizedBox.shrink();
            return FilledButton(
              key: const ValueKey('web-download-run'),
              onPressed: running ? _task.cancel : () => _task.start(),
              child: Text(
                running
                    ? 'Cancel'
                    : progress.status == WebDownloadStatus.idle
                    ? 'Start download'
                    : 'Retry',
              ),
            );
          },
        ),
      ],
    );
  }
}
