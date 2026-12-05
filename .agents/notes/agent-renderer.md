# agent-renderer

## Goal

`agent-renderer` is a GUI-oriented rendering library for three-dimensional editors. It accepts a render graph and GPU resources, renders the same graph to a realtime surface or an offscreen image, and makes no assumption about the editor's scene format.

Advanced offline rendering is outside this crate. An editor may export its own scene to Cycles through a separate path.

## Source boundary

The graph contract is informed by `windwhiterain/whiting` at `d3cbb8669386c9bc7382d15135634a4dfcfbacfa`, especially `crates/graphics`. The headless `whiting` renderer is not reused as a realtime backend because it recreates buffer and texture caches and reads pixels back on every render.

## Explicit graph contract

The API audit found hidden fixed slots and targets. The graph now declares vertex buffer slots and layouts, bind group layouts and uniform bindings, shader entry points, colour attachments, depth attachments, and draw counts explicitly. The demo uses `vertex_main` / `fragment_main`, `group(1) binding(3)`, and two colour attachments to prove those values are not hardcoded.

Unsupported or incomplete capabilities were removed rather than advertised: storage buffers, sampled textures, the broken dedicated instance-buffer field, and configurable sample count. Instancing remains available through explicit vertex layouts with `VertexStepMode::Instance`.

The IPC protocol version was raised to `2` because the serialized graph shape changed, then to `3` when keyboard and text input events were added.

## Process mode

The direct and IPC paths share `agent-renderer-viewport`, `WgpuRenderer`, graph validation, resource caches, uniform updates, bind group caches, and still rendering. The IPC daemon owns the window and surface; the client owns input policy and camera state. Raw input events flow from daemon to client, and uniform bytes flow from client to daemon.

Cross-process HWND transfer was rejected because it violates the `raw-window-handle` safety contract. No unsafe surface path was added.

## First milestone

- A scene-independent render graph with clear and draw passes.
- Versioned buffer and texture resources with persistent GPU caches.
- A wgpu backend that renders to a caller-provided surface view without readback.
- An offscreen path that renders the same graph and returns PNG bytes.
- A realtime viewport example and a still-image example.

## Cache lifetime

- GPU buffers, textures, pipelines, and bind groups are process-local and die with the `wgpu::Device`.
- The renderer keeps those objects alive across frames and reuses them until their graph or resource version changes.
- Bind groups are keyed by pipeline generation and uniform buffer, so pipeline changes invalidate them without rebuilding them every frame.
- A disk cache may persist only backend/driver-specific pipeline compilation data. It must be keyed by backend, adapter, driver, and wgpu version, and a miss or invalid blob is a normal fallback.

## Non-goals

- No scene schema or scene compiler.
- No shadow maps, PBR, or default post-processing.
- No Cycles integration.
- No RPC control plane in the first milestone.
- No disk pipeline cache in the first milestone.
- No shared-memory transport in the first IPC milestone; local TCP with length-prefixed postcard messages is the initial protocol.

## Verification

- `mbx build`
- `mbx build --examples`
- `mbx fmt --check`
- `mbx run -p agent-renderer --example still -- .dev/still.png`
- `mbx run -p agent-renderer --example viewport -- --smoke`

Observed on 2026-12-05:

- Still PNG: `800x600`, `20669` bytes, SHA-256 `272278344e1aff5f6427c4014205b3e90ae6711737d9288768eeb64023944d0c`, with non-uniform pixel content.
- Realtime: one real winit frame at `1680x1260` on `NVIDIA GeForce RTX 3060 Laptop GPU`.
- No `unwrap`, `expect`, `panic!`, `unreachable!`, `todo!`, or `unimplemented!` calls in `crates/`.
- After the uniform/bind-group optimization, the still PNG remained byte-identical: `800x600`, `20669` bytes, the same SHA-256, and the realtime smoke frame still rendered on the RTX 3060.
- IPC smoke: daemon listened on `127.0.0.1:65455`; the client completed `Hello`, `SetState`, `UpdateUniform`, `RenderStill`, and `Shutdown`. The returned PNG was `1680x1260`, `64507` bytes, SHA-256 `66ac6c74c6261f0717a4e31e944292ae4ebe222b5fcb912314c03e8fff927a8a`, with non-uniform pixels.
- Explicit-graph verification: direct and IPC still outputs remained byte-identical to the previous verified PNGs while using non-default shader entry points, `group(1) binding(3)`, and two colour attachments.
- Virtual-event verification: the project skill connected to the daemon control endpoint, injected a mouse drag, wheel, key, and text events, and captured two viewport PNGs. The before hash was `66ac6c74c6261f0717a4e31e944292ae4ebe222b5fcb912314c03e8fff927a8a`; the after hash was `b340ea7a289b9c0d5ce14f3f9e810edb04c4fd0340c20156f878a85af200b7b4`. The app printed the key and text events, and skill `shutdown()` exited the daemon cleanly.
