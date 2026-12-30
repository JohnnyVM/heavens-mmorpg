"""Exercise gesture recognition and projectile snapshots with two Chrome clients."""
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
    assert guard["control_radius"] == 1
    assert guard["body_height"] == 0.5

    def current():
        return entity(messages, player)

    def draw(*path, check_pull=False):
        page.mouse.move(500, 350)
        page.mouse.down(button="right")
        page.locator("#gesture").wait_for()
        page.locator("#aim-guide").wait_for()
        for x, y in path:
            page.mouse.move(x, y, steps=6)
        if check_pull:
            wait_for(page, lambda: (current()["motion"]["draw"] or {}).get("strength", 0) > 0)
            wait_for(witness, lambda: (entity(remote, player)["motion"]["draw"] or {}).get("strength", 0) > 0)
        page.mouse.up(button="right")
        page.locator("#gesture").wait_for(state="hidden")
        page.locator("#aim-guide").wait_for(state="hidden")

    page.keyboard.down("w")
    try:
        wait_for(page, lambda: current()["position"][2] < 6)
    finally:
        page.keyboard.up("w")
    page.wait_for_timeout(500)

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

    page.keyboard.press("i")
    page.locator("#inventory .rpg-row").filter(has_text="Basic bow").get_by_role("button", name="Equip").click()
    wait_for(page, lambda: current()["character"]["equipment"]["left"] == "bow", timeout_ms=10000)
    assert current()["control_radius"] == 0
    page.keyboard.press("Escape")
    canvas.focus()
    page.wait_for_timeout(300)
    draw((500, 260), check_pull=True)
    wait_for(page, lambda: current()["motion"]["draw"] is None)
    wait_for(page, lambda: any(
        message.get("type") == "command" and '"kind":"ranged"' in message.get("line", "")
        for message in sent
    ))
    wait_for(page, lambda: any(
        projectile["kind"] == "ranged" and projectile.get("source_id", player) == player
        for message in messages if message["type"] == "snapshot"
        for projectile in message["projectiles"] + message["projectile_impacts"]
    ))
    print("PASS: bow draw sends a ranged attack and the server publishes its flight or impact.")
    wait_for(page, lambda: page.locator("#attack-effect").get_attribute("data-kind") == "arrow")


def main():
    args = browser_options(__doc__)
    with sync_playwright() as playwright:
        browser = launch(playwright, args)
        page = browser.new_page(viewport={"width": 1000, "height": 700})
        witness = browser.new_page(viewport={"width": 1000, "height": 700})
        try:
            run(page, witness, args.url)
        except Exception:
            page.screenshot(path="target/browser-combat-failure.png")
            raise
        finally:
            browser.close()


if __name__ == "__main__":
    main()
