"""Exercise melee, spell and bow controls in desktop and touch Chrome sessions."""
import json

from playwright.sync_api import sync_playwright
from browser_common import browser_options, launch, start
from browser_multiplayer import entity, wait_for


def run(page, witness, url):
    sent = []
    page.on("websocket", lambda ws: ws.on("framesent", lambda frame: sent.append(json.loads(frame))))
    messages, player = start(page, url)
    remote, other = start(witness, url)
    initial = next(m for m in messages if m["type"] == "snapshot")
    guard = next(e for e in initial["entities"] if e["alias"] == "west")
    page.bring_to_front()
    canvas = page.locator("#viewport canvas")
    canvas.focus()
    assert page.locator("#crosshair").count() == 0
    assert page.locator("#aim-guide").is_hidden()
    assert guard["body_height"] == 0.5

    def current():
        return entity(messages, player)

    def draw(*path):
        page.mouse.move(500, 350)
        page.mouse.down(button="right")
        page.locator("#gesture").wait_for()
        page.locator("#aim-guide").wait_for()
        for x, y in path:
            page.mouse.move(x, y, steps=6)
        page.mouse.up(button="right")
        page.locator("#gesture").wait_for(state="hidden")
        page.locator("#aim-guide").wait_for(state="hidden")

    def equip(name, item):
        page.keyboard.press("i")
        page.locator("#inventory .rpg-row").filter(has_text=name).get_by_role("button", name="Equip").click()
        wait_for(page, lambda: current()["character"]["equipment"]["right"] == item, timeout_ms=10000)
        page.keyboard.press("Escape")
        canvas.focus()

    assert current()["character"]["equipment"] == {"left": None, "right": "dagger", "armor": None}
    star = page.locator("#attack-star")
    assert star.is_hidden()
    page.keyboard.down("w")
    try:
        wait_for(page, lambda: current()["position"][2] < 6)
    finally:
        page.keyboard.up("w")
    page.wait_for_timeout(500)
    star.wait_for()
    assert star.get_attribute("data-direction") == "thrust"
    assert star.evaluate("el => getComputedStyle(el, '::before').backgroundColor") == "rgb(255, 56, 56)"

    page.keyboard.down("q")
    wait_for(page, lambda: current()["combat"]["phase"] == "guard")
    page.keyboard.up("q")
    wait_for(page, lambda: current()["combat"]["guard_since"] is None)
    page.mouse.move(500, 300)
    page.keyboard.down("Space")
    wait_for(page, lambda: current()["combat"]["phase"] == "preparing")
    # Follow the five markers in one preparation, changing direction before release.
    x, y = 500, 300
    for dx, dy, direction in (
        (0, -30, "overhead"),
        (-18, -26, "upper_left"),
        (-24, 24, "lower_left"),
        (24, 24, "lower_right"),
        (18, -26, "upper_right"),
    ):
        x += dx
        y += dy
        page.mouse.move(x, y)
        wait_for(page, lambda: current()["combat"]["direction"] == direction)
        assert star.is_visible() and star.get_attribute("data-direction") == direction
        selected = star.locator("span").evaluate_all(
            "points => points.filter(p => getComputedStyle(p).backgroundColor === 'rgb(255, 56, 56)').map(p => p.className)"
        )
        assert selected == [direction.replace("_", "-")]
        assert current()["adventurer"]["stamina"] == 100
    page.keyboard.up("Space")
    wait_for(page, lambda: current()["combat"]["phase"] == "swing")
    assert current()["combat"]["direction"] == "upper_right"
    wait_for(page, lambda: current()["combat"]["phase"] == "ready")
    assert current()["adventurer"]["stamina"] < 100
    print("PASS: held guard, all five cut directions, feints and release without mouse lock.")

    equip("Crystal book", "book")
    assert star.is_hidden()
    # Drag the view down to the slime before drawing the upward Bolt gesture.
    page.mouse.move(500, 280)
    page.mouse.down()
    page.mouse.move(500, 350, steps=7)
    page.mouse.up()
    draw((500, 260))
    wait_for(page, lambda: any(
        message.get("type") == "command" and '"kind":"bolt"' in message.get("line", "")
        for message in sent
    ))
    command = next(json.loads(message["line"].split(" ", 1)[1]) for message in sent
                   if message.get("type") == "command" and '"kind":"bolt"' in message.get("line", ""))
    assert command["data"]["draw_started_at_ms"] > 0
    assert 0 <= command["data"]["draw_ms"] <= 3000
    assert command["data"]["pitch"] < 0
    wait_for(page, lambda: page.locator("#attack-effect").get_attribute("data-kind") == "bolt")
    wait_for(page, lambda: any(
        impact["source_id"] == player and impact["kind"] == "bolt"
        and impact["target_id"] == guard["id"] and impact["result"] == "hit"
        and impact["contact"] and impact["attached"] is not None
        for message in messages if message["type"] == "snapshot"
        for impact in message["projectile_impacts"]
    ))
    assert any(
        hit["source_id"] == player and hit["target_id"] == guard["id"] and hit["amount"] > 0
        for message in messages if message["type"] == "snapshot"
        for hit in message["hits"]
    )
    wait_for(witness, lambda: entity(remote, guard["id"])["hp"] < guard["hp"])
    assert entity(remote, other)["hp"] > 0
    print("PASS: client recognizes Bolt, sends draw timing, and both clients observe the hit.")

    equip("Basic bow", "bow")
    page.wait_for_timeout(300)
    assert star.is_hidden()
    page.mouse.down(button="right")
    wait_for(page, lambda: (current()["motion"]["draw"] or {}).get("strength", 0) >= 0.5)
    wait_for(witness, lambda: (entity(remote, player)["motion"]["draw"] or {}).get("strength", 0) > 0)
    assert page.locator("#gesture").is_hidden()
    assert page.locator("#aim-guide").is_hidden()
    page.mouse.up(button="right")
    wait_for(page, lambda: current()["motion"]["draw"] is None)
    wait_for(page, lambda: any(
        message.get("type") == "command" and message["line"].startswith("/bow ") and '"action":"release"' in message["line"]
        for message in sent
    ))
    wait_for(page, lambda: any(
        projectile["kind"] == "ranged" and projectile.get("source_id", player) == player
        for message in messages if message["type"] == "snapshot"
        for projectile in message["projectiles"] + message["projectile_impacts"]
    ))
    print("PASS: bow draw sends a ranged attack and the server publishes its flight or impact.")
    wait_for(page, lambda: page.locator("#attack-effect").get_attribute("data-kind") == "arrow")


