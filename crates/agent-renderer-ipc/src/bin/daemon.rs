use std::error::Error;
use std::io::{Read, Write};
use std::net::{SocketAddr, TcpListener};

use agent_renderer::{Graph, RenderError, Resources, WgpuRenderer};
use agent_renderer_ipc::{Command, InputEvent, PROTOCOL_VERSION, Response, write_message};
use agent_renderer_viewport::{ViewportApp, run_viewport};
use winit::event::{ElementState, MouseButton, MouseScrollDelta, WindowEvent};

struct IpcApp {
    listener: TcpListener,
    client: Option<std::net::TcpStream>,
    read_buffer: Vec<u8>,
    read_offset: usize,
    graph: Graph,
    resources: Resources,
    width: u32,
    height: u32,
    exit: bool,
}

impl IpcApp {
    fn new(bind: SocketAddr) -> Result<(Self, SocketAddr), Box<dyn Error>> {
        let listener = TcpListener::bind(bind)?;
        listener.set_nonblocking(true)?;
        let address = listener.local_addr()?;
        Ok((
            Self {
                listener,
                client: None,
                read_buffer: Vec::new(),
                read_offset: 0,
                graph: Graph::default(),
                resources: Resources::default(),
                width: 960,
                height: 720,
                exit: false,
            },
            address,
        ))
    }

    fn poll_commands(&mut self, renderer: &mut WgpuRenderer) -> Result<(), RenderError> {
        loop {
            match self.listener.accept() {
                Ok((stream, _)) => {
                    stream
                        .set_nonblocking(true)
                        .map_err(|error| RenderError::Backend(error.to_string()))?;
                    self.client = Some(stream);
                    self.read_buffer.clear();
                    self.read_offset = 0;
                }
                Err(error) if error.kind() == std::io::ErrorKind::WouldBlock => break,
                Err(error) => return Err(RenderError::Backend(error.to_string())),
            }
        }
        let Some(stream) = self.client.as_mut() else {
            return Ok(());
        };
        let mut chunk = [0; 8192];
        loop {
            match stream.read(&mut chunk) {
                Ok(0) => {
                    self.client = None;
                    self.read_buffer.clear();
                    self.read_offset = 0;
                    return Ok(());
                }
                Ok(count) => {
                    self.read_buffer.extend_from_slice(&chunk[..count]);
                    if count < chunk.len() {
                        break;
                    }
                }
                Err(error) if error.kind() == std::io::ErrorKind::WouldBlock => break,
                Err(error) => return Err(RenderError::Backend(error.to_string())),
            }
        }
        while self.read_offset.saturating_add(4) <= self.read_buffer.len() {
            let start = self.read_offset;
            let length_bytes = [
                self.read_buffer[start],
                self.read_buffer[start + 1],
                self.read_buffer[start + 2],
                self.read_buffer[start + 3],
            ];
            let length = u32::from_be_bytes(length_bytes) as usize;
            let end = start
                .checked_add(4)
                .and_then(|value| value.checked_add(length))
                .ok_or_else(|| RenderError::Backend("IPC frame length overflows".into()))?;
            if end > self.read_buffer.len() {
                break;
            }
            let command = postcard::from_bytes(&self.read_buffer[start + 4..end])
                .map_err(|error| RenderError::Backend(format!("invalid IPC command: {error}")))?;
            if let Err(error) = self.handle_command(command, renderer) {
                self.send_response(&Response::Error(error.to_string()))
                    .map_err(|error| RenderError::Backend(error.to_string()))?;
            }
            self.read_offset = end;
        }
        if self.read_offset > 0 {
            self.read_buffer.drain(..self.read_offset);
            self.read_offset = 0;
        }
        Ok(())
    }

