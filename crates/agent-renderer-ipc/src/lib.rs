//! Length-prefixed binary protocol for a separate renderer process.

mod client;
mod control;
mod protocol;

pub use client::RendererClient;
pub use control::{ControlCommand, ControlServer};
pub use protocol::{Command, InputEvent, PROTOCOL_VERSION, Response, read_message, write_message};
