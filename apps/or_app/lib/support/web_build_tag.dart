/// Short build identifier baked into the Web bundle with
/// `--dart-define=OR_BUILD_TAG=<git-sha>`.
///
/// Shown discreetly in Settings and logged once on the browser console so a
/// phone can prove which bundle it is actually running instead of relying on
/// the service worker having refreshed.
const String kOrBuildTag = String.fromEnvironment(
  'OR_BUILD_TAG',
  defaultValue: 'dev',
);
