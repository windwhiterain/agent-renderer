use std::net::{SocketAddr, TcpStream};

use crate::protocol::{Command, InputEvent, ProtocolError, Response, read_message, write_message};
use agent_renderer::{BufferId, Graph, Resources, TextureId};

pub struct RendererClient {
    stream: TcpStream,
}

impl RendererClient {
    pub fn connect(address: SocketAddr) -> Result<Self, ProtocolError> {
        Ok(Self {
            stream: TcpStream::connect(address)?,
        })
    }

    pub fn hello(&mut self, client: &str) -> Result<Response, ProtocolError> {
        write_message(
            &mut self.stream,
            &Command::Hello {
                client: client.to_owned(),
            },
        )?;
        self.response()
    }

    pub fn set_state(&mut self, graph: &Graph, resources: &Resources) -> Result<(), ProtocolError> {
        write_message(
            &mut self.stream,
            &Command::SetState {
                graph: graph.clone(),
                resources: resources.clone(),
            },
        )?;
        expect_ok(self.response()?)
    }

    pub fn update_uniform(&mut self, buffer: BufferId, bytes: &[u8]) -> Result<(), ProtocolError> {
        write_message(
            &mut self.stream,
            &Command::UpdateUniform {
                buffer,
                bytes: bytes.to_vec(),
            },
        )
    }

    pub fn read_texture(
        &mut self,
        texture: TextureId,
        x: u32,
        y: u32,
        width: u32,
        height: u32,
    ) -> Result<(u32, u32, Vec<u8>), ProtocolError> {
        write_message(
            &mut self.stream,
            &Command::ReadTexture {
                texture,
                x,
                y,
                width,
                height,
            },
        )?;
        match self.response()? {
            Response::Texels {
                width,
                height,
                bytes,
            } => Ok((width, height, bytes)),
            Response::Error(message) => Err(ProtocolError::Remote(message)),
            _ => Err(ProtocolError::Decode(
                "unexpected texture-read response".into(),
            )),
        }
    }

    pub fn render_still(&mut self, width: u32, height: u32) -> Result<Vec<u8>, ProtocolError> {
        write_message(&mut self.stream, &Command::RenderStill { width, height })?;
        match self.response()? {
            Response::Png(bytes) => Ok(bytes),
            Response::Error(message) => Err(ProtocolError::Remote(message)),
            _ => Err(ProtocolError::Decode(
                "unexpected render-still response".into(),
            )),
        }
    }

    pub fn shutdown(&mut self) -> Result<(), ProtocolError> {
        write_message(&mut self.stream, &Command::Shutdown)?;
        expect_ok(self.response()?)
    }

    pub fn read_event(&mut self) -> Result<InputEvent, ProtocolError> {
        read_message(&mut self.stream)
    }

    fn response(&mut self) -> Result<Response, ProtocolError> {
        read_message(&mut self.stream)
    }
}

fn expect_ok(response: Response) -> Result<(), ProtocolError> {
    match response {
        Response::Ok => Ok(()),
        Response::Error(message) => Err(ProtocolError::Remote(message)),
        _ => Err(ProtocolError::Decode("unexpected response".into())),
    }
}