def check_touch(page, url):
    messages, actor = start(page, url)
    session = page.context.new_cdp_session(page)
    session.send("Network.enable")
    session.send("Runtime.enable")
    errors = []
    session.on("Runtime.exceptionThrown", lambda event: errors.append(event["exceptionDetails"]["text"]))

    def current():
        return entity(messages, actor)

    def center(selector):
        box = page.locator(selector).bounding_box()
        return dict(x=box["x"] + box["width"] / 2, y=box["y"] + box["height"] / 2)

    def touch(kind, *points):
        session.send("Input.dispatchTouchEvent", {"type": kind, "touchPoints": list(points)})

    assert current()["character"]["equipment"]["right"] == "dagger"
    stick = dict(id=0, **center("#touch-stick"))
    stick["y"] -= 41
    touch("touchStart", stick)
    wait_for(page, lambda: not current()["safe_zone"])
    touch("touchEnd")
    wait_for(page, lambda: current()["motion"]["speed"] == 0)

    zone = dict(id=1, **center("#touch-draw-zone"))
    touch("touchStart", zone)
    wait_for(page, lambda: current()["combat"]["phase"] == "preparing")
    zone["x"] += 18
    zone["y"] -= 26
    touch("touchMove", zone)
    wait_for(page, lambda: current()["combat"]["direction"] == "upper_right")
    assert page.locator("#attack-star").get_attribute("data-direction") == "upper_right"
    assert page.locator("#attack-star .upper-right").evaluate(
        "el => getComputedStyle(el).backgroundColor"
    ) == "rgb(255, 56, 56)"
    touch("touchCancel")
    wait_for(page, lambda: current()["combat"]["phase"] == "ready")
    assert current()["adventurer"]["stamina"] == 100

    print("PASS: touch selected an upper-right cut and canceled without spending stamina.")
    page.locator("#menu-toggle").tap()
    page.locator("#menu-inventory").tap()
    bow = page.locator("#inventory .rpg-row").filter(has_text="Basic bow")
    label = bow.get_by_text("Basic bow", exact=True)
    for width, height in ((667, 375), (844, 390)):
        page.set_viewport_size({"width": width, "height": height})
        label.scroll_into_view_if_needed()
        assert label.is_visible()
        # The badge ignores pointer events, so a successful tap can still hide the text.
        text = label.bounding_box()
        assert 0 <= text["x"] < text["x"] + text["width"] <= width
        assert 0 <= text["y"] < text["y"] + text["height"] <= height
        badge = page.locator("#body-status").bounding_box()
        if badge:
            overlap = all(
                text[axis] < badge[axis] + badge[size] and badge[axis] < text[axis] + text[size]
                for axis, size in (("x", "width"), ("y", "height"))
            )
            assert not overlap, f"Badge covers Basic bow at {width}x{height}"
        assert page.locator("#combat").is_hidden()
    bow.get_by_role("button", name="Equip").tap()
    wait_for(page, lambda: current()["character"]["equipment"]["left"] == "bow", timeout_ms=10000)
    page.locator("#resume").tap()
    page.locator("#touch-draw-zone").wait_for()
    assert page.locator("#body-status").is_visible()
    assert page.locator("#combat").is_visible()
    zone = dict(id=1, **center("#touch-draw-zone"))
    look = dict(id=2, **center("#touch-look"))
    touch("touchStart", zone)
    wait_for(page, lambda: current()["motion"]["draw"] is not None)
    yaw = current()["yaw"]
    touch("touchStart", zone, look)
    look["x"] += 30
    touch("touchMove", zone, look)
    wait_for(page, lambda: abs(current()["yaw"] - yaw) > .05)
    assert current()["motion"]["draw"]["strength"] > 0
    touch("touchCancel")
    wait_for(page, lambda: current()["motion"]["draw"] is None)
    assert not errors, errors
    print("PASS: Chrome touch held a bow draw while the look stick turned, then canceled the draw.")


def main():
    args = browser_options(__doc__)
    with sync_playwright() as playwright:
        browser = launch(playwright, args)
        page = browser.new_page(viewport={"width": 1000, "height": 700})
        witness = browser.new_page(viewport={"width": 1000, "height": 700})
        try:
            run(page, witness, args.url)
            page.close()
            witness.close()
            page = browser.new_page(viewport={"width": 844, "height": 390}, has_touch=True, is_mobile=True)
            check_touch(page, args.url)
        except Exception:
            page.screenshot(path="target/browser-combat-failure.png")
            raise
        finally:
            browser.close()


if __name__ == "__main__":
    main()
