---
name: window-event
description: Simulate mouse, keyboard, and text input for an agent-renderer IPC viewport, inspect daemon status, and capture the current viewport as a PNG. Use this to validate GUI programs driven through the separate renderer process.
---

# Window events for agent validation

The renderer daemon writes `.dev/agent-renderer-daemon.json` by default. It contains the app and control endpoints. Every function below accepts an optional `rendezvous` path.

Start the daemon and app first:

```text
mbx run -p agent-renderer-ipc --bin agent-renderer-daemon -- 127.0.0.1:0
mbx run -p agent-renderer --example ipc_viewport -- <app-endpoint>
```

## Functions

- `status()` returns whether an app client is connected, the current viewport size, and protocol version.
- `shutdown()` asks the daemon to exit cleanly.
- `mouse_move(x, y)` moves the pointer.
- `mouse_button(button, pressed)` presses or releases `left`, `right`, or `middle`.
- `mouse_wheel(lines)` scrolls vertically.
- `key(key_name, pressed=True)` presses or releases a named key such as `Escape`.
- `text(value)` sends text input.
- `screenshot(path=".dev/virtual-window.png", width=None, height=None)` renders the current graph through the daemon and writes a PNG.

The daemon forwards these commands as the same `InputEvent` values used by real winit input. Camera and orbit policy remain in the downstream app.
