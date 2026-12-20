import 'web_low_data_base.dart';
import 'web_low_data_stub.dart'
    if (dart.library.js_interop) 'web_low_data_web.dart'
    as implementation;

export 'web_low_data_base.dart';

WebLowDataMode webLowDataMode() => implementation.webLowDataMode();
