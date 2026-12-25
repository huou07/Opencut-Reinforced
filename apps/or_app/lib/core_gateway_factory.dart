// Which core gateway the running platform uses.
//
// Native: the bridge, in this process. Browser: the host's own answers over the
// surface that served the page, because a browser has no machine of its own to
// describe and must not pretend otherwise.
export 'core_gateway_factory_native.dart'
    if (dart.library.js_interop) 'core_gateway_factory_web.dart';
