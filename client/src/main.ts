import './style.css';
import { CameraManager } from './camera';
import { Input } from './input';
import { Connection } from './network';
import { RpgMenu, attributes } from './rpg';
import type { Choice, Dialogue, EntityState, Role, ServerMessage, Snapshot } from './protocol';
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
    const superuserButton = element<HTMLButtonElement>('superuser');
    const terminal = element<HTMLFormElement>('terminal');
    const command = element<HTMLInputElement>('command');
    const output = element('output');
    const token = element<HTMLInputElement>('token');
    const connectPanel = element('connect');
    const hud = element('hud');
    const mode = element('mode');
    const metrics = element('metrics');
    const controls = element('controls');
    const cameraButton = element<HTMLButtonElement>('camera');
    const crosshair = element('crosshair');
    const prompt = element('talk-prompt');
    const overlay = element('performance');
    const frameRate = element('frame-rate');
    const mapInfo = element('map-info');
    const positionInfo = element('position-info');
    const characterStats = element('character-stats');
    const invitation = element('invitation');
    let inviter: number | null = null;
    const rpg = new RpgMenu(line => {
        if (snapshot?.controlled_id != null) connection?.command(line);
    });
    const debugPanel = element('debug');
    const geometry = element<HTMLInputElement>('geometry');
    const markers = element<HTMLInputElement>('markers');
    const entities = element('entities');
    const notice = element('notice');
    const combat = element('combat');
    const dialogue = element('dialogue');
    const ask = element<HTMLButtonElement>('ask');
    const resume = element('resume');
    const labels = { information: 'Get information', another: 'Ask another question', again: 'Ask again', invite: 'Invite to party', exit: 'Exit conversation' };
    let choice: Choice = 'information';
    const feedback = element('feedback');
    const encounter = element('encounter');
    const meters = ['health', 'mana', 'stamina'].map(id => element<HTMLMeterElement>(id));
    const viewport = element('viewport');
    const touchDevice = window.matchMedia('(hover: none) and (pointer: coarse)');
    const landscape = window.matchMedia('(orientation: landscape)');
    const touchControls = element('touch-controls');
    const rotate = element('rotate');
    const gameMenu = element('game-menu');
    const menuOptions = element('menu-options');
    const menuToggle = element<HTMLButtonElement>('menu-toggle');
    const confirm = element<HTMLDialogElement>('confirm');
    playerButton.disabled = observerButton.disabled = superuserButton.disabled = true;
    document.body.classList.toggle('touch-player', touchDevice.matches);

    const world = await WorldRenderer.create(viewport, message => { status.textContent = message; });
    let connection: Connection | null = null;
    let role: Role | null = null;
    let noviceId: number | null = null;
    let playerId: number | null = null;
    let snapshot: Snapshot | null = null;
    let joined = false;
    let lastError = '';
    let lastSnapshotTime = 0;
    let renderFailed = false;
    const input = new Input(world.renderer.domElement, toggleCamera,
        element<HTMLCanvasElement>('gesture'), action => connection?.act(action), {
            stick: element('touch-stick'), thumb: element('touch-thumb'),
            look: element('touch-look'), lookThumb: element('touch-look-thumb'), drawZone: element('touch-draw-zone'),
        });
    const cameras = new CameraManager(input, world.map);
    world.attachCamera(cameras.camera);
    cameras.startObserver();

    function updateDebug(): void {
        world.debug(role === 'observer' && geometry.checked, role === 'observer' && markers.checked);
    }
    function updateTouchControls(): void {
        const touchPlayer = touchDevice.matches && (role === null || role === 'player');
        const portrait = touchPlayer && !landscape.matches;
        if (portrait && rotate.hidden) {
            releaseInput();
            if (confirm.open) confirm.close();
        }
        rotate.hidden = !portrait;
        document.body.classList.toggle('touch-player', touchPlayer);
        for (const panel of [viewport, connectPanel, hud, dialogue, invitation]) panel.inert = portrait;
        touchControls.hidden = !touchPlayer || portrait || !joined || !hud.hidden || !dialogue.hidden;
        input.setTouchEnabled(!touchControls.hidden);
        gameMenu.hidden = !joined || role === 'observer' || portrait || !hud.hidden || !dialogue.hidden;
        if (gameMenu.hidden) { menuOptions.hidden = true; menuToggle.setAttribute('aria-expanded', 'false'); }
    }

    function updateHud(): void {
        updateTouchControls();
        mode.textContent = role === 'observer' ? 'Observer · Free camera' : cameras.mode === 'third_person' ? 'Player · Third person' : 'Player · First person';
        cameraButton.hidden = role !== 'superuser';
        cameraButton.textContent = cameras.mode === 'third_person' ? 'First person (C)' : 'Third person (C)';
        crosshair.hidden = !joined || snapshot?.controlled_id == null || role === 'observer' ||
            cameras.mode !== 'first_person' || !dialogue.hidden || !hud.hidden;
        const player = snapshot?.entities.find(entity => entity.id === snapshot?.controlled_id);
        prompt.hidden = !player?.adventurer?.can_talk || !dialogue.hidden || !terminal.hidden ||
            (role === 'player' && !hud.hidden) || input.drawing;
        controls.textContent = role === 'player' && touchDevice.matches
            ? 'Use the left joystick to move and the right joystick to look. Draw in the gray area, or tap it to attack with a melee weapon.'
            : role === 'observer'
            ? 'WASD fly · Q/E down/up · Shift boost · Click scene to lock mouse, or drag to look · Esc unlock'
            : 'WASD move · Click to lock mouse or drag to look · Esc menu · E talk\n' +
              'F or left click · Melee   I · Inventory\\n' +
              'Hold right click to draw a spell or aim a bow. Release to use.';
        if (role === 'superuser') controls.textContent += '\nC switch camera · ~ console';
    }
    function releaseInput(): void {
        if (document.pointerLockElement) document.exitPointerLock();
        input.reset(input.yaw, input.pitch);
    }

    function showMenu(open: boolean): void {
        hud.hidden = !open;
        if (open) {
            releaseInput();
            const controlled = snapshot?.entities.find(entity => entity.id === snapshot?.controlled_id);
            if (controlled && snapshot) rpg.update(controlled, snapshot);
            else rpg.clear();
            resume.focus();
        } else {
            rpg.close();
            input.focus();
        }
        updateHud();
    }

    function showDialogue(state: Dialogue | null, frame: Snapshot): void {
        if (!state) {
            if (!dialogue.hidden) {
                dialogue.hidden = true;
                hud.hidden = role === 'player';
                if (terminal.hidden) input.focus();
            }
            return;
        }
        if (dialogue.hidden) {
            releaseInput();
            hud.hidden = terminal.hidden = true;
            dialogue.hidden = false;
            ask.focus();
        }
        const partner = frame.entities.find(e => e.id === state.partner_id);
        const text = (node: HTMLElement, value: string) => {
            if (node.textContent !== value) node.textContent = value;
        };
        text(element('partner'), partner?.alias ?? '');
        text(element('question'), state.question ?? '');
        text(element('reply'), state.reply ?? '');
        choice = state.options[0];
        text(ask, (role === 'player' && touchDevice.matches ? '' : '1    ') + labels[choice]);
    }

    function choose(option: Choice): void {
        if (snapshot?.controlled_id != null) connection?.command('/choose ' + JSON.stringify({ choice: option }));
    }

    function updateCombat(player: EntityState, controlled: boolean, frame: Snapshot): void {
        const status = player.adventurer;
        input.combatEnabled = controlled && player.hp > 0 && !player.character?.change;
        input.bow = controlled && player.character?.equipment.left === 'bow';
        input.melee = controlled && [player.character?.equipment.left, player.character?.equipment.right]
            .some(item => item === 'dagger' || item === 'sword' || item === 'mace');
        if (controlled) rpg.update(player, frame);
        else rpg.clear();
        inviter = controlled ? status?.invitation ?? null : null;
        invitation.hidden = inviter === null;
        if (inviter !== null) {
            element('inviter').textContent = frame.entities.find(e => e.id === inviter)?.alias + ' invited you to a party';
        }
        showDialogue(controlled ? status?.dialogue ?? null : null, frame);
        meters[0].max = player.max_hp;
        meters[1].max = player.derived?.max_mana ?? 100;
        meters[2].max = player.derived?.max_stamina ?? 100;
        const values = [player.hp, status?.mana ?? 0, status?.stamina ?? 0];
        meters.forEach((meter, index) => {
            meter.parentElement!.hidden = index > 0 && !status;
            meter.value = values[index];
            element(`${meter.id}-value`).textContent = String(meter.value);
        });
        const nearby = frame.entities.filter(e => e.mob && Math.hypot(
            e.position[0] - player.position[0], e.position[2] - player.position[2]) <= 15);
        encounter.textContent = nearby.map(e => {
            const target = e.mob!.target_id;
            const focus = target === player.id ? ' you' : target ? ` #${target}` : '';
            return `${e.alias} #${e.id} · Lv ${e.level} · ${e.hp}/${e.max_hp} · ${e.mob!.state}${focus}`;
        }).join('\n');
        const last = status?.last_action;
        const target = frame.entities.find(e => e.id === last?.target_id);
        const result = last && frame.tick - last.tick < 25 && last.action !== 'talk'
            ? last.damage_type
                ? (target?.alias ?? '') + ' · ' + last.amount + ' ' + last.damage_type + (last.critical ? ' · Critical' : '')
                : last.action.replaceAll('_', ' ') + ' · ' + last.result.replaceAll('_', ' ') +
                    (last.result === 'healed' ? ' · +' + last.amount + ' HP' : '')
            : '';
        feedback.textContent = player.hp === 0 ? `Respawning in ${Math.ceil(player.respawn_ticks / 10)}s`
            : input.drawing ? input.bow ? 'Draw a line · Release to fire' : 'Draw a gesture · Release to use' : result;
        if (last?.action === 'talk' && frame.tick - last.tick < 25) {
            if (last.result === 'party_unavailable') feedback.textContent = 'Party full or player already grouped.';
            if (last.result === 'busy') feedback.textContent = 'Already in conversation.';
            if (last.result === 'out_of_reach') feedback.textContent = 'No NPC in reach.';
        }
        if (!controlled && role !== 'observer') feedback.textContent = 'Another controller has taken over this NPC.';
        crosshair.style.color = last?.result === 'hit' && frame.tick - last.tick < 4 ? '#ff866a' : 'white';
    }
    function toggleCamera(): void {
        if (role !== 'superuser') return;
        cameras.toggle();
        updateHud();
    }
    function log(text: string): void {
        output.textContent = (output.textContent + text + '\n').slice(-8000);
        output.scrollTop = output.scrollHeight;
    }
    function applyControl(frame: Snapshot): EntityState | undefined {
        const previous = snapshot?.controlled_id;
        const viewedId = frame.controlled_id ?? noviceId;
        if (playerId !== viewedId || (previous !== undefined && previous !== frame.controlled_id)) {
            playerId = viewedId;
            const angle = frame.entities.find(entity => entity.id === viewedId)?.yaw ?? 0;
            input.reset(angle);
            connection?.resetInput(angle);
            rpg.clear();
            inviter = null;
            invitation.hidden = true;
        }
        return frame.entities.find(entity => entity.id === viewedId);
    }

    function onMessage(message: ServerMessage): void {
        if (message.type === 'command_result') {
            if (message.result && typeof message.result === 'object' && 'queued' in message.result) return;
            log(JSON.stringify(message.result));
            return;
        }
        if (message.type === 'error') {
            if (joined && !terminal.hidden) { log(message.message); return; }
            lastError = `${message.code}: ${message.message}`;
            if (joined) { notice.hidden = false; notice.textContent = lastError; }
            else status.textContent = lastError;
            return;
        }
        if (message.type === 'joined') {
            joined = true;
            noviceId = message.npc_id;
            playerId = noviceId;
            element('instance').textContent = message.instance_id;
            if (role === 'observer') cameras.startObserver(); else cameras.startPlayer();
            connectPanel.hidden = true;
            hud.hidden = role === 'player';
            resume.hidden = role === 'observer';
            debugPanel.hidden = role !== 'observer';
            combat.hidden = role === 'observer';
            updateDebug();
            updateHud();
            input.focus();
        }
        if (message.type === 'snapshot') {
            if (snapshot && message.revision <= snapshot.revision) return;
            try { world.apply(message); }
            catch (error) {
                lastError = String(error);
                connection?.close();
                return;
            }
            const player = applyControl(message);
            snapshot = message;
            lastSnapshotTime = performance.now();
            const debug = message.debug;
            metrics.textContent = `Tick ${message.tick}${message.paused ? ' · Paused' : ''} · ${message.entities.length} entities`;
            characterStats.hidden = !player || message.controlled_id !== player.id;
            if (player && !characterStats.hidden) {
                for (const name of attributes) {
                    const value = element(name);
                    const text = String(player.stats[name]);
                    if (value.textContent !== text) value.textContent = text;
                }
            }
            if (player) {
                metrics.textContent += ` · ${player.alias} · Lv ${player.level} · ${player.zone}${player.safe_zone ? ' · Safe zone' : ''}`;
                metrics.textContent += ` · Position [${player.position.map(v => v.toFixed(2)).join(', ')}]`;
                updateCombat(player, message.controlled_id === player.id, message);
            } else {
                input.combatEnabled = false;
                input.bow = false;
                input.melee = false;
                rpg.clear();
                inviter = null;
                invitation.hidden = true;
                showDialogue(null, message);
            }
            updateHud();
            if (role === 'observer' && debug) {
                metrics.textContent += ` · Step ${debug.tick_ms.toFixed(2)} ms`;
                entities.textContent = message.entities.map(e => {
                        const behavior = e.mob ? ` ${e.mob.state}${e.mob.target_id ? ` → #${e.mob.target_id}` : ''}` : '';
                        return `#${e.id} ${e.alias} ${e.type} Lv ${e.level} ${e.hp}/${e.max_hp}${behavior}\n  ${e.zone} [${e.position.map(v => v.toFixed(1)).join(', ')}]`;
                    }).join('\n');
            }
        }
    }
    function start(selectedRole: Role): void {
        if (connection || renderFailed) return;
        role = selectedRole;
        lastError = '';
        status.textContent = 'Connecting to the Heavens server…';
        playerButton.disabled = observerButton.disabled = superuserButton.disabled = true;
        connection = new Connection(selectedRole, token.value, onMessage, () => {
            connection = null;
            role = null;
            joined = false;
            noviceId = playerId = null;
            terminal.hidden = true;
            output.textContent = command.value = '';
            snapshot = null;
            input.combatEnabled = false;
            world.clear();
            cameras.startObserver();
            if (document.pointerLockElement) document.exitPointerLock();
            hud.hidden = crosshair.hidden = notice.hidden = dialogue.hidden = combat.hidden = true;
            overlay.hidden = prompt.hidden = invitation.hidden = true;
            inviter = null;
            rpg.clear();
            connectPanel.hidden = false;
            playerButton.disabled = observerButton.disabled = superuserButton.disabled = renderFailed;
            status.textContent = lastError || 'Disconnected. You can connect again.';
            updateTouchControls();
        }, message => { lastError = message; status.textContent = message; });
        token.value = '';
    }
    playerButton.addEventListener('click', () => start('player'));
    observerForm.addEventListener('submit', event => {
        event.preventDefault();
        start(event.submitter === superuserButton ? 'superuser' : 'observer');
    });
    window.addEventListener('keydown', event => {
        if (!joined || event.repeat || confirm.open || !rotate.hidden) return;
        if (event.code === 'F3') {
            event.preventDefault();
            overlay.hidden = !overlay.hidden;
            return;
        }
        if (!dialogue.hidden) {
            if (event.key === 'Escape' || event.code === 'Digit2' || event.code === 'Digit1') {
                event.preventDefault();
                choose(event.code === 'Digit1' ? choice : 'exit');
            }
            return;
        }
        if (inviter !== null && (event.code === 'Digit1' || event.code === 'Digit2')) {
            event.preventDefault();
            respond(event.code === 'Digit1');
            return;
        }
        if (event.code === 'KeyI' && role !== 'observer' && terminal.hidden) {
            event.preventDefault();
            const open = hud.hidden || element('inventory').hidden;
            rpg.select(true);
            showMenu(open);
            return;
        }
        if (role === 'superuser' && !hud.hidden && terminal.hidden && event.key === 'Escape') {
            showMenu(false);
            return;
        }
        if (role === 'player' && event.key === 'Escape') {
            if (hud.hidden) rpg.select(false);
            event.preventDefault();
            showMenu(hud.hidden);
            return;
        }
        if (role !== 'superuser') return;
        if (event.code !== 'Backquote' && !(event.key === 'Escape' && !terminal.hidden)) return;
        event.preventDefault();
        terminal.hidden = !terminal.hidden;
        updateHud();
        if (terminal.hidden) {
            input.focus();
        } else {
            if (document.pointerLockElement) document.exitPointerLock();
            input.reset(input.yaw, input.pitch);
            command.focus();
        }
    });
    terminal.addEventListener('submit', event => {
        event.preventDefault();
        if (!joined || role !== 'superuser' || terminal.hidden) return;
        const line = command.value.trim();
        if (!line) return;
        log('> ' + line);
        connection?.command(line);
        command.value = '';
    });
    function respond(accept: boolean) {
        if (snapshot?.controlled_id != null && inviter !== null) connection?.command('/party ' + JSON.stringify({ action: accept ? 'accept' : 'decline', inviter }));
        if (hud.hidden && terminal.hidden) input.focus();
    }
    element('accept').onclick = () => respond(true);
    element('decline').onclick = () => respond(false);
    cameraButton.addEventListener('click', () => { toggleCamera(); input.focus(); });
    geometry.addEventListener('change', updateDebug);
    markers.addEventListener('change', updateDebug);
    resume.addEventListener('click', () => showMenu(false));
    menuToggle.addEventListener('click', () => {
        menuOptions.hidden = !menuOptions.hidden;
        menuToggle.setAttribute('aria-expanded', String(!menuOptions.hidden));
    });
    element('menu-character').addEventListener('click', () => { rpg.select(false); showMenu(true); });
    element('menu-inventory').addEventListener('click', () => { rpg.select(true); showMenu(true); });
    element('menu-settings').addEventListener('click', () => { rpg.select(false); showMenu(true); });
    prompt.addEventListener('click', () => input.use('talk'));
    ask.addEventListener('click', () => choose(choice));
    element('exit-conversation').addEventListener('click', () => choose('exit'));
    element('disconnect').addEventListener('click', () => connection?.close());
    window.addEventListener('pagehide', () => connection?.close());
    const resize = () => {
        const { innerWidth: width, innerHeight: height } = window;
        cameras.camera.aspect = width / Math.max(1, height);
        cameras.camera.updateProjectionMatrix();
        world.renderer.setSize(width, height);
    };
    window.addEventListener('resize', resize);
    touchDevice.addEventListener('change', updateHud);
    landscape.addEventListener('change', updateHud);
    resize();
    updateTouchControls();
    let previous = performance.now();
    let sampleStart = previous;
    let frames = 0;
    let fps = 0;
    world.renderer.setAnimationLoop(() => {
        const now = performance.now();
        const dt = Math.min(0.1, (now - previous) / 1000);
        previous = now;
        input.update(dt);
        frames++;
        if (now - sampleStart >= 500) {
            fps = Math.round(frames * 1000 / (now - sampleStart));
            frames = 0;
            sampleStart = now;
        }
        if (!overlay.hidden && snapshot) {
            const player = snapshot.entities.find(entity => entity.id === playerId);
            const position = player?.position ?? cameras.camera.position.toArray();
            frameRate.textContent = fps + ' FPS';
            mapInfo.textContent = snapshot.map_id + ' / ' + (player?.zone ?? snapshot.instance_id);
            positionInfo.textContent = 'XYZ ' + position.map(value => value.toFixed(2)).join('  ');
        }
        world.update(dt, playerId, cameras.mode === 'first_person', input.drawing && input.bow);
        cameras.update(dt, world.position(playerId));
        try {
            world.renderer.render(world.scene, cameras.camera);
        } catch (error) {
            renderFailed = true;
            playerButton.disabled = observerButton.disabled = superuserButton.disabled = true;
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
        if (joined && !snapshot?.paused && now - lastSnapshotTime > 2000) {
            notice.textContent = 'Waiting for live server snapshots…';
            notice.hidden = false;
        } else if (notice.textContent === 'Waiting for live server snapshots…') notice.hidden = true;
    });
    window.setInterval(() => {
        if (joined && dialogue.hidden && snapshot?.controlled_id != null) connection?.move(input.forward, input.strafe, input.yaw);
    }, 50);
    status.textContent = 'WebGPU ready. Choose a session.';
    playerButton.disabled = observerButton.disabled = superuserButton.disabled = false;
}

main().catch(error => {
    console.error(error);
    element('status').textContent = error instanceof Error ? error.message : String(error);
});
