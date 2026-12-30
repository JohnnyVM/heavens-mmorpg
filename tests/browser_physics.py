"""Run eight scripted NPCs in the physics arena and measure the live Chrome observer."""
import argparse
from collections import Counter
import json
import math
import os
from pathlib import Path
import secrets
import subprocess

from playwright.sync_api import sync_playwright
from browser_common import launch


ROOT = Path(__file__).resolve().parents[1]
TICK_MS = 100

# Capture the actual client's incoming event and its next animation frame.
# The HUD tick confirms that the client applied this snapshot before that frame.
MONITOR = """
window.samples = [];
window.finalSample = null;
let lastTick = -1;
const Socket = window.WebSocket;
window.WebSocket = class extends Socket {
    constructor(...args) {
        super(...args);
        this.addEventListener('message', event => {
            const message = JSON.parse(event.data);
            if (message.type !== 'snapshot') return;
            const physics = message.debug.physics;
            if (message.paused) {
                if (physics.comparison.pending === 0) {
                    window.finalSample = {tick: message.tick, comparison: physics.comparison};
                }
                return;
            }
            if (message.tick <= lastTick) return;
            lastTick = message.tick;
            requestAnimationFrame(() => {
                const elapsed = performance.now() - event.timeStamp;
                const tick = Number(document.querySelector('#metrics').textContent.split(' ')[1]);
                window.samples.push({
                    tick: message.tick, applied: tick, elapsed,
                    server: message.debug.tick_ms, actors: physics.actors,
                    outgoing: physics.outgoing, comparison: physics.comparison,
                    hits: message.hits, entities: message.entities,
                });
            });
        });
    }
};
"""


def setup(command):
    command("world", resource="physics", alias="arena")
    command("remove", alias="target")
    fighters = {}
    for lane in range(4):
        for team, z, yaw, weapons in (
            ("red", 5.2, 0, ("sword", "dagger", "mace", "sword")),
            ("blue", 1.2, math.pi, ("dagger", "mace", "sword", "dagger")),
        ):
            weapon = weapons[lane]
            alias = f"{team}-{lane}"
            npc = command("create", alias=alias, item="adventurer",
                          position=[-5.7 + 2.4 * lane, z], angle=yaw, team=1 if team == "red" else 2)
            fighters[npc["id"]] = (alias, weapon)
            if weapon != "dagger":
                command("grant", alias=alias, item=weapon)
                command("equip", alias=alias, item=weapon, equip=True)
    command("time", args="advance", ticks=40)
    return fighters


def observe(page, portal, token):
    page.add_init_script(MONITOR)
    page.goto(portal, wait_until="domcontentloaded")
    page.wait_for_function("!document.getElementById('player').disabled", timeout=45000)
    page.locator("#token").fill(token)
    page.get_by_role("button", name="Join as observer").click()
    page.wait_for_function("document.getElementById('metrics').textContent.includes('8 entities')")
    page.locator("#geometry").check()
    # Let the renderer finish its initial shader compilation before measuring.
    page.wait_for_function("window.samples.length >= 5", timeout=15000)


def choose_target(soldier, enemies):
    x, _, z = soldier["position"]
    yaw = soldier["yaw"]

    def to(enemy):
        ex, _, ez = enemy["position"]
        return ex - x, ez - z

    def in_front(enemy):
        dx, dz = to(enemy)
        return -dx * math.sin(yaw) - dz * math.cos(yaw) > 0

    # If the forward half-plane is empty, turn toward the closest opponent.
    visible = [enemy for enemy in enemies if in_front(enemy)]
    target = min(visible or enemies, key=lambda e: (math.hypot(*to(e)), e["id"]))
    dx, dz = to(target)
    return math.atan2(-dx, -dz), math.hypot(dx, dz)


