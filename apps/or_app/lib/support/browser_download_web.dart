import 'dart:js_interop';

import 'package:web/web.dart' as web;

/// Saves the URL the host's download route answered with.
///
/// A synthetic anchor rather than `window.open`: a same-origin response with
/// `Content-Disposition: attachment` is saved by the browser's download manager
/// when an anchor with `download` navigates to it, and `window.open` would instead
/// try to display a video in a tab.
void downloadFromBrowser(String url) {
  final anchor = web.document.createElement('a') as web.HTMLAnchorElement
    ..href = url
    ..download = '';
  web.document.body?.appendChild(anchor);
  anchor.click();
  anchor.remove();
}

/// Saves text the page produced without a host file: the bytes never leave the
/// browser, because the conversion already answered them.
void downloadTextFromBrowser(String fileName, String contents) {
  final blob = web.Blob(
    [contents.toJS].toJS,
    web.BlobPropertyBag(type: 'application/json'),
  );
  final url = web.URL.createObjectURL(blob);
  final anchor = web.HTMLAnchorElement()
    ..href = url
    ..download = fileName;
  web.document.body?.appendChild(anchor);
  anchor.click();
  anchor.remove();
  web.URL.revokeObjectURL(url);
}
