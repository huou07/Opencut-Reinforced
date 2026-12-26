/// Native builds ask the linked Rust bridge directly; this stub is never called
/// on a non-web target and exists so the conditional import compiles.
Future<Map<String, Object?>> fetchExportCapabilityJson() => Future.error(
  UnsupportedError(
    'export capability is read through the Rust bridge natively',
  ),
);
