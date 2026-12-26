import 'package:flutter/foundation.dart' show kIsWeb;
import 'package:or_app_bridge/or_app_bridge.dart' as rust;

import 'machine_profile_remote_stub.dart'
    if (dart.library.js_interop) 'machine_profile_remote_web.dart'
    as remote;

/// One GPU node discovered on the host.
class MachineGpu {
  const MachineGpu({
    required this.node,
    required this.vendor,
    required this.vendorId,
    required this.deviceId,
    required this.name,
    required this.driver,
    required this.pciBdf,
    required this.accessibleRw,
    required this.discrete,
  });

  final String node;
  final String vendor;
  final String vendorId;
  final String deviceId;
  final String name;
  final String driver;
  final String? pciBdf;
  final bool accessibleRw;
  final bool discrete;

  factory MachineGpu.fromJson(Map<String, Object?> json) => MachineGpu(
    node: _string(json, 'node'),
    vendor: _string(json, 'vendor'),
    vendorId: _string(json, 'vendor_id'),
    deviceId: _string(json, 'device_id'),
    name: _string(json, 'name'),
    driver: _string(json, 'driver'),
    pciBdf: _nullableString(json, 'pci_bdf'),
    accessibleRw: _bool(json, 'accessible_rw'),
    discrete: _bool(json, 'discrete'),
  );
}

/// The frozen encoder lane chosen for one codec and bit depth.
class MachineEncoderLane {
  const MachineEncoderLane({
    required this.codec,
    required this.bitDepth,
    required this.encoder,
    required this.hardware,
    required this.software,
    required this.device,
    required this.softwareFallback,
    required this.note,
  });

  final String codec;
  final int bitDepth;
  final String? encoder;
  final bool hardware;
  final bool software;
  final String? device;
  final String softwareFallback;
  final String? note;

  factory MachineEncoderLane.fromJson(Map<String, Object?> json) =>
      MachineEncoderLane(
        codec: _string(json, 'codec'),
        bitDepth: _int(json, 'bit_depth'),
        encoder: _nullableString(json, 'encoder'),
        hardware: _bool(json, 'hardware'),
        software: _bool(json, 'software'),
        device: _nullableString(json, 'device'),
        softwareFallback: _string(json, 'software_fallback'),
        note: _nullableString(json, 'note'),
      );
}

/// This machine's frozen `MachineProfile` from the Rust backend.
///
/// Desktop reads it over FFI and Web over `GET /api/machine/profile`; both
/// carry the same fields. Parsing is strict so a malformed payload is refused
/// rather than rendered as a half-guessed machine.
class MachineProfileData {
  const MachineProfileData({
    required this.adapterId,
    required this.cpuVendor,
    required this.cpuModel,
    required this.physicalCores,
    required this.logicalCores,
    required this.performanceCores,
    required this.efficiencyCores,
    required this.simd,
    required this.memoryBytes,
    required this.gpus,
    required this.renderAdapter,
    required this.renderBackend,
    required this.renderDeviceType,
    required this.renderDriver,
    required this.renderPciBdf,
    required this.renderSoftware,
    required this.renderReason,
    required this.encoders,
    required this.decodeThreads,
    required this.previewDecodeThreads,
    required this.swscaleThreads,
    required this.pngWorkers,
    required this.audioPredecodeThreads,
    required this.libx264Threads,
    required this.libvpxThreads,
    required this.osId,
    required this.osPrettyName,
    required this.osVersionId,
    required this.kernel,
    required this.sessionType,
    required this.displayServer,
    required this.desktopEnv,
    required this.toolkitHint,
    required this.portalAvailable,
    required this.xdgOpenPresent,
    required this.flatpak,
    required this.sandbox,
    required this.flatpakId,
    required this.driAccessible,
    required this.dataHomeWritable,
    required this.cacheHomeWritable,
    required this.appTreeReadOnly,
    required this.overrides,
    required this.disableHwEncode,
    required this.profileDebug,
    required this.warnings,
    required this.fingerprint,
  });

