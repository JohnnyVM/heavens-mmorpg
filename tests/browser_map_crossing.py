"""Follow the live map route in Chrome and check the rendered floors for flicker."""
import base64
import json
import math
import os
from pathlib import Path
import subprocess
from time import monotonic

from playwright.sync_api import sync_playwright
from browser_common import browser_options, launch, start


ROUTE = json.loads(Path(__file__).with_name("map_route.json").read_text())
FAILURE = Path("target/browser-map-crossing-failure.png")


def walk(page, messages, player_id, name, x, z, destination=None):
    """Steer on authoritative positions, including on slow software renderers."""
    deadline = monotonic() + 20
    revision = None
    stopped = False
    use_door = destination == "sewer"
    requested_entry = False
    while monotonic() < deadline:
        page.wait_for_timeout(20)
        frame = next(m for m in reversed(messages) if m["type"] == "snapshot")
        key = frame["instance_id"], frame["revision"]
        if revision == key:
            continue
        revision = key
        player = next(e for e in frame["entities"] if e["id"] == player_id)
        px, _, pz = player["position"]
        location = f'{name} in {frame["instance_id"]} at ({px:.2f}, {pz:.2f})'
        assert player["hp"] > 0, location
        if destination and frame["instance_id"] == destination:
            assert frame["controlled_id"] == player_id, location
            assert not use_door or requested_entry, "Entered the sewer without using the door"
            joined = next(m for m in reversed(messages) if m["type"] == "joined")
            assert joined["instance_id"] == destination and joined["npc_id"] == player_id, location
            return location
        if requested_entry:
            continue
        dx, dz = x - px, z - pz
        distance = math.hypot(dx, dz)
        if stopped and player["motion"]["speed"] == 0:
            assert distance < 0.25, f"Overshot {location}"
            if use_door:
                assert player["adventurer"]["can_enter"], location
                page.locator("#talk-prompt").filter(has_text="Enter sewer").wait_for(timeout=5000)
                page.keyboard.press("e")
                requested_entry = True
                continue
            return location
        stopped = (not destination or use_door) and distance < 0.2
        scale = max(0.45, distance)
        yaw = player["yaw"]
        move = {
            "forward": 0 if stopped else (-dx * math.sin(yaw) - dz * math.cos(yaw)) / scale,
            "strafe": 0 if stopped else (dx * math.cos(yaw) - dz * math.sin(yaw)) / scale,
        }
        page.evaluate("line => window.gameSocket.send(JSON.stringify({type: 'command', line}))",
                      "/move " + json.dumps(move))
    raise AssertionError(f"Blocked on the way to {location}")


def look(page, deltas):
    page.evaluate("""async deltas => {
        for (const dy of deltas) {
            document.dispatchEvent(new PointerEvent('pointermove', {
                pointerType: 'mouse', buttons: 1, movementY: dy
            }));
        }
        // Request a real frame, then wait for the game's GPU and compositor.
        const present = async () => {
            await new Promise(resolve => requestAnimationFrame(() => requestAnimationFrame(resolve)));
            await window.gameQueue.onSubmittedWorkDone();
            await new Promise(resolve => requestAnimationFrame(resolve));
        };
        await Promise.race([present(), new Promise((_, reject) =>
            setTimeout(() => reject(new Error("Timed out presenting the floor")), 10000))]);
    }""", deltas)


def check_floor(page, location):
    print(f"Sampling {location}", flush=True)
    # Look down at the ground between the hands, above the status indicators.
    # The pitch limit makes this repeatable after a portal resets the camera.
    clip = {"x": 256, "y": 154, "width": 128, "height": 70}
    frames = []
    for deltas in ([750, -150], [0], [2]):
        look(page, deltas)
        # Capture the complete composited frame. A clipped capture can omit
        # the WebGPU layer on headless Chrome.
        frames.append(base64.b64encode(page.screenshot()).decode())
    # At 448 px and a 70° field of view, two mouse units (0.004 rad)
    # move the center of the image up about one pixel. Compare the same ground.
    stats = page.evaluate("""async ({frames, x, y, width, height}) => {
        const canvas = document.createElement('canvas');
        canvas.width = width;
        canvas.height = height;
        const ctx = canvas.getContext('2d', {willReadFrequently: true});
        const images = [];
        for (const data of frames) {
            const bytes = Uint8Array.from(atob(data), c => c.charCodeAt(0));
            const bitmap = await createImageBitmap(new Blob([bytes], {type:'image/png'}));
            ctx.drawImage(bitmap, x, y, width, height, 0, 0, width, height);
            bitmap.close();
            images.push(ctx.getImageData(0, 0, width, height).data);
        }
        let changed = 0, shifted = 0, low = 255, high = 0;
        const row = width * 4;
        for (let i = row; i < images[0].length; i += 4) {
            const a = images[0];
            const distance = (b, j) => Math.max(...[0, 1, 2].map(c => Math.abs(a[i+c] - b[j+c])));
            if (distance(images[1], i) > 30) changed++;
            if (distance(images[2], i - row) > 30) shifted++;
            const light = (a[i] + a[i+1] + a[i+2]) / 3;
            low = Math.min(low, light);
            high = Math.max(high, light);
        }
        const pixels = width * (height - 1);
        return {contrast: high - low, changed: changed / pixels, shifted: shifted / pixels,
                center: Array.from(images[0].slice(images[0].length / 2, images[0].length / 2 + 3))};
    }""", {"frames": frames, **clip})
    print(f"{location}: {stats}", flush=True)
    assert stats["contrast"] > 5, f"Blank floor at {location}: {stats}"
    assert stats["changed"] < .05 and stats["shifted"] < .1, f"Unstable floor at {location}: {stats}"


