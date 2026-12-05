use std::io::{Read, Write};

use agent_renderer::{BufferId, Graph, Resources};
use serde::de::DeserializeOwned;
use serde::{Deserialize, Serialize};
use thiserror::Error;

pub const PROTOCOL_VERSION: u32 = 3;

#[derive(Debug, Serialize, Deserialize)]
pub enum Command {
    Hello { client: String },
    SetState { graph: Graph, resources: Resources },
    UpdateUniform { buffer: BufferId, bytes: Vec<u8> },
    RenderStill { width: u32, height: u32 },
    Shutdown,
}

#[derive(Debug, Serialize, Deserialize)]
pub enum Response {
    Hello {
        protocol: u32,
        version: String,
        adapter: String,
        width: u32,
        height: u32,
    },
    Ok,
    Png(Vec<u8>),
    Error(String),
}

#[derive(Debug, Serialize, Deserialize)]
pub enum InputEvent {
    Resized { width: u32, height: u32 },
    MouseInput { button: u8, pressed: bool },
    CursorMoved { x: f64, y: f64 },
    MouseWheel { lines: f32 },
    KeyInput { key: String, pressed: bool },
    TextInput { text: String },
    CloseRequested,
}

#[derive(Debug, Error)]
pub enum ProtocolError {
    #[error("IPC I/O failed: {0}")]
    Io(#[from] std::io::Error),
    #[error("IPC message could not be decoded: {0}")]
    Decode(String),
    #[error("IPC message could not be encoded: {0}")]
    Encode(String),
    #[error("renderer refused the request: {0}")]
    Remote(String),
}

pub fn write_message<T: Serialize>(
    stream: &mut impl Write,
    message: &T,
) -> Result<(), ProtocolError> {
    let payload =
        postcard::to_allocvec(message).map_err(|error| ProtocolError::Encode(error.to_string()))?;
    let length = u32::try_from(payload.len())
        .map_err(|_| ProtocolError::Encode("message is larger than u32::MAX".into()))?;
    stream.write_all(&length.to_be_bytes())?;
    stream.write_all(&payload)?;
    stream.flush()?;
    Ok(())
}

pub fn read_message<T: DeserializeOwned>(stream: &mut impl Read) -> Result<T, ProtocolError> {
    let mut length = [0; 4];
    stream.read_exact(&mut length)?;
    let length = u32::from_be_bytes(length) as usize;
    let mut payload = vec![0; length];
    stream.read_exact(&mut payload)?;
    postcard::from_bytes(&payload).map_err(|error| ProtocolError::Decode(error.to_string()))
}
