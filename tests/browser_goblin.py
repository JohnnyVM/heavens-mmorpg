"""Check the patrol, mace preparation and contact on a fresh Heavens server."""
import json
import os
from pathlib import Path
import subprocess

from playwright.sync_api import sync_playwright
from browser_common import browser_options, launch, start
from browser_multiplayer import entity, wait_for

ROOT = Path(__file__).resolve().parents[1]


def encounter(page, url, command):
    errors = []
    page.on("pageerror", lambda error: errors.append(str(error)))
    page.on("console", lambda msg: errors.append(msg.text) if msg.type == "error" else None)
    page.on("response", lambda r: errors.append((r.url, r.status)) if r.status >= 400 else None)
    messages, player = start(page, url)
    alias = entity(messages, player)["alias"]
    assert entity(messages, player)["character"]["equipment"]["right"] == "dagger"
    command("set", instance="village", alias=alias, position=[-25, 15.2], angle=0)
    wait_for(page, lambda: entity(messages, player)["adventurer"]["can_enter"])
    command("time", instance="sewer", args="resume")
    page.locator("#viewport canvas").focus()
    page.keyboard.press("e")
    wait_for(page, lambda: any(m.get("instance_id") == "sewer" for m in messages))
    command("time", instance="sewer", args="stop")

    def snapshot():
        return next(m for m in reversed(messages) if m["type"] == "snapshot")

    def advance(ticks):
        tick = command("time", instance="sewer", args="advance", ticks=ticks)["tick"]
        wait_for(page, lambda: snapshot()["tick"] == tick)

    wait_for(page, lambda: snapshot()["instance_id"] == "sewer" and snapshot()["paused"])
    page.wait_for_function("document.getElementById('metrics').textContent.includes('Sewer')")
    goblin, = [e for e in snapshot()["entities"] if e["type"] == "goblin"]
    assert goblin["mob"]["state"] == "patrol"
    # Meet the patrol in the eastern corridor, away from other monsters.
    advance(95 - snapshot()["tick"])
    x, _, z = entity(messages, goblin["id"])["position"]
    assert abs(z) < 4, (x, z)
    command("set", instance="sewer", alias=alias, position=[x, z + 3], angle=0)
    advance(3)
    enemy = entity(messages, goblin["id"])
    assert enemy["mob"]["target_id"] == player and enemy["mob"]["state"] == "chase"
    page.mouse.move(600, 240)
    page.mouse.down()
    page.mouse.move(600, 450, steps=8)
    page.mouse.up()
    page.wait_for_timeout(800)
    if path := os.environ.get("HEAVENS_GOBLIN_SCREENSHOT"):
        page.screenshot(path=path)
    for _ in range(10):
        advance(1)
        if entity(messages, goblin["id"])["combat"]["phase"] == "preparing":
            break
    enemy = entity(messages, goblin["id"])
    assert enemy["combat"]["phase"] == "preparing"
    assert enemy["combat"]["direction"] == "overhead"
    assert enemy["mob"]["stamina"] == 100
    advance(4)
    assert entity(messages, goblin["id"])["mob"]["stamina"] == 84
    assert any(e["source_id"] == goblin["id"] and e["weapon"] == "mace"
               and e["result"] == "swing" for e in snapshot()["combat_events"])
    advance(6)
    assert entity(messages, player)["hp"] < 100
    assert any(h["source_id"] == goblin["id"] and h["target_id"] == player for h in snapshot()["hits"])
    for _ in range(30):
        advance(1)
        if entity(messages, goblin["id"])["combat"]["phase"] == "guard":
            break
    assert entity(messages, goblin["id"])["combat"]["phase"] == "guard"
    assert not errors, errors
    print("PASS: Chrome crossed the sewer door, saw the patrol, chase, overhead mace, damage and guard.")


def main():
    options = browser_options(__doc__, local_server=True)
    binary = ROOT / "target/debug" / ("heavens-server.exe" if os.name == "nt" else "heavens-server")
    server = subprocess.Popen([os.environ.get("HEAVENS_SERVER_BINARY", binary)], cwd=ROOT,
                              env={**os.environ, "HEAVENS_BIND_ADDR": "127.0.0.1:0"},
                              stdin=subprocess.PIPE, stdout=subprocess.PIPE, text=True)

    def command(name, **args):
        args["alias" if name == "world" else "world"] = "live"
        server.stdin.write(f"/{name} {json.dumps(args)}\n")
        server.stdin.flush()
        response = json.loads(server.stdout.readline())
        assert "error" not in response, response
        return response

    try:
        command("world", resource="world1")
        command("time", instance="village", args="resume")
        url = command("portal", port=0)["portal"]
        with sync_playwright() as playwright:
            browser = launch(playwright, options)
            try:
                encounter(browser.new_page(viewport={"width": 1200, "height": 780}), url, command)
            finally:
                browser.close()
    finally:
        server.terminate()
        server.wait(timeout=5)


if __name__ == "__main__":
    main()
