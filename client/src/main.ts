import './style.css';
import { GameAudio } from './audio';
import { version as clientVersion } from '../package.json';
import { CameraManager } from './camera';
import { Control } from './control';
import { Input } from './input';
import { Connection } from './network';
import { RpgMenu, attributes, gearNames } from './rpg';
import type { Choice, Dialogue, EntityState, Role, ServerMessage, Snapshot } from './protocol';
import { WorldRenderer } from './rendering';
import { slashHeight } from './physics';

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
    const soundButton = element<HTMLButtonElement>('sound-toggle');
    const audio = new GameAudio(soundButton);
    const mode = element('mode');
    const metrics = element('metrics');
    const controls = element('controls');
    const cameraButton = element<HTMLButtonElement>('camera');
    const aimGuide = element('aim-guide');
    const attackEffect = element('attack-effect');
    const combatStatus = element('combat-status');
    let attackTick = -1;
    const prompt = element('talk-prompt');
    const overlay = element('performance');
    const frameRate = element('frame-rate');
    const mapInfo = element('map-info');
    const positionInfo = element('position-info');
    const characterStats = element('character-stats');
    const invitation = element('invitation');
    let inviter: number | null = null;
    const rpg = new RpgMenu((name, args) => connection?.gameplay(name, args));
    const debugPanel = element('debug');
    const geometry = element<HTMLInputElement>('geometry');
    const markers = element<HTMLInputElement>('markers');
    const entities = element('entities');
    const notice = element('notice');
    const combat = element('combat');
    const bodyStatus = element('body-status');
    const bodyHealth = element('body-health');
    const heldWeapon = element('held-weapon');
    const wornArmor = element('worn-armor');
    const damageFlash = element('damage-flash');
    const rearHit = element('rear-hit');
    const dialogue = element('dialogue');
    const ask = element<HTMLButtonElement>('ask');
    const resume = element('resume');
    const shop = element('shop');
    const weapons = [
        ['buy_sword', 'Sword · 30 base damage', 'sword'],
        ['buy_longbow', 'Longbow · 20 damage at full draw', 'longbow'],
        ['buy_wand', 'Mage wand · +25% Bolt and Fire Bolt damage', 'wand'],
    ] as const;
    const labels = { information: 'Get information', another: 'Ask another question', again: 'Ask again', invite: 'Invite to party', exit: 'Exit conversation' };
    let choice: keyof typeof labels = 'information';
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

    element('client-version').textContent = 'v' + clientVersion;
    status.textContent = 'Loading portal information…';
    const portal = await fetch('/portal', { cache: 'no-store', signal: AbortSignal.timeout(15000) });
    if (!portal.ok) throw new Error('Cannot load the portal.');
    element('server-version').textContent = portal.headers.get('x-heavens-server-version') ?? 'Unknown';
    const { map } = await portal.json() as { map: string };
    const entry = await WorldRenderer.create(viewport, map, message => { status.textContent = message; });
    let world = entry;
    let loading: Promise<WorldRenderer> | null = null;
    let latest: Snapshot | null = null;
    let connection: Connection | null = null;
    let role: Role | null = null;
    let snapshot: Snapshot | null = null;
    let joined = false;
    let lastError = '';
    let lastSnapshotTime = 0;
    let renderFailed = false;
    const physicsPanel = element('physics');
    const observerStats = element('physics-observer');
    const playerStats = element('physics-player');
    const peaks = { step: 0, solve: 0, client: 0 };
    let pendingFrame: number | null = null;
    function timing(key: keyof typeof peaks, ms: number) {
        peaks[key] = Math.max(peaks[key], ms);
        const latest = element(key + '-ms');
        const peak = element(key + '-peak');
        latest.textContent = ms.toFixed(2) + ' ms';
        peak.textContent = peaks[key].toFixed(2) + ' ms';
        latest.classList.toggle('over-budget', ms >= 100);
        peak.classList.toggle('over-budget', peaks[key] >= 100);
    }
    let showBoxes = true;
    const input = new Input(world.renderer.domElement, toggleCamera,
        element<HTMLCanvasElement>('gesture'), action => {
            const physics = snapshot?.physics ?? snapshot?.debug?.physics;
            const id = snapshot?.controlled_id;
            const height = physics && id != null && action.type === 'attack' && (action.kind === 'melee' || action.kind === 'heavy_strike')
                ? slashHeight(physics, id, action.yaw, input.pitch) : undefined;
            connection?.act(action, height);
        }, {
            stick: element('touch-stick'), thumb: element('touch-thumb'),
            look: element('touch-look'), lookThumb: element('touch-look-thumb'), drawZone: element('touch-draw-zone'),
        });
    const cameras = new CameraManager(input, world.map);
    world.attachCamera(cameras.camera);
    cameras.startObserver();

    function updateDebug(): void {
        const physics = !!snapshot?.debug?.physics;
        world.debug(role !== 'player' && geometry.checked && !physics, role === 'observer' && markers.checked);
        world.physics.group.visible = physics && showBoxes && geometry.checked;
        physicsPanel.hidden = !physics || (role !== 'observer' && !world.physics.group.visible);
        hud.classList.toggle('physics-observer', physics && role === 'observer');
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
        aimGuide.hidden = !input.drawing || !joined || snapshot?.controlled_id == null || role === 'observer' ||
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
            (state.price === null ? ask : element("buy-sword")).focus();
        }
        const partner = frame.entities.find(e => e.id === state.partner_id);
        const text = (node: HTMLElement, value: string) => {
            if (node.textContent !== value) node.textContent = value;
        };
        text(element('partner'), state.price !== null ? 'Weapon smith' : partner?.alias ?? '');
        shop.hidden = state.price === null;
        ask.hidden = !shop.hidden;
        const exit = element('exit-conversation');
        if (state.price !== null) {
            const character = frame.entities.find(e => e.id === frame.controlled_id)?.character;
            text(element('question'), character?.gold + ' gold');
            text(element('reply'), state.reply ?? '');
            text(exit, 'Esc    Leave shop');
            for (const [option, label, gear] of weapons) {
                const button = element<HTMLButtonElement>(option.replace('_', '-'));
                const owned = character?.inventory.includes(gear);
                text(button, label + ' · ' + (owned ? 'Owned' : state.price + ' gold'));
                button.disabled = !!owned;
                button.onclick = () => choose(option);
            }
            return;
        }
        text(exit, '2    Exit conversation');
        text(element('question'), state.question ?? '');
        text(element('reply'), state.reply ?? '');
        choice = state.options[0] as keyof typeof labels;
        text(ask, (role === 'player' && touchDevice.matches ? '' : '1    ') + labels[choice]);
    }

    function choose(option: Choice): void {
        connection?.gameplay('/choose', { choice: option });
    }

    function updateDamage(frame: Snapshot): void {
        if (!snapshot || frame.controlled_id === null || frame.controlled_id !== snapshot.controlled_id) return;
        const previousTick = snapshot.tick;
        const hits = frame.combat_events.filter(event => event.result === 'hit' && event.amount > 0 &&
            event.target_id === frame.controlled_id && event.tick > previousTick && (!frame.paused || event.tick === frame.tick));
        if (!hits.length) return;
        cameras.shake(true);
        damageFlash.getAnimations().forEach(animation => animation.cancel());
        damageFlash.animate([{ opacity: .8 }, { opacity: 0 }], { duration: 450, easing: 'ease-out' });
        if (hits.some(hit => hit.from_behind)) {
            rearHit.getAnimations().forEach(animation => animation.cancel());
            rearHit.animate([{ opacity: 1 }, { opacity: 1, offset: .45 }, { opacity: 0 }], 850);
        }
    }

    function updateCombat(player: EntityState, controlled: boolean, frame: Snapshot): void {
        const status = player.adventurer;
        const equipment = controlled ? player.character?.equipment : undefined;
        bodyStatus.hidden = !equipment;
        if (equipment) {
            const weapon = equipment.right ?? equipment.left;
            heldWeapon.textContent = weapon ? gearNames[weapon] : 'Unarmed';
            wornArmor.textContent = equipment.armor ? gearNames[equipment.armor] : 'No armor';
            bodyHealth.style.setProperty('--hp', 100 * player.hp / player.max_hp + '%');
            bodyHealth.setAttribute('aria-label', player.hp + ' of ' + player.max_hp + ' HP');
        }
        input.setCombatState(
            controlled && player.hp > 0 && !player.character?.change,
            controlled && (player.character?.equipment.left === 'bow' || player.character?.equipment.left === 'longbow'),
            controlled && [player.character?.equipment.left, player.character?.equipment.right]
                .some(item => item === 'dagger' || item === 'sword' || item === 'mace'),
        );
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
        if (controlled && player.hp > 0 && !status?.dialogue && world.definition.passage) {
            const door = world.definition.passage;
            const dx = (door.max[0] + door.min[0]) / 2 - player.position[0];
            const dz = (door.max[1] + door.min[1]) / 2 - player.position[2];
            if (Math.hypot(dx, dz) < 4 && dx * Math.sin(player.yaw) + dz * Math.cos(player.yaw) < 0) {
                feedback.textContent = last?.action === 'travel' && frame.tick - last.tick < 25
                    ? 'Entrance unavailable. Step back and try again.'
                    : 'Walk through to enter the ' + door.destination;
            }
        }
        if (status?.dialogue) feedback.textContent = '';
        if (!controlled && role !== 'observer') feedback.textContent = 'Another controller has taken over this NPC.';
        combatStatus.hidden = !controlled || !(player.in_combat || player.slowed);
        const statusText = player.slowed ? 'In combat · Slowed' : 'In combat';
        if (combatStatus.textContent !== statusText) combatStatus.textContent = statusText;
        const attack = player.attack;
        if (controlled && attack && frame.tick - attack.tick < 3 && attack.tick !== attackTick) {
            attackTick = attack.tick;
            const weapon = player.character?.equipment.right;
            const effect = attack.kind === 'melee' || attack.kind === 'heavy_strike'
                ? weapon === 'dagger' || weapon === 'sword' ? 'slash' : 'blunt'
                : attack.kind === 'ranged' || attack.kind === 'double_shot' ? 'arrow' : attack.kind;
            attackEffect.dataset.kind = effect;
            attackEffect.getAnimations().forEach(animation => animation.cancel());
            attackEffect.animate([
                { opacity: 0, transform: 'translate(-50%, -50%) scale(.3)' },
                { opacity: .9, transform: 'translate(-50%, -50%) scale(1)', offset: .35 },
                { opacity: 0, transform: 'translate(-50%, -50%) scale(1.35)' },
            ], { duration: 270, easing: 'ease-out' });
        }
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
    function resetControl(actor: string | null, angle: number): void {
        bodyStatus.hidden = true;
        cameras.shake(false);
        for (const effect of [damageFlash, rearHit]) effect.getAnimations().forEach(animation => animation.cancel());
        input.reset(angle);
        input.setCombatState(false);
        connection?.resetInput(actor, angle);
        rpg.clear();
        inviter = null;
        invitation.hidden = true;
    }
    const control = new Control(resetControl);

    function onMessage(message: ServerMessage, received = performance.now()): void {
        if (message.type === 'command_result') {
            if (message.result && typeof message.result === 'object' && 'queued' in message.result) return;
            log(JSON.stringify(message.result));
            return;
        }
        if (message.type === 'error') {
            if (message.code === 'travel_unavailable') { feedback.textContent = message.message; return; }
            if (joined && !terminal.hidden) { log(message.message); return; }
            lastError = `${message.code}: ${message.message}`;
            if (joined) { notice.hidden = false; notice.textContent = lastError; }
            else status.textContent = lastError;
            return;
        }
        if (message.type === 'joined') {
            peaks.step = peaks.solve = peaks.client = 0;
            pendingFrame = null;
            for (const cell of observerStats.querySelectorAll('td')) {
                cell.textContent = '—';
                cell.classList.remove('over-budget');
            }
            if (joined) {
                snapshot = null;
                lastSnapshotTime = performance.now();
                control.clear();
                world.clear();
                dialogue.hidden = true;
                notice.hidden = true;
            }
            joined = true;
            audio.setWorld(true);
            hud.querySelector('.panel-heading')!.append(soundButton);
            control.join(message.npc_id);
            element('instance').textContent = message.instance_id;
            if (role === 'observer') cameras.startObserver(); else cameras.startPlayer();
            connectPanel.hidden = true;
            hud.hidden = role === 'player';
            resume.hidden = role === 'observer';
            debugPanel.hidden = role === 'player';
            combat.hidden = role === 'observer';
            updateDebug();
            updateHud();
            input.focus();
        }
        if (message.type === 'snapshot') {
            if (snapshot && message.revision <= snapshot.revision) return;
            if (world.definition.id !== message.map_id) {
                latest = message;
                if (loading) return;
                const current = connection;
                notice.textContent = 'Entering ' + message.instance_id + '…';
                notice.hidden = false;
                loading = entry.loadMap(message.map_id);
                loading.then(next => {
                    if (connection !== current || !latest) return;
                    world = next;
                    cameras.map = next.map;
                    world.attachCamera(cameras.camera);
                    notice.hidden = true;
                    updateDebug();
                    const frame = latest;
                    latest = null;
                    loading = null;
                    onMessage(frame);
                }).catch(error => {
                    if (connection !== current) return;
                    lastError = String(error);
                    connection?.close();
                });
                return;
            }
            try { world.apply(message); }
            catch (error) {
                lastError = String(error);
                connection?.close();
                return;
            }
            const player = control.apply(message);
            const physics = message.debug?.physics;
            if (physics && !snapshot?.debug?.physics && role === 'observer' && message.map_id === 'physics') {
                cameras.frameArena(physics);
            }
            if (physics && !snapshot?.debug?.physics && role === 'superuser' && message.map_id === 'physics') {
                hud.hidden = true;
                cameras.mode = 'third_person';
                input.reset(input.yaw, -0.19);
                input.focus();
            }
            updateDamage(message);
            snapshot = message;
            if (physics && role === 'observer') {
                observerStats.hidden = false;
                playerStats.hidden = true;
                element('physics-weapon').textContent = 'Physics · ' + physics.actors.length + ' actors';
                if (!message.paused) {
                    timing('step', message.debug!.tick_ms);
                    const solves = physics.actors.flatMap(a => a.solve_ms === null ? [] : [a.solve_ms]);
                    if (solves.length) timing('solve', Math.max(...solves));
                    // Measure the oldest snapshot waiting for this frame.
                    pendingFrame ??= received;
                }
                updateDebug();
            } else if (physics) {
                observerStats.hidden = true;
                playerStats.hidden = false;
                const actor = physics.actors.find(a => a.id === message.controlled_id);
                const frame = actor?.frame;
                element('physics-weapon').textContent = frame ? 'Physics · ' + frame.blade.label : 'Physics';
                const phase = actor?.solving ? 'Solving…' : frame?.phase ?? 'Ready';
                element('physics-phase').textContent = phase + (frame ? ' · ' + Math.round(frame.progress * 100) + '%' : '');
                element('physics-hit').textContent = actor?.contact
                    ? actor.contact + ' · ' + ((actor.fraction ?? 0) * 100).toFixed(2) + '% of arc time' : 'No swing yet';
                element('physics-position').textContent = 'XYZ  ' + (player?.position ?? []).map(v => v.toFixed(2)).join('  ');
                element('physics-time').textContent = 'Tick ' + message.tick + (actor?.solve_ms != null ? ' · Solve ' + actor.solve_ms.toFixed(0) + ' ms' : '');
                updateDebug();
            }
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
                input.setCombatState(false);
                rpg.clear();
                inviter = null;
                invitation.hidden = true;
                showDialogue(null, message);
            }
            updateHud();
            if (role === 'observer' && debug) {
                if (!physics) metrics.textContent += ` · Step ${debug.tick_ms.toFixed(2)} ms`;
                entities.textContent = message.entities.map(e => {
                        if (physics) return `${e.alias} · ${e.hp}/${e.max_hp}`;
                        const behavior = e.mob ? ` ${e.mob.state}${e.mob.target_id ? ` → #${e.mob.target_id}` : ''}` : '';
                        return `#${e.id} ${e.alias} ${e.type} Lv ${e.level} ${e.hp}/${e.max_hp}${behavior}\n  ${e.zone} [${e.position.map(v => v.toFixed(1)).join(', ')}]`;
                    }).join('\n');
            }
        }
    }
    function start(selectedRole: Role): void {
        if (connection || renderFailed) return;
        audio.beginJoin();
        role = selectedRole;
        lastError = '';
        status.textContent = 'Connecting to the Heavens server…';
        playerButton.disabled = observerButton.disabled = superuserButton.disabled = true;
        connection = new Connection(selectedRole, token.value, onMessage, () => {
            control.clear();
            connection = null;
            role = null;
            joined = false;
            audio.setWorld(false);
            connectPanel.querySelector('.panel-heading')!.append(soundButton);
            terminal.hidden = true;
            output.textContent = command.value = '';
            snapshot = latest = null;
            pendingFrame = null;
            loading = null;
            world.clear();
            world = entry;
            cameras.map = entry.map;
            world.attachCamera(cameras.camera);
            cameras.startObserver();
            if (document.pointerLockElement) document.exitPointerLock();
            attackTick = -1;
            hud.hidden = aimGuide.hidden = combatStatus.hidden = notice.hidden = dialogue.hidden = combat.hidden = true;
            overlay.hidden = prompt.hidden = invitation.hidden = physicsPanel.hidden = true;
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
        if (event.code === 'KeyH' && snapshot?.debug?.physics && terminal.hidden) {
            showBoxes = !showBoxes;
            updateDebug();
            return;
        }
        if (event.code === 'F3') {
            event.preventDefault();
            overlay.hidden = !overlay.hidden;
            return;
        }
        if (!dialogue.hidden) {
            if (event.key === 'Escape' || (shop.hidden && (event.code === 'Digit2' || event.code === 'Digit1'))) {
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
        if (inviter !== null) connection?.gameplay('/party', { action: accept ? 'accept' : 'decline', inviter });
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
        if (pendingFrame !== null) {
            timing('client', now - pendingFrame);
            pendingFrame = null;
        }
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
            const player = snapshot.entities.find(entity => entity.id === control.viewedId);
            const position = player?.position ?? cameras.camera.position.toArray();
            frameRate.textContent = fps + ' FPS';
            mapInfo.textContent = snapshot.map_id + ' / ' + (player?.zone ?? snapshot.instance_id);
            positionInfo.textContent = 'XYZ ' + position.map(value => value.toFixed(2)).join('  ');
        }
        aimGuide.hidden = !input.drawing || cameras.mode !== 'first_person';
        const draw = input.bowDraw;
        world.update(dt, control.viewedId, cameras.mode === 'first_person', {
            forward: input.forward, strafe: input.strafe, yaw: input.yaw, draw,
        });
        cameras.update(dt, world.position(control.viewedId));
        const drawing = draw && snapshot?.entities.some(entity =>
            entity.id === snapshot?.controlled_id && entity.can_attack);
        audio.update(cameras.camera, snapshot, lastSnapshotTime, drawing ? draw.strength : 0);
        try {
            world.renderDamage(cameras.camera);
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
        if (joined && !loading && !snapshot?.paused && now - lastSnapshotTime > 2000) {
            notice.textContent = 'Waiting for live server snapshots…';
            notice.hidden = false;
        } else if (notice.textContent === 'Waiting for live server snapshots…') notice.hidden = true;
    });
    window.setInterval(() => {
        if (joined && dialogue.hidden && snapshot?.controlled_id != null) {
            connection?.move(input.forward, input.strafe, input.yaw, input.bowDraw);
        }
    }, 50);
    status.textContent = 'WebGPU ready. Choose a session.';
    playerButton.disabled = observerButton.disabled = superuserButton.disabled = false;
}

main().catch(error => {
    console.error(error);
    element('status').textContent = error instanceof Error ? error.message : String(error);
});
