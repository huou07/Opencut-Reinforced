import 'web_download_base.dart';
import 'web_download_stub.dart'
    if (dart.library.js_interop) 'web_download_web.dart'
    as implementation;

export 'web_download_base.dart';

WebDownloadTask createWebDownloadTask({
  required String url,
  required String name,
  required int size,
  bool lowData = false,
}) => implementation.createWebDownloadTask(
  url: url,
  name: name,
  size: size,
  lowData: lowData,
);
