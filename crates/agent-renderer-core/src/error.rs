use thiserror::Error;

/// Errors returned while validating or executing a render graph.
#[derive(Debug, Error)]
pub enum RenderError {
    #[error("invalid render graph: {0}")]
    InvalidGraph(String),
    #[error("{kind} resource {id} is not registered")]
    MissingResource { kind: &'static str, id: u32 },
    #[error("resource {kind} {id} has an incompatible usage or format")]
    IncompatibleResource { kind: &'static str, id: u32 },
    #[error("rendering backend failed: {0}")]
    Backend(String),
    #[error("surface failed: {0}")]
    Surface(String),
    #[error("image encoding failed: {0}")]
    Png(String),
}
