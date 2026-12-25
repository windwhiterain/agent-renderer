use std::error::Error;
use std::fs;
use std::io::{Read, Write};
use std::net::{SocketAddr, TcpListener};
use std::path::PathBuf;

use agent_renderer::{Graph, RenderError, Resources, TextureId, WgpuRenderer};
use agent_renderer_ipc::{
    Command, ControlCommand, ControlServer, InputEvent, PROTOCOL_VERSION, Response, write_message,
};
use agent_renderer_viewport::{ViewportApp, run_viewport};
use base64::Engine;
use serde::Serialize;
use winit::event::{ElementState, MouseButton, MouseScrollDelta, WindowEvent};

#[derive(Serialize)]
struct DaemonEndpoints {
    pid: u32,
    app: SocketAddr,
    control: SocketAddr,
    protocol: u32,
}

struct IpcApp {
    listener: TcpListener,
    control: ControlServer,
    client: Option<std::net::TcpStream>,
    read_buffer: Vec<u8>,
    read_offset: usize,
    graph: Graph,
    resources: Resources,
    width: u32,
    height: u32,
    pending_read: Option<(TextureId, u32, u32, u32, u32)>,
    exit: bool,
}

impl IpcApp {
    fn new(bind: SocketAddr) -> Result<(Self, DaemonEndpoints), Box<dyn Error>> {
        let listener = TcpListener::bind(bind)?;
        listener.set_nonblocking(true)?;
        let address = listener.local_addr()?;
        let (control, control_address) = ControlServer::new(SocketAddr::from(([127, 0, 0, 1], 0)))?;
        let endpoints = DaemonEndpoints {
            pid: std::process::id(),
            app: address,
            control: control_address,
            protocol: PROTOCOL_VERSION,
        };
        Ok((
            Self {
                listener,
                control,
                client: None,
                read_buffer: Vec::new(),
                read_offset: 0,
                graph: Graph::default(),
                resources: Resources::default(),
                width: 960,
                height: 720,
                pending_read: None,
                exit: false,
            },
            endpoints,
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
            Command::ReadTexture {
                texture,
                x,
                y,
                width,
                height,
            } => {
                self.pending_read = Some((texture, x, y, width, height));
                Ok(())
            }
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

    fn poll_control(&mut self, renderer: &mut WgpuRenderer) -> Result<(), RenderError> {
        let IpcApp {
            control,
            client,
            graph,
            resources,
            width,
            height,
            exit,
            ..
        } = self;
        control
            .poll(|command| match command {
                ControlCommand::Status => Ok(serde_json::json!({
                    "ok": true,
                    "app_connected": client.is_some(),
                    "width": *width,
                    "height": *height,
                    "protocol": PROTOCOL_VERSION,
                })),
                ControlCommand::Shutdown => {
                    *exit = true;
                    Ok(serde_json::json!({ "ok": true }))
                }
                ControlCommand::RenderStill {
                    width: requested_width,
                    height: requested_height,
                } => {
                    let still_width = requested_width.unwrap_or(*width);
                    let still_height = requested_height.unwrap_or(*height);
                    let png = renderer
                        .render_png(graph, resources, still_width, still_height)
                        .map_err(|error| error.to_string())?;
                    let encoded = base64::engine::general_purpose::STANDARD.encode(png);
                    Ok(serde_json::json!({
                        "ok": true,
                        "width": still_width,
                        "height": still_height,
                        "png_base64": encoded,
                    }))
                }
                command => {
                    let event = command.into_input()?;
                    let stream = client
                        .as_mut()
                        .ok_or_else(|| "no app client is connected".to_owned())?;
                    write_message(stream, &event).map_err(|error| error.to_string())?;
                    Ok(serde_json::json!({ "ok": true }))
                }
            })
            .map_err(|error| RenderError::Backend(error))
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
            WindowEvent::KeyboardInput { event, .. } => InputEvent::KeyInput {
                key: format!("{:?}", event.logical_key),
                pressed: event.state == ElementState::Pressed,
            },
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
        self.poll_commands(renderer)?;
        self.poll_control(renderer)
    }

    fn after_render(
        &mut self,
        renderer: &mut WgpuRenderer,
        _width: u32,
        _height: u32,
    ) -> Result<(), RenderError> {
        let Some((texture, x, y, width, height)) = self.pending_read.take() else {
            return Ok(());
        };
        let response = match renderer.read_texture(texture, x, y, width, height) {
            Ok(bytes) => Response::Texels {
                width,
                height,
                bytes,
            },
            Err(error) => Response::Error(error.to_string()),
        };
        self.send_response(&response).map_err(RenderError::Backend)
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

fn write_rendezvous(path: &PathBuf, endpoints: &DaemonEndpoints) -> Result<(), Box<dyn Error>> {
    if let Some(parent) = path
        .parent()
        .filter(|parent| !parent.as_os_str().is_empty())
    {
        fs::create_dir_all(parent)?;
    }
    let data = serde_json::to_vec_pretty(endpoints)?;
    fs::write(path, data)?;
    Ok(())
}

fn main() -> Result<(), Box<dyn Error>> {
    let mut arguments = std::env::args().skip(1);
    let bind = arguments
        .next()
        .map(|value| value.parse::<SocketAddr>())
        .transpose()?
        .unwrap_or_else(|| SocketAddr::from(([127, 0, 0, 1], 0)));
    let rendezvous = PathBuf::from(
        arguments
            .next()
            .unwrap_or_else(|| ".dev/agent-renderer-daemon.json".to_owned()),
    );
    let renderer = pollster::block_on(WgpuRenderer::new())?;
    let (app, endpoints) = IpcApp::new(bind)?;
    write_rendezvous(&rendezvous, &endpoints)?;
    println!("READY {} {}", endpoints.app, endpoints.control);
    std::io::stdout().flush()?;
    let result = run_viewport(renderer, app, false);
    let _ = fs::remove_file(&rendezvous);
    result
}
