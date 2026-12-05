"""Virtual window input and viewport capture for agent-renderer."""

from __future__ import annotations

import base64
import json
import socket
from pathlib import Path
from typing import Any

_DEFAULT_RENDEZVOUS = ".dev/agent-renderer-daemon.json"

__all__ = [
    "key",
    "mouse_button",
    "mouse_move",
    "mouse_wheel",
    "screenshot",
    "shutdown",
    "status",
    "text",
]


def _control_address(rendezvous: str) -> tuple[str, int]:
    data = json.loads(Path(rendezvous).read_text(encoding="utf-8"))
    host, port = data["control"].rsplit(":", 1)
    return host, int(port)


def _command(payload: dict[str, Any], rendezvous: str) -> dict[str, Any]:
    host, port = _control_address(rendezvous)
    with socket.create_connection((host, port)) as stream:
        stream.sendall(
            json.dumps(payload, separators=(",", ":")).encode("utf-8") + b"\n"
        )
        with stream.makefile("rb") as reader:
            line = reader.readline()
    if not line:
        raise RuntimeError("renderer control channel closed without a response")
    response = json.loads(line)
    if not response.get("ok"):
        raise RuntimeError(response.get("error", "renderer control command failed"))
    return response


def shutdown(rendezvous: str = _DEFAULT_RENDEZVOUS) -> dict[str, Any]:
    return _command({"command": "shutdown"}, rendezvous)


def status(rendezvous: str = _DEFAULT_RENDEZVOUS) -> dict[str, Any]:
    return _command({"command": "status"}, rendezvous)


def mouse_move(
    x: float,
    y: float,
    rendezvous: str = _DEFAULT_RENDEZVOUS,
) -> dict[str, Any]:
    return _command({"command": "mouse_move", "x": x, "y": y}, rendezvous)


def mouse_button(
    button: str,
    pressed: bool,
    rendezvous: str = _DEFAULT_RENDEZVOUS,
) -> dict[str, Any]:
    if button not in {"left", "right", "middle"}:
        raise ValueError("button must be left, right, or middle")
    return _command(
        {"command": "mouse_button", "button": button, "pressed": pressed},
        rendezvous,
    )


def mouse_wheel(
    lines: float,
    rendezvous: str = _DEFAULT_RENDEZVOUS,
) -> dict[str, Any]:
    return _command({"command": "mouse_wheel", "lines": lines}, rendezvous)


def key(
    key_name: str,
    pressed: bool = True,
    rendezvous: str = _DEFAULT_RENDEZVOUS,
) -> dict[str, Any]:
    return _command(
        {"command": "key", "key": key_name, "pressed": pressed},
        rendezvous,
    )


def text(
    value: str,
    rendezvous: str = _DEFAULT_RENDEZVOUS,
) -> dict[str, Any]:
    return _command({"command": "text", "text": value}, rendezvous)


def screenshot(
    path: str = ".dev/virtual-window.png",
    width: int | None = None,
    height: int | None = None,
    rendezvous: str = _DEFAULT_RENDEZVOUS,
) -> dict[str, Any]:
    response = _command(
        {
            "command": "render_still",
            "width": width,
            "height": height,
        },
        rendezvous,
    )
    png = base64.b64decode(response["png_base64"])
    output = Path(path)
    output.parent.mkdir(parents=True, exist_ok=True)
    output.write_bytes(png)
    return {
        "ok": True,
        "path": str(output),
        "width": response["width"],
        "height": response["height"],
        "bytes": len(png),
    }
