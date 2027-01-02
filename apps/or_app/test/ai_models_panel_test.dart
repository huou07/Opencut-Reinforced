import 'package:flutter/material.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:or_app/project/ai_models.dart';
import 'package:or_app/updates/ai_models_panel.dart';

class _FakeModels
    implements ProjectAiModelGateway, ProjectAiModelDownloadGateway {
  bool installed = false;
  final installs = <(String, String)>[];
  final removals = <String>[];
  final downloads = <String>[];

  @override
  Future<ProjectAiModelActionResult> downloadAiModel(String modelId) async {
    downloads.add(modelId);
    if (modelId == 'u2netp') installed = true;
    return ProjectAiModelActionResult(
      ok: modelId == 'u2netp',
      modelId: modelId,
      installed: modelId == 'u2netp',
      code: modelId == 'u2netp' ? '' : 'MODEL_NOT_DOWNLOADABLE',
      message: modelId == 'u2netp'
          ? 'Installed u2netp.'
          : 'No direct download link; use Install from file…',
    );
  }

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
      const ProjectAiModel(
        modelId: 'beat-this-page',
        label: 'Beat This! page-only',
        task: 'beats',
        taskLabel: 'Beat detection',
        summary: 'Source is a project page, not a file.',
        license: 'MIT',
        provenance: 'beat_this',
        source: 'https://github.com/CPJKU/beat_this',
        sizeBytes: 10318025,
        sha256: 'ghi',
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
    expect(find.text('Not installed'), findsNWidgets(3));

    // A file URL is downloadable in one click; the project-page source is not.
    expect(
      find.byKey(const ValueKey('ai-model-download-u2netp')),
      findsOneWidget,
    );
    expect(
      find.byKey(const ValueKey('ai-model-download-beat-this-page')),
      findsNothing,
    );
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

  testWidgets('a downloadable model installs in one click from the catalog', (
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
    await tester.tap(find.byKey(const ValueKey('ai-model-download-u2netp')));
    await tester.pumpAndSettle();
    expect(gateway.downloads, ['u2netp']);
    expect(find.text('Installed'), findsOneWidget);
    expect(find.text('Installed u2netp.'), findsOneWidget);
    expect(
      find.byKey(const ValueKey('ai-model-download-u2netp')),
      findsNothing,
    );
    expect(tester.takeException(), isNull);
  });

  testWidgets(
    'a model with no direct link says why and offers its source page',
    (tester) async {
      final gateway = _FakeModels();
      final opened = <String>[];
      await tester.pumpWidget(
        MaterialApp(
          home: Scaffold(
            body: SingleChildScrollView(
              child: AiModelsPanel(
                gateway: gateway,
                openPage: (url) async => opened.add(url),
              ),
            ),
          ),
        ),
      );
      await tester.pumpAndSettle();
      // The page-source model shows the honest note and the source button, no
      // Download button.
      expect(
        find.byKey(const ValueKey('ai-model-no-direct-link-beat-this-page')),
        findsOneWidget,
      );
      expect(
        find.byKey(const ValueKey('ai-model-source-beat-this-page')),
        findsOneWidget,
      );
      expect(
        find.byKey(const ValueKey('ai-model-download-beat-this-page')),
        findsNothing,
      );
      final sourceButton = find.byKey(
        const ValueKey('ai-model-source-beat-this-page'),
      );
      await tester.ensureVisible(sourceButton);
      await tester.pumpAndSettle();
      await tester.tap(sourceButton);
      await tester.pumpAndSettle();
      expect(opened, ['https://github.com/CPJKU/beat_this']);

      // The install dialog names the source URL for a non-downloadable model.
      final installButton = find.byKey(
        const ValueKey('ai-model-install-beat-this-page'),
      );
      await tester.ensureVisible(installButton);
      await tester.pumpAndSettle();
      await tester.tap(installButton);
      await tester.pumpAndSettle();
      expect(
        find.byKey(const ValueKey('ai-model-install-source')),
        findsOneWidget,
      );
      expect(tester.takeException(), isNull);
    },
  );

  test('only direct file URLs are treated as downloadable', () {
    expect(
      aiModelSourceIsDownloadable(
        'https://github.com/danielgatis/rembg/releases/download/v0.0.0/u2netp.onnx',
      ),
      isTrue,
    );
    expect(
      aiModelSourceIsDownloadable('https://example.invalid/model.bin?raw=1'),
      isTrue,
    );
    expect(
      aiModelSourceIsDownloadable('https://github.com/CPJKU/beat_this'),
      isFalse,
    );
    expect(
      aiModelSourceIsDownloadable('http://example.invalid/m.onnx'),
      isFalse,
    );
    expect(aiModelSourceIsDownloadable(''), isFalse);
  });
}
