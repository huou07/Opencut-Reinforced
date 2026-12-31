import 'dart:async';
import 'dart:io';

import 'package:crypto/crypto.dart';

import 'ai_models.dart';

/// A failed download of an optional AI model, with a stable code.
class AiModelDownloadException implements Exception {
  const AiModelDownloadException(this.code, this.message);

  final String code;
  final String message;

  @override
  String toString() => message;
}

bool _isTrustedAiModelHost(String host) =>
    host == 'github.com' ||
    host == 'objects.githubusercontent.com' ||
    host == 'release-assets.githubusercontent.com' ||
    host.endsWith('.githubusercontent.com');

/// Downloads the model's catalog `source` to a temporary file and verifies its
/// size and SHA-256 against the catalog metadata.
///
/// The caller then passes the file to the existing verified installer
/// (`installAiModel`), which verifies again and installs atomically; the file's
/// parent is a fresh temp folder the caller removes.
Future<File> downloadAiModelFile(
  ProjectAiModel model, {
  void Function(int received, int total)? onProgress,
  HttpClient Function()? createHttpClient,
}) async {
  if (!model.downloadable) {
    throw const AiModelDownloadException(
      'MODEL_NOT_DOWNLOADABLE',
      'This model has no direct download link in the catalog. Download it and '
          'use Install from file…',
    );
  }
  if (model.sizeBytes <= 0 || model.sha256.isEmpty) {
    throw const AiModelDownloadException(
      'MODEL_CATALOG_INCOMPLETE',
      'The catalog entry has no size or checksum to verify the download.',
    );
  }
  final uri = Uri.parse(model.source.trim());
  final name = uri.pathSegments.isEmpty
      ? '${model.modelId}.bin'
      : Uri.decodeComponent(uri.pathSegments.last);
  final safeName = name.replaceAll(RegExp(r'[^A-Za-z0-9._-]'), '_');
  final temporary = await Directory.systemTemp.createTemp('or-ai-model-');
  final destination = File(
    '${temporary.path}${Platform.pathSeparator}$safeName',
  );
  final partial = File('${destination.path}.part');
  final client = (createHttpClient ?? HttpClient.new)();
  IOSink? sink;
  try {
    var current = uri;
    HttpClientResponse? response;
    for (var redirect = 0; redirect <= 6; redirect++) {
      if (current.scheme != 'https' || !_isTrustedAiModelHost(current.host)) {
        throw const AiModelDownloadException(
          'MODEL_DOWNLOAD_UNTRUSTED',
          'The model download URL is not a trusted GitHub HTTPS address.',
        );
      }
      final request = await client
          .getUrl(current)
          .timeout(const Duration(seconds: 20));
      request.followRedirects = false;
      request.headers.set(HttpHeaders.userAgentHeader, 'Opencut-Reinforced');
      response = await request.close().timeout(const Duration(seconds: 30));
      if (response.statusCode >= 300 && response.statusCode < 400) {
        final location = response.headers.value(HttpHeaders.locationHeader);
        if (location == null || redirect == 6) {
          throw const AiModelDownloadException(
            'MODEL_DOWNLOAD_REDIRECT',
            'The model download redirected incorrectly.',
          );
        }
        await response.drain<void>();
        current = current.resolve(location);
        continue;
      }
      break;
    }
    if (response == null || response.statusCode != HttpStatus.ok) {
      throw AiModelDownloadException(
        'MODEL_DOWNLOAD_FAILED',
        'The model download failed with HTTP ${response?.statusCode ?? 0}.',
      );
    }
    var received = 0;
    sink = partial.openWrite(mode: FileMode.write);
    await for (final chunk in response) {
      received += chunk.length;
      if (received > model.sizeBytes) {
        throw const AiModelDownloadException(
          'MODEL_DOWNLOAD_FAILED',
          'The model download exceeded its advertised size.',
        );
      }
      sink.add(chunk);
      onProgress?.call(received, model.sizeBytes);
    }
    await sink.flush();
    await sink.close();
    sink = null;
    if (received != model.sizeBytes) {
      throw const AiModelDownloadException(
        'MODEL_DOWNLOAD_FAILED',
        'The model download was incomplete.',
      );
    }
    final digest = await sha256.bind(partial.openRead()).first;
    if (digest.toString().toLowerCase() != model.sha256.toLowerCase()) {
      throw const AiModelDownloadException(
        'MODEL_DOWNLOAD_CHECKSUM',
        'The model checksum does not match the catalog.',
      );
    }
    await partial.rename(destination.path);
    return destination;
  } on FileSystemException catch (error) {
    throw AiModelDownloadException(
      'MODEL_DOWNLOAD_FAILED',
      'The model could not be saved: ${error.message}',
    );
  } finally {
    await sink?.close();
    client.close(force: true);
    if (await partial.exists()) {
      try {
        await partial.delete();
      } on FileSystemException {
        // A failed cleanup must not hide the real download error.
      }
    }
  }
}

/// Removes the temporary folder that holds a downloaded model file.
Future<void> deleteAiModelDownload(File file) async {
  try {
    final parent = file.parent;
    if (parent.existsSync() && parent.path.contains('or-ai-model-')) {
      await parent.delete(recursive: true);
    }
  } on FileSystemException {
    // Best-effort: a leftover temp file is harmless.
  }
}