  final String adapterId;
  final String cpuVendor;
  final String cpuModel;
  final int physicalCores;
  final int logicalCores;
  final int? performanceCores;
  final int? efficiencyCores;
  final List<String> simd;
  final int memoryBytes;
  final List<MachineGpu> gpus;
  final String renderAdapter;
  final String renderBackend;
  final String renderDeviceType;
  final String renderDriver;
  final String? renderPciBdf;
  final bool renderSoftware;
  final String renderReason;
  final List<MachineEncoderLane> encoders;
  final int decodeThreads;
  final int previewDecodeThreads;
  final int swscaleThreads;
  final int pngWorkers;
  final int audioPredecodeThreads;
  final int libx264Threads;
  final int libvpxThreads;
  final String osId;
  final String osPrettyName;
  final String osVersionId;
  final String kernel;
  final String sessionType;
  final String displayServer;
  final String desktopEnv;
  final String toolkitHint;
  final bool portalAvailable;
  final bool xdgOpenPresent;
  final bool flatpak;
  final bool sandbox;
  final String? flatpakId;
  final bool driAccessible;
  final bool dataHomeWritable;
  final bool cacheHomeWritable;
  final bool appTreeReadOnly;
  final List<String> overrides;
  final bool disableHwEncode;
  final bool profileDebug;
  final List<String> warnings;
  final String fingerprint;

  factory MachineProfileData.fromJson(Map<String, Object?> json) {
    final gpuList = _list(json, 'gpus');
    final encoderList = _list(json, 'encoders');
    return MachineProfileData(
      adapterId: _string(json, 'adapter_id'),
      cpuVendor: _string(json, 'cpu_vendor'),
      cpuModel: _string(json, 'cpu_model'),
      physicalCores: _int(json, 'physical_cores'),
      logicalCores: _int(json, 'logical_cores'),
      performanceCores: _nullableInt(json, 'performance_cores'),
      efficiencyCores: _nullableInt(json, 'efficiency_cores'),
      simd: _stringList(json, 'simd'),
      memoryBytes: _int(json, 'memory_bytes'),
      gpus: [
        for (final value in gpuList)
          if (value is Map<String, Object?>)
            MachineGpu.fromJson(value)
          else
            throw const FormatException('machine gpu entry must be an object'),
      ],
      renderAdapter: _string(json, 'render_adapter'),
      renderBackend: _string(json, 'render_backend'),
      renderDeviceType: _string(json, 'render_device_type'),
      renderDriver: _string(json, 'render_driver'),
      renderPciBdf: _nullableString(json, 'render_pci_bdf'),
      renderSoftware: _bool(json, 'render_software'),
      renderReason: _string(json, 'render_reason'),
      encoders: [
        for (final value in encoderList)
          if (value is Map<String, Object?>)
            MachineEncoderLane.fromJson(value)
          else
            throw const FormatException(
              'machine encoder entry must be an object',
            ),
      ],
      decodeThreads: _int(json, 'decode_threads'),
      previewDecodeThreads: _int(json, 'preview_decode_threads'),
      swscaleThreads: _int(json, 'swscale_threads'),
      pngWorkers: _int(json, 'png_workers'),
      audioPredecodeThreads: _int(json, 'audio_predecode_threads'),
      libx264Threads: _int(json, 'libx264_threads'),
      libvpxThreads: _int(json, 'libvpx_threads'),
      osId: _string(json, 'os_id'),
      osPrettyName: _string(json, 'os_pretty_name'),
      osVersionId: _string(json, 'os_version_id'),
      kernel: _string(json, 'kernel'),
      sessionType: _string(json, 'session_type'),
      displayServer: _string(json, 'display_server'),
      desktopEnv: _string(json, 'desktop_env'),
      toolkitHint: _string(json, 'toolkit_hint'),
      portalAvailable: _bool(json, 'portal_available'),
      xdgOpenPresent: _bool(json, 'xdg_open_present'),
      flatpak: _bool(json, 'flatpak'),
      sandbox: _bool(json, 'sandbox'),
      flatpakId: _nullableString(json, 'flatpak_id'),
      driAccessible: _bool(json, 'dri_accessible'),
      dataHomeWritable: _bool(json, 'data_home_writable'),
      cacheHomeWritable: _bool(json, 'cache_home_writable'),
      appTreeReadOnly: _bool(json, 'app_tree_read_only'),
      overrides: _stringList(json, 'overrides'),
      disableHwEncode: _bool(json, 'disable_hw_encode'),
      profileDebug: _bool(json, 'profile_debug'),
      warnings: _stringList(json, 'warnings'),
      fingerprint: _string(json, 'fingerprint'),
    );
  }

