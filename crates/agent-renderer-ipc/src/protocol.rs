use std::io::{Read, Write};

use agent_renderer::{BufferId, Graph, Resources, TextureId};
use serde::de::DeserializeOwned;
use serde::{Deserialize, Serialize};
use thiserror::Error;

/// The wire version of this protocol.
///
/// Version 5 added `BufferResource::revision`, and version 6 added
/// `BufferUsage::storage` together with `BindGroupLayoutEntry::binding_type`.
/// Both changed the `SetState` encoding: an older peer would decode the old
/// layout.
pub const PROTOCOL_VERSION: u32 = 6;

#[derive(Debug, Serialize, Deserialize)]
pub enum Command {
    Hello {
        client: String,
    },
    SetState {
        graph: Graph,
        resources: Resources,
    },
    UpdateUniform {
        buffer: BufferId,
        bytes: Vec<u8>,
    },
    ReadTexture {
        texture: TextureId,
        x: u32,
        y: u32,
        width: u32,
        height: u32,
    },
    RenderStill {
        width: u32,
        height: u32,
    },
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
    Texels {
        width: u32,
        height: u32,
        bytes: Vec<u8>,
    },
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

#[cfg(test)]
mod tests {
    use super::*;
    use agent_renderer::{BufferUsage, Resources};

    fn round_trip(command: Command) -> Command {
        let mut wire = Vec::new();
        write_message(&mut wire, &command).unwrap();
        let mut reader = wire.as_slice();
        read_message(&mut reader).unwrap()
    }

    #[test]
    fn a_state_round_trip_carries_buffer_versions_and_revisions() {
        let id = BufferId::new(3);
        let mut resources = Resources::default();
        let version = resources.insert_buffer(id, vec![0x11; 16], BufferUsage::UNIFORM);
        let revision = resources.write_buffer(id, &[0x22; 16]).unwrap();

        let Command::SetState {
            resources: decoded, ..
        } = round_trip(Command::SetState {
            graph: Graph::default(),
            resources,
        })
        else {
            panic!("a state round trip must stay a state command");
        };

        let buffer = decoded.buffer(id).unwrap();
        assert_eq!(buffer.version, version, "the identity survives the wire");
        assert_eq!(
            buffer.revision, revision,
            "the content revision survives the wire, so a peer does not re-upload"
        );
        assert_eq!(buffer.bytes, vec![0x22; 16]);
    }

    #[test]
    fn the_protocol_version_matches_the_buffer_resource_layout() {
        assert_eq!(
            PROTOCOL_VERSION, 6,
            "storage usage and binding types changed the SetState layout"
        );
    }
}
