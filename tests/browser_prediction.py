"""Verify prediction corrections on the encounter map's wall at x = -23."""
from playwright.sync_api import sync_playwright
from browser_common import browser_options, launch, start
from browser_multiplayer import entity, wait_for


def run(page, url):
    messages, actor = start(page, url)
    canvas = page.locator("#viewport canvas")
    canvas.focus()

    def position():
        return entity(messages, actor)["position"]

    assert position() == [-20, 0, 16], position()
    page.keyboard.down("w")
    try:
        wait_for(page, lambda: position()[2] <= 12, timeout_ms=15000)
    except AssertionError as error:
        raise AssertionError(f"Failed to reach the wall approach from spawn. Player at {position()}") from error
    finally:
        page.keyboard.up("w")
    wait_for(page, lambda: entity(messages, actor)["motion"]["speed"] == 0)
    assert 10 < position()[2] < 14
    # Keep the look drag active until the strafe ends. Releasing it triggers
    # a pointer-lock request, which resets held keys when the browser grants it.
    page.mouse.move(500, 300)
    page.mouse.down()
    page.mouse.move(500, 550, steps=20)
    page.evaluate("performance.clearMarks('heavens:pose-correction')")
    page.keyboard.down("a")
    try:
        wait_for(page, lambda: position()[0] < -22.6)
        wait_for(page, lambda: entity(messages, actor)["motion"]["speed"] == 0)
        page.evaluate("performance.clearMarks('heavens:pose-correction')")
        page.wait_for_function("performance.getEntriesByName('heavens:pose-correction').length >= 2")
        corrections = page.evaluate("performance.getEntriesByName('heavens:pose-correction').map(m => m.detail)")
        assert all(m["actor"] == actor and m["body"] is None for m in corrections)
        assert all(max(m["grip"] or 0, m["tip"] or 0) >= 1 for m in corrections)
        assert len({m["tick"] for m in corrections}) == len(corrections)
        print(f"PASS: {len(corrections)} visible corrections while strafing into the wall.")
    finally:
        page.keyboard.up("a")
        page.mouse.up()


if __name__ == "__main__":
    args = browser_options(__doc__)
    with sync_playwright() as playwright:
        browser = launch(playwright, args)
        try:
            run(browser.new_page(viewport={"width": 1000, "height": 700}), args.url)
        finally:
            browser.close()
