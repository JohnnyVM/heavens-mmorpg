"""Exercise two real browser players against a running local game server."""
import argparse
import json
from pathlib import Path
import tempfile

from playwright.sync_api import sync_playwright


def start(page, url):
    messages = []
    wasm = []
    page.on("websocket", lambda ws: ws.on("framereceived", lambda frame: messages.append(json.loads(frame))))
    page.on("response", lambda response: wasm.append(response.status) if response.url.endswith("/world-display.wasm") else None)
    page.goto(url, wait_until="domcontentloaded")
    page.wait_for_function("!document.getElementById('player').disabled", timeout=45000)
    assert wasm == [200], f"WebAssembly response: {wasm}"
    page.get_by_role("button", name="Join as player").click()
    page.locator("#combat").wait_for(state="visible", timeout=15000)
    page.wait_for_function("document.getElementById('metrics').textContent.includes('Position')")
    player_id = next(m["npc_id"] for m in messages if m["type"] == "joined")
    return messages, player_id


def entity(messages, player_id):
    for message in reversed(messages):
        if message["type"] == "snapshot":
            return next((e for e in message["entities"] if e["id"] == player_id), None)
    return None


def wait_for(page, predicate, timeout_ms=10000):
    for _ in range(timeout_ms // 50):
        if predicate():
            return
        page.wait_for_timeout(50)
    raise AssertionError("Timed out waiting for expected multiplayer state")


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--url", default="http://localhost:5173")
    parser.add_argument("--channel", default="chrome")
    args = parser.parse_args()
    with sync_playwright() as playwright:
        browser = playwright.chromium.launch(channel=args.channel, headless=False)
        first = browser.new_page(viewport={"width": 1000, "height": 700})
        second = browser.new_page(viewport={"width": 1000, "height": 700})
        try:
            first_messages, first_id = start(first, args.url)
            second_messages, second_id = start(second, args.url)
            assert first_id != second_id
            wait_for(first, lambda: entity(first_messages, second_id) is not None)
            wait_for(second, lambda: entity(second_messages, first_id) is not None)
            first.bring_to_front()
            first.keyboard.press("e")
            first.locator("#dialogue").wait_for(timeout=5000)
            assert second.locator("#dialogue").is_hidden()
            first.locator("#exit-conversation").click()
            first.locator("#dialogue").wait_for(state="hidden", timeout=5000)
            before = entity(second_messages, first_id)["position"][2]
            assert "Village" in first.locator("#metrics").text_content()
            first.bring_to_front()
            first.locator("#viewport canvas").focus()
            first.keyboard.down("w")
            try:
                wait_for(second, lambda: entity(second_messages, first_id)["position"][2] < before - 4.0)
                second.screenshot(path=str(Path(tempfile.gettempdir()) / "heavens-multiplayer-near.png"))
                wait_for(second, lambda: entity(second_messages, first_id)["zone"] == "Meadow")
                first.locator("#metrics").filter(has_text="Meadow").wait_for(state="attached")
                wait_for(second, lambda: entity(second_messages, first_id)["zone"] == "Dungeon Entrance")
                first.locator("#metrics").filter(has_text="Dungeon Entrance").wait_for(state="attached")
                assert entity(second_messages, second_id)["zone"] == "Village"
            finally:
                first.keyboard.up("w")
            first.keyboard.down("s")
            try:
                wait_for(second, lambda: entity(second_messages, first_id)["zone"] == "Meadow")
                wait_for(second, lambda: entity(second_messages, first_id)["safe_zone"])
                first.locator("#metrics").filter(has_text="Village · Safe zone").wait_for(state="attached")
            finally:
                first.keyboard.up("s")
            print("PASS: Village, Meadow and Dungeon Entrance round trip in the HUD and remote snapshots.")
            second.bring_to_front()
            second.wait_for_timeout(500)
            second.screenshot(path=str(Path(tempfile.gettempdir()) / "heavens-multiplayer-second.png"))
            before_second = entity(second_messages, second_id)["position"][2]
            second.locator("#viewport canvas").focus()
            second.keyboard.down("w")
            try:
                wait_for(first, lambda: entity(first_messages, second_id)["position"][2] < before_second - 10.0)
                first.screenshot(path=str(Path(tempfile.gettempdir()) / "heavens-multiplayer-first-near.png"))
                wait_for(first, lambda: entity(first_messages, second_id)["position"][2] < before_second - 13.0)
                first.screenshot(path=str(Path(tempfile.gettempdir()) / "heavens-multiplayer-first-far.png"))
            finally:
                second.keyboard.up("w")
            first.close()
            wait_for(second, lambda: entity(second_messages, first_id) is None)
            print("PASS: two Chrome clients initialized WebAssembly and WebGPU, exchanged movement in both directions, and observed disconnect cleanup.")
            broken = browser.new_page()
            broken.route("**/world-display.wasm", lambda route: route.fulfill(status=404, body="missing"))
            broken.goto(args.url, wait_until="domcontentloaded")
            broken.wait_for_function("document.getElementById('status').textContent.includes('Cannot initialize WebAssembly')", timeout=15000)
            assert broken.locator("#player").is_disabled(), "Missing WebAssembly must prevent joining"
            print("PASS: a missing WebAssembly module displays an error and prevents joining.")
            print("Movement screenshots saved in", tempfile.gettempdir(), "with prefix heavens-multiplayer-" )
        finally:
            browser.close()


if __name__ == "__main__":
    main()
