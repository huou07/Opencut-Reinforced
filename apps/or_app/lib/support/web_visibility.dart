import 'web_visibility_stub.dart'
    if (dart.library.js_interop) 'web_visibility_web.dart'
    as implementation;

/// Registers a callback for browser tab visibility changes and returns a
/// disposer. Native platforms have no tab visibility and return a no-op.
void Function() addWebVisibilityListener(
  void Function(bool visible) listener,
) => implementation.addWebVisibilityListener(listener);
