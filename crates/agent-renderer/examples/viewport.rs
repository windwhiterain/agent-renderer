#[path = "common/mod.rs"]
mod common;

use std::error::Error;

use agent_renderer::{Graph, RenderError, Resources, WgpuRenderer};
use agent_renderer_viewport::{ViewportApp, run_viewport};
use winit::event::{ElementState, MouseButton, MouseScrollDelta, WindowEvent};

struct DemoApp {
    graph: Graph,
    resources: Resources,
    width: u32,
    height: u32,
    yaw: f32,
    pitch: f32,
    distance: f32,
    dragging: bool,
    cursor: Option<(f64, f64)>,
}

impl DemoApp {
    fn new() -> Self {
        let width = 960;
        let height = 720;
        Self {
            graph: common::graph(),
            resources: common::resources(width, height),
            width,
            height,
            yaw: 0.72,
            pitch: 0.42,
            distance: 5.2,
            dragging: false,
            cursor: None,
        }
    }
}

impl ViewportApp for DemoApp {
    fn graph(&self) -> &Graph {
        &self.graph
    }

    fn resources(&self) -> &Resources {
        &self.resources
    }

    fn on_resize(&mut self, width: u32, height: u32) -> Result<(), RenderError> {
        self.width = width;
        self.height = height;
        self.resources.insert_texture(
            common::DEPTH,
            width,
            height,
            agent_renderer::TextureFormat::Depth32Float,
            agent_renderer::TextureUsage::RENDER_ATTACHMENT,
        );
        Ok(())
    }

    fn on_event(&mut self, event: &WindowEvent) {
        match event {
            WindowEvent::MouseInput { button, state, .. } => {
                if *button == MouseButton::Left {
                    self.dragging = *state == ElementState::Pressed;
                    if !self.dragging {
                        self.cursor = None;
                    }
                }
            }
            WindowEvent::CursorMoved { position, .. } => {
                if self.dragging {
                    if let Some((previous_x, previous_y)) = self.cursor {
                        self.yaw -= (position.x - previous_x) as f32 * 0.008;
                        self.pitch += (position.y - previous_y) as f32 * 0.008;
                        self.pitch = self.pitch.clamp(-1.45, 1.45);
                    }
                    self.cursor = Some((position.x, position.y));
                }
            }
            WindowEvent::MouseWheel { delta, .. } => {
                let lines = match delta {
                    MouseScrollDelta::LineDelta(_, lines) => *lines,
                    MouseScrollDelta::PixelDelta(position) => position.y as f32 / 40.0,
                };
                self.distance = (self.distance * (1.0 - lines * 0.08)).clamp(1.5, 30.0);
            }
            _ => {}
        }
    }

    fn before_render(
        &mut self,
        renderer: &mut WgpuRenderer,
        width: u32,
        height: u32,
    ) -> Result<(), RenderError> {
        let camera = common::camera_bytes(self.yaw, self.pitch, self.distance, width, height);
        renderer.update_uniform(common::UNIFORM, &camera)
    }
}

fn main() -> Result<(), Box<dyn Error>> {
    let smoke = std::env::args().any(|argument| argument == "--smoke");
    let renderer = pollster::block_on(WgpuRenderer::new())?;
    run_viewport(renderer, DemoApp::new(), smoke)
}
