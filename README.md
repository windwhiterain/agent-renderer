# agent-renderer

A scene-independent rendering library for three-dimensional editor GUIs.

The same render graph can be executed realtime into a `wgpu::TextureView` or offline into PNG bytes. The editor owns its scene model; `agent-renderer` owns only rendering.

## Workspace

- `crates/agent-renderer-core`: graph, resources, validation, and public types.
- `crates/agent-renderer-wgpu`: persistent wgpu realtime and still backend.
- `crates/agent-renderer-viewport`: shared winit window, surface, input, and render-loop runtime.
- `crates/agent-renderer-ipc`: binary process protocol, client, and renderer daemon.
- `crates/agent-renderer`: public facade and examples.

## Examples

```text
mbx run -p agent-renderer --example viewport
mbx run -p agent-renderer --example viewport -- --smoke
mbx run -p agent-renderer --example still
```

## Separate renderer process

```text
mbx run -p agent-renderer-ipc --bin agent-renderer-daemon -- 127.0.0.1:0
mbx run -p agent-renderer --example ipc_viewport -- 127.0.0.1:<port>
```

The daemon owns the winit window, surface, `WgpuRenderer`, and GPU caches. The client owns orbit/input policy and sends the same `Graph`, `Resources`, and per-frame uniform bytes used by the direct path. The daemon forwards raw input events to the client. Add `--smoke` to the client to render one still PNG through IPC and shut the daemon down.

The daemon also writes `.dev/agent-renderer-daemon.json` with its app and control endpoints. The project skill at `.agents/skills/window-event` can inject mouse, keyboard, and text events, query status, capture the current viewport, and shut the daemon down.

The viewport example renders a coloured cube with orbit and wheel camera controls. The still example renders the same graph offscreen and writes PNG bytes.

Structural resources are prepared with `WgpuRenderer::prepare`. Per-frame uniform data is written in place with `WgpuRenderer::update_uniform`, so the realtime path does not allocate or replace buffers each frame. GPU objects live only as long as their `WgpuRenderer` process; only backend-specific pipeline compilation data can optionally be persisted to disk.

The graph names vertex buffer slots, bind group layouts, uniform bindings, shader entry points, colour attachments, and depth attachments explicitly. The current backend supports single-sample raster draw and clear passes with uniform-buffer bind groups; it does not pretend to support storage buffers, sampled textures, or compute passes.
