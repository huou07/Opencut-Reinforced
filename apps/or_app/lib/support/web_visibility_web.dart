import 'dart:js_interop';

import 'package:web/web.dart' as web;

void Function() addWebVisibilityListener(void Function(bool visible) listener) {
  void notify(web.Event _) {
    final visible = web.document.visibilityState != 'hidden';
    listener(visible);
  }

  final callback = notify.toJS;
  web.document.addEventListener('visibilitychange', callback);
  return () => web.document.removeEventListener('visibilitychange', callback);
}
