import argparse
import json
import os
import sys
from urllib.parse import urlparse

from playwright.sync_api import TimeoutError as PlaywrightTimeout


def browser_options(description, *, local_server=False):
    parser = argparse.ArgumentParser(description=description)
    if not local_server:
        parser.add_argument("--url", default="http://localhost:5173")
    parser.add_argument("--channel", default="chrome")
    parser.add_argument("--headless", action="store_true", help="Run Chrome without a visible window")
    args = parser.parse_args()
    if not local_server and urlparse(args.url).scheme not in ("http", "https"):
        parser.error("--url must use HTTP or HTTPS")
    return args


def launch(playwright, options, *, capture_frames=False):
    flags = []
    if options.headless and sys.platform == "linux":
        # GitHub-hosted Linux runners use SwiftShader for WebGPU.
        flags = [
            "--enable-unsafe-webgpu",
            "--enable-unsafe-swiftshader",
            "--use-angle=swiftshader",
        ]
        if capture_frames:
            # The compositor needs Vulkan to share the WebGPU canvas on Linux.
            # https://issues.chromium.org/issues/575926500
            flags.extend(["--use-vulkan=swiftshader", "--enable-features=Vulkan"])
        else:
            flags.append("--use-webgpu-adapter=swiftshader")
    return playwright.chromium.launch(
        channel=options.channel, headless=options.headless, args=flags,
        executable_path=os.environ.get("CHROME_BIN"),
    )


def start(page, url, *, before_join=None):
    messages = []
    wasm = []
    page.on("websocket", lambda ws: ws.on("framereceived", lambda frame: messages.append(json.loads(frame))))
    page.on("response", lambda response: wasm.append(response.status) if response.url.endswith("/world-display.wasm") else None)
    page.goto(url, wait_until="domcontentloaded")
    try:
        page.wait_for_function("!document.getElementById('player').disabled", timeout=45000)
    except PlaywrightTimeout as exc:
        raise AssertionError(f"Client startup failed: {page.locator('#status').inner_text()}") from exc
    assert wasm == [200], f"WebAssembly response: {wasm}"
    assert "WebGPU ready" in page.locator("#status").inner_text()
    if before_join:
        before_join()
    page.get_by_role("button", name="Join as player").click()
    page.locator("#combat").wait_for(state="visible", timeout=15000)
    page.wait_for_function("document.getElementById('metrics').textContent.includes('Position')")
    player_id = next(m["npc_id"] for m in messages if m["type"] == "joined")
    return messages, player_id
