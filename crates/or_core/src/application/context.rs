use super::*;
use crate::portable::{
    MAX_AGENT_NOTES_BYTES, MAX_ASSISTANT_SESSIONS, build_bundle_summary, build_context,
    current_context_source_hash, read_authoring_source, refresh_context_data,
    sanitize_assistant_session, verify_bundle, write_authoring_source,
};
use crate::{PortableError, ProjectAssistantSession};
use base64::{Engine as _, engine::general_purpose::STANDARD as BASE64};

fn portable_state(project: &ProjectDocument) -> PortableHistoryState {
    PortableHistoryState {
        agent_context: project.agent_context().cloned(),
        authoring_bundle: project.authoring_bundle().cloned(),
        assistant_sessions: project.assistant_sessions().to_vec(),
    }
}

fn portable_error(error: PortableError) -> OperationError {
    OperationError::new(super::portable_error_code(&error))
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct AgentContextNotesArguments {
    #[serde(default)]
    mode: Option<String>,
    #[serde(default)]
    text: Option<String>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct AssistantSessionUpsertArguments {
    session: ProjectAssistantSession,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct AssistantSessionRemoveArguments {
    session_id: String,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct AuthoringSourceWriteArguments {
    #[serde(default)]
    source_id: Option<String>,
    #[serde(default)]
    path: Option<String>,
    content_base64: String,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct AuthoringSourceQueryArguments {
    #[serde(default)]
    source_id: Option<String>,
    #[serde(default)]
    path: Option<String>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct AssistantSessionsQueryArguments {
    #[serde(default)]
    session_id: Option<String>,
    #[serde(default)]
    query: Option<String>,
}

impl ProjectSession {
    pub(super) fn apply_agent_context_notes(
        &mut self,
        arguments: Value,
    ) -> Result<ChangeSet, OperationError> {
        let arguments: AgentContextNotesArguments = serde_json::from_value(arguments)
            .map_err(|_| OperationError::new(OperationErrorCode::InvalidArguments))?;
        let before = portable_state(&self.project);
        let before_notes = self.project.manual_notes().to_owned();
        let mode = arguments.mode.as_deref().unwrap_or("replace");
        let after_notes = match mode {
            "replace" => arguments
                .text
                .ok_or_else(|| OperationError::new(OperationErrorCode::InvalidArguments))?,
            "append" => {
                let addition = arguments
                    .text
                    .ok_or_else(|| OperationError::new(OperationErrorCode::InvalidArguments))?;
                if before_notes.trim().is_empty() {
                    addition
                } else if addition.trim().is_empty() {
                    before_notes.clone()
                } else {
                    format!("{}\n{}", before_notes.trim_end(), addition)
                }
            }
            "clear" => String::new(),
            _ => return Err(OperationError::new(OperationErrorCode::InvalidArguments)),
        };
        if after_notes.len() > MAX_AGENT_NOTES_BYTES || after_notes == before_notes {
            return if after_notes == before_notes {
                Ok(ChangeSet::default())
            } else {
                Err(OperationError::new(OperationErrorCode::InvalidArguments))
            };
        }
        let after_revision = self
            .project_revision()
            .checked_next()
            .map_err(|_| OperationError::new(OperationErrorCode::RevisionOverflow))?;
        self.history
            .undo
            .try_reserve(1)
            .map_err(|_| OperationError::new(OperationErrorCode::HistoryStorageFailure))?;
        self.project
            .set_notes_and_context_for_command(&after_notes, after_revision)
            .map_err(portable_error)?;
        let after = portable_state(&self.project);
        let change_set = ChangeSet::portable_data_changed(
            "agent_context_notes",
            format!(
                "Agent Context manual notes updated ({} bytes)",
                after_notes.len()
            ),
            before,
            after,
        )?;
        self.history.push_undo(change_set.clone());
        Ok(change_set)
    }

    pub(super) fn apply_agent_context_refresh(
        &mut self,
        arguments: Value,
    ) -> Result<ChangeSet, OperationError> {
        parse_empty_arguments(arguments)?;
        let before = portable_state(&self.project);
        let next_revision = self
            .project_revision()
            .checked_next()
            .map_err(|_| OperationError::new(OperationErrorCode::RevisionOverflow))?;
        let changed = self
            .project
            .refresh_context_for_command(next_revision)
            .map_err(portable_error)?;
        if !changed {
            return Ok(ChangeSet::default());
        }
        self.history
            .undo
            .try_reserve(1)
            .map_err(|_| OperationError::new(OperationErrorCode::HistoryStorageFailure))?;
        let after = portable_state(&self.project);
        let change_set = ChangeSet::portable_data_changed(
            "agent_context_refresh",
            "Agent Context refreshed from project state".to_owned(),
            before,
            after,
        )?;
        self.history.push_undo(change_set.clone());
        Ok(change_set)
    }

    pub(super) fn apply_assistant_session_upsert(
        &mut self,
        arguments: Value,
    ) -> Result<ChangeSet, OperationError> {
        let arguments: AssistantSessionUpsertArguments = serde_json::from_value(arguments)
            .map_err(|_| OperationError::new(OperationErrorCode::InvalidArguments))?;
        let session = sanitize_assistant_session(&arguments.session).map_err(portable_error)?;
        let before = portable_state(&self.project);
        let existing_index = self
            .project
            .assistant_sessions()
            .iter()
            .position(|candidate| candidate.id == session.id);
        if existing_index.is_none()
            && self.project.assistant_sessions().len() >= MAX_ASSISTANT_SESSIONS
        {
            return Err(OperationError::new(OperationErrorCode::PortableDataInvalid));
        }
        if existing_index.is_some_and(|index| self.project.assistant_sessions()[index] == session) {
            return Ok(ChangeSet::default());
        }
        let after_revision = self
            .project_revision()
            .checked_next()
            .map_err(|_| OperationError::new(OperationErrorCode::RevisionOverflow))?;
        self.history
            .undo
            .try_reserve(1)
            .map_err(|_| OperationError::new(OperationErrorCode::HistoryStorageFailure))?;
        let summary = format!(
            "Assistant session {} stored ({} entries)",
            session.id,
            session.entries.len()
        );
        self.project
            .set_assistant_session_for_command(session, after_revision);
        refresh_context_data(&mut self.project).map_err(portable_error)?;
        let after = portable_state(&self.project);
        let change_set =
            ChangeSet::portable_data_changed("assistant_session_upsert", summary, before, after)?;
        self.history.push_undo(change_set.clone());
        Ok(change_set)
    }

    pub(super) fn apply_assistant_session_remove(
        &mut self,
        arguments: Value,
    ) -> Result<ChangeSet, OperationError> {
        let arguments: AssistantSessionRemoveArguments = serde_json::from_value(arguments)
            .map_err(|_| OperationError::new(OperationErrorCode::InvalidArguments))?;
        if !self
            .project
            .assistant_sessions()
            .iter()
            .any(|session| session.id == arguments.session_id)
        {
            return Err(OperationError::new(
                OperationErrorCode::AssistantSessionNotFound,
            ));
        }
        let before = portable_state(&self.project);
        let after_revision = self
            .project_revision()
            .checked_next()
            .map_err(|_| OperationError::new(OperationErrorCode::RevisionOverflow))?;
        self.history
            .undo
            .try_reserve(1)
            .map_err(|_| OperationError::new(OperationErrorCode::HistoryStorageFailure))?;
        self.project
            .remove_assistant_session_for_command(&arguments.session_id, after_revision);
        refresh_context_data(&mut self.project).map_err(portable_error)?;
        let after = portable_state(&self.project);
        let change_set = ChangeSet::portable_data_changed(
            "assistant_session_remove",
            format!("Assistant session {} removed", arguments.session_id),
            before,
            after,
        )?;
        self.history.push_undo(change_set.clone());
        Ok(change_set)
    }

    pub(super) fn apply_authoring_source_write(
        &mut self,
        arguments: Value,
    ) -> Result<ChangeSet, OperationError> {
        let arguments: AuthoringSourceWriteArguments = serde_json::from_value(arguments)
            .map_err(|_| OperationError::new(OperationErrorCode::InvalidArguments))?;
        if arguments.source_id.is_none() == arguments.path.is_none() {
            return Err(OperationError::new(OperationErrorCode::InvalidArguments));
        }
        let bytes = BASE64
            .decode(arguments.content_base64.as_bytes())
            .map_err(|_| OperationError::new(OperationErrorCode::InvalidArguments))?;
        let before = portable_state(&self.project);
        let after_revision = self
            .project_revision()
            .checked_next()
            .map_err(|_| OperationError::new(OperationErrorCode::RevisionOverflow))?;
        self.history
            .undo
            .try_reserve(1)
            .map_err(|_| OperationError::new(OperationErrorCode::HistoryStorageFailure))?;
        let (entry, media_id) = write_authoring_source(
            &mut self.project,
            arguments.source_id.as_deref(),
            arguments.path.as_deref(),
            bytes,
        )
        .map_err(portable_error)?;
        self.project.set_revision_for_command(after_revision);
        refresh_context_data(&mut self.project).map_err(portable_error)?;
        let after = portable_state(&self.project);
        let change_set = ChangeSet::portable_data_changed(
            "authoring_source_write",
            format!(
                "Authoring source {} ({}) updated to {} bytes{}",
                entry.path,
                entry.digest,
                entry.size_bytes,
                media_id
                    .map(|id| format!("; media {id} may be regenerated"))
                    .unwrap_or_default()
            ),
            before,
            after,
        )?;
        self.history.push_undo(change_set.clone());
        Ok(change_set)
    }

    pub(super) fn query_agent_context(&self) -> Result<PortableQueryResult, OperationError> {
        let context = match self.project.agent_context() {
            Some(context) => context.clone(),
            None => build_context(&self.project, self.project.authoring_bundle(), None)
                .map_err(portable_error)?,
        };
        let current = current_context_source_hash(&self.project).map_err(portable_error)?;
        let in_sync = context.source_hash == current;
        Ok(PortableQueryResult {
            agent_context: Some(context),
            context_in_sync: Some(in_sync),
            ..PortableQueryResult::default()
        })
    }

    pub(super) fn query_authoring_bundle(&self) -> PortableQueryResult {
        PortableQueryResult {
            bundle: Some(build_bundle_summary(&self.project)),
            bundle_verification: Some(verify_bundle(&self.project, None, None)),
            ..PortableQueryResult::default()
        }
    }

    pub(super) fn query_authoring_source(
        &self,
        arguments: Value,
    ) -> Result<PortableQueryResult, OperationError> {
        let arguments: AuthoringSourceQueryArguments = serde_json::from_value(arguments)
            .map_err(|_| OperationError::new(OperationErrorCode::InvalidArguments))?;
        if arguments.source_id.is_none() == arguments.path.is_none() {
            return Err(OperationError::new(OperationErrorCode::InvalidArguments));
        }
        let source = read_authoring_source(
            &self.project,
            arguments.source_id.as_deref(),
            arguments.path.as_deref(),
        )
        .map_err(|error| match error {
            PortableError::MissingBlob(_) => {
                OperationError::new(OperationErrorCode::AuthoringSourceNotFound)
            }
            other => portable_error(other),
        })?;
        Ok(PortableQueryResult {
            authoring_source: Some(source),
            ..PortableQueryResult::default()
        })
    }

    pub(super) fn query_assistant_sessions(
        &self,
        arguments: Value,
    ) -> Result<PortableQueryResult, OperationError> {
        let arguments: AssistantSessionsQueryArguments = serde_json::from_value(arguments)
            .map_err(|_| OperationError::new(OperationErrorCode::InvalidArguments))?;
        if let Some(session_id) = arguments.session_id.as_deref() {
            let session = self
                .project
                .assistant_sessions()
                .iter()
                .find(|session| session.id == session_id)
                .cloned()
                .ok_or_else(|| OperationError::new(OperationErrorCode::AssistantSessionNotFound))?;
            return Ok(PortableQueryResult {
                assistant_sessions: Some(AssistantSessionsView {
                    total: 1,
                    query: arguments.query,
                    summaries: vec![AssistantSessionSummaryView::from(&session)],
                    session: Some(session),
                }),
                ..PortableQueryResult::default()
            });
        }
        let needle = arguments
            .query
            .as_deref()
            .map(|value| value.trim().to_ascii_lowercase())
            .filter(|value| !value.is_empty());
        let matches = |session: &ProjectAssistantSession| -> bool {
            let Some(needle) = needle.as_deref() else {
                return true;
            };
            session.title.to_ascii_lowercase().contains(needle)
                || session
                    .open_items
                    .iter()
                    .any(|item| item.to_ascii_lowercase().contains(needle))
                || session.entries.iter().any(|entry| {
                    entry.text.to_ascii_lowercase().contains(needle)
                        || entry
                            .detail
                            .as_deref()
                            .is_some_and(|detail| detail.to_ascii_lowercase().contains(needle))
                        || entry
                            .tool_name
                            .as_deref()
                            .is_some_and(|name| name.to_ascii_lowercase().contains(needle))
                })
        };
        let summaries: Vec<AssistantSessionSummaryView> = self
            .project
            .assistant_sessions()
            .iter()
            .filter(|session| matches(session))
            .map(AssistantSessionSummaryView::from)
            .collect();
        Ok(PortableQueryResult {
            assistant_sessions: Some(AssistantSessionsView {
                total: summaries.len() as u32,
                query: arguments.query,
                summaries,
                session: None,
            }),
            ..PortableQueryResult::default()
        })
    }

    pub(super) fn query_bundle_verify(&self) -> PortableQueryResult {
        PortableQueryResult {
            bundle_verification: Some(verify_bundle(&self.project, None, None)),
            ..PortableQueryResult::default()
        }
    }
}
