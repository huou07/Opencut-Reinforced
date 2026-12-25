import 'three_d_scene_service_base.dart';
import 'three_d_scene_service_native.dart'
    if (dart.library.js_interop) 'three_d_scene_service_web.dart'
    as implementation;

export 'three_d_scene_service_base.dart';

ThreeDSceneService createThreeDSceneService() =>
    implementation.createThreeDSceneService();
