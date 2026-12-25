import 'assistant_draft_base.dart';
import 'assistant_draft_stub.dart'
    if (dart.library.js_interop) 'assistant_draft_web.dart'
    as implementation;

export 'assistant_draft_base.dart';

AssistantDraftStore assistantDraftStore() =>
    implementation.assistantDraftStore();
