#[path = "common/mod.rs"]
mod common;

use std::error::Error;
use std::fs;
use std::path::PathBuf;

use agent_renderer::WgpuRenderer;

fn main() -> Result<(), Box<dyn Error>> {
    let width = 800;
    let height = 600;
    let resources = common::resources(width, height);
    let graph = common::graph();
    let mut renderer = pollster::block_on(WgpuRenderer::new())?;
    renderer.prepare(&resources)?;
    let camera = common::camera_bytes(0.72, 0.42, 5.2, width, height);
    renderer.update_uniform(common::UNIFORM, &camera)?;
    let png = renderer.render_png(&graph, &resources, width, height)?;
    let output = std::env::args_os()
        .nth(1)
        .map(PathBuf::from)
        .unwrap_or_else(|| PathBuf::from("agent-renderer-still.png"));
    if let Some(parent) = output.parent() {
        fs::create_dir_all(parent)?;
    }
    fs::write(&output, &png)?;
    println!("wrote {} bytes to {}", png.len(), output.display());
    Ok(())
}
