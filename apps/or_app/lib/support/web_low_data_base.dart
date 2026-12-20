import 'package:flutter/foundation.dart';

/// The browser's low-data preference: smaller preview frames, lighter
/// thumbnails and no eager audio fetches on a phone over VPN.
abstract class WebLowDataMode extends ChangeNotifier {
  bool get enabled;

  Future<void> setEnabled(bool value);
}
