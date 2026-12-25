import 'package:flutter/material.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:or_app/project/ai_models.dart';
import 'package:or_app/updates/ai_models_panel.dart';

class _FakeModels implements ProjectAiModelGateway {
  bool installed = false;
  final installs = <(String, String)>[];
  final removals = <String>[];

  @override
  Future<ProjectAiModelCatalog> aiModels() async => ProjectAiModelCatalog(
    storeRoot: '/tmp/or-models',
    models: [
      ProjectAiModel(
        modelId: 'u2netp',
        label: 'U2-Netp background removal',
        task: 'matte',
        taskLabel: 'Background removal',
        summary: 'Compact matting model.',
        license: 'Apache-2.0',
        provenance: 'u2netp',
        source: 'https://example.invalid/u2netp.onnx',
        sizeBytes: 4574861,
        sha256: 'abc',
        installed: installed,
      ),
      const ProjectAiModel(
        modelId: 'beat-this-small0',
        label: 'Beat This! small0',
        task: 'beats',
        taskLabel: 'Beat detection',
        summary: 'Finds beats.',
        license: 'MIT',
        provenance: 'beat_this',
        source: 'https://example.invalid/beat.onnx',
        sizeBytes: 10318025,
        sha256: 'def',
        installed: false,
      ),
    ],
  );

  @override
  Future<ProjectAiModelActionResult> installAiModel({
    required String modelId,
    required String sourcePath,
  }) async {
    installs.add((modelId, sourcePath));
    installed = true;
    return const ProjectAiModelActionResult(
      ok: true,
      modelId: 'u2netp',
      installed: true,
      code: '',
      message: 'Installed.',
    );
  }

  @override
  Future<ProjectAiModelActionResult> removeAiModel(String modelId) async {
    removals.add(modelId);
    installed = false;
    return const ProjectAiModelActionResult(
      ok: true,
      modelId: 'u2netp',
      installed: false,
      code: '',
      message: 'Removed.',
    );
  }
}

void main() {
  testWidgets('optional AI models show status and install from a chosen file', (
    tester,
  ) async {
    final gateway = _FakeModels();
    await tester.pumpWidget(
      MaterialApp(
        home: Scaffold(
          body: SingleChildScrollView(child: AiModelsPanel(gateway: gateway)),
        ),
      ),
    );
    await tester.pumpAndSettle();
    expect(find.text('U2-Netp background removal'), findsOneWidget);
    expect(find.text('Beat This! small0'), findsOneWidget);
    expect(find.text('Not installed'), findsNWidgets(2));

    await tester.tap(find.byKey(const ValueKey('ai-model-install-u2netp')));
    await tester.pumpAndSettle();
    expect(
      find.byKey(const ValueKey('ai-model-install-dialog')),
      findsOneWidget,
    );
    await tester.enterText(
      find.byKey(const ValueKey('ai-model-path')),
      '/tmp/u2netp.onnx',
    );
    await tester.tap(find.byKey(const ValueKey('ai-model-install-confirm')));
    await tester.pumpAndSettle();
    expect(gateway.installs, [('u2netp', '/tmp/u2netp.onnx')]);
    expect(find.text('Installed'), findsOneWidget);
    expect(find.text('Installed.'), findsOneWidget);

    await tester.tap(find.byKey(const ValueKey('ai-model-remove-u2netp')));
    await tester.pumpAndSettle();
    await tester.tap(find.byKey(const ValueKey('ai-model-remove-confirm')));
    await tester.pumpAndSettle();
    expect(gateway.removals, ['u2netp']);
    expect(tester.takeException(), isNull);
  });
}
