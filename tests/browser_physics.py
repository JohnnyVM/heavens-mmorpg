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

# The client applies each snapshot synchronously. A later tick may replace it
# before the next animation frame, so check the HUD at both instants.
MONITOR = """
window.samples = [];
window.finalSample = null;
window.pendingFrames = 0;
let baseline = null;
let lastTick = -1;
let lastRevision = -1;
let repeatedTicks = 0;
const hudTick = () => Number(document.querySelector('#metrics').textContent.split(' ')[1]);
window.resetMonitor = () => {
    baseline = window.finalSample;
    window.samples = [];
    window.finalSample = null;
    lastTick = baseline.tick;
    repeatedTicks = 0;
};
const Socket = window.WebSocket;
window.WebSocket = class extends Socket {
    constructor(...args) {
        super(...args);
        // Connection registers its listener before the constructor's microtask runs.
        queueMicrotask(() => this.addEventListener('message', event => {
            const message = JSON.parse(event.data);
            if (message.type !== 'snapshot' || message.revision <= lastRevision) return;
            lastRevision = message.revision;
            const physics = message.debug.physics;
            const sample = {
                tick: message.tick, revision: message.revision, applied: hudTick(),
                server: message.debug.tick_ms, actors: physics.actors,
                outgoing: physics.outgoing, contacts: physics.contacts,
                hits: message.hits, entities: message.entities,
            };
            if (message.paused) {
                window.finalSample = {
                    ...sample, paused: true, repeatedTicks, startTick: baseline?.tick,
                };
                return;
            }
            if (message.tick === lastTick) {
                repeatedTicks++;
                return;
            }
            lastTick = message.tick;
            window.pendingFrames++;
            requestAnimationFrame(() => {
                window.pendingFrames--;
                // A warm-up callback may still be queued when the fight starts.
                if (baseline && message.revision <= baseline.revision) return;
                sample.elapsed = performance.now() - event.timeStamp;
                sample.frameTick = hudTick();
                window.samples.push(sample);
            });
        }));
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


def issue_orders(command, sample, fighters, fallen, returns):
    bodies = {a["id"]: a for a in sample["actors"]}
    living = [e for e in sample["entities"] if e["hp"] > 0]
    for e in sample["entities"]:
        if e["hp"] == 0 and e["id"] not in fallen:
            # Remove defeated soldiers before their normal respawn timer expires.
            command("remove", alias=e["alias"])
            fallen.add(e["id"])
    # A surviving actor can lose the ability to fight before losing all HP.
    teams = {e["alias"].split("-")[0] for e in living if bodies[e["id"]]["frame"]}
    if len(teams) <= 1:
        return teams.pop() if teams else "neither team"

    for soldier in living:
        npc = soldier["id"]
        alias, weapon = fighters[npc]
        actor = bodies[npc]
        if not actor["frame"]:
            continue
        if actor["solving"]:
            # Keep the sidestep through the first outgoing segment.
            continue
        if actor["frame"]["phase"] == "Swing":
            command("move", alias=alias, forward=0, strafe=0)
        if actor["frame"]["phase"] == "Return":
            progress = actor["frame"]["progress"]
            if returns.get(npc) == progress:
                # A wall can hold the return until the shoulder moves clear.
                # Keep approaching the opponent while the weapon is held.
                enemies = [e for e in living if e["alias"].split("-")[0] != alias.split("-")[0]]
                yaw, _ = choose_target(soldier, enemies)
                command("aim", alias=alias, angle=yaw)
                command("move", alias=alias, forward=1, strafe=0)
            returns[npc] = progress
            continue
        returns.pop(npc, None)
        # A failed strike returns to preparation. Wait for enough stamina
        # before committing again so a retry does not restart exhaustion.
        exhausted = soldier["adventurer"]["last_action"]
        retry = (actor["frame"]["phase"] == "Preparing" and exhausted
                 and exhausted["result"] == "exhausted")
        if actor["frame"]["phase"] != "Ready" and not retry:
            continue
        enemies = [e for e in living if e["alias"].split("-")[0] != alias.split("-")[0]]
        yaw, distance = choose_target(soldier, enemies)
        command("aim", alias=alias, angle=yaw)
        reach = {"sword": 1.3, "dagger": 1.1, "mace": 1.2}[weapon]
        if distance > reach:
            command("move", alias=alias, forward=min(1, (distance - 0.9) / 0.45), strafe=0)
        elif (soldier["adventurer"]["cooldown_ticks"] == 0
              and soldier["adventurer"]["stamina"] >= {"dagger": 8, "sword": 12, "mace": 16}[weapon]):
            # Step into the strike while circling the opponent.
            side = 1 if npc % 2 == 0 else -1
            command("move", alias=alias, forward=min(0.35, max(0, distance - 0.85)), strafe=side * 0.7)
            direction = "thrust" if weapon == "dagger" else "upper_left" if side == 1 else "upper_right"
            command("melee", alias=alias, action="release", direction=direction, yaw=yaw, height=1.2)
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
    totals = Counter()
    wounded = set()
    errors = []
    blocked = 0
    canceled = 0
    superseded = 0
    previous = final.get("startTick", samples[0]["tick"] - 1)
    for sample in samples:
        tick = sample["tick"]
        if tick != previous + 1:
            errors.append(f"Expected socket tick {previous + 1}, received {tick}")
        previous = tick
        if "applied" in sample:
            frame_tick = sample.get("frameTick")
            if sample["applied"] != tick:
                errors.append(f"HUD applied tick {sample['applied']} for revision {sample['revision']} at tick {tick}")
            elif frame_tick is not None and frame_tick > tick:
                superseded += 1
            elif frame_tick is not None and frame_tick < tick:
                errors.append(f"HUD regressed to tick {frame_tick} at the frame for tick {tick}")
        totals.update(sample["contacts"])
        if sample["contacts"]["sweeps"] != len(sample["outgoing"]):
            errors.append(f"Missing live sweep at tick {tick}")
        entities = {e["id"]: e for e in sample["entities"]}
        actors = {a["id"]: a for a in sample["actors"]}
        for entity in entities.values():
            for part in entity["parts"]:
                assert 0 <= part["hp"] <= part["max_hp"]
                if part["hp"] < part["max_hp"]:
                    wounded.add((entity["id"], part["name"]))
        if sample["outgoing"]:
            batches.add(tick)
            for npc in sample["outgoing"]:
                assert npc in fighters and (tick, npc) not in outgoing
                outgoing.add((tick, npc))
        # A rejected or canceled start must not be paired with a later swing.
        for npc, (start, position) in starts.items():
            alias = fighters[npc][0]
            entity = entities.get(npc)
            if tick != start + 1:
                errors.append(f"{alias} missed the next tick at {start}")
            elif npc in sample["outgoing"]:
                if npc in actors and math.dist(position, actors[npc]["body"]["center"]) > 0.001:
                    moving.add(npc)
            elif entity and (entity["hp"] == 0 or not entity["can_attack"]):
                canceled += 1
            else:
                action = entity["adventurer"]["last_action"] if entity else None
                if (action and action["tick"] == tick and action["action"] == "melee"
                        and action["result"] == "blocked"):
                    blocked += 1
                else:
                    errors.append(f"{alias} missing outward sweep at tick {tick} after start at {start}")
        starts.clear()
        for actor in actors.values():
            npc = actor["id"]
            alias, weapon = fighters[npc]
            if actor["frame"]:
                assert actor["frame"]["blade"]["label"].lower() == weapon, alias
            if (tick, npc) in outgoing and actor["solve_ms"] is not None:
                solves.append(actor["solve_ms"])
            if actor["solving"]:
                starts[npc] = (tick, actor["body"]["center"])
                attacks.add(npc)
                count += 1
        for hit in sample["hits"]:
            source, target = hit["source_id"], hit["target_id"]
            assert fighters[source][0].split("-")[0] != fighters[target][0].split("-")[0], hit
            assert hit["parts"] and len(hit["parts"]) == len(set(hit["parts"])), hit
            hits.add((source, hit["tick"]))
    if attacks != fighters.keys():
        errors.append(f"Missing attackers: {fighters.keys() - attacks}")
    if moving != fighters.keys():
        errors.append(f"Missing moving attacks: {fighters.keys() - moving}")
    if not hits or not solves:
        errors.append("Missing combat hits or solver timings")
    if not totals["candidates"] or not totals["evaluations"] or not wounded:
        errors.append("Missing candidates, skeleton evaluations or injured parts")
    if totals["sweeps"] != len(outgoing):
        errors.append("Total sweep count differs from recorded outgoing attacks")
    print("Live contacts", dict(totals), "batches", len(batches), "wounded parts", len(wounded), flush=True)
    if final["tick"] != samples[-1]["tick"]:
        errors.append(f"Missing live ticks before pause at tick {final['tick']}")
    peaks = {"server step": max(s["server"] for s in samples)}
    if solves:
        peaks["solver"] = max(solves)
    if "elapsed" in samples[0]:
        peaks["client frame"] = max(s["elapsed"] for s in samples if "elapsed" in s)
        print(f"{superseded} applied ticks superseded before the next frame, "
              f"{final['repeatedTicks']} additional same-tick revisions", flush=True)
    for name, peak in peaks.items():
        print(f"Peak {name} {peak:.2f} ms", flush=True)
        if peak >= TICK_MS:
            errors.append(f"{name} over budget")
    print(f"{len(hits)} hits, {count} attacks, {len(moving)} moving soldiers", flush=True)
    print(f"{blocked} blocked starts, {canceled} starts canceled by defeat or injury", flush=True)
    return errors


def fight(command, fighters, read_samples, read_final):
    command("time", args="resume")
    samples = []
    fallen = set()
    returns = {}
    while len(samples) < 450:
        batch = read_samples()
        samples.extend(batch)
        winner = issue_orders(command, batch[-1], fighters, fallen, returns)
        if winner:
            print(f"{winner} wins on tick {batch[-1]['tick']} with {8 - len(fallen)} surviving soldiers", flush=True)
            stopped = command("time", args="stop")["tick"]
            # The watch channel can publish the paused revision in place of
            # the final running one. Drain through the pause instead of waiting
            # for a running tick that can no longer arrive.
            remaining, final = read_final(stopped)
            samples.extend(remaining)
            missing = final["tick"] > samples[-1]["tick"]
            if missing:
                samples.append(final)
            errors = check_battle(samples, fighters, final)
            if missing:
                errors.append(f"Missing running snapshot at tick {stopped}, recovered contacts from pause")
            return errors
    remaining = [
        (fighters[actor["id"]][0], actor["body"]["center"], actor["frame"]["phase"], actor["contact"])
        for actor in samples[-1]["actors"] if actor["frame"]
    ]
    raise AssertionError(f"Battle did not finish in 450 ticks. Remaining fighters {remaining}")


def live_fight(command, fighters, portal, token):
    # Use the repository's WebSocket client for the AI. Only the user's
    # observer renders the arena and measures its own frame latency.
    listener = """
        import { sessions } from './tests/sessions.mjs';
        const client = await sessions(process.argv[1]).join('observer', process.env.HEAVENS_OBSERVER_TOKEN);
        let last = -1;
        while (true) {
            const s = await client.waitFor(m => m.type === 'snapshot' &&
                (m.paused ? last >= 0 && m.tick >= last
                          : m.tick > last), 180000);
            last = s.tick;
            console.log(JSON.stringify({tick: s.tick, revision: s.revision, paused: s.paused, server: s.debug.tick_ms,
                actors: s.debug.physics.actors, contacts: s.debug.physics.contacts,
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
            remaining = []
            while True:
                sample = read_sample()
                if sample["paused"]:
                    assert sample["tick"] == stopped
                    return remaining, sample
                remaining.append(sample)

        for error in fight(command, fighters, lambda: [read_sample()], final):
            print(error, flush=True)
    finally:
        stream.terminate()
        stream.wait(timeout=5)
    input("Fight finished. Press Enter to close the server.\n")


def browser_fight(page, command, fighters, portal, token):
    command("time", args="resume")
    observe(page, portal, token)
    stopped = command("time", args="stop")["tick"]
    page.wait_for_function("tick => window.finalSample?.tick === tick", arg=stopped)
    page.evaluate("window.resetMonitor()")

    def samples():
        page.wait_for_function("window.samples.length > 0", timeout=5000)
        return page.evaluate("window.samples.splice(0)")

    def final(stopped):
        page.wait_for_function(
            "tick => window.finalSample?.tick === tick && window.pendingFrames === 0",
            arg=stopped, timeout=5000,
        )
        return page.evaluate("[window.samples.splice(0), window.finalSample]")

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
