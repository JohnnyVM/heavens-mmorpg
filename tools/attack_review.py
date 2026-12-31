"""Generate an offline combat viewer from the current client and Heavens server.

From the repository root, build the client and release server, install Python
Playwright and run python tools/attack_review.py. Set HEAVENS_SERVER_BINARY
to use a separate Cargo target directory. The report opens directly in Chrome.
"""
import argparse
import json
import math
import os
from pathlib import Path
import secrets
import subprocess

from playwright.sync_api import sync_playwright


ROOT = Path(__file__).resolve().parents[1]
TOOLS = ROOT / "tools"
RATE = 3  # Three pictures per 100 ms server tick.
TARGETS = {"Human": "adventurer", "Poring": "guard", "Cockroach": "cockroach"}
HEIGHTS = {"Human": 1.2, "Poring": .25, "Cockroach": .16}


def command(server, name, **args):
    if name != "world":
        args["world"] = "review"
    if name not in ("world", "portal"):
        args["instance"] = "yard"
    server.stdin.write(f"/{name} {json.dumps(args)}\n")
    server.stdin.flush()
    result = json.loads(server.stdout.readline())
    if "error" in result:
        raise RuntimeError(f"{name} {args}: {result['error']}")
    return result


def capture_script():
    # Use Vite's installed bundler and the same renderer, models and WASM as the game.
    return subprocess.check_output([
        "node", "-e",
        """const {buildSync} = require('esbuild');
        const bundle = buildSync({entryPoints:['../tools/attack_capture.js'], bundle:true,
            write:false, nodePaths:['node_modules'], format:'iife', platform:'browser'});
        process.stdout.write(bundle.outputFiles[0].contents);"""
    ], cwd=ROOT / "client")


def encounter(server, page, weapon, target, distance, height, title, spacing=1.6, slash=False):
    def issue(name, **args):
        return command(server, name, **args)

    def advance(ticks=1):
        tick = issue("time", args="advance", ticks=ticks)["tick"]
        return page.evaluate("tick => readTick(tick)", tick)

    ranged = weapon == "Bow"
    x, z = -2, 5.2
    attacker = issue("create", alias="Player", item="adventurer", position=[x, z],
                     stats={"luck": 100})["id"]
    if weapon in ("Mace", "Sword"):
        issue("grant", alias="Player", item=weapon.lower())
    if weapon != "Dagger":
        issue("equip", alias="Player", item=weapon.lower(), equip=True)
        advance(40)

    # Keep the other two targets in view. A tighter group lets the first contact
    # interrupt a swing aimed at the center target.
    order = [name for name in TARGETS if name != target]
    for name, offset in zip([order[0], target, order[1]], [-spacing, 0, spacing]):
        issue("create", alias=name, item=TARGETS[name], position=[x + offset, z - distance],
              angle=math.pi)
        issue("set", alias=name, immobilized=True)

    pitch = math.atan2(height - 1.65, distance)
    if ranged:
        pitch += .5 * 9.81 * distance / 20**2
    snapshots = [advance()]
    for strength in (.2, .4, .6, .8, 1) if ranged else ():
        data = {"strength": strength, "offset": 0, "pitch": pitch}
        issue("draw", alias="Player", angle=0, **data)
        snapshots.append(advance())
    if ranged:
        issue("attack", alias="Player", kind="ranged", data=data)
    else:
        aim = {"yaw": 0, "height": height}
        issue("attack", alias="Player", kind="melee", **({"slash": aim} if slash else {"aim": aim}))
    for _ in range(13 if ranged else 17):
        snapshots.append(advance())
    for name in ["Player", *TARGETS]:
        issue("remove", alias=name)

    names = {entity["id"]: entity["alias"] for entity in snapshots[0]["entities"]}
    ticks = []
    for sample in snapshots:
        tick = sample["tick"]
        frame = next(a["frame"] for a in sample["debug"]["physics"]["actors"] if a["id"] == attacker)
        player = next(e for e in sample["entities"] if e["id"] == attacker)
        phase = frame["phase"] if frame else "Ready"
        if player["motion"]["draw"]:
            phase = "Draw"
        if sample["projectiles"]:
            phase = "Flight"
        if frame and frame.get("impact"):
            phase = "Contact"
        events = []
        for event in sample["combat_events"]:
            if event["source_id"] != attacker or event["tick"] != tick:
                continue
            result = event["result"]
            if result in ("swing", "launched"):
                phase = "Release" if ranged else "Preparing"
                continue
            victim = names.get(event["target_id"], event["surface"] or "")
            events.append({"result": result, "target": victim, "damage": event["amount"],
                           "critical": event["critical"], "killed": event["killed"]})
        # A clear melee arc reports a miss through last_action without a contact event.
        action = player["adventurer"]["last_action"]
        if not events and action and action["tick"] == tick and action["result"] == "miss":
            events.append({"result": "miss", "target": ""})
        hp = {e["alias"]: [e["hp"], e["max_hp"]] for e in sample["entities"] if e["id"] != attacker}
        impact = frame.get("impact") if frame else None
        # A capture samples the end of each subframe. Mark the first image
        # at or after contact, even if the weapon has already started returning.
        contact = max(0, math.ceil(impact["fraction"] * RATE) - 1) if impact else 0
        ticks.append({"tick": tick, "phase": phase, "hp": hp, "events": events, "contact": contact})
    print(title, [e for t in ticks for e in t["events"]], flush=True)
    frames = page.evaluate("record", dict(snapshots=snapshots, attacker=attacker,
                                         pitch=pitch, distance=distance, rate=RATE))
    return {"title": title, "weapon": weapon, "frames": frames, "ticks": ticks,
            "distance": distance, "height": height}


