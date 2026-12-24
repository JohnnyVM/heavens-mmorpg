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
    page.locator("#hud").wait_for(state="visible", timeout=15000)
    page.wait_for_function("document.getElementById('metrics').textContent.includes('Position')")
    player_id = next(m["player_id"] for m in messages if m["type"] == "joined")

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
    page.keyboard.press("c")
    page.wait_for_function("document.getElementById('mode').textContent.includes('Third person')")
    page.keyboard.down("w")
    try:
        page.wait_for_function("document.getElementById('mode').textContent.includes('First person')", timeout=8000)
        page.wait_for_timeout(200)
        outside = current_player()
        assert not outside["safe_zone"], outside
        assert outside["position"][2] < start["position"][2] - 7.5, (start, outside)
    finally:
        page.keyboard.up("w")
    page.wait_for_timeout(700)
    stopped = current_player()["position"]
    page.wait_for_timeout(400)
    assert current_player()["position"] == stopped, "Player did not stop after key release"
    print(f"PASS: actual server position {start['position']} -> {stopped}; safe-zone camera restored; movement stops.")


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
            page.screenshot(path="browser-smoke-failure.png")
            raise
        finally:
            browser.close()


if __name__ == "__main__":
    main()
