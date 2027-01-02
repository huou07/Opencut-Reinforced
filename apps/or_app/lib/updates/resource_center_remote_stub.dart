import 'github_release.dart';

Future<Map<String, Object?>> fetchRuntimeJson() => Future.error(
  const GithubReleaseException(
    'runtime facts are read through the desktop filesystem natively',
  ),
);

Future<Map<String, Object?>> fetchAssistantStatusJson() => Future.error(
  const GithubReleaseException(
    'assistant status is read through the desktop filesystem natively',
  ),
);

Future<Map<String, Object?>> installSpeechRuntimeJson() =>
    Future.error(const GithubReleaseException('native only'));

Future<Map<String, Object?>> addSpeechRuntimeJson(String source) =>
    Future.error(const GithubReleaseException('native only'));

Future<Map<String, Object?>> removeSpeechRuntimeJson() =>
    Future.error(const GithubReleaseException('native only'));

Future<String?> chooseHostPath(String prompt) async => null;

Future<void> saveHostHarnessPath(String path) async {}

Future<void> openExternalUrl(String url) async {}