def main():
    args = browser_options(__doc__, local_server=True)
    binary = "target/release/heavens-server" + (".exe" if os.name == "nt" else "")
    server = subprocess.Popen([os.environ.get("HEAVENS_SERVER_BINARY", binary)],
                              stdin=subprocess.PIPE, stdout=subprocess.PIPE, text=True)

    def command(name, **fields):
        server.stdin.write(f"/{name} {json.dumps(fields)}\n")
        server.stdin.flush()
        result = json.loads(server.stdout.readline())
        assert "error" not in result, result
        return result

    try:
        command("world", resource="world1", alias="live")
        portal = command("portal", world="live", port=0)["portal"]
        for instance in ("village", "sewer"):
            command("time", world="live", instance=instance, args="resume")
        run(args, portal, command)
    finally:
        server.terminate()
        server.wait(timeout=5)


def run(args, portal, command):
    with sync_playwright() as playwright:
        browser = launch(playwright, args, capture_frames=True)
        page = browser.new_page(viewport={"width": 640, "height": 448})
        errors = set()
        def log_error(item):
            if item.type == "error" and item.text not in errors:
                errors.add(item.text)
                print("Browser error:", item.text[:400], flush=True)
        page.on("console", log_error)
        # Use the player's existing connection, leaving all rendering and
        # snapshot handling to the client under test.
        page.add_init_script("""const configure = GPUCanvasContext.prototype.configure;
        GPUCanvasContext.prototype.configure = function(options) {
            window.gameQueue = options.device.queue;
            options.device.lost.then(info => console.error("WebGPU device lost: " + info.message));
            options.device.addEventListener("uncapturederror", event => console.error(event.error.message));
            return configure.call(this, options);
        };
        window.WebSocket = class extends WebSocket {
            constructor(...args) {
                super(...args);
                window.gameSocket = this;
            }
        };""")
        try:
            messages, player_id = start(page, portal)
            page.locator("#viewport canvas").focus()
            # The training yard check expects the melee hint for the equipped dagger.
            page.evaluate("line => window.gameSocket.send(JSON.stringify({type: 'command', line}))",
                          '/equip {"item":"dagger","equip":true}')
            page.locator("#body-status").filter(has_text="Dagger").wait_for(timeout=15000)
            checked = set()
            for waypoint in ROUTE:
                location = walk(page, messages, player_id, *waypoint)
                name = waypoint[0]
                if name == "Training yard":
                    page.locator("#practice").filter(has_text="Release to strike").wait_for(timeout=5000)
                # The pump house and stairs are transfer points with nearby walls.
                if name not in checked and name not in {"Pump house", "Sewer", "Sewer stairs"}:
                    # The software renderer can take several seconds per image.
                    # Freeze simulation during the comparison so a nearby mob
                    # cannot move or damage the player between camera samples.
                    instance = next(m["instance_id"] for m in reversed(messages) if m["type"] == "snapshot")
                    command("time", world="live", instance=instance, args="stop")
                    page.wait_for_function("document.getElementById('metrics').textContent.includes('Paused')")
                    check_floor(page, location)
                    command("time", world="live", instance=instance, args="resume")
                    checked.add(name)
            assert "Training yard" in checked
            print("PASS: Chrome crossed the Village and sewer with stable rendered floors.")
        except Exception:
            FAILURE.parent.mkdir(exist_ok=True)
            page.screenshot(path=FAILURE)
            raise
        finally:
            browser.close()


if __name__ == "__main__":
    main()