def issue_orders(command, sample, fighters, fallen):
    bodies = {a["id"]: a for a in sample["actors"]}
    living = [e for e in sample["entities"] if e["hp"] > 0]
    for e in sample["entities"]:
        if e["hp"] == 0 and e["id"] not in fallen:
            # Remove defeated soldiers before their normal respawn timer expires.
            command("remove", alias=e["alias"])
            fallen.add(e["id"])
    teams = {e["alias"].split("-")[0] for e in living}
    if len(teams) <= 1:
        assert teams, "Both teams were wiped out"
        return teams.pop()

    for soldier in living:
        npc = soldier["id"]
        alias, weapon = fighters[npc]
        actor = bodies[npc]
        if actor["solving"]:
            # Keep the sidestep through the first outgoing segment.
            continue
        if actor["frame"]["phase"] == "Swing":
            command("move", alias=alias, forward=0, strafe=0)
        if actor["frame"]["phase"] != "Ready":
            continue
        enemies = [e for e in living if e["alias"].split("-")[0] != alias.split("-")[0]]
        yaw, distance = choose_target(soldier, enemies)
        command("aim", alias=alias, angle=yaw)
        reach = {"sword": 1.3, "dagger": 1.1, "mace": 1.2}[weapon]
        if distance > reach:
            command("move", alias=alias, forward=min(1, (distance - 0.9) / 0.45), strafe=0)
        elif soldier["adventurer"]["cooldown_ticks"] == 0:
            # Step into the strike while circling the opponent.
            side = 1 if npc % 2 == 0 else -1
            command("move", alias=alias, forward=min(0.35, max(0, distance - 0.85)), strafe=side * 0.7)
            command("attack", alias=alias, kind="melee", slash={"yaw": yaw, "height": 1.2})
    return None


def check_battle(samples, fighters, final):
    starts = {}
    attacks = set()
    count = 0
    moving = set()
    hits = set()
    solves = []
    outgoing = set()
    batches = set()
    errors = []
    for index, sample in enumerate(samples):
        tick = sample["tick"]
        if tick != samples[0]["tick"] + index or sample.get("applied", tick) != tick:
            errors.append(f"Missed or skipped snapshot at tick {tick}")
        if sample["outgoing"]:
            batches.add(tick)
            for npc in sample["outgoing"]:
                assert npc in fighters and (tick, npc) not in outgoing
                outgoing.add((tick, npc))
        for actor in sample["actors"]:
            npc = actor["id"]
            alias, weapon = fighters[npc]
            assert actor["frame"]["blade"]["label"].lower() == weapon, alias
            if (tick, npc) in outgoing:
                assert actor["solve_ms"] is not None
                solves.append(actor["solve_ms"])
            if actor["solving"]:
                starts.setdefault(npc, (tick, actor["body"]["center"]))
                attacks.add(npc)
                count += 1
            elif npc in starts and (tick, npc) in outgoing:
                start, position = starts.pop(npc)
                if tick != start + 1:
                    errors.append(f"{alias} missed the next tick at {start}")
                if math.dist(position, actor["body"]["center"]) > 0.001:
                    moving.add(npc)
        for hit in sample["hits"]:
            source, target = hit["source_id"], hit["target_id"]
            assert fighters[source][0].split("-")[0] != fighters[target][0].split("-")[0], hit
            hits.add((source, hit["tick"]))
    assert attacks == fighters.keys(), f"Missing attackers: {fighters.keys() - attacks}"
    assert moving == fighters.keys(), f"Stationary attacks: {fighters.keys() - moving}"
    assert hits and solves
    counts = final["comparison"].copy()
    differences = counts.pop("differences")
    counts["revisions"] = sum(s["comparison"]["revisions"] for s in samples)
    counts["peak_pending"] = max(s["comparison"]["pending"] for s in samples)
    assert counts["candidates"] and counts["evaluations"]
    print("Skeleton comparison", counts, flush=True)
    if final["tick"] != samples[-1]["tick"]:
        errors.append(f"Missing live ticks before pause at tick {final['tick']}")
    if counts["submitted"] != len(batches) or counts["completed"] != len(batches):
        errors.append(f"Expected {len(batches)} comparison batches")
    if counts["pending"] or counts["skipped"] or counts["failed"]:
        errors.append("Incomplete comparison batches")
    if counts["sweeps"] != len(outgoing) or counts["tick"] != max(batches):
        errors.append(f"Expected {len(outgoing)} comparisons through tick {max(batches)}")
    if len(differences) != counts["disagreements"] or Counter(d["cause"] for d in differences) != counts["causes"]:
        errors.append("Missing disagreement details")
    for difference in differences:
        key = (difference["tick"], difference["attacker"])
        if key not in outgoing:
            errors.append(f"Disagreement without live sweep at {key}")
        print("Difference", json.dumps(difference), flush=True)
    peaks = {"solver": max(solves), "server step": max(s["server"] for s in samples)}
    if "elapsed" in samples[0]:
        peaks["client frame"] = max(s["elapsed"] for s in samples)
    for name, peak in peaks.items():
        print(f"Peak {name} {peak:.2f} ms", flush=True)
        if peak >= TICK_MS:
            errors.append(f"{name} over budget")
    print(f"{len(hits)} hits, {count} attacks, {len(moving)} moving soldiers", flush=True)
    return errors


