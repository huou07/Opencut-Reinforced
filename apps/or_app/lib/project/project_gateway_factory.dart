// The gateway the running platform should use.
//
// A native target runs the core in its own process, so `RustProjectGateway` is
// the implementation. A browser has no core of its own — the whole point of the
// browser surface is that it drives the host's core instead of a second copy —
// so it gets `RemoteProjectGateway`. The choice is made by the compiler, which is
// why the native file is not even compiled into the web build: its `int` arguments
// where the web binding wants `BigInt` cannot compile there, and that failure is
// the type system agreeing with the design.
export 'project_gateway_factory_native.dart'
    if (dart.library.js_interop) 'project_gateway_factory_web.dart';
