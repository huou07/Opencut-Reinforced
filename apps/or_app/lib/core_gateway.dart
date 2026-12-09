import 'project/project_gateway.dart' show AssetEntry;

import 'package:or_app_bridge/or_app_bridge.dart'
    show
        AppInfo,
        Capability,
        EncodingPlanView,
        HealthStatus,
        PerformanceReportView;

export 'package:or_app_bridge/or_app_bridge.dart'
    show
        AppInfo,
        Capability,
        EncodingPlanView,
        HealthStatus,
        PerformanceReportView;

abstract interface class CoreGateway {
  Future<AppInfo> appInfo();
  Future<HealthStatus> health();
  Future<List<Capability>> capabilities();

  /// The bundled catalogue, searched the way the library panel searches it.
  ///
  /// A fact about this BUILD rather than about a project: the same entry list has to
  /// answer a window and the page that window serves, so both read it from the host
  /// that was built with it instead of from a copy compiled into each bundle.
  ///
  /// An empty [query] matches everything and an unknown [kind] filters nothing — the
  /// same answers `search_asset_library` gives, because a stale spelling in a saved
  /// query should show the library rather than an empty one.
  Future<List<AssetEntry>> searchAssets({
    String query = '',
    String kind = '',
    bool commercialOnly = false,
  });

  /// This machine's execution-relevant facts: CPU, GPU adapter, the encoders
  /// and decoders this build actually opened, and the plan each profile implies.
  Future<PerformanceReportView> performanceReport();

  /// The plan for one profile, honouring an encoder the person chose.
  Future<EncodingPlanView> encodingPlan({
    required String profile,
    String? preferredH264Encoder,
  });

  /// Records the graphics backend for the renderer's next start.
  ///
  /// The device is opened once per process, so this is a stored preference,
  /// not a live switch; Settings says so next to the control.
  Future<void> setGraphicsPreference(String backend);
}