  factory MachineProfileData.fromRust(rust.MachineProfileView view) =>
      MachineProfileData(
        adapterId: view.adapterId,
        cpuVendor: view.cpuVendor,
        cpuModel: view.cpuModel,
        physicalCores: view.physicalCores,
        logicalCores: view.logicalCores,
        performanceCores: view.performanceCores,
        efficiencyCores: view.efficiencyCores,
        simd: view.simd,
        memoryBytes: view.memoryBytes.toInt(),
        gpus: [
          for (final gpu in view.gpus)
            MachineGpu(
              node: gpu.node,
              vendor: gpu.vendor,
              vendorId: gpu.vendorId,
              deviceId: gpu.deviceId,
              name: gpu.name,
              driver: gpu.driver,
              pciBdf: gpu.pciBdf,
              accessibleRw: gpu.accessibleRw,
              discrete: gpu.discrete,
            ),
        ],
        renderAdapter: view.renderAdapter,
        renderBackend: view.renderBackend,
        renderDeviceType: view.renderDeviceType,
        renderDriver: view.renderDriver,
        renderPciBdf: view.renderPciBdf,
        renderSoftware: view.renderSoftware,
        renderReason: view.renderReason,
        encoders: [
          for (final lane in view.encoders)
            MachineEncoderLane(
              codec: lane.codec,
              bitDepth: lane.bitDepth,
              encoder: lane.encoder,
              hardware: lane.hardware,
              software: lane.software,
              device: lane.device,
              softwareFallback: lane.softwareFallback,
              note: lane.note,
            ),
        ],
        decodeThreads: view.decodeThreads,
        previewDecodeThreads: view.previewDecodeThreads,
        swscaleThreads: view.swscaleThreads,
        pngWorkers: view.pngWorkers,
        audioPredecodeThreads: view.audioPredecodeThreads,
        libx264Threads: view.libx264Threads,
        libvpxThreads: view.libvpxThreads,
        osId: view.osId,
        osPrettyName: view.osPrettyName,
        osVersionId: view.osVersionId,
        kernel: view.kernel,
        sessionType: view.sessionType,
        displayServer: view.displayServer,
        desktopEnv: view.desktopEnv,
        toolkitHint: view.toolkitHint,
        portalAvailable: view.portalAvailable,
        xdgOpenPresent: view.xdgOpenPresent,
        flatpak: view.flatpak,
        sandbox: view.sandbox,
        flatpakId: view.flatpakId,
        driAccessible: view.driAccessible,
        dataHomeWritable: view.dataHomeWritable,
        cacheHomeWritable: view.cacheHomeWritable,
        appTreeReadOnly: view.appTreeReadOnly,
        overrides: view.overrides,
        disableHwEncode: view.disableHwEncode,
        profileDebug: view.profileDebug,
        warnings: view.warnings,
        fingerprint: view.fingerprint,
      );

  String get cpuSummary {
    final coreBits = <String>[];
    if (performanceCores != null && efficiencyCores != null) {
      coreBits.add('${performanceCores}P + ${efficiencyCores}E');
    }
    coreBits.add('$physicalCores cores / $logicalCores threads');
    if (simd.isNotEmpty) coreBits.add('SIMD ${simd.join(' ')}');
    final vendor = cpuVendor.isEmpty ? '' : '$cpuVendor · ';
    return '$vendor$cpuModel · ${coreBits.join(' · ')}';
  }

  String get renderSummary {
    final pci = renderPciBdf == null ? '' : ' · $renderPciBdf';
    if (renderSoftware) {
      return '$renderAdapter · software fallback$pci';
    }
    return '$renderAdapter · $renderBackend ($renderDeviceType)$pci';
  }

