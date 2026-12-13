import 'dart:async';
import 'dart:js_interop';
import 'dart:typed_data';

import 'package:web/web.dart' as web;

/// One file a browser's file dialog answered.
class BrowserPickedFile {
  const BrowserPickedFile({required this.name, required this.bytes});

  final String name;
  final Uint8List bytes;
}

/// Opens the page's file dialog and reads what the person chose.
///
/// A page cannot be handed a host path, so the file's bytes are what crosses to
/// the host: the dialog reads them here, and the upload route writes them beside
/// the project. The input element is created and removed per call rather than
/// kept, because a reused input would fire `change` for a re-chosen file only
/// when the browser decides it changed, which is not a rule worth depending on.
Future<List<BrowserPickedFile>> pickBrowserFiles({String? accept}) async {
  final completion = Completer<List<BrowserPickedFile>>();
  final input = web.document.createElement('input') as web.HTMLInputElement
    ..type = 'file'
    ..multiple = true;
  if (accept != null) input.accept = accept;
  input.style.display = 'none';
  web.document.body?.appendChild(input);

  late final JSFunction onFocus;
  void dispose() {
    web.window.removeEventListener('focus', onFocus);
    input.remove();
  }

  Future<void> read(web.FileList files) async {
    final picked = <BrowserPickedFile>[];
    for (var index = 0; index < files.length; index += 1) {
      final file = files.item(index);
      if (file == null) continue;
      final buffer = await file.arrayBuffer().toDart;
      picked.add(
        BrowserPickedFile(
          name: file.name,
          bytes: buffer.toDart.asUint8List(),
        ),
      );
    }
    if (!completion.isCompleted) completion.complete(picked);
  }

  // A dialog the person cancelled fires no `change`; the window regains focus
  // instead, and a short grace period tells "cancelled" from "still choosing".
  onFocus = ((web.Event _) {
    Timer(const Duration(milliseconds: 400), () {
      if (completion.isCompleted) return;
      dispose();
      completion.complete(const []);
    });
  }).toJS;

  web.window.addEventListener('focus', onFocus);
  input.onchange = ((web.Event _) {
    final files = input.files;
    if (files == null) {
      dispose();
      if (!completion.isCompleted) completion.complete(const []);
      return;
    }
    unawaited(
      read(files).whenComplete(() {
        dispose();
      }),
    );
  }).toJS;
  input.click();
  return completion.future;
}