def fight(command, fighters, read_samples, read_final):
    command("time", args="resume")
    samples = []
    fallen = set()
    while len(samples) < 450:
        batch = read_samples()
        samples.extend(batch)
        winner = issue_orders(command, batch[-1], fighters, fallen)
        if winner:
            print(f"{winner} wins on tick {batch[-1]['tick']} with {8 - len(fallen)} surviving soldiers", flush=True)
            stopped = command("time", args="stop")["tick"]
            while samples[-1]["tick"] < stopped:
                samples.extend(read_samples())
            final = read_final(stopped)
            return check_battle(samples, fighters, final)
    raise AssertionError("Battle did not finish in 450 ticks")


def live_fight(command, fighters, portal, token):
    # Use the repository's WebSocket client for the AI. Only the user's
    # observer renders the arena and measures its own frame latency.
    listener = """
        import { sessions } from './tests/sessions.mjs';
        const client = await sessions(process.argv[1]).join('observer', process.env.HEAVENS_OBSERVER_TOKEN);
        let last = -1;
        while (true) {
            const s = await client.waitFor(m => m.type === 'snapshot' &&
                (m.paused ? last >= 0 && m.tick >= last && m.debug.physics.comparison.pending === 0
                          : m.tick > last), 180000);
            last = s.tick;
            console.log(JSON.stringify({tick: s.tick, paused: s.paused, server: s.debug.tick_ms,
                actors: s.debug.physics.actors, comparison: s.debug.physics.comparison,
                outgoing: s.debug.physics.outgoing, entities: s.entities, hits: s.hits}));
        }
    """
    stream = subprocess.Popen(["node", "--input-type=module", "-e", listener, portal],
                              cwd=ROOT, env={**os.environ, "HEAVENS_OBSERVER_TOKEN": token},
                              stdout=subprocess.PIPE, text=True)
    try:
        print(f"Observer portal {portal}", flush=True)
        print(f"Observer token {token}", flush=True)
        input("Press Enter to start the fight.\n")
        def read_sample():
            return json.loads(stream.stdout.readline())

        def final(stopped):
            sample = read_sample()
            assert sample["paused"] and sample["tick"] == stopped
            return sample

        for error in fight(command, fighters, lambda: [read_sample()], final):
            print(error, flush=True)
    finally:
        stream.terminate()
        stream.wait(timeout=5)
    input("Fight finished. Press Enter to close the server.\n")


def browser_fight(page, command, fighters, portal, token):
    command("time", args="resume")
    observe(page, portal, token)
    command("time", args="stop")
    page.evaluate("window.samples = []; window.finalSample = null")

    def samples():
        page.wait_for_function("window.samples.length > 0", timeout=5000)
        return page.evaluate("window.samples.splice(0)")

    def final(stopped):
        page.wait_for_function("tick => window.finalSample?.tick === tick", arg=stopped, timeout=180000)
        return page.evaluate("window.finalSample")

    errors = fight(command, fighters, samples, final)
    assert not errors, errors


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--channel", default="chrome")
    parser.add_argument("--headless", action="store_true")
    parser.add_argument("--observe", action="store_true", help="Wait for the observer and keep the result visible")
    args = parser.parse_args()
    binary = ROOT / "target/release" / ("heavens-server.exe" if os.name == "nt" else "heavens-server")
    token = secrets.token_hex(16)
    env = {**os.environ, "HEAVENS_BIND_ADDR": "127.0.0.1:0", "HEAVENS_OBSERVER_TOKEN": token}
    server = subprocess.Popen([os.environ.get("HEAVENS_SERVER_BINARY", binary)], cwd=ROOT, env=env,
                              stdin=subprocess.PIPE, stdout=subprocess.PIPE, text=True)

    def command(name, **args):
        if name != "world":
            args["world"] = "arena"
        if name not in ("world", "portal", "instance"):
            args["instance"] = "yard"
        server.stdin.write(f"/{name} {json.dumps(args)}\n")
        server.stdin.flush()
        result = json.loads(server.stdout.readline())
        assert "error" not in result, result
        return result

    try:
        fighters = setup(command)
        portal = command("portal", port=0)["portal"]
        if args.observe:
            live_fight(command, fighters, portal, token)
            return
        with sync_playwright() as playwright:
            browser = launch(playwright, args)
            try:
                browser_fight(browser.new_page(viewport={"width": 1000, "height": 700}),
                              command, fighters, portal, token)
            finally:
                browser.close()
    finally:
        server.terminate()
        server.wait(timeout=5)


if __name__ == "__main__":
    main()
