#[path = "common/mod.rs"]
mod common;

use std::error::Error;
use std::io;
use std::sync::Arc;

use agent_renderer::{Graph, Resources, SurfaceTarget, WgpuRenderer};
use winit::application::ApplicationHandler;
use winit::dpi::LogicalSize;
use winit::event::{ElementState, MouseButton, MouseScrollDelta, WindowEvent};
use winit::event_loop::{ActiveEventLoop, EventLoop};
use winit::window::{Window, WindowAttributes, WindowId};

struct Viewport {
    renderer: WgpuRenderer,
    window: Option<Arc<Window>>,
    surface: Option<wgpu::Surface<'static>>,
    config: Option<wgpu::SurfaceConfiguration>,
    graph: Graph,
    resources: Resources,
    width: u32,
    height: u32,
    yaw: f32,
    pitch: f32,
    distance: f32,
    dragging: bool,
    cursor: Option<(f64, f64)>,
    smoke: bool,
}

impl Viewport {
    fn new(renderer: WgpuRenderer, smoke: bool) -> Result<Self, Box<dyn Error>> {
        let width = 960;
        let height = 720;
        let mut resources = common::resources(width, height, &[]);
        common::update_camera(&mut resources, 0.72, 0.42, 5.2, width, height);
        Ok(Self {
            renderer,
            window: None,
            surface: None,
            config: None,
            graph: common::graph(),
            resources,
            width,
            height,
            yaw: 0.72,
            pitch: 0.42,
            distance: 5.2,
            dragging: false,
            cursor: None,
            smoke,
        })
    }

    fn resize(&mut self, width: u32, height: u32) -> Result<(), Box<dyn Error>> {
        if width == 0 || height == 0 {
            return Ok(());
        }
        self.width = width;
        self.height = height;
        if let (Some(surface), Some(config)) = (self.surface.as_ref(), self.config.as_mut()) {
            config.width = width;
            config.height = height;
            surface.configure(self.renderer.device(), config);
        }
        self.resources.insert_texture(
            common::DEPTH,
            width,
            height,
            agent_renderer::TextureFormat::Depth32Float,
            agent_renderer::TextureUsage::RENDER_ATTACHMENT,
        );
        common::update_camera(
            &mut self.resources,
            self.yaw,
            self.pitch,
            self.distance,
            width,
            height,
        );
        Ok(())
    }

    fn draw(&mut self, event_loop: &ActiveEventLoop) -> Result<(), Box<dyn Error>> {
        let surface = self
            .surface
            .as_ref()
            .ok_or_else(|| io::Error::other("viewport surface is not ready"))?;
        let config = self
            .config
            .as_ref()
            .ok_or_else(|| io::Error::other("viewport configuration is not ready"))?;
        let frame = match surface.get_current_texture() {
            wgpu::CurrentSurfaceTexture::Success(frame)
            | wgpu::CurrentSurfaceTexture::Suboptimal(frame) => frame,
            wgpu::CurrentSurfaceTexture::Timeout | wgpu::CurrentSurfaceTexture::Occluded => {
                if self.smoke {
                    return Err(io::Error::other(
                        "surface did not provide a frame for smoke render",
                    )
                    .into());
                }
                return Ok(());
            }
            wgpu::CurrentSurfaceTexture::Outdated => {
                if let Some(config) = self.config.as_ref() {
                    surface.configure(self.renderer.device(), config);
                }
                if self.smoke {
                    return Err(io::Error::other(
                        "surface configuration was outdated for smoke render",
                    )
                    .into());
                }
                return Ok(());
            }
            wgpu::CurrentSurfaceTexture::Lost | wgpu::CurrentSurfaceTexture::Validation => {
                return Err(
                    io::Error::other("surface was lost or rejected its configuration").into(),
                );
            }
        };
        let view = frame
            .texture
            .create_view(&wgpu::TextureViewDescriptor::default());
        common::update_camera(
            &mut self.resources,
            self.yaw,
            self.pitch,
            self.distance,
            self.width,
            self.height,
        );
        self.renderer.render_surface(
            &self.graph,
            &self.resources,
            &SurfaceTarget {
                view: &view,
                format: config.format,
                width: self.width,
                height: self.height,
            },
        )?;
        self.renderer.queue().present(frame);
        if self.smoke {
            println!(
                "realtime frame rendered: {}x{} via {}",
                self.width,
                self.height,
                self.renderer.adapter().get_info().name
            );
            event_loop.exit();
        }
        Ok(())
    }
}

impl ApplicationHandler for Viewport {
    fn resumed(&mut self, event_loop: &ActiveEventLoop) {
        let created = (|| -> Result<(), Box<dyn Error>> {
            let window = Arc::new(
                event_loop.create_window(
                    WindowAttributes::default()
                        .with_title("agent-renderer viewport")
                        .with_inner_size(LogicalSize::new(self.width, self.height)),
                )?,
            );
            let size = window.inner_size();
            let surface = self.renderer.instance().create_surface(window.clone())?;
            let config = surface
                .get_default_config(self.renderer.adapter(), size.width, size.height)
                .ok_or_else(|| io::Error::other("surface has no default configuration"))?;
            surface.configure(self.renderer.device(), &config);
            self.surface = Some(surface);
            self.config = Some(config);
            self.window = Some(window);
            self.resize(size.width, size.height)?;
            if let Some(window) = self.window.as_ref() {
                window.request_redraw();
            }
            Ok(())
        })();
        if let Err(error) = created {
            eprintln!("could not create viewport: {error}");
            event_loop.exit();
        }
    }

    fn window_event(
        &mut self,
        event_loop: &ActiveEventLoop,
        window_id: WindowId,
        event: WindowEvent,
    ) {
        if self.window.as_ref().map(|window| window.id()) != Some(window_id) {
            return;
        }
        match event {
            WindowEvent::CloseRequested => event_loop.exit(),
            WindowEvent::Resized(size) => {
                if let Err(error) = self.resize(size.width, size.height) {
                    eprintln!("could not resize viewport: {error}");
                    event_loop.exit();
                }
            }
            WindowEvent::RedrawRequested => {
                if let Err(error) = self.draw(event_loop) {
                    eprintln!("could not render viewport: {error}");
                    event_loop.exit();
                }
            }
            WindowEvent::MouseInput { button, state, .. } => {
                if button == MouseButton::Left {
                    self.dragging = state == ElementState::Pressed;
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
                    MouseScrollDelta::LineDelta(_, lines) => lines,
                    MouseScrollDelta::PixelDelta(position) => position.y as f32 / 40.0,
                };
                self.distance = (self.distance * (1.0 - lines * 0.08)).clamp(1.5, 30.0);
            }
            _ => {}
        }
    }

    fn about_to_wait(&mut self, _event_loop: &ActiveEventLoop) {
        if !self.smoke {
            if let Some(window) = self.window.as_ref() {
                window.request_redraw();
            }
        }
    }
}

fn main() -> Result<(), Box<dyn Error>> {
    let smoke = std::env::args().any(|argument| argument == "--smoke");
    let event_loop = EventLoop::new()?;
    let renderer = pollster::block_on(WgpuRenderer::new())?;
    let mut viewport = Viewport::new(renderer, smoke)?;
    event_loop.run_app(&mut viewport)?;
    Ok(())
}
