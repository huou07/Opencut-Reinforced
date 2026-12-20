import 'package:flutter/foundation.dart';

enum WebDownloadStatus { idle, downloading, done, cancelled, error }

class WebDownloadProgress {
  const WebDownloadProgress({
    required this.status,
    this.received = 0,
    this.total = 0,
    this.error = '',
    this.resumed = false,
  });

  final WebDownloadStatus status;
  final int received;
  final int total;
  final String error;
  final bool resumed;

  double get fraction {
    if (total <= 0) return 0;
    return (received / total).clamp(0.0, 1.0).toDouble();
  }
}

abstract interface class WebDownloadTask {
  ValueListenable<WebDownloadProgress> get progress;

  void start();

  void cancel();

  void dispose();
}
