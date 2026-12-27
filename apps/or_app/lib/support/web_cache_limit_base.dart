import 'package:flutter/foundation.dart';

const List<int> kRemoteCacheLimitChoicesMb = [64, 128, 256];

/// The browser's shared remote cache (video + audio) capacity preference.
///
/// `null` means automatic: 128 MiB in low-data mode, 256 MiB otherwise.
abstract class WebCacheLimit extends ChangeNotifier {
  int? get explicitLimitMb;

  int get limitMb;

  Future<void> setLimitMb(int? value);
}
