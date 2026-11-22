/// Which speech model a catalogue answer names, spelled once.
///
/// The captions dialog asks two different questions, and they must not be
/// answered by the same rule:
///
/// * **Draw something now.** A dialog needs a selected row, so when the
///   catalogue reports no active model the first row is the honest placeholder —
///   the person is looking at the list and can see nothing is marked.
/// * **Re-pick after an action.** After a download finishes, the row that must be
///   selected is the model that was just downloaded. Falling back to the first
///   row there selects a different model, and the button underneath it then says
///   "Use model" about something the person did not choose.
///
/// So the by-id answer is `null` rather than a substitute: the caller that has a
/// person watching can say what happened instead of quietly changing the answer.
library;

import 'package:or_app/project/project_gateway.dart';

/// The model named [modelId], or null when this catalogue answer dropped it.
ProjectTranscriptionModel? speechModelById(
  List<ProjectTranscriptionModel> catalog,
  String modelId,
) {
  for (final candidate in catalog) {
    if (candidate.modelId == modelId) return candidate;
  }
  return null;
}

/// The model the catalogue marks active, or the first row when none is marked.
///
/// Null only for an empty catalogue, which is a state the caller has to answer in
/// words rather than by selecting nothing.
ProjectTranscriptionModel? activeSpeechModel(
  List<ProjectTranscriptionModel> catalog,
) {
  for (final candidate in catalog) {
    if (candidate.active) return candidate;
  }
  return catalog.isEmpty ? null : catalog.first;
}
