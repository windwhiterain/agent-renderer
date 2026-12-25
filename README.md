# agent-renderer

**A rendering library for agents that rapidly build and iterate on GUI applications.**

`agent-renderer` is scene-independent. It gives a GUI application a realtime renderer, an offscreen image renderer, and an agent-facing control plane without deciding what the application's scene, camera, materials, or editing model look like.

The same render graph can run:

- directly inside the GUI process;
- in a long-lived renderer process driven over IPC;
- to a realtime window surface;
- to an offscreen PNG for agent inspection.

Advanced rendering, such as Cycles path tracing, stays outside this library. The editor owns its scene and may export it to a separate offline rendering path.

## Why agent-renderer

Agents iterate fastest when they can change a GUI, send input, capture the result, and compare it with the previous frame without restarting the renderer or rebuilding the application.

`agent-renderer` provides that loop:

```text
agent edits graph/resources
        │
        ▼
app process ── IPC ──► renderer process
    │                      │
    │                      ├── persistent GPU caches
    │                      ├── realtime surface
    │                      └── offscreen PNG
    │
    └── receives real or virtual window events
```

The renderer process can stay alive while the app, scene, graph, and resources change. The project skill can inject mouse, keyboard, and text input and capture screenshots, so an agent can validate GUI behavior through real rendered frames.

## Features

### Scene-independent render graph

The graph describes rendering work, not a scene format:

- ordered clear and draw passes;
- explicit vertex buffer slots and layouts;
- explicit bind group layouts and buffer bindings (uniform or storage);
- explicit shader entry points;
- multiple colour attachments;
- depth attachments;
- explicit vertex, index, and instance counts.

There is no built-in scene, mesh, material, light, camera, or orbit model. A camera is ordinary uniform data supplied by the downstream application.

### One graph, realtime and still output

The same `Graph` and `Resources` can be rendered:

```rust
renderer.render_surface(&graph, &resources, surface_target)?;
renderer.render_png(&graph, &resources, width, height)?;
```

Realtime rendering does not read pixels back. Still rendering reads the image back only when requested.

### Persistent GPU resources

Structural resources are prepared explicitly:

```rust
renderer.prepare(&resources)?;
```

Per-frame data is updated in place:

```rust
renderer.update_uniform(uniform_id, &camera_matrix_bytes)?;
```

The backend retains buffers, textures, pipelines, and bind groups across frames. Pipeline changes invalidate only the affected cached objects.

### Direct and process modes share the same core

Both modes use the same:

- graph validation;
- resource model;
- wgpu backend;
- pipeline and bind group caches;
- uniform update path;
- realtime renderer;
- still renderer.

The process mode adds IPC and a daemon, not a second rendering implementation.

### Agent-facing virtual window events

The project skill at `.agents/skills/window-event` can:

- query daemon status;
- move the mouse;
- press and release mouse buttons;
- send wheel input;
- press and release keys;
- send text;
- capture the current viewport as a PNG;
- shut the daemon down.

Virtual events are forwarded as the same `InputEvent` values as real winit input, so the downstream app cannot accidentally depend on OS-level automation.

## Quick start

### Build

```text
mbx build --workspace --bins --examples
```

### Direct viewport

```text
mbx run -p agent-renderer --example viewport
```

The example owns orbit and wheel camera policy. The renderer only receives graph, resources, and uniform bytes.

One-frame smoke run:

```text
mbx run -p agent-renderer --example viewport -- --smoke
```

### Offscreen PNG

```text
mbx run -p agent-renderer --example still -- .dev/still.png
```

### Separate renderer process

Start the daemon:

```text
mbx run -p agent-renderer-ipc --bin agent-renderer-daemon -- 127.0.0.1:0
```

It prints the app and control endpoints and writes:

```text
.dev/agent-renderer-daemon.json
```

Start the downstream app with the app endpoint:

```text
mbx run -p agent-renderer --example ipc_viewport -- 127.0.0.1:<app-port>
```

The daemon owns the winit window, surface, `WgpuRenderer`, and GPU caches. The app owns input policy and camera state.

Automated IPC smoke run:

```text
mbx run -p agent-renderer --example ipc_viewport -- 127.0.0.1:<app-port> --smoke
```

## Agent iteration loop

A typical agent-driven GUI iteration looks like this:

1. Start the renderer daemon once.
2. Start or restart the downstream app as needed.
3. Build a `Graph` and `Resources` in the app.
4. Send structural changes over IPC.
5. Inject input through the `window-event` skill.
6. Capture the viewport with `screenshot()`.
7. Inspect the PNG and continue editing.

The daemon does not need to restart when the app changes its scene or graph. GPU objects are recreated only when the process or device is recreated; backend-specific pipeline compilation caches may optionally be persisted later.

## Minimal direct API

```rust
use agent_renderer::WgpuRenderer;

let mut renderer = pollster::block_on(WgpuRenderer::new())?;
renderer.prepare(&resources)?;
renderer.update_uniform(uniform_id, &camera_matrix_bytes)?;
renderer.render_surface(&graph, &resources, &surface_target)?;
```

The `surface_target` is supplied by the GUI host. The renderer does not own input, camera, window policy, or scene state.

## Project layout

| crate | responsibility |
| --- | --- |
| `agent-renderer-core` | graph, resources, validation, public types |
| `agent-renderer-wgpu` | persistent wgpu realtime and still backend |
| `agent-renderer-viewport` | shared winit window, surface, input, and render-loop runtime |
| `agent-renderer-ipc` | binary app protocol, client, daemon, virtual-event control server |
| `agent-renderer` | public facade and examples |

## Current rendering scope

The first backend intentionally implements a focused editor-oriented subset:

- single-sample raster clear and draw passes;
- uniform- and storage-buffer bind groups (read-only storage is visible to the vertex stage when the adapter has `VERTEX_STORAGE`);
- multiple colour attachments;
- `Depth32Float`;
- RGBA8 colour targets;
- explicit vertex, index, and instance data.

It does not advertise sampled textures, compute passes, shadow maps, PBR, or a default post-processing stack. Those belong in explicit future graph features or in a separate offline renderer.

## Verification

```text
mbx build --workspace --bins --examples
mbx fmt --check
mbx run -p agent-renderer --example viewport -- --smoke
mbx run -p agent-renderer --example still -- .dev/still.png
```

For the process and skill path, start the daemon and app, then call the `window-event` skill functions. The skill can capture before/after screenshots so an agent can verify that input changed the rendered GUI.

## License

MIT.
