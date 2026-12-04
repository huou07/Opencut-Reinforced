/// The sound effects the library offers, and nothing about how they are made.
///
/// The bytes are NOT produced here. `or_audio::sfx` renders them, the catalogue
/// records their digests, and this file only says what the Sound tab draws: an id,
/// a name, a sentence and a length. That split is deliberate — this module used to
/// carry its own synthesiser (`renderSoundWav`), which was a SECOND answer to
/// "what does the tick sound like": the CLI could not produce the sound the button
/// inserted, the catalogue could not record a hash for it, and an edit to one
/// renderer would have silently disagreed with the other. Deleting it removed a
/// whole class of that.
///
/// The ids are the catalogue's ids, so `or assets render --id or-sfx-tick` writes
/// the same file this tab inserts.
library;

/// One generated sound effect.
class SoundEffect {
  const SoundEffect({
    required this.id,
    required this.name,
    required this.description,
    required this.durationMilliseconds,
  });

  final String id;
  final String name;
  final String description;
  final int durationMilliseconds;

  /// The file name the rendered bytes are written under.
  ///
  /// Built from the id so the app, the CLI and the catalogue spell one file the
  /// same way.
  String get fileName => '$id.wav';
}

/// Sound effects the library can write into a project.
///
/// Durations are short on purpose: an effect is a punctuation mark, and a long
/// one is music, which belongs in the music generator instead. They are also the
/// catalogue's durations, so the length the tab prints is the length that lands on
/// the timeline.
const List<SoundEffect> soundEffects = [
  SoundEffect(
    id: 'or-sfx-tick',
    name: 'Tick',
    description: 'A very short high blip for a cut or a countdown.',
    durationMilliseconds: 60,
  ),
  SoundEffect(
    id: 'or-sfx-click',
    name: 'Click',
    description: 'A dry transient for a button, a snap or a marker.',
    durationMilliseconds: 40,
  ),
  SoundEffect(
    id: 'or-sfx-pop',
    name: 'Pop',
    description: 'A small pitch drop that lands a word or an on-screen item.',
    durationMilliseconds: 140,
  ),
  SoundEffect(
    id: 'or-sfx-whoosh',
    name: 'Whoosh',
    description: 'Noise sweeping past for a transition or a wipe.',
    durationMilliseconds: 700,
  ),
  SoundEffect(
    id: 'or-sfx-riser',
    name: 'Riser',
    description: 'A rising tone that builds into a reveal.',
    durationMilliseconds: 1400,
  ),
  SoundEffect(
    id: 'or-sfx-impact',
    name: 'Impact',
    description: 'A low hit that lands a cut or a title.',
    durationMilliseconds: 500,
  ),
  SoundEffect(
    id: 'or-sfx-chime',
    name: 'Chime',
    description: 'Two soft tones for a confirmation or an end card.',
    durationMilliseconds: 1000,
  ),
];

/// The effect with [id], or null when this build does not offer it.
SoundEffect? soundEffectById(String id) {
  for (final effect in soundEffects) {
    if (effect.id == id) return effect;
  }
  return null;
}
