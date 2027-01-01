"""Exercise the real running Heavens client and server using a desktop browser.

Requires Python Playwright and installed Chrome. No mocked services.
"""
import json
from pathlib import Path
import tomllib

from playwright.sync_api import sync_playwright
from browser_common import browser_options, launch, start
from browser_multiplayer import wait_for


def check_webgpu(page):
    adapter = page.evaluate("""async () => {
        const adapter = await navigator.gpu.requestAdapter();
        const device = await adapter.requestDevice();
        const buffer = device.createBuffer({
            size: 4, usage: GPUBufferUsage.COPY_DST | GPUBufferUsage.MAP_READ
        });
        try {
            device.queue.writeBuffer(buffer, 0, new Uint32Array([42]));
            await buffer.mapAsync(GPUMapMode.READ);
            if (new Uint32Array(buffer.getMappedRange())[0] !== 42) {
                throw new Error("WebGPU buffer readback failed");
            }
            return adapter.info.description || adapter.info.vendor;
        } finally {
            buffer.destroy();
            device.destroy();
        }
    }""")
    print(f"PASS: WebGPU renderer initialized and GPU buffer readback succeeded ({adapter}).")


def run(page, url):
    root = Path(__file__).resolve().parents[1]
    server = tomllib.loads((root / "server/Cargo.toml").read_text(encoding="utf-8"))
    client = json.loads((root / "client/package.json").read_text(encoding="utf-8"))
    version = "v" + server["package"]["version"]

    def check_versions():
        for selector, expected in (("#server-version", version), ("#client-version", "v" + client["version"])):
            label = page.locator(selector)
            assert label.is_visible() and label.inner_text() == expected

    with page.expect_response("**/portal") as portal:
        messages, player_id = start(page, url, before_join=check_versions)
    assert portal.value.header_value("x-heavens-server-version") == version
    print("PASS: portal header and displayed server and client builds match their packages.")
    check_webgpu(page)

    def current_player():
        for message in reversed(messages):
            if message["type"] == "snapshot":
                for entity in message["entities"]:
                    if entity["id"] == player_id:
                        return entity
        raise AssertionError("No authoritative player snapshot")

    assert page.locator("#viewport canvas").is_visible(), "No rendered canvas"
    assert page.evaluate("document.pointerLockElement === null"), "Test must run without pointer lock"
    initial = current_player()
    assert initial["safe_zone"], initial
    page.keyboard.press("Backquote")
    assert page.locator("#terminal").is_hidden()
    assert page.locator("#hud").is_hidden()
    assert page.locator("#disconnect").is_hidden()
    meters = page.locator(".resources").bounding_box()
    viewport = page.viewport_size
    assert abs(meters["x"] + meters["width"] / 2 - viewport["width"] / 2) < 1
    assert meters["y"] + meters["height"] > viewport["height"] - 30
    page.keyboard.press("e")
    page.locator("#dialogue").wait_for(timeout=5000)
    assert page.locator("#partner").inner_text() == "guide"
    assert "Get information" in page.locator("#ask").inner_text()
    assert "Exit conversation" in page.locator("#exit-conversation").inner_text()
    page.keyboard.press("1")
    page.locator("#reply").filter(has_text="fenced training yard").wait_for(timeout=5000)
    page.locator("#ask").click()
    page.locator("#reply").filter(has_text="Enter sewer").wait_for(timeout=5000)
    page.keyboard.press("2")
    page.locator("#dialogue").wait_for(state="hidden", timeout=5000)
    page.keyboard.press("e")
    page.locator("#dialogue").wait_for(timeout=5000)
    page.keyboard.press("Escape")
    page.locator("#dialogue").wait_for(state="hidden", timeout=5000)
    page.keyboard.press("Escape")
    assert page.locator("#disconnect").is_visible()
    assert "console" not in page.locator("#controls").inner_text()
    assert "Village · Safe zone" in page.locator("#metrics").inner_text()
    print("PASS: bottom meters, conversation, keyboard and mouse choices, exit and session menu.")
    page.keyboard.press("c")
    assert page.locator("#camera").is_hidden()
    assert "First person" in page.locator("#mode").inner_text()
    page.keyboard.press("Escape")
    page.keyboard.down("w")
    try:
        wait_for(page, lambda: current_player()["position"][2] < initial["position"][2] - 10)
        street = current_player()
        assert street["zone"] == "Village" and street["safe_zone"], street
        assert "Village · Safe zone" in page.locator("#metrics").inner_text()
    finally:
        page.keyboard.up("w")
    page.keyboard.press("c")
    assert page.locator("#camera").is_hidden()
    assert page.locator("#hud").is_hidden()
    page.keyboard.press("e")
    page.locator("#feedback").filter(has_text="No NPC in reach").wait_for(timeout=5000)
    assert page.locator("#dialogue").is_hidden()
    page.wait_for_timeout(700)
    stopped = current_player()["position"]
    page.wait_for_timeout(400)
    assert current_player()["position"] == stopped, "Player did not stop after key release"
    print(f"PASS: actual server position {initial['position']} -> {stopped}; first person throughout; movement stops.")


def main():
    args = browser_options(__doc__)
    with sync_playwright() as playwright:
        browser = launch(playwright, args)
        page = browser.new_page()
        try:
            run(page, args.url)
        except Exception:
            print("Startup status:", page.locator("#status").text_content(timeout=3000))
            print("World status:", page.locator("#metrics").text_content(timeout=3000))
            page.screenshot(path="target/browser-smoke-failure.png")
            raise
        finally:
            browser.close()


if __name__ == "__main__":
    main()
