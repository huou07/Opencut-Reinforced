//! The embedded web server: one live OR project, served to a browser.
//!
//! This crate owns no project logic. Every edit, query and export it answers for
//! goes through [`or_ipc::SharedProjectHost`], which is the same validated path
//! the desktop window and the CLI take; a route here selects a verb, it does not
//! implement one. The two things a browser needs that the other clients do not
//! are media bytes and preview frames, so this crate carries a Range-capable file
//! responder over the project's own media URIs and a frame relay in front of the
//! application's preview runtime.

mod acp_install;
mod assistant;
mod http;
mod server;
mod support_cache;
mod tts;

pub use acp_install::{
    AcpAdapterPackage, AdapterInstallError, acp_adapter_package, acp_adapter_packages,
    adapter_installed_in_place, adapters_root_for_cli, install_acp_adapter_locked,
};
pub use assistant::{
    AssistantService, app_support_root, host_preferences, set_host_harness_preferences,
    shared_assistant_service,
};
pub use http::{
    MAX_BODY_BYTES, MAX_HEAD_BYTES, MAX_UPLOAD_BYTES, RangeError, Request, RequestError, Response,
    content_type_for, parse_range, percent_decode, percent_encode, read_request, write_response,
};
pub use server::{
    AssistantTarget, FrameError, FrameReply, FrameRequest, LoudnessCorrectionSnapshot,
    MediaArtifact, MediaArtifactHandler, MediaArtifactOutcome, MediaImportHandler,
    MediaImportOutcome, PreviewAudioEncoding, PreviewAudioQuality, PreviewFrameHandler,
    PreviewPreset, PreviewStateSnapshot, PreviewTrackingHandler, PreviewTransitionHandler,
    SharedFrameReply, SharedTickFrameReply, TickFrameReply, TransportAction, WebProjectActions,
    WebProjectHosting, WebProjectSurface, WebServer, WebServerConfig, WebServerError,
    WebServerStatus, WebTranscriptionControl, default_web_bind_addresses, notify_workspace_changed,
    resolve_web_bind_addresses, vpn_ipv4_addresses, workspace_generation,
};
pub use support_cache::{prune_directory_to_newest, prune_stale_bak_files};
