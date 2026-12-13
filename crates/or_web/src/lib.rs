//! The embedded web server: one live OR project, served to a browser.
//!
//! This crate owns no project logic. Every edit, query and export it answers for
//! goes through [`or_ipc::SharedProjectHost`], which is the same validated path
//! the desktop window and the CLI take; a route here selects a verb, it does not
//! implement one. The two things a browser needs that the other clients do not
//! are media bytes and preview frames, so this crate carries a Range-capable file
//! responder over the project's own media URIs and a frame relay in front of the
//! application's preview runtime.

mod http;
mod server;

pub use http::{
    MAX_BODY_BYTES, MAX_HEAD_BYTES, MAX_UPLOAD_BYTES, RangeError, Request, RequestError, Response,
    content_type_for, parse_range, percent_decode, read_request, write_response,
};
pub use server::{
    FrameError, FrameRequest, LoudnessCorrectionSnapshot, MediaArtifact, MediaArtifactHandler,
    MediaArtifactOutcome, MediaImportHandler, MediaImportOutcome, PreviewFrameHandler, PreviewStateSnapshot, PreviewTrackingHandler,
    PreviewTransitionHandler,
    TransportAction, WebServer, WebServerConfig, WebServerError,
    WebServerStatus,
};