  String get environmentSummary {
    final os = osPrettyName.isEmpty ? osId : osPrettyName;
    return '$os · $kernel';
  }

  String get sessionSummary {
    final desktop = desktopEnv.isEmpty ? '' : ' · $desktopEnv';
    return '$displayServer$desktop · $toolkitHint';
  }

  String get sandboxSummary {
    if (flatpak) {
      final id = flatpakId == null ? '' : ' ($flatpakId)';
      return 'Flatpak$id · portal ${portalAvailable ? 'available' : 'unavailable'} · '
          '/dev/dri ${driAccessible ? 'accessible' : 'unavailable'}';
    }
    if (sandbox) {
      return 'sandboxed · portal ${portalAvailable ? 'available' : 'unavailable'}';
    }
    return 'native · portal ${portalAvailable ? 'available' : 'unavailable'} · '
        'DRI ${driAccessible ? 'accessible' : 'unavailable'}';
  }
}

class MachineProfileRequestFailure implements Exception {
  const MachineProfileRequestFailure(this.message);

  final String message;

  @override
  String toString() => 'MachineProfileRequestFailure: $message';
}

/// Asks the host for its frozen machine profile once per session.
///
/// Concurrent callers share one request and the result (including a failure)
/// is cached: opening Settings repeatedly never polls or re-requests.
class MachineProfileCache {
  factory MachineProfileCache({
    MachineProfileData? measured,
    Future<MachineProfileData> Function()? fetch,
  }) => MachineProfileCache._(measured, fetch);

  MachineProfileCache._(this._value, this._fetch);

  MachineProfileData? _value;
  final Future<MachineProfileData> Function()? _fetch;
  Future<MachineProfileData>? _pending;

  Future<MachineProfileData> load() {
    final cached = _value;
    if (cached != null) return Future.value(cached);
    return _pending ??= _load();
  }

  Future<MachineProfileData> _load() async {
    final data = _fetch != null ? await _fetch() : await _fetchFromBackend();
    _value = data;
    return data;
  }

  Future<MachineProfileData> _fetchFromBackend() async {
    if (kIsWeb) {
      final Map<String, Object?> payload;
      try {
        payload = await remote.fetchMachineProfileJson();
      } catch (error) {
        throw MachineProfileRequestFailure('$error');
      }
      return MachineProfileData.fromJson(payload);
    }
    return MachineProfileData.fromRust(await rust.machineProfile());
  }
}

MachineProfileCache? _sessionCache;

/// The window's one machine-profile cache for the session.
MachineProfileCache defaultMachineProfileCache() =>
    _sessionCache ??= MachineProfileCache();

/// Test hook: replaces the process cache so a lane starts from a clean session.
void resetDefaultMachineProfileCacheForTests() {
  _sessionCache = null;
}

String _string(Map<String, Object?> json, String key) {
  final value = json[key];
  if (value is String) return value;
  throw FormatException('machine profile field $key must be a string');
}

String? _nullableString(Map<String, Object?> json, String key) {
  final value = json[key];
  if (value == null) return null;
  if (value is String) return value;
  throw FormatException('machine profile field $key must be a string or null');
}

int _int(Map<String, Object?> json, String key) {
  final value = json[key];
  if (value is int) return value;
  throw FormatException('machine profile field $key must be an integer');
}

int? _nullableInt(Map<String, Object?> json, String key) {
  final value = json[key];
  if (value == null) return null;
  if (value is int) return value;
  throw FormatException(
    'machine profile field $key must be an integer or null',
  );
}

bool _bool(Map<String, Object?> json, String key) {
  final value = json[key];
  if (value is bool) return value;
  throw FormatException('machine profile field $key must be a boolean');
}

List<Object?> _list(Map<String, Object?> json, String key) {
  final value = json[key];
  if (value is List<Object?>) return value;
  throw FormatException('machine profile field $key must be a list');
}

List<String> _stringList(Map<String, Object?> json, String key) => [
  for (final value in _list(json, key))
    if (value is String)
      value
    else
      throw FormatException('machine profile list $key must contain strings'),
];
