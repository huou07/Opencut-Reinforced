/// What a person reads when the ACP harness exits.
///
/// The client turns an exit into an `AcpException` and the controller turns the
/// same exit into a transcript entry, and each built the sentence itself — so the
/// dialog that reports a stopped harness and the panel that shows one could say
/// different things about the same exit. One function, two callers.
String harnessStoppedSentence(int exitCode) => exitCode == 0
    ? 'The harness stopped.'
    : 'The harness stopped with exit code $exitCode.';
