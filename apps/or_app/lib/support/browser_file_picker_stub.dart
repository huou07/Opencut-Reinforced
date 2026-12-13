import 'dart:typed_data';

/// One file a browser's file dialog answered.
class BrowserPickedFile {
  const BrowserPickedFile({required this.name, required this.bytes});

  final String name;
  final Uint8List bytes;
}

/// Opens the page's file dialog, on a host that has no page.
///
/// This arm exists so the shell can name one function on every platform; the only
/// caller decides on `kIsWeb`, and reaching this one is a programming error rather
/// than a user-facing failure.
Future<List<BrowserPickedFile>> pickBrowserFiles({String? accept}) =>
    throw UnsupportedError('a browser file dialog on a native host');
