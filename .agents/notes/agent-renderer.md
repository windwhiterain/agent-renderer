# agent-renderer

## Goal

`agent-renderer` is a GUI-oriented rendering library for three-dimensional editors. It accepts a render graph and GPU resources, renders the same graph to a realtime surface or an offscreen image, and makes no assumption about the editor's scene format.

Advanced offline rendering is outside this crate. An editor may export its own scene to Cycles through a separate path.

## Source boundary

The graph contract is informed by `windwhiterain/whiting` at `d3cbb8669386c9bc7382d15135634a4dfcfbacfa`, especially `crates/graphics`. The headless `whiting` renderer is not reused as a realtime backend because it recreates buffer and texture caches and reads pixels back on every render.

## First milestone

- A scene-independent render graph with clear and draw passes.
- Versioned buffer and texture resources with persistent GPU caches.
- A wgpu backend that renders to a caller-provided surface view without readback.
- An offscreen path that renders the same graph and returns PNG bytes.
- A realtime viewport example and a still-image example.

## Non-goals

- No scene schema or scene compiler.
- No shadow maps, PBR, or default post-processing.
- No Cycles integration.
- No RPC control plane in the first milestone.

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
