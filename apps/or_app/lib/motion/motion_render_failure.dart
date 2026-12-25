import '../project/project_error_message.dart';
import '../project/project_gateway.dart';

/// The sentence a refused motion render deserves, from the view it answered.
///
/// `crates/or_app_bridge/src/api/motion.rs` forwards the rasteriser's, the
/// parser's and the encoder's refusals as
/// `failure(error.code(), error.code().to_owned(), …)`, so for those the view's
/// MESSAGE is the wire code and printing it shows a person `MOTION_INVALID_JSON`
/// under the button they just pressed. The tables in
/// `project_error_message.dart` answer those codes; a message the table does not
/// know keeps its own text, which is what the encoder's own sentences rely on.
///
/// [fallback] is used only when no view came back at all — a null answer means
/// the controller refused before reaching the bridge.
String motionRenderFailure(
  String? code,
  String? message, {
  String fallback = motionRenderFallback,
}) {
  if (code == null || code.isEmpty) {
    return message == null || message.isEmpty ? fallback : message;
  }
  return projectErrorMessage(ProjectGatewayException(code, message ?? ''));
}

/// What a refused render says when no view came back at all.
///
/// Both surfaces that start a render — the tool panel and the editor's own
/// library — passed this sentence as a literal, so a wording change would have
/// reached one of them. The parameter stays for a lane that wants its own words,
/// but no call site has to think about it.
const String motionRenderFallback = 'The motion clip could not be rendered.';
