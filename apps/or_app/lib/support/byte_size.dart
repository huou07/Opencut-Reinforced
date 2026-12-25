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

/// A download size in the units the download rows speak.
///
/// The resource center, the runtime setup panel and the speech-model dialog all
/// report a transfer in binary units with that spelling — `MiB`, and `GiB` once a
/// model passes 1024 MiB — and each did the division itself, four times over:
/// `(_received / (1024 * 1024)).toStringAsFixed(1)` appears in
/// `apps/or_app/lib/updates/resource_center_panel.dart`,
/// `apps/or_app/lib/updates/runtime_setup_panel.dart` and twice in
/// `apps/or_app/lib/shell/app_shell.dart`. A person compares that number against
/// the model's advertised size, so the four answers have to be one answer.
String mibLabel(num bytes, {int decimals = 1}) {
  final mib = bytes / (1024 * 1024);
  if (mib >= 1024) return '${(mib / 1024).toStringAsFixed(decimals)} GiB';
  return '${mib.toStringAsFixed(decimals)} MiB';
}

/// The whole mebibytes of [bytes], for a sentence that names a model's size
/// without a decimal ("needs a 74 MiB model").
int wholeMib(num bytes) => (bytes / (1024 * 1024)).floor();

/// How much of a model download has arrived, where the total is rounded UP.
///
/// The speech-model dialog is the one place that rounds the total up, on purpose:
/// a person waiting for a download should not be told it is finished when the
/// last fraction of a mebibyte is still arriving. Kept beside the other rule
/// rather than folded into it, because folding it would change one of the two
/// sentences.
String downloadProgressLabel({required int received, required BigInt total}) {
  final arrived = wholeMib(received);
  final coming = (total.toInt() / (1024 * 1024)).ceil();
  return '$arrived of $coming MiB';
}

/// How much of a transfer has arrived, and how much is coming.
///
/// The resource center and the runtime setup panel drew this line twice with the
/// same arithmetic and different words around it. One sentence now, so a person
/// reading either panel reads the same progress.
String transferProgressLabel({required num received, required num total}) {
  if (total <= 0) return 'Starting…';
  return '${mibLabel(received)} of ${mibLabel(total)}';
}
