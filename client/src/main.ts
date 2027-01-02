import './style.css';
import { GameAudio } from './audio';
import { CombatPresentation, type CombatFrame } from './combat-presentation';
import { version as clientVersion } from '../package.json';
import { CameraManager, eyeHeight } from './camera';
import { Control } from './control';
import { Input } from './input';
import { InstanceSnapshots } from './instance-snapshots';
import { Connection } from './network';
import { RpgMenu, attributes, gearNames } from './rpg';
import { equipmentOf, type Choice, type Dialogue, type EntityState, type Role, type ServerMessage, type Snapshot } from './protocol';
import { WorldRenderer } from './rendering';
import { CombatAim } from './physics';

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
    const reducedMotion = window.matchMedia('(prefers-reduced-motion: reduce)');
    const cameraImpacts = element<HTMLInputElement>('camera-impacts');
    let presentation: CombatPresentation | undefined;
    let tickHz: number;
    try { cameraImpacts.checked = localStorage.getItem('heavens.cameraImpacts') !== 'off'; } catch { /* Optional storage. */ }
    cameraImpacts.onchange = () => {
        cameras.clearImpulse();
        try { localStorage.setItem('heavens.cameraImpacts', cameraImpacts.checked ? 'on' : 'off'); } catch { /* Session only. */ }
    };
    const mode = element('mode');
    const metrics = element('metrics');
    const controls = element('controls');
    const cameraButton = element<HTMLButtonElement>('camera');
    const aimGuide = element('aim-guide');
    const attackStar = element('attack-star');
    const weaponCue = element('weapon-cue');
    const incomingCue = element('incoming-cue');
    const focusMarker = element('focus-marker');
    const aim = new CombatAim();
    const attackEffect = element('attack-effect');
    const combatStatus = element('combat-status');
    let attackTick = -1;
    const prompt = element('talk-prompt');
    const interactionLabel = element('interaction-label');
    const practice = element('practice');
    const practiceHint = element('practice-hint');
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
    const defeat = element('defeat');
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
    let connection: Connection | null = null;
    let role: Role | null = null;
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
    const input: Input = new Input(world.renderer.domElement, toggleCamera,
        element<HTMLCanvasElement>('gesture'), action => connection?.act(action), {
            stick: element('touch-stick'), thumb: element('touch-thumb'),
            look: element('touch-look'), lookThumb: element('touch-look-thumb'), drawZone: element('touch-draw-zone'),
            evade: element('touch-evade'),
            spell: element('touch-spell'),
        }, () => aim.height(input), (action, point) => {
            if (action === 'clear') aim.clear();
            else aim.select(cameras.camera, point);
        });
    const cameras = new CameraManager(input, world.map);
    world.attachCamera(cameras.camera);
    cameras.startObserver();

    function updateDebug(): void {
        const physics = !!snapshots.snapshot?.debug?.physics;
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
        const ready = snapshots.snapshot !== null;
        touchControls.hidden = !touchPlayer || portrait || !ready || !hud.hidden || !dialogue.hidden;
        input.setTouchEnabled(!touchControls.hidden);
        gameMenu.hidden = !ready || role === 'observer' || portrait || !hud.hidden || !dialogue.hidden;
        if (gameMenu.hidden) { menuOptions.hidden = true; menuToggle.setAttribute('aria-expanded', 'false'); }
    }

    function text(node: HTMLElement, value: string): void {
        if (node.textContent !== value) node.textContent = value;
    }

    function updateHud(): void {
        updateTouchControls();
        mode.textContent = role === 'observer' ? 'Observer · Free camera' : cameras.mode === 'third_person' ? 'Player · Third person' : 'Player · First person';
        const snapshot = snapshots.snapshot;
        cameraButton.hidden = role !== 'superuser' || !snapshot;
        cameraButton.textContent = cameras.mode === 'third_person' ? 'First person (C)' : 'Third person (C)';
        const player = snapshot?.entities.find(entity => entity.id === snapshot?.controlled_id);
        const canEnter = player?.adventurer?.can_enter;
        prompt.hidden = !(canEnter || player?.adventurer?.can_talk) || !dialogue.hidden || !terminal.hidden ||
            (role === 'player' && !hud.hidden) || input.drawing || input.drawingBow || input.preparing;
        if (!prompt.hidden) text(interactionLabel, canEnter ? 'Enter sewer' : 'Talk');
        controls.textContent = role === 'player' && touchDevice.matches
            ? 'Move and look with the sticks. Open Menu → Inventory to change equipment.\n' +
              'Melee · See Options for your attack gestures. Move sideways or back and tap Evade.\n' +
              'Bow · Hold the zone, aim with the right stick and release.\n' +
              'Crystal book · Stand still and draw a spell in the zone. With a wand and weapon, tap Spell first.'
            : role === 'observer'
            ? 'WASD fly · Q/E down/up · Shift boost · Click scene to lock mouse, or drag to look · Esc unlock'
            : 'WASD move · Click to lock mouse or drag to look · Esc menu · E interact\n' +
              'Press I to equip the crystal book, bow or another weapon.\n' +
              'Hold left click and move to select a cut. Release to strike. Use Space without mouse lock.\n' +
              'R thrust · Q guard · Shift + side or back evade · Tab focus\n' +
              'Hold right click to draw a spell or bow. Release to use. R cancels a bow draw.';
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
            const snapshot = snapshots.snapshot;
            const controlled = snapshot?.entities.find(entity => entity.id === snapshot?.controlled_id);
            if (controlled && snapshot) rpg.update(controlled, snapshot);
            else rpg.clear();
            hud.scrollTop = 0;
            resume.focus({ preventScroll: true });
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

    function updateDamage(frame: CombatFrame, player: number): void {
        if (cameraImpacts.checked && !reducedMotion.matches) cameras.impact(frame.events, player);
        const hits = frame.events.filter(event => event.result === 'hit' && event.amount > 0 && event.target_id === player);
        if (!hits.length) return;
        damageFlash.getAnimations().forEach(animation => animation.cancel());
        damageFlash.animate([{ opacity: .8 }, { opacity: 0 }], { duration: 450, easing: 'ease-out' });
        if (hits.some(hit => hit.from_behind)) {
            rearHit.getAnimations().forEach(animation => animation.cancel());
            rearHit.animate([{ opacity: 1 }, { opacity: 1, offset: .45 }, { opacity: 0 }], 850);
        }
    }

    function updateCombat(player: EntityState, controlled: boolean, frame: Snapshot): void {
        const status = player.adventurer;
        const equipment = controlled ? equipmentOf(player) : undefined;
        bodyStatus.hidden = !equipment;
        if (equipment) {
            const weapon = equipment.right ?? equipment.left;
            heldWeapon.textContent = weapon ? gearNames[weapon] : 'Unarmed';
            wornArmor.textContent = equipment.armor ? gearNames[equipment.armor] : 'No armor';
            bodyHealth.style.setProperty('--hp', 100 * player.hp / player.max_hp + '%');
            bodyHealth.setAttribute('aria-label', player.hp + ' of ' + player.max_hp + ' HP');
        }
        input.setCombatState(controlled && player.hp > 0 && !player.character?.change, player);
        if (controlled) aim.apply(frame, player);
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
        const stamina = status?.stamina ?? player.mob?.stamina;
        const values = [player.hp, status?.mana ?? 0, stamina ?? 0];
        meters.forEach((meter, index) => {
            meter.parentElement!.hidden = index === 1 ? !status : index === 2 && stamina === undefined;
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
        feedback.textContent = player.hp === 0 ? `Respawning in ${Math.ceil(player.respawn_ticks / tickHz)}s`
            : input.drawing ? 'Draw a gesture · Release to use' : result;
        if (last?.action === 'talk' && frame.tick - last.tick < 25) {
            if (last.result === 'party_unavailable') feedback.textContent = 'Party full or player already grouped.';
            if (last.result === 'busy') feedback.textContent = 'Already in conversation.';
            if (last.result === 'out_of_reach') feedback.textContent = 'No NPC in reach.';
        }
        const door = world.definition.passage;
        if (controlled && player.hp > 0 && !status?.dialogue && door) {
            const dx = (door.max[0] + door.min[0]) / 2 - player.position[0];
            const dz = (door.max[1] + door.min[1]) / 2 - player.position[2];
            if (last?.action === 'travel' && frame.tick - last.tick < 25) {
                feedback.textContent = 'Entrance unavailable. Step back and try again.';
            } else if (!door.requires_interaction && Math.hypot(dx, dz) < 4 && dx * Math.sin(player.yaw) + dz * Math.cos(player.yaw) < 0) {
                feedback.textContent = 'Walk through to enter the ' + door.destination;
            }
        }
        if (status?.dialogue) feedback.textContent = '';
        if (!controlled && role !== 'observer') feedback.textContent = 'Another controller has taken over this NPC.';
        combatStatus.hidden = !controlled || !player.hp || !player.in_combat;
        const attack = player.attack;
        if (controlled && attack && frame.tick - attack.tick < 3 && attack.tick !== attackTick) {
            attackTick = attack.tick;
            const direction = player.combat.direction;
            const effect = attack.kind === 'melee'
                ? direction === 'overhead' ? 'overhead' : direction === 'thrust' || direction === 'punch' ? 'thrust' : 'slash'
                : attack.kind === 'ranged' ? 'arrow' : attack.kind;
            attackEffect.dataset.kind = effect;
            attackEffect.getAnimations().forEach(animation => animation.cancel());
            attackEffect.animate([
                { opacity: 0, transform: 'translate(-50%, -50%) scale(.3)' },
                { opacity: attack.kind === 'melee' ? .35 : .9, transform: 'translate(-50%, -50%) scale(1)', offset: .35 },
                { opacity: 0, transform: 'translate(-50%, -50%) scale(1.35)' },
            ], { duration: 270, easing: 'ease-out' });
        }
    }
    const directions = {
        overhead: '↓', upper_left: '↘', upper_right: '↙', lower_left: '↗', lower_right: '↖',
        thrust: '↑', punch: '↑',
    };

    function updateWeaponCues(frame: Snapshot | null, dt: number): number {
        const player = frame?.entities.find(e => e.id === frame.controlled_id);
        if (!frame || !player?.hp || player.character?.change || !dialogue.hidden || !terminal.hidden || !hud.hidden) {
            aimGuide.hidden = attackStar.hidden = weaponCue.hidden = incomingCue.hidden = focusMarker.hidden = practice.hidden = true;
            return 0;
        }
        const hint = frame.map_id === 'village' && player.training && rotate.hidden && notice.hidden ? input.practiceHint : '';
        practice.hidden = !hint;
        if (hint) text(practiceHint, hint);
        const { combat, motion } = player;
        if (!input.preparing && !input.drawing && !input.drawingBow && combat.phase !== 'swing' && combat.phase !== 'return') {
            aim.follow(input, dt);
        }
        const draw = input.drawingBow ? motion.draw : null;
        aimGuide.hidden = cameras.mode !== 'first_person' || !(input.drawing || (player.training && input.drawingBow));
        const direction = input.preparing ? input.direction : combat.phase === 'preparing' ? combat.direction : null;
        const ready = combat.phase === 'ready' && (player.training || !player.safe_zone);
        const posture = cameras.mode === 'first_person' && equipmentOf(player) && !input.drawing && !input.drawingBow
            ? direction ?? (ready ? input.meleeDirection : null) : null;
        attackStar.hidden = !posture;
        if (posture && attackStar.dataset.direction !== posture) {
            attackStar.dataset.direction = posture;
            attackStar.setAttribute('aria-label', posture.replace('_', ' '));
        }
        const cue = input.drawingBow ? Math.round((draw?.strength ?? 0) * 100) + '%'
            : posture && direction ? ''
            : direction ? directions[direction] + ' ' + direction.replace('_', ' ')
            : combat.riposte_until > frame.tick ? 'Riposte' : combat.phase === 'guard' ? 'Guard' : '';
        weaponCue.hidden = !cue;
        weaponCue.classList.toggle('riposte', cue === 'Riposte');
        if (weaponCue.textContent !== cue) weaponCue.textContent = cue;
        const incoming = !input.bow && player.character?.equipment.right !== 'book' && player.can_attack ? aim.incoming(input, frame.tick) : undefined;
        incomingCue.hidden = !incoming?.combat.direction;
        if (incoming?.combat.direction) {
            const text = 'Block ' + directions[incoming.combat.direction];
            if (incomingCue.textContent !== text) incomingCue.textContent = text;
        }
        return draw?.strength ?? 0;
    }

    function toggleCamera(): void {
        if (role !== 'superuser' || !snapshots.snapshot) return;
        cameras.toggle();
        updateHud();
    }
    function log(text: string): void {
        output.textContent = (output.textContent + text + '\n').slice(-8000);
        output.scrollTop = output.scrollHeight;
    }
    function resetControl(actor: string | null, angle: number): void {
        cameras.clearImpulse();
        for (const effect of [damageFlash, rearHit, meters[2]]) effect.getAnimations().forEach(animation => animation.cancel());
        input.reset(angle);
        attackStar.hidden = weaponCue.hidden = incomingCue.hidden = focusMarker.hidden = aimGuide.hidden = true;
        input.setCombatState(false);
        connection?.resetInput(actor, angle);
        rpg.clear();
        inviter = null;
        invitation.hidden = true;
    }
    const control = new Control(resetControl);
    const snapshots = new InstanceSnapshots(
        id => entry.loadMap(id),
        activate,
        error => {
            lastError = String(error);
            connection?.close();
        },
        entry,
    );

    function onMessage(message: ServerMessage, received: number): void {
        if (message.type === 'welcome') tickHz = message.tick_hz;
        if (message.type === 'command_result') {
            if (message.result && typeof message.result === 'object' && 'queued' in message.result) return;
            log(JSON.stringify(message.result));
            return;
        }
        if (message.type === 'error') {
            if (message.code === 'travel_unavailable') { feedback.textContent = message.message; return; }
            if (snapshots.joined && !terminal.hidden) { log(message.message); return; }
            lastError = `${message.code}: ${message.message}`;
            if (snapshots.joined) { notice.hidden = false; notice.textContent = lastError; }
            else status.textContent = lastError;
            return;
        }
        if (message.type === 'joined') {
            defeat.hidden = true;
            presentation = new CombatPresentation(tickHz);
            snapshots.join(message.instance_id);
            control.clear();
            control.join(message.npc_id);
            releaseInput();
            audio.setWorld(true);
            dialogue.hidden = terminal.hidden = true;
            attackEffect.getAnimations().forEach(animation => animation.cancel());
            pendingFrame = null;
            notice.textContent = 'Entering ' + message.instance_id + '…';
            notice.hidden = false;
            updateHud();
        }
        if (message.type === 'snapshot') snapshots.receive(message, received);
    }

    function activate(next: WorldRenderer, message: Snapshot, previous: Snapshot | null, received: number): void {
        if (!previous) {
            world.clear();
            world = next;
            cameras.map = world.map;
            world.attachCamera(cameras.camera);
            attackTick = -1;
            peaks.step = peaks.solve = peaks.client = 0;
            for (const cell of observerStats.querySelectorAll('td')) {
                cell.textContent = '—';
                cell.classList.remove('over-budget');
            }
            hud.querySelector('.panel-heading')!.append(soundButton);
            element('instance').textContent = message.instance_id;
            if (role === 'observer') cameras.startObserver(); else cameras.startPlayer();
            connectPanel.hidden = true;
            hud.hidden = role === 'player';
            resume.hidden = role === 'observer';
            debugPanel.hidden = role === 'player';
            combat.hidden = role === 'observer';
            notice.hidden = true;
            input.focus();
        }
        world.apply(message);
        const player = control.apply(message);
        const physics = message.debug?.physics;
        if (physics && !previous?.debug?.physics && role === 'observer' && message.map_id === 'physics') {
            cameras.frameArena(physics);
        }
        if (physics && !previous?.debug?.physics && role === 'superuser' && message.map_id === 'physics') {
            hud.hidden = true;
            cameras.mode = 'third_person';
            input.reset(input.yaw, -0.19);
            input.focus();
        }
        presentation!.accept(message, received);
        if (player && message.controlled_id === player.id && previous?.controlled_id === player.id) {
            const prior = previous.entities.find(e => e.id === player.id)?.combat.exhaustion_count ?? 0;
            const failures = player.combat.exhaustion_count - prior;
            if (failures > 0) {
                input.exhausted(player);
                const stamina = meters[2];
                stamina.getAnimations().forEach(animation => animation.cancel());
                stamina.animate([
                    { background: 'transparent', boxShadow: 'none' },
                    { background: '#ffcb67', boxShadow: '0 0 12px 3px #ffae46' },
                    { background: 'transparent', boxShadow: 'none' },
                ], { duration: 220, iterations: failures });
            }
        }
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
        }
        if (!previous || physics) updateDebug();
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
            bodyStatus.hidden = combatStatus.hidden = true;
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
    function start(selectedRole: Role): void {
        if (connection || renderFailed) return;
        audio.beginJoin();
        role = selectedRole;
        lastError = '';
        status.textContent = 'Connecting to the Heavens server…';
        playerButton.disabled = observerButton.disabled = superuserButton.disabled = true;
        connection = new Connection(selectedRole, token.value, onMessage, () => {
            snapshots.clear();
            defeat.hidden = true;
            presentation = undefined;
            control.clear();
            connection = null;
            role = null;
            audio.setWorld(false);
            connectPanel.querySelector('.panel-heading')!.append(soundButton);
            terminal.hidden = true;
            output.textContent = command.value = '';
            pendingFrame = null;
            world.clear();
            world = entry;
            cameras.map = entry.map;
            world.attachCamera(cameras.camera);
            cameras.startObserver();
            if (document.pointerLockElement) document.exitPointerLock();
            attackTick = -1;
            hud.hidden = aimGuide.hidden = combatStatus.hidden = notice.hidden = dialogue.hidden = combat.hidden = true;
            bodyStatus.hidden = true;
            overlay.hidden = prompt.hidden = practice.hidden = invitation.hidden = physicsPanel.hidden = true;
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
        const snapshot = snapshots.snapshot;
        if (!snapshot || event.repeat || confirm.open || !rotate.hidden) return;
        if (event.code === 'KeyH' && snapshot.debug?.physics && terminal.hidden) {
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
            rpg.select('inventory');
            showMenu(open);
            return;
        }
        if (role === 'superuser' && !hud.hidden && terminal.hidden && event.key === 'Escape') {
            showMenu(false);
            return;
        }
        if (role === 'player' && event.key === 'Escape') {
            if (hud.hidden) rpg.select('character');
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
        if (!snapshots.snapshot || role !== 'superuser' || terminal.hidden) return;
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
    element('menu-character').addEventListener('click', () => { rpg.select('character'); showMenu(true); });
    element('menu-inventory').addEventListener('click', () => { rpg.select('inventory'); showMenu(true); });
    element('menu-settings').addEventListener('click', () => { rpg.select('options'); showMenu(true); });
    prompt.addEventListener('click', () => { input.interact(); input.focus(); });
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
        const snapshot = snapshots.snapshot;
        frames++;
        if (now - sampleStart >= 500) {
            fps = Math.round(frames * 1000 / (now - sampleStart));
            frames = 0;
            sampleStart = now;
        }
        const player = snapshot?.entities.find(entity => entity.id === control.viewedId);
        if (!overlay.hidden && snapshot) {
            const position = player?.position ?? cameras.camera.position.toArray();
            frameRate.textContent = fps + ' FPS';
            mapInfo.textContent = snapshot.map_id + ' / ' + (player?.zone ?? snapshot.instance_id);
            positionInfo.textContent = 'XYZ ' + position.map(value => value.toFixed(2)).join('  ');
        }
        if (!snapshots.joined || snapshot) {
            input.update(dt);
            const strength = updateWeaponCues(snapshot, dt);
            const cues = snapshot && presentation?.sample(now, reducedMotion.matches);
            if (cues && defeat.hidden === cues.defeated) defeat.hidden = !cues.defeated;
            if (cues && snapshot.controlled_id !== null) updateDamage(cues, snapshot.controlled_id);
            world.update(dt, control.viewedId, cameras.mode === 'first_person' ? input.pitch : undefined, input.drawing, {
                forward: input.forward, strafe: input.strafe, yaw: input.yaw,
            }, cues ?? undefined);
            cameras.update(dt, world.position(control.viewedId), eyeHeight(player));
            audio.update(cameras.camera, snapshot, lastSnapshotTime, strength, cues ?? undefined);
        }
        try {
            world.renderDamage(cameras.camera);
            if (snapshot?.controlled_id != null && defeat.hidden && hud.hidden && terminal.hidden && dialogue.hidden) {
                aim.marker(cameras.camera, focusMarker);
            }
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
        if (snapshot && !snapshot.paused && now - lastSnapshotTime > 2000) {
            notice.textContent = 'Waiting for live server snapshots…';
            notice.hidden = false;
        } else if (notice.textContent === 'Waiting for live server snapshots…') notice.hidden = true;
    });
    window.setInterval(() => {
        if (dialogue.hidden && snapshots.snapshot?.controlled_id != null) {
            input.refresh();
            connection?.move(input.forward, input.strafe, input.yaw);
        }
    }, 50);
    status.textContent = 'WebGPU ready. Choose a session.';
    playerButton.disabled = observerButton.disabled = superuserButton.disabled = false;
}

main().catch(error => {
    console.error(error);
    element('status').textContent = error instanceof Error ? error.message : String(error);
});
