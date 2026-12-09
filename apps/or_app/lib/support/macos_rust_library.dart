// Whether the running macOS bundle carries the bridge as a dynamic library.
//
// The answer on a browser is always "no", and the browser cannot even name
// `ExternalLibrary.open`: the web build of the FFI package has the type but not
// that member, so a `kIsWeb` test in the same function body is not enough — the
// compiler type-checks the body it never runs. The platform picks the file instead.
export 'macos_rust_library_native.dart'
    if (dart.library.js_interop) 'macos_rust_library_web.dart';
