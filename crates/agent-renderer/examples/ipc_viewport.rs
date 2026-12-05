#[path = "common/mod.rs"]
mod common;

use std::error::Error;
use std::fs;
use std::net::SocketAddr;
use std::path::PathBuf;

use agent_renderer_ipc::{InputEvent, RendererClient, Response};

fn main() -> Result<(), Box<dyn Error>> {
    let mut arguments = std::env::args().skip(1);
    let address: SocketAddr = arguments
        .next()
        .ok_or_else(|| std::io::Error::other("usage: ipc_viewport <127.0.0.1:port> [--smoke]"))?
        .parse()?;
    let smoke = arguments.any(|argument| argument == "--smoke");
    let mut client = RendererClient::connect(address)?;
    let (mut width, mut height) = match client.hello("ipc-viewport")? {
        Response::Hello {
            protocol: _,
            version: _,
            adapter: _,
            width: hello_width,
            height: hello_height,
        } => (hello_width, hello_height),
        _ => return Err(std::io::Error::other("unexpected hello response").into()),
    };
    let graph = common::graph();
    let mut resources = common::resources(width, height);
    client.set_state(&graph, &resources)?;
    let mut yaw = 0.72;
    let mut pitch = 0.42;
    let mut distance = 5.2;
    let mut dragging = false;
    let mut cursor: Option<(f64, f64)> = None;
    let update_camera = |client: &mut RendererClient,
                         yaw: f32,
                         pitch: f32,
                         distance: f32,
                         width: u32,
                         height: u32|
     -> Result<(), Box<dyn Error>> {
        let camera = common::camera_bytes(yaw, pitch, distance, width, height);
        client.update_uniform(common::UNIFORM, &camera)?;
        Ok(())
    };
    update_camera(&mut client, yaw, pitch, distance, width, height)?;
    if smoke {
        let png = client.render_still(width, height)?;
        let output = PathBuf::from(".dev/ipc-still.png");
        if let Some(parent) = output.parent() {
            fs::create_dir_all(parent)?;
        }
        fs::write(&output, &png)?;
        println!("wrote {} bytes to {}", png.len(), output.display());
        client.shutdown()?;
        return Ok(());
    }
    loop {
        match client.read_event()? {
            InputEvent::Resized {
                width: new_width,
                height: new_height,
            } => {
                width = new_width;
                height = new_height;
                resources = common::resources(width, height);
                client.set_state(&graph, &resources)?;
                update_camera(&mut client, yaw, pitch, distance, width, height)?;
            }
            InputEvent::MouseInput { button, pressed } => {
                if button == 0 {
                    dragging = pressed;
                    if !dragging {
                        cursor = None;
                    }
                }
            }
            InputEvent::CursorMoved { x, y } => {
                if dragging {
                    if let Some((previous_x, previous_y)) = cursor {
                        yaw -= (x - previous_x) as f32 * 0.008;
                        pitch += (y - previous_y) as f32 * 0.008;
                        pitch = pitch.clamp(-1.45, 1.45);
                    }
                    cursor = Some((x, y));
                }
                update_camera(&mut client, yaw, pitch, distance, width, height)?;
            }
            InputEvent::MouseWheel { lines } => {
                distance = (distance * (1.0 - lines * 0.08)).clamp(1.5, 30.0);
                update_camera(&mut client, yaw, pitch, distance, width, height)?;
            }
            InputEvent::KeyInput { key, pressed } => {
                println!("key {key} pressed={pressed}");
                if key == "Escape" && pressed {
                    break;
                }
            }
            InputEvent::TextInput { text } => println!("text {text}"),
            InputEvent::CloseRequested => break,
        }
    }
    Ok(())
}