def generate(binary, output):
    token = secrets.token_hex(16)
    env = {**os.environ, "HEAVENS_BIND_ADDR": "127.0.0.1:0", "HEAVENS_OBSERVER_TOKEN": token}
    script = capture_script()
    server = subprocess.Popen([binary], cwd=ROOT, stdin=subprocess.PIPE, stdout=subprocess.PIPE,
                              env=env, text=True)
    try:
        command(server, "world", resource="physics", alias="review")
        command(server, "remove", alias="target")
        portal = command(server, "portal", port=0)["portal"]
        with sync_playwright() as pw:
            browser = pw.chromium.launch(channel="chrome", headless=True)
            page = browser.new_page(viewport={"width": 640, "height": 384})
            page.on("pageerror", lambda error: print(error, flush=True))
            page.on("console", lambda m: print(m.text, flush=True) if m.type == "error" else None)
            page.goto(portal + "/portal")
            page.evaluate("document.body.replaceChildren()")
            page.add_script_tag(content=script.decode())
            page.evaluate("connectReview", token)
            clips = []
            for weapon in ("Bow", "Mace"):
                for target, height in HEIGHTS.items():
                    distance = 4.2 if weapon == "Bow" else 1.0
                    clips.append(encounter(server, page, weapon, target, distance, height, target))
                if weapon == "Bow":
                    clips.append(encounter(server, page, weapon, "Poring", 4.2, 1.35, "High shot"))
                else:
                    clips.append(encounter(server, page, weapon, "Poring", 1, .25, "Crowded swing", 1.05))
                    clips.append(encounter(server, page, weapon, "Poring", 1, .25, "Crowded slash", 1.05, slash=True))
                    clips.append(encounter(server, page, weapon, "Human", 1.85, 1.2, "Out of reach"))
            clips.append(encounter(server, page, "Dagger", "Poring", .9, .25, "Poring"))
            clips.append(encounter(server, page, "Dagger", "Human", .95, 1.2, "Human"))
            clips.append(encounter(server, page, "Dagger", "Cockroach", .85, .16, "Cockroach"))
            clips.append(encounter(server, page, "Sword", "Human", 1.12, 1.2, "Human"))
            report = {"clips": clips, "rate": RATE, "version": page.evaluate("reviewVersion")}
            browser.close()
    finally:
        server.terminate()
        server.wait(timeout=5)

    template = (TOOLS / "attack_review.html").read_text(encoding="utf-8")
    output.parent.mkdir(exist_ok=True, parents=True)
    data = json.dumps(report, separators=(",", ":")).replace("<", "\\u003c")
    output.write_text(template.replace("/* RECORDING */", data), encoding="utf-8")
    print(output.resolve())


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--output", type=Path, default=ROOT / "target/attack-review.html")
    args = parser.parse_args()
    binary = ROOT / "target/release" / ("heavens-server.exe" if os.name == "nt" else "heavens-server")
    generate(os.environ.get("HEAVENS_SERVER_BINARY", binary), args.output)
