//! Length-prefixed binary protocol for a separate renderer process.

mod client;
mod protocol;

pub use client::RendererClient;
pub use protocol::{Command, InputEvent, PROTOCOL_VERSION, Response, read_message, write_message};
