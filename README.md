# agent-renderer

A scene-independent rendering library for three-dimensional editor GUIs.

The same render graph can be executed realtime into a `wgpu::TextureView` or offline into PNG bytes. The editor owns its scene model; `agent-renderer` owns only rendering.

## Workspace

- `crates/agent-renderer-core`: graph, resources, validation, and public types.
- `crates/agent-renderer-wgpu`: persistent wgpu realtime and still backend.
- `crates/agent-renderer`: public facade and examples.

## Examples

```text
mbx run -p agent-renderer --example viewport
mbx run -p agent-renderer --example viewport -- --smoke
mbx run -p agent-renderer --example still
```

The viewport example renders a coloured cube with orbit and wheel camera controls. The still example renders the same graph offscreen and writes PNG bytes.
