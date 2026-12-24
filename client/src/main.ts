import './style.css';
import { CameraManager } from './camera';
import { Input } from './input';
import { Connection } from './network';
import type { EntityState, Role, ServerMessage, Snapshot } from './protocol';
import { WorldRenderer } from './rendering';

function element<T extends HTMLElement>(id: string): T {
    const result = document.getElementById(id);
    if (!result) throw new Error(`Missing element ${id}`);
    return result as T;
}

async function main(): Promise<void> {
    const status = element('status');
    const playerButton = element<HTMLButtonElement>('player');
    const observerForm = element<HTMLFormElement>('observer-form');
    const observerButton = observerForm.querySelector('button')!;
    const token = element<HTMLInputElement>('token');
    const connectPanel = element('connect');
    const hud = element('hud');
    const mode = element('mode');
    const metrics = element('metrics');
    const controls = element('controls');
    const cameraButton = element<HTMLButtonElement>('camera');
    const crosshair = element('crosshair');
    const debugPanel = element('debug');
    const geometry = element<HTMLInputElement>('geometry');
    const markers = element<HTMLInputElement>('markers');
    const entities = element('entities');
    const notice = element('notice');
    const combat = element('combat');
    const feedback = element('feedback');
    const encounter = element('encounter');
    const meters = ['health', 'stamina', 'mana'].map(id => element<HTMLMeterElement>(id));
    playerButton.disabled = observerButton.disabled = true;

    const world = await WorldRenderer.create(element('viewport'), message => { status.textContent = message; });
    let connection: Connection | null = null;
    let role: Role | null = null;
    let playerId: number | null = null;
    let snapshot: Snapshot | null = null;
    let joined = false;
    let lastError = '';
    let lastSnapshotTime = 0;
    let renderFailed = false;
    const safeZone = () => snapshot?.entities.find(entity => entity.id === playerId)?.safe_zone ?? false;
    const input = new Input(world.renderer.domElement, toggleCamera,
        element<HTMLCanvasElement>('gesture'), action => connection?.act(action));
    const cameras = new CameraManager(input, world.map);
    cameras.startObserver();

    function updateDebug(): void {
        world.debug(role === 'observer' && geometry.checked, role === 'observer' && markers.checked);
    }
    function updateHud(): void {
        mode.textContent = role === 'observer' ? 'Observer · Free camera' : cameras.mode === 'third_person' ? 'Player · Third person' : 'Player · First person';
        cameraButton.hidden = role !== 'player' || !safeZone();
        cameraButton.textContent = cameras.mode === 'third_person' ? 'First person (C)' : 'Third person (C)';
        crosshair.hidden = !joined || role !== 'player' || cameras.mode !== 'first_person';
        controls.textContent = role === 'observer'
            ? 'WASD fly · Q/E down/up · Shift boost · Click scene to lock mouse, or drag to look · Esc unlock'
            : 'WASD move · Click to lock mouse or drag to look · C camera in safe zone · Esc unlock\n' +
              'F melee · R ranged · Hold G and draw ↑ for Bolt or V to heal. Release to cast.';
    }
    function updateCombat(player: EntityState, frame: Snapshot): void {
        const status = player.player!;
        input.combatEnabled = player.hp > 0;
        const values = [player.hp, status.stamina, status.mana];
        meters.forEach((meter, index) => {
            meter.value = values[index];
            element(`${meter.id}-value`).textContent = String(meter.value);
        });
        const nearby = frame.entities.filter(e => e.mob && Math.hypot(
            e.position[0] - player.position[0], e.position[2] - player.position[2]) <= 15);
        encounter.textContent = nearby.map(e => {
            const target = e.mob!.target_id;
            const focus = target === player.id ? ' you' : target ? ` #${target}` : '';
            return `Monster #${e.id} · Lv ${e.level} · ${e.hp}/${e.max_hp} · ${e.mob!.state}${focus}`;
        }).join('\n');
        const last = status.last_action;
        const result = last && frame.tick - last.tick < 25
            ? `${last.action} · ${last.result}${last.target_id ? ` #${last.target_id} (${last.amount})` : ''}` : '';
        feedback.textContent = player.hp === 0 ? `Respawning in ${Math.ceil(player.respawn_ticks / 10)}s`
            : input.drawing ? 'Draw ↑ or V, then release G' : result;
        crosshair.style.color = last?.result === 'hit' && frame.tick - last.tick < 4 ? '#ff866a' : 'white';
    }
    function toggleCamera(): void {
        if (role !== 'player') return;
        cameras.toggle(safeZone());
        updateHud();
    }
    function onMessage(message: ServerMessage): void {
        if (message.type === 'error') {
            lastError = `${message.code}: ${message.message}`;
            if (joined) { notice.hidden = false; notice.textContent = lastError; }
            else status.textContent = lastError;
            return;
        }
        if (message.type === 'joined') {
            joined = true;
            playerId = message.player_id;
            if (role === 'observer') cameras.startObserver(); else cameras.startPlayer();
            connectPanel.hidden = true;
            hud.hidden = false;
            debugPanel.hidden = role !== 'observer';
            combat.hidden = role !== 'player';
            updateDebug();
            updateHud();
            input.focus();
        }
        if (message.type === 'snapshot') {
            if (snapshot && message.tick <= snapshot.tick) return;
            try { world.apply(message); }
            catch (error) {
                lastError = String(error);
                connection?.close();
                return;
            }
            snapshot = message;
            lastSnapshotTime = performance.now();
            cameras.enforceZone(safeZone());
            updateHud();
            const debug = message.debug;
            metrics.textContent = `Tick ${message.tick} · ${message.entities.length} entities`;
            const player = message.entities.find(entity => entity.id === playerId);
            if (player) {
                metrics.textContent += ` · Lv ${player.level} · ${player.zone}${player.safe_zone ? ' · Safe zone' : ''}`;
                metrics.textContent += ` · Position [${player.position.map(v => v.toFixed(2)).join(', ')}]`;
                updateCombat(player, message);
            }
            if (role === 'observer' && debug) {
                metrics.textContent += ` · Step ${debug.tick_ms.toFixed(2)} ms`;
                entities.textContent = `Mob AI: ${debug.mob_state} → waypoint ${debug.patrol_target + 1}\n` +
                    message.entities.map(e => {
                        const behavior = e.mob ? ` ${e.mob.state}${e.mob.target_id ? ` → #${e.mob.target_id}` : ''}` : '';
                        return `#${e.id} ${e.type} Lv ${e.level} ${e.hp}/${e.max_hp}${behavior}\n  ${e.zone} [${e.position.map(v => v.toFixed(1)).join(', ')}]`;
                    }).join('\n');
            }
        }
    }
    function start(selectedRole: Role): void {
        if (connection || renderFailed) return;
        role = selectedRole;
        lastError = '';
        status.textContent = 'Connecting to the Rust server…';
        playerButton.disabled = observerButton.disabled = true;
        connection = new Connection(selectedRole, token.value, onMessage, () => {
            connection = null;
            role = null;
            joined = false;
            playerId = null;
            snapshot = null;
            input.combatEnabled = false;
            world.clear();
            cameras.startObserver();
            if (document.pointerLockElement) document.exitPointerLock();
            hud.hidden = crosshair.hidden = notice.hidden = true;
            connectPanel.hidden = false;
            playerButton.disabled = observerButton.disabled = renderFailed;
            status.textContent = lastError || 'Disconnected. You can connect again.';
        }, message => { lastError = message; status.textContent = message; });
        token.value = '';
    }
    playerButton.addEventListener('click', () => start('player'));
    observerForm.addEventListener('submit', event => { event.preventDefault(); start('observer'); });
    cameraButton.addEventListener('click', () => { toggleCamera(); input.focus(); });
    geometry.addEventListener('change', updateDebug);
    markers.addEventListener('change', updateDebug);
    element('disconnect').addEventListener('click', () => connection?.close());
    window.addEventListener('pagehide', () => connection?.close());
    const resize = () => {
        const { innerWidth: width, innerHeight: height } = window;
        cameras.camera.aspect = width / Math.max(1, height);
        cameras.camera.updateProjectionMatrix();
        world.renderer.setSize(width, height);
    };
    window.addEventListener('resize', resize);
    resize();
    let previous = performance.now();
    world.renderer.setAnimationLoop(() => {
        const now = performance.now();
        const dt = Math.min(0.1, (now - previous) / 1000);
        previous = now;
        world.update(dt, playerId, cameras.mode === 'first_person');
        cameras.update(dt, world.position(playerId));
        try {
            world.renderer.render(world.scene, cameras.camera);
        } catch (error) {
            renderFailed = true;
            playerButton.disabled = observerButton.disabled = true;
            world.renderer.setAnimationLoop(null);
            connection?.close();
            const message = error instanceof Error ? error.message : String(error);
            lastError = `WebGPU rendering failed: ${message}. Reload after checking your GPU.`;
            status.textContent = lastError;
            notice.textContent = lastError;
            notice.hidden = false;
            console.error(error);
            return;
        }
        if (joined && now - lastSnapshotTime > 2000) {
            notice.textContent = 'Waiting for live server snapshots…';
            notice.hidden = false;
        } else if (notice.textContent === 'Waiting for live server snapshots…') notice.hidden = true;
    });
    window.setInterval(() => {
        if (joined && role === 'player') connection?.move(input.forward, input.strafe, input.yaw);
    }, 50);
    status.textContent = 'WebGPU ready. Choose a session.';
    playerButton.disabled = observerButton.disabled = false;
}

main().catch(error => {
    console.error(error);
    element('status').textContent = error instanceof Error ? error.message : String(error);
});
