/// Makes a page follow a project the host brings back, on a host that has no page.
///
/// The shell names one function on every platform and calls it only when the
/// page is the surface reading the host (`kIsWeb`), so this arm is never reached
/// in a window; the no-op keeps the name honest rather than pretending a window
/// has a page to reload.
Future<void> reloadPageWhenSessionReady() async {}

/// Starts the page's watch for a host that went away, on a host with no page.
void startPageSessionWatch() {}