    fn handle_command(
        &mut self,
        command: Command,
        renderer: &mut WgpuRenderer,
    ) -> Result<(), String> {
        match command {
            Command::Hello { .. } => self.send_response(&Response::Hello {
                protocol: PROTOCOL_VERSION,
                version: env!("CARGO_PKG_VERSION").to_owned(),
                adapter: renderer.adapter().get_info().name,
                width: self.width,
                height: self.height,
            }),
            Command::SetState { graph, resources } => {
                graph
                    .validate(&resources)
                    .map_err(|error| error.to_string())?;
                renderer
                    .prepare(&resources)
                    .map_err(|error| error.to_string())?;
                self.graph = graph;
                self.resources = resources;
                self.send_response(&Response::Ok)
            }
            Command::UpdateUniform { buffer, bytes } => renderer
                .update_uniform(buffer, &bytes)
                .map_err(|error| error.to_string()),
            Command::RenderStill { width, height } => {
                let png = renderer
                    .render_png(&self.graph, &self.resources, width, height)
                    .map_err(|error| error.to_string())?;
                self.send_response(&Response::Png(png))
            }
            Command::Shutdown => {
                self.send_response(&Response::Ok)?;
                self.exit = true;
                Ok(())
            }
        }
    }

    fn send_response(&mut self, response: &Response) -> Result<(), String> {
        let Some(stream) = self.client.as_mut() else {
            return Ok(());
        };
        write_message(stream, response).map_err(|error| error.to_string())
    }
}

impl ViewportApp for IpcApp {
    fn graph(&self) -> &Graph {
        &self.graph
    }

    fn resources(&self) -> &Resources {
        &self.resources
    }

    fn ready(&self) -> bool {
        !self.graph.passes.is_empty()
    }

    fn on_resize(&mut self, width: u32, height: u32) -> Result<(), RenderError> {
        self.width = width;
        self.height = height;
        self.send_input(InputEvent::Resized { width, height })
            .map_err(|error| RenderError::Backend(error))
    }

    fn on_event(&mut self, event: &WindowEvent) {
        let input = match event {
            WindowEvent::MouseInput { button, state, .. } => {
                let button = match button {
                    MouseButton::Left => 0,
                    MouseButton::Right => 1,
                    MouseButton::Middle => 2,
                    _ => return,
                };
                InputEvent::MouseInput {
                    button,
                    pressed: *state == ElementState::Pressed,
                }
            }
            WindowEvent::CursorMoved { position, .. } => InputEvent::CursorMoved {
                x: position.x,
                y: position.y,
            },
            WindowEvent::MouseWheel { delta, .. } => {
                let lines = match delta {
                    MouseScrollDelta::LineDelta(_, lines) => *lines,
                    MouseScrollDelta::PixelDelta(position) => position.y as f32 / 40.0,
                };
                InputEvent::MouseWheel { lines }
            }
            WindowEvent::CloseRequested => InputEvent::CloseRequested,
            _ => return,
        };
        if let Err(error) = self.send_input(input) {
            eprintln!("could not forward input event: {error}");
        }
    }

    fn before_render(
        &mut self,
        renderer: &mut WgpuRenderer,
        _width: u32,
        _height: u32,
    ) -> Result<(), RenderError> {
        self.poll_commands(renderer)
    }

    fn should_exit(&self) -> bool {
        self.exit
    }
}

impl IpcApp {
    fn send_input(&mut self, event: InputEvent) -> Result<(), String> {
        let Some(stream) = self.client.as_mut() else {
            return Ok(());
        };
        write_message(stream, &event).map_err(|error| error.to_string())
    }
}

fn main() -> Result<(), Box<dyn Error>> {
    let bind = std::env::args()
        .nth(1)
        .map(|value| value.parse::<SocketAddr>())
        .transpose()?
        .unwrap_or_else(|| SocketAddr::from(([127, 0, 0, 1], 0)));
    let renderer = pollster::block_on(WgpuRenderer::new())?;
    let (app, address) = IpcApp::new(bind)?;
    println!("READY {address}");
    std::io::stdout().flush()?;
    run_viewport(renderer, app, false)
}
