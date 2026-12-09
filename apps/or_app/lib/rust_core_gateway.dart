import 'core_gateway.dart';
import 'project/project_gateway.dart' show AssetEntry;

import 'package:or_app_bridge/or_app_bridge.dart' as rust;

class RustCoreGateway implements CoreGateway {
  const RustCoreGateway();

  @override
  Future<rust.AppInfo> appInfo() => rust.appInfo();

  @override
  Future<rust.HealthStatus> health() => rust.health();

  @override
  Future<List<rust.Capability>> capabilities() => rust.capabilities();

  @override
  Future<List<AssetEntry>> searchAssets({
    String query = '',
    String kind = '',
    bool commercialOnly = false,
  }) async {
    final entries = await rust.searchAssetLibrary(
      query: rust.AssetQuery(
        text: query,
        kind: kind,
        commercialOnly: commercialOnly,
      ),
    );
    return [
      for (final entry in entries)
        AssetEntry(
          id: entry.id,
          label: entry.label,
          kind: entry.kind,
          summary: entry.summary,
          tags: entry.tags,
          licence: entry.licence,
          commercialUse: entry.commercialUse,
          needsCredit: entry.needsCredit,
          attribution: entry.attribution,
          generated: entry.generated,
          sha256: entry.sha256,
          bytes: entry.bytes.toInt(),
        ),
    ];
  }

  @override
  Future<rust.PerformanceReportView> performanceReport() =>
      rust.performanceReport();

  @override
  Future<rust.EncodingPlanView> encodingPlan({
    required String profile,
    String? preferredH264Encoder,
  }) => rust.encodingPlan(
    profile: profile,
    preferredH264Encoder: preferredH264Encoder,
  );

  @override
  Future<void> setGraphicsPreference(String backend) =>
      rust.setGraphicsPreference(backend: backend);
}
