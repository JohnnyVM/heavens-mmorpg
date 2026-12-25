"""Play the Meadow encounter with two real Chrome clients and a running server."""
import argparse
from playwright.sync_api import sync_playwright
from browser_multiplayer import entity, start, wait_for


def run(page, witness, url):
    messages, player = start(page, url)
    remote, other = start(witness, url)
    page.bring_to_front()
    page.locator("#viewport canvas").focus()

    def current():
        return entity(messages, player)

    def ready():
        wait_for(page, lambda: current()["adventurer"]["cooldown_ticks"] == 0)

    def outcome(action, result):
        def received():
            last = current()["adventurer"]["last_action"]
            return last and last["action"] == action and last["result"] == result
        wait_for(page, received)
        page.locator("#feedback").filter(has_text=action).wait_for(timeout=3000)
        return current()["adventurer"]["last_action"]

    def cast(*path):
        page.mouse.move(600, 350)
        page.keyboard.down("g")
        page.locator("#gesture").wait_for()
        wait_for(page, lambda: current()["adventurer"]["drawing"])
        for x, y in path:
            page.mouse.move(x, y, steps=6)
        page.keyboard.up("g")
        page.locator("#gesture").wait_for(state="hidden")

    page.keyboard.down("w")
    wait_for(page, lambda: current()["position"][2] < 6)
    page.keyboard.up("w")
    page.wait_for_timeout(250)
    page.keyboard.press("r")
    hit = outcome("ranged", "hit")
    assert hit["target_id"] == 2 and hit["amount"] == 15
    wait_for(witness, lambda: entity(remote, 2)["hp"] == 45 and
             all(entity(remote, mob)["mob"]["target_id"] == player for mob in (2, 3)))
    assert entity(remote, other)["hp"] == 100
    assert current()["adventurer"]["stamina"] < 100
    print("PASS: ranged damage and both monsters pursuing the attacker in the second client.")

    ready()
    cast((600, 260))
    assert outcome("bolt", "hit")["amount"] == 30
    assert current()["adventurer"]["mana"] < 100
    wait_for(witness, lambda: entity(remote, 2)["mob"]["state"] == "flee")
    print("PASS: upward stroke casts Bolt and the wounded monster flees.")

    wait_for(page, lambda: current()["hp"] < 100)
    ready()
    cast((650, 400), (700, 350))
    assert outcome("mend", "healed")["amount"] > 0
    ready()
    page.keyboard.down("w")
    # The second guard can block the path to the fleeing one.
    wait_for(page, lambda: any(
        0 < current()["position"][2] - entity(messages, mob)["position"][2] < 2
        for mob in (2, 3) if entity(messages, mob)["hp"] > 0
    ))
    page.keyboard.up("w")
    page.wait_for_timeout(200)
    page.keyboard.press("f")
    assert outcome("melee", "hit")["amount"] > 0
    print("PASS: V restores health and melee hits a nearby monster.")


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--url", default="http://localhost:5173")
    parser.add_argument("--channel", default="chrome")
    args = parser.parse_args()
    with sync_playwright() as playwright:
        browser = playwright.chromium.launch(channel=args.channel, headless=False)
        page = browser.new_page(viewport={"width": 1000, "height": 700})
        witness = browser.new_page(viewport={"width": 1000, "height": 700})
        try:
            run(page, witness, args.url)
        except Exception:
            print(page.locator("#combat").text_content(timeout=3000))
            page.screenshot(path="target/browser-combat-failure.png")
            raise
        finally:
            browser.close()


if __name__ == "__main__":
    main()
