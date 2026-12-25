import 'dart:io';

import 'package:or_app_bridge/or_app_bridge.dart' show ExternalLibrary;

/// The bridge framework that ships inside a macOS `.app`, or `null` when the
/// library is linked into the executable instead (Linux, Windows) or absent.
ExternalLibrary? bundledMacosRustLibrary() {
  if (!Platform.isMacOS) return null;
  final contents = Directory(Platform.resolvedExecutable).parent.parent;
  final path =
      '${contents.path}${Platform.pathSeparator}'
      'Frameworks${Platform.pathSeparator}'
      'or_app_bridge.framework${Platform.pathSeparator}'
      'Versions${Platform.pathSeparator}A${Platform.pathSeparator}'
      'or_app_bridge';
  return File(path).existsSync() ? ExternalLibrary.open(path) : null;
}
