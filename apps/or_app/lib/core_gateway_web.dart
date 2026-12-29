import 'package:or_app_bridge/or_app_bridge.dart' as rust;

import 'core_gateway.dart';
import 'project/project_gateway.dart' show AssetEntry, ProjectGatewayException;
import 'project/remote_project_gateway.dart' show RemoteProjectTransport;

/// The host's own facts, read over the surface that serves this page.
///
/// The page is served *by* the desktop window, so the version, name, licence and
/// capability list it shows are the window's — not a copy compiled into the bundle
/// that could disagree with the process it is talking to.
///
/// The three machine-level members still throw: they describe this host's CPU, GPU
/// and encoders, and the surface does not publish them yet. A browser that guessed
/// would be showing numbers about a machine it is not running on.
class WebCoreGateway implements CoreGateway {
  WebCoreGateway(this.transport);

  final RemoteProjectTransport transport;

  @override
  Future<AppInfo> appInfo() async {
    final answer = await transport.get('/api/app-info');
    return AppInfo(
      name: _string(answer, 'name'),
      version: _string(answer, 'version'),
      coreApiVersion: _int(answer, 'core_api_version'),
      license: _string(answer, 'license'),
    );
  }

  @override
  Future<HealthStatus> health() async {
    final answer = await transport.get('/api/health');
    return HealthStatus(status: _string(answer, 'status'));
  }

  @override
  Future<List<Capability>> capabilities() async {
    final answer = await transport.get('/api/capabilities');
    final list = answer['capabilities'];
    if (list is! List<Object?>) {
      throw const ProjectGatewayException(
        'WEB_CAPABILITIES_UNREADABLE',
        'the host did not list its capabilities',
      );
    }
    return [
      for (final value in list)
        if (value is Map<String, Object?>)
          Capability(id: _string(value, 'id'), version: _int(value, 'version')),
    ];
  }

  @override
  Future<List<AssetEntry>> searchAssets({
    String query = '',
    String kind = '',
    bool commercialOnly = false,
  }) async {
    final parameters = <String>[
      if (query.trim().isNotEmpty) 'query=${Uri.encodeQueryComponent(query)}',
      if (kind.trim().isNotEmpty) 'kind=${Uri.encodeQueryComponent(kind)}',
      if (commercialOnly) 'commercial_only=1',
    ];
    final path = parameters.isEmpty
        ? '/api/assets'
        : '/api/assets?${parameters.join('&')}';
    final answer = await transport.get(path);
    final list = answer['assets'];
    if (list is! List<Object?>) {
      throw const ProjectGatewayException(
        'WEB_ASSETS_UNREADABLE',
        'the host did not list its catalogue',
      );
    }
    return [
      for (final value in list)
        if (value is Map<String, Object?>)
          AssetEntry(
            id: _string(value, 'id'),
            label: _string(value, 'label'),
            kind: _string(value, 'kind'),
            summary: _string(value, 'summary'),
            tags: [
              if (value['tags'] is List<Object?>)
                for (final tag in value['tags']! as List<Object?>)
                  if (tag is String) tag,
            ],
            licence: _string(value, 'licence'),
            commercialUse: value['commercial_use'] == true,
            needsCredit: value['needs_credit'] == true,
            attribution: _string(value, 'attribution'),
            generated: value['generated'] == true,
            sha256: _string(value, 'sha256'),
            bytes: _int(value, 'bytes'),
          ),
    ];
  }

  @override
  Future<rust.PerformanceReportView> performanceReport() async {
    final answer = await transport.get('/api/performance/report');
    return _performanceReport(answer);
  }

  @override
  Future<rust.EncodingPlanView> encodingPlan({
    required String profile,
    String? preferredH264Encoder,
  }) async {
    final answer = await transport.post('/api/performance/plan', {
      'profile': profile,
      'preferred_h264_encoder': ?preferredH264Encoder,
    });
    return _encodingPlan(answer);
  }

  @override
  Future<void> setGraphicsPreference(String backend) async {
    await transport.post('/api/performance/graphics', {'backend': backend});
  }

  rust.EncodingPlanView _encodingPlan(Map<String, Object?> value) =>
      rust.EncodingPlanView(
        profile: _string(value, 'profile'),
        quality: _string(value, 'quality'),
        h264Encoder: _nullableString(value, 'h264_encoder'),
        hardware: value['hardware'] == true,
        software: value['software'] == true,
        fallback: _nullableString(value, 'fallback'),
        notes: _stringList(value, 'notes'),
        summary: _string(value, 'summary'),
      );

  rust.PerformanceReportView _performanceReport(Map<String, Object?> value) {
    final rawEncoders = value['h264_encoders'];
    final rawDecoders = value['decoders'];
    final rawPlans = value['plans'];
    return rust.PerformanceReportView(
      cpuArch: _string(value, 'cpu_arch'),
      logicalCores: _int(value, 'logical_cores'),
      gpuName: _string(value, 'gpu_name'),
      gpuBackend: _string(value, 'gpu_backend'),
      gpuDeviceType: _string(value, 'gpu_device_type'),
      gpuDriver: _string(value, 'gpu_driver'),
      gpuDriverInfo: _string(value, 'gpu_driver_info'),
      gpuCompiledBackends: _stringList(value, 'gpu_compiled_backends'),
      preferredBackend: _string(value, 'preferred_backend'),
      gpuError: _nullableString(value, 'gpu_error'),
      h264Encoders: [
        if (rawEncoders is List)
          for (final raw in rawEncoders)
            if (raw is Map<String, Object?>)
              rust.EncoderProbeView(
                name: _string(raw, 'name'),
                present: raw['present'] == true,
                opens: raw['opens'] == true,
                hardware: raw['hardware'] == true,
                note: _nullableString(raw, 'note'),
              ),
      ],
      decoders: [
        if (rawDecoders is List)
          for (final raw in rawDecoders)
            if (raw is Map<String, Object?>)
              rust.DecoderProbeView(
                name: _string(raw, 'name'),
                present: raw['present'] == true,
              ),
      ],
      plans: [
        if (rawPlans is List)
          for (final raw in rawPlans)
            if (raw is Map<String, Object?>) _encodingPlan(raw),
      ],
    );
  }

  String? _nullableString(Map<String, Object?> value, String key) {
    final raw = value[key];
    return raw is String && raw.isNotEmpty ? raw : null;
  }

  List<String> _stringList(Map<String, Object?> value, String key) {
    final raw = value[key];
    if (raw is! List) return const [];
    return [
      for (final item in raw)
        if (item is String) item,
    ];
  }

  String _string(Map<String, Object?> answer, String key) {
    final value = answer[key];
    if (value is String) return value;
    throw ProjectGatewayException(
      'WEB_FIELD_MISSING',
      'the host did not report $key',
    );
  }

  int _int(Map<String, Object?> answer, String key) {
    final value = answer[key];
    if (value is int) return value;
    throw ProjectGatewayException(
      'WEB_FIELD_MISSING',
      'the host did not report $key',
    );
  }
}
