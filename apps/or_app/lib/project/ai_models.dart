/// One optional local AI model (background removal or beat detection).
class ProjectAiModel {
  const ProjectAiModel({
    required this.modelId,
    required this.label,
    required this.task,
    required this.taskLabel,
    required this.summary,
    required this.license,
    required this.provenance,
    required this.source,
    required this.sizeBytes,
    required this.sha256,
    required this.installed,
  });

  final String modelId;
  final String label;
  final String task;
  final String taskLabel;
  final String summary;
  final String license;
  final String provenance;
  final String source;
  final int sizeBytes;
  final String sha256;
  final bool installed;

  factory ProjectAiModel.fromMap(Map<String, Object?> raw) => ProjectAiModel(
    modelId: raw['model_id']?.toString() ?? '',
    label: raw['label']?.toString() ?? '',
    task: raw['task']?.toString() ?? '',
    taskLabel: raw['task_label']?.toString() ?? '',
    summary: raw['summary']?.toString() ?? '',
    license: raw['license']?.toString() ?? '',
    provenance: raw['provenance']?.toString() ?? '',
    source: raw['source']?.toString() ?? '',
    sizeBytes: raw['size_bytes'] is int ? raw['size_bytes']! as int : 0,
    sha256: raw['sha256']?.toString() ?? '',
    installed: raw['installed'] == true,
  );
}

class ProjectAiModelCatalog {
  const ProjectAiModelCatalog({required this.storeRoot, required this.models});

  final String storeRoot;
  final List<ProjectAiModel> models;

  factory ProjectAiModelCatalog.fromMap(Map<String, Object?> raw) {
    final models = raw['models'];
    return ProjectAiModelCatalog(
      storeRoot: raw['store_root']?.toString() ?? '',
      models: models is List
          ? [
              for (final entry in models)
                if (entry is Map<String, Object?>)
                  ProjectAiModel.fromMap(entry),
            ]
          : const [],
    );
  }
}

class ProjectAiModelActionResult {
  const ProjectAiModelActionResult({
    required this.ok,
    required this.modelId,
    required this.installed,
    required this.code,
    required this.message,
  });

  final bool ok;
  final String modelId;
  final bool installed;
  final String code;
  final String message;
}

/// Host-global optional AI model management.
abstract interface class ProjectAiModelGateway {
  Future<ProjectAiModelCatalog> aiModels();
  Future<ProjectAiModelActionResult> installAiModel({
    required String modelId,
    required String sourcePath,
  });
  Future<ProjectAiModelActionResult> removeAiModel(String modelId);
}

ProjectAiModelActionResult parseAiModelActionResult(Map<String, Object?> raw) =>
    ProjectAiModelActionResult(
      ok: raw['ok'] == true,
      modelId: raw['model_id']?.toString() ?? '',
      installed: raw['installed'] == true,
      code: raw['code']?.toString() ?? '',
      message:
          raw['message']?.toString() ??
          'The model action did not report a message.',
    );
