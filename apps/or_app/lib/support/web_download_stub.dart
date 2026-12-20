import 'package:flutter/foundation.dart';

import 'web_download_base.dart';

class _UnsupportedDownloadTask implements WebDownloadTask {
  final ValueNotifier<WebDownloadProgress> _progress =
      ValueNotifier<WebDownloadProgress>(
        const WebDownloadProgress(status: WebDownloadStatus.idle),
      );

  @override
  ValueListenable<WebDownloadProgress> get progress => _progress;

  @override
  void start() {
    _progress.value = const WebDownloadProgress(
      status: WebDownloadStatus.error,
      error: 'Downloads to this device are only available in the browser.',
    );
  }

  @override
  void cancel() {}

  @override
  void dispose() {
    _progress.dispose();
  }
}

WebDownloadTask createWebDownloadTask({
  required String url,
  required String name,
  required int size,
  bool lowData = false,
}) => _UnsupportedDownloadTask();
