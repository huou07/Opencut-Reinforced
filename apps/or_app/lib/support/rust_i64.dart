// A Rust `i64`/`u64` argument means different Dart types on the two sides of the
// same source: `int` on the native targets, `BigInt` on the web, because a
// JavaScript number cannot hold 64 bits. The generated bindings follow the
// target, so a call site that hard-codes `int` compiles on macOS, Linux and
// Windows and fails only for the browser — which is exactly the build nobody
// runs while editing.
//
// `rustI64` is the one place that names the difference. Call sites stay
// type-correct on every target without a `dynamic` cast.
export 'rust_i64_native.dart' if (dart.library.js_interop) 'rust_i64_web.dart';
