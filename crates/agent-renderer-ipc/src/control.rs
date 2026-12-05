use std::io::{Read, Write};
use std::net::{SocketAddr, TcpListener};

use serde::{Deserialize, Serialize};
use serde_json::Value;

use crate::InputEvent;

#[derive(Debug, Serialize, Deserialize)]
#[serde(tag = "command", rename_all = "snake_case")]
pub enum ControlCommand {
    Status,
    MouseMove {
        x: f64,
        y: f64,
    },
    MouseButton {
        button: String,
        pressed: bool,
    },
    MouseWheel {
        lines: f32,
    },
    Key {
        key: String,
        pressed: bool,
    },
    Text {
        text: String,
    },
    RenderStill {
        width: Option<u32>,
        height: Option<u32>,
    },
    Shutdown,
}

impl ControlCommand {
    pub fn into_input(self) -> Result<InputEvent, String> {
        match self {
            Self::MouseMove { x, y } => Ok(InputEvent::CursorMoved { x, y }),
            Self::MouseButton { button, pressed } => {
                let button = match button.as_str() {
                    "left" => 0,
                    "right" => 1,
                    "middle" => 2,
                    other => return Err(format!("unknown mouse button {other}")),
                };
                Ok(InputEvent::MouseInput { button, pressed })
            }
            Self::MouseWheel { lines } => Ok(InputEvent::MouseWheel { lines }),
            Self::Key { key, pressed } => Ok(InputEvent::KeyInput { key, pressed }),
            Self::Text { text } => Ok(InputEvent::TextInput { text }),
            Self::Status | Self::RenderStill { .. } | Self::Shutdown => {
                Err("control command is not an input event".into())
            }
        }
    }
}

pub struct ControlServer {
    listener: TcpListener,
    client: Option<std::net::TcpStream>,
    buffer: Vec<u8>,
    address: SocketAddr,
}

impl ControlServer {
    pub fn new(bind: SocketAddr) -> Result<(Self, SocketAddr), String> {
        let listener = TcpListener::bind(bind).map_err(|error| error.to_string())?;
        listener
            .set_nonblocking(true)
            .map_err(|error| error.to_string())?;
        let address = listener.local_addr().map_err(|error| error.to_string())?;
        Ok((
            Self {
                listener,
                client: None,
                buffer: Vec::new(),
                address,
            },
            address,
        ))
    }

    pub fn address(&self) -> SocketAddr {
        self.address
    }

    pub fn poll<F>(&mut self, mut handle: F) -> Result<(), String>
    where
        F: FnMut(ControlCommand) -> Result<Value, String>,
    {
        loop {
            match self.listener.accept() {
                Ok((stream, _)) => {
                    stream
                        .set_nonblocking(true)
                        .map_err(|error| error.to_string())?;
                    self.client = Some(stream);
                    self.buffer.clear();
                }
                Err(error) if error.kind() == std::io::ErrorKind::WouldBlock => break,
                Err(error) => return Err(error.to_string()),
            }
        }
        let Some(stream) = self.client.as_mut() else {
            return Ok(());
        };
        let mut chunk = [0; 4096];
        loop {
            match stream.read(&mut chunk) {
                Ok(0) => {
                    self.client = None;
                    self.buffer.clear();
                    return Ok(());
                }
                Ok(count) => {
                    self.buffer.extend_from_slice(&chunk[..count]);
                    if count < chunk.len() {
                        break;
                    }
                }
                Err(error) if error.kind() == std::io::ErrorKind::WouldBlock => break,
                Err(error) => return Err(error.to_string()),
            }
        }
        while let Some(index) = self.buffer.iter().position(|byte| *byte == b'\n') {
            let line = self.buffer.drain(..=index).collect::<Vec<_>>();
            let line = std::str::from_utf8(&line[..line.len().saturating_sub(1)])
                .map_err(|error| error.to_string())?;
            if line.trim().is_empty() {
                continue;
            }
            let command = serde_json::from_str::<ControlCommand>(line)
                .map_err(|error| format!("invalid control command: {error}"))?;
            let response = match handle(command) {
                Ok(value) => value,
                Err(error) => serde_json::json!({ "ok": false, "error": error }),
            };
            let mut payload = serde_json::to_vec(&response).map_err(|error| error.to_string())?;
            payload.push(b'\n');
            stream
                .write_all(&payload)
                .map_err(|error| error.to_string())?;
            stream.flush().map_err(|error| error.to_string())?;
        }
        Ok(())
    }
}
