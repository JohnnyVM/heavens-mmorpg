"""Exercise the real running Heavens client and server using a desktop browser.

Requires Python Playwright and installed Chrome. No mocked services.
"""
import argparse
import json
from urllib.parse import urlparse

from playwright.sync_api import sync_playwright


def run(page, url):
    messages = []
    page.on("websocket", lambda ws: ws.on("framereceived", lambda frame: messages.append(json.loads(frame))))
    page.goto(url, wait_until="domcontentloaded")
    page.locator("#status").wait_for()
    try:
        page.wait_for_function("!document.getElementById('player').disabled", timeout=45000)
    except Exception as exc:
        raise AssertionError(f"Client startup failed: {page.locator('#status').inner_text()}") from exc
    page.get_by_role("button", name="Join as player").click()
    page.locator("#combat").wait_for(state="visible", timeout=15000)
    page.wait_for_function("document.getElementById('metrics').textContent.includes('Position')")
    player_id = next(m["npc_id"] for m in messages if m["type"] == "joined")

    def current_player():
        for message in reversed(messages):
            if message["type"] == "snapshot":
                for entity in message["entities"]:
                    if entity["id"] == player_id:
                        return entity
        raise AssertionError("No authoritative player snapshot")

    assert page.locator("#viewport canvas").is_visible(), "No rendered canvas"
    assert page.evaluate("document.pointerLockElement === null"), "Test must run without pointer lock"
    start = current_player()
    assert start["safe_zone"], start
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
    page.locator("#reply").filter(has_text="farm gate").wait_for(timeout=5000)
    page.locator("#ask").click()
    page.locator("#reply").filter(has_text="Dungeon Entrance").wait_for(timeout=5000)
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
        page.wait_for_function("document.getElementById('metrics').textContent.includes('Meadow')", timeout=8000)
        page.wait_for_timeout(200)
        outside = current_player()
        assert not outside["safe_zone"], outside
        assert outside["position"][2] < start["position"][2] - 7.5, (start, outside)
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
    print(f"PASS: actual server position {start['position']} -> {stopped}; first person throughout; movement stops.")


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--url", default="http://localhost:5173")
    parser.add_argument("--channel", default="chrome", help="browser channel (Chrome is supported)")
    args = parser.parse_args()
    assert urlparse(args.url).scheme in ("http", "https")
    with sync_playwright() as playwright:
        browser = playwright.chromium.launch(channel=args.channel, headless=False)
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
