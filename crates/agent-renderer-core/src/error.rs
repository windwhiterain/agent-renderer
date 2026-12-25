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
    #[error(
        "buffer {id} holds {expected} bytes and cannot be rewritten with {found}; register a new buffer instead"
    )]
    BufferLengthChanged {
        id: u32,
        expected: usize,
        found: usize,
    },
    #[error("rendering backend failed: {0}")]
    Backend(String),
    #[error("surface failed: {0}")]
    Surface(String),
    #[error("image encoding failed: {0}")]
    Png(String),
}
