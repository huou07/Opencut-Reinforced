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

/// One file the browser keeps on this device for a resumable upload.
class BrowserUploadFile {
  const BrowserUploadFile({
    required this.name,
    required this.size,
    required this.readRange,
  });

  final String name;
  final int size;
  final Future<Uint8List> Function(int start, int end) readRange;
}

/// Opens the page's file dialog and keeps the chosen [web.File] handles so a
/// large upload can be sliced and resumed instead of held in memory at once.
Future<List<BrowserUploadFile>> pickBrowserUploadFiles({
  String? accept,
  bool multiple = true,
}) async {
  final completion = Completer<List<BrowserUploadFile>>();
  final input = web.document.createElement('input') as web.HTMLInputElement
    ..type = 'file'
    ..multiple = multiple;
  if (accept != null) input.accept = accept;
  input.style.display = 'none';
  web.document.body?.appendChild(input);

  late final JSFunction onFocus;
  void dispose() {
    web.window.removeEventListener('focus', onFocus);
    input.remove();
  }

  void completeFiles(web.FileList files) {
    final picked = <BrowserUploadFile>[];
    for (var index = 0; index < files.length; index += 1) {
      final file = files.item(index);
      if (file == null) continue;
      picked.add(
        BrowserUploadFile(
          name: file.name,
          size: file.size,
          readRange: (start, end) async {
            final buffer = await file.slice(start, end).arrayBuffer().toDart;
            return buffer.toDart.asUint8List();
          },
        ),
      );
    }
    if (!completion.isCompleted) completion.complete(picked);
  }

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
    dispose();
    if (files == null) {
      if (!completion.isCompleted) completion.complete(const []);
      return;
    }
    completeFiles(files);
  }).toJS;
  input.click();
  return completion.future;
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
        BrowserPickedFile(name: file.name, bytes: buffer.toDart.asUint8List()),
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
