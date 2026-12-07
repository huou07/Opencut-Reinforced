/// A file size in the unit a person reads it in.
///
/// One spelling for the whole app: the bundled catalogue's rows and the rows for
/// files the person added are drawn side by side in the Library, and they each
/// carried their own copy of this arithmetic. Two copies of a rounding rule are
/// two answers waiting to disagree — and the size is the fact a person compares
/// against the file on disk, so it has to be the same fact in both rows.
///
/// Binary units with the `kB`/`MB`/`GB` spelling the app already used, one
/// decimal above a kilobyte and whole units below it. Other surfaces still round
/// differently (`apps/or_app/lib/updates/system_check.dart` reports RAM and disk
/// in `KB`/`MB`/`GB`/`TB` with its own rule, and the download rows say `MiB`);
/// they are named in the evidence as the remaining disagreement rather than
/// changed under a lane that pins their words.
String byteSizeLabel(int bytes) {
  if (bytes >= 1024 * 1024 * 1024) {
    return '${(bytes / (1024 * 1024 * 1024)).toStringAsFixed(1)} GB';
  }
  if (bytes >= 1024 * 1024) {
    return '${(bytes / (1024 * 1024)).toStringAsFixed(1)} MB';
  }
  if (bytes >= 1024) return '${(bytes / 1024).toStringAsFixed(0)} kB';
  return '$bytes bytes';
}
