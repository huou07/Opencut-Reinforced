/// Saves a host file through the page, on a host that has no page.
///
/// This arm exists so the shell can name one function on every platform; the
/// only caller decides on `kIsWeb`, and reaching this one is a programming error
/// rather than a user-facing failure.
void downloadFromBrowser(String url) =>
    throw UnsupportedError('a browser download on a native host');
