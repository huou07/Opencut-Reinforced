/// The kinds the bundled catalogue can hold, with the label a person reads.
///
/// One list, because two panels draw it: the assets tab's filter chips and the
/// bundled-credits panel. Two copies would be a second vocabulary for the same
/// eight kinds, and the first time a kind was added the two would disagree about
/// whether it exists.
///
/// Empty wire name means "every kind", which is what the filter's first chip and
/// the credits panel both ask for.
const List<(String, String)> assetKindSections = [
  ('', 'Everything'),
  ('template', 'Templates'),
  ('sound_effect', 'Sound effects'),
  ('music', 'Music'),
  ('animation', 'Animations'),
  ('image', 'Images'),
  ('font', 'Fonts'),
  ('lut', 'Looks'),
  ('model', '3D models'),
];

/// The label for one kind's wire name, or the wire name when this build has no
/// section for it.
///
/// Falling back to the wire name rather than to "Other" keeps a kind a newer core
/// added visible and nameable: a panel that hid it would say the catalogue holds
/// less than it does.
String assetKindLabel(String wire) {
  for (final (name, label) in assetKindSections) {
    if (name == wire) return label;
  }
  return wire;
}

/// The credit row id one kind's catalogue entries are drawn under.
///
/// The sound effects keep the id they have always had, so a lane that names
/// `library-credit-licence-sound-effects` still finds the row — what changed is
/// where the sentence comes from, not where a person looks for it.
String assetKindCreditId(String wire) {
  return switch (wire) {
    'sound_effect' => 'sound-effects',
    _ => 'catalogue-$wire',
  };
}
