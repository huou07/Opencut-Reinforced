import 'dart:convert';
import 'dart:typed_data';

import 'package:flutter/material.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:or_app/design/or_theme.dart';
import 'package:or_app/screens/three_d_model.dart';
import 'package:or_app/screens/three_d_panel.dart';
import 'package:or_app/screens/three_d_scene_service.dart';

class _FakeService implements ThreeDSceneService {
  @override
  Future<ThreeDRenderState> render({
    required String projectPath,
    required String shape,
    required int colorRgb,
    required String motion,
    String? modelPath,
    ThreeDTransform transform = ThreeDTransform.identity,
    ThreeDCamera camera = ThreeDCamera.initial,
  }) async => const ThreeDRenderState(tool: 'three');

  @override
  Future<ThreeDRenderState> status(String tool) async =>
      const ThreeDRenderState(tool: 'three');
}

void main() {
  testWidgets(
    'native 3D controls edit object, material, light and camera into the scene payload',
    (tester) async {
      String? previewJson;
      String? addedJson;
      String? updatedMediaId;
      String? updatedJson;
      final previewPng = base64Decode(
        'iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAYAAAAfFcSJAAAADUlEQVR42mNk+M/wHwAF/gL+X+0cWQAAAABJRU5ErkJggg==',
      );

      await tester.pumpWidget(
        MaterialApp(
          theme: OrTheme.dark,
          home: Scaffold(
            body: SizedBox(
              width: 480,
              height: 900,
              child: ThreeDPanel(
                service: _FakeService(),
                projectPath: '/tmp/scene.orproj',
                onImportOutput: (_) async {},
                onPreviewScene: (json, timeMs, width, height) async {
                  previewJson = json;
                  return Uint8List.fromList(previewPng);
                },
                onAddScene: (json) async {
                  addedJson = json;
                  return '00000000-0000-4000-8000-000000000001';
                },
                onUpdateScene: (mediaId, json) async {
                  updatedMediaId = mediaId;
                  updatedJson = json;
                },
              ),
            ),
          ),
        ),
      );
      await tester.pump();

      await tester.enterText(
        find.byKey(const ValueKey('three-d-native-model')),
        'sports-car-cc0.glb',
      );
      final coralChip = tester.widget<ChoiceChip>(
        find.byKey(const ValueKey('three-d-native-color-coral')),
      );
      coralChip.onSelected!(true);
      await tester.pump();

      Future<void> setSlider(String key, double value) async {
        final slider = tester.widget<Slider>(find.byKey(ValueKey(key)));
        slider.onChanged!(value);
        await tester.pump();
      }

      await setSlider('three-d-native-pos-x', 2.5);
      await setSlider('three-d-native-metallic', 0.9);
      await setSlider('three-d-native-roughness', 0.15);
      await setSlider('three-d-native-sun-intensity', 7.0);
      await setSlider('three-d-native-speed', 12.0);
      await setSlider('three-d-native-cam-start-x', -6.5);
      await setSlider('three-d-native-cam-end-x', 3.5);
      await setSlider('three-d-native-fov-end', 50);
      await tester.pump();

      await tester.ensureVisible(
        find.byKey(const ValueKey('three-d-native-preview-button')),
      );
      await tester.tap(
        find.byKey(const ValueKey('three-d-native-preview-button')),
      );
      await tester.pump();
      await tester.pump();

      final preview = jsonDecode(previewJson!) as Map<String, Object?>;
      expect(preview['format'], 'or.scene3d/1');
      final objects = preview['objects']! as List<Object?>;
      final car = objects[1]! as Map<String, Object?>; // road, car, scenery
      expect(car['kind'], 'model');
      expect(car['model'], 'sports-car-cc0.glb');
      final transform = car['transform']! as Map<String, Object?>;
      expect((transform['position']! as List<Object?>).first, 2.5);
      expect(car['metallic'], 0.9);
      expect(car['roughness'], 0.15);
      expect(
        (car['color']! as List<Object?>).first,
        closeTo(0xFB / 255.0, 1e-6),
      );
      expect((car['motion']! as Map<String, Object?>)['speed'], 12.0);
      final environment = preview['environment']! as Map<String, Object?>;
      expect(environment['sun_intensity'], 7.0);
      final camera = preview['camera']! as Map<String, Object?>;
      final keyframes = camera['keyframes']! as List<Object?>;
      expect(keyframes.length, 3);
      final start = keyframes.first! as Map<String, Object?>;
      final end = keyframes.last! as Map<String, Object?>;
      expect((start['position']! as List<Object?>).first, -6.5);
      expect((end['position']! as List<Object?>).first, 3.5);
      expect(end['fov_degrees'], 50.0);
      expect(end['at_ms'], 8000);
      expect(
        find.byKey(const ValueKey('three-d-native-preview')),
        findsOneWidget,
      );

      await tester.ensureVisible(
        find.byKey(const ValueKey('three-d-native-add')),
      );
      await tester.tap(find.byKey(const ValueKey('three-d-native-add')));
      await tester.pump();
      await tester.pump();
      expect(addedJson, isNotNull);
      expect(
        find.byKey(const ValueKey('three-d-native-update')),
        findsOneWidget,
      );

      await setSlider('three-d-native-ambient', 1.25);
      await tester.pump();
      await tester.ensureVisible(
        find.byKey(const ValueKey('three-d-native-update')),
      );
      await tester.tap(find.byKey(const ValueKey('three-d-native-update')));
      await tester.pump();
      await tester.pump();
      expect(updatedMediaId, '00000000-0000-4000-8000-000000000001');
      final updated = jsonDecode(updatedJson!) as Map<String, Object?>;
      expect(
        (updated['environment']! as Map<String, Object?>)['ambient_intensity'],
        1.25,
      );

      await tester.ensureVisible(
        find.byKey(const ValueKey('three-d-native-reset')),
      );
      await tester.tap(find.byKey(const ValueKey('three-d-native-reset')));
      await tester.pump();
      await tester.ensureVisible(
        find.byKey(const ValueKey('three-d-native-preview-button')),
      );
      await tester.tap(
        find.byKey(const ValueKey('three-d-native-preview-button')),
      );
      await tester.pump();
      await tester.pump();
      final reset = jsonDecode(previewJson!) as Map<String, Object?>;
      final resetCar =
          (reset['objects']! as List<Object?>)[1]! as Map<String, Object?>;
      expect(
        ((resetCar['transform']! as Map<String, Object?>)['position']!
                as List<Object?>)
            .first,
        1.6,
      );
      expect(resetCar['kind'], 'car');
    },
  );


  testWidgets(
    'scene document panel edits hierarchy, transform, material and previews',
    (tester) async {
      String? previewJson;
      final previewPng = base64Decode(
        'iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAYAAAAfFcSJAAAADUlEQVR42mNk+M/wHwAF/gL+X+0cWQAAAABJRU5ErkJggg==',
      );
      await tester.pumpWidget(
        MaterialApp(
          theme: OrTheme.dark,
          home: Scaffold(
            body: SizedBox(
              width: 480,
              height: 900,
              child: ThreeDPanel(
                service: _FakeService(),
                projectPath: '/tmp/scene.orproj',
                onImportOutput: (_) async {},
                onPreviewScene: (json, timeMs, width, height) async {
                  previewJson = json;
                  return Uint8List.fromList(previewPng);
                },
                onAddScene: (json) async => '00000000-0000-4000-8000-000000000002',
                onUpdateScene: (mediaId, json) async {},
              ),
            ),
          ),
        ),
      );
      await tester.pump();
      await tester.tap(find.text('Scene'));
      await tester.pump();
      expect(
        find.byKey(const ValueKey('three-d-doc-placeholder')),
        findsOneWidget,
      );

      final carNode = find.byKey(const ValueKey('three-d-doc-object-car'));
      await tester.ensureVisible(carNode);
      await tester.tap(carNode);
      await tester.pump();

      final posSlider = tester.widget<Slider>(
        find.byKey(const ValueKey('three-d-doc-pos-x')),
      );
      posSlider.onChanged!(3.5);
      await tester.pump();
      final metallic = tester.widget<Slider>(
        find.byKey(const ValueKey('three-d-doc-metallic')),
      );
      metallic.onChanged!(0.75);
      await tester.pump();

      await tester.ensureVisible(
        find.byKey(const ValueKey('three-d-doc-preview-button')),
      );
      await tester.tap(
        find.byKey(const ValueKey('three-d-doc-preview-button')),
      );
      await tester.pump();
      await tester.pump();
      final preview = jsonDecode(previewJson!) as Map<String, Object?>;
      final car =
          (preview['objects']! as List<Object?>)[1]! as Map<String, Object?>;
      final transform = car['transform']! as Map<String, Object?>;
      expect((transform['position']! as List<Object?>).first, 3.5);
      final material = car['material']! as Map<String, Object?>;
      expect(material['metallic'], 0.75);
      expect(
        find.byKey(const ValueKey('three-d-doc-preview')),
        findsOneWidget,
      );

      final addButton = find.byKey(const ValueKey('three-d-doc-add-object'));
      await tester.ensureVisible(addButton);
      await tester.tap(addButton);
      await tester.pump();
      expect(
        find.byKey(const ValueKey('three-d-doc-object-box')),
        findsOneWidget,
      );
      final duplicate = find.byKey(const ValueKey('three-d-doc-duplicate'));
      await tester.ensureVisible(duplicate);
      await tester.tap(duplicate);
      await tester.pump();
      final copy = find.byKey(const ValueKey('three-d-doc-object-box-copy'));
      expect(copy, findsOneWidget);
      final delete = find.byKey(const ValueKey('three-d-doc-delete'));
      await tester.ensureVisible(delete);
      await tester.tap(delete);
      await tester.pump();
      expect(copy, findsNothing);
    },
  );
}
