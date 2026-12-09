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
  Future<dynamic> noSuchMethod(Invocation invocation) => throw UnsupportedError(
    '${invocation.memberName} reads this machine, and the surface does not '
    'publish it yet: docs/architecture/remote-web-shares-the-window.md',
  );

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
