import * as THREE from 'three/webgpu';
import { GLTFLoader } from 'three/addons/loaders/GLTFLoader.js';
import type { MapDefinition, PhysicsFrame, Rect, Snapshot } from './protocol';
import { Actor, type Landmarks, type Prediction } from './actor';
import { PhysicsOverlay } from './physics';
import { decorate } from './terrain';
import { loadWorldDisplay, type WorldDisplay } from './world-display';

interface Correction {
    tick: number;
    actor: number;
    body: number | null;
    grip: number | null;
    tip: number | null;
}

function screenDistance(camera: THREE.PerspectiveCamera, before?: THREE.Vector3, after?: THREE.Vector3) {
    if (!before || !after) return null;
    const a = before.project(camera);
    const b = after.project(camera);
    const visible = (p: THREE.Vector3) => Math.abs(p.x) <= 1 && Math.abs(p.y) <= 1 && Math.abs(p.z) <= 1;
    if (!visible(a) && !visible(b)) return null;
    return Math.hypot((a.x - b.x) * window.innerWidth, (a.y - b.y) * window.innerHeight) / 2;
}

function closedLine(points: THREE.Vector3[], material: THREE.LineBasicMaterial) {
    // WebGPU draws line strips, so repeat the first vertex to close the loop.
    if (points.length > 1) points.push(points[0]);
    return new THREE.Line(new THREE.BufferGeometry().setFromPoints(points), material);
}

export class WorldRenderer {
    readonly scene = new THREE.Scene();
    readonly physics = new PhysicsOverlay();
    private readonly entities = new Map<number, Actor>();
    private readonly projectiles = new Map<number, THREE.Group>();
    private readonly impacts = new Map<number, { visual: THREE.Group; age: number; arrow: boolean }>();
    private readonly damage = new Map<string, { label: HTMLElement; target: Actor; age: number }>();
    private readonly zones = new Map<number, THREE.Group>();
    private hostile = new Set<number>();
    private readonly arc = new THREE.RingGeometry(.985, 1, 48, 1, 0, Math.PI);
    private readonly sector = new THREE.CircleGeometry(1, 48, 0, Math.PI);
    private readonly arcMaterial = new THREE.MeshBasicMaterial({
        color: 0xff7555, transparent: true, opacity: .46, depthWrite: false, side: THREE.DoubleSide,
    });
    private readonly sectorMaterial = new THREE.MeshBasicMaterial({
        color: 0xff7555, transparent: true, opacity: .14, depthWrite: false, side: THREE.DoubleSide,
    });
    private readonly sparkGeometry = new THREE.OctahedronGeometry(.025);
    private readonly markGeometry = new THREE.SphereGeometry(.09, 12, 8);
    private readonly arrowhead = new THREE.ConeGeometry(.032, .09, 6);
    private readonly fireMaterial = new THREE.MeshBasicMaterial({ color: 0xff7822 });
    private readonly arrowGeometry = new THREE.CylinderGeometry(.012, .012, .52, 6);
    private readonly spellGeometry = new THREE.SphereGeometry(0.18, 16, 12);
    private readonly arrowMaterial = new THREE.MeshBasicMaterial({ color: 0xcaa776 });
    private readonly spellMaterial = new THREE.MeshBasicMaterial({ color: 0x78dfff });
    private readonly overlay = new THREE.Group();
    private readonly markers = new Map<number, THREE.Mesh>();
    private readonly markerGeometry = new THREE.RingGeometry(0.46, 0.54, 24);
    private readonly markerMaterial = new THREE.MeshBasicMaterial({ color: 0xffe6a1, side: THREE.DoubleSide });
    private showMarkers = false;
    private readonly routes = new THREE.Group();
    private readonly routeMaterial = new THREE.LineBasicMaterial({ color: 0xffd36b, depthTest: false });
    private routeKey = '';
    private readonly daylight: THREE.Group;
    private previous?: { tick: number; actor: number | null; paused: boolean };
    private pendingCorrection?: { before: Landmarks; after: Landmarks; tick: number; actor: number };
    readonly corrections: (Correction & { time: number })[] = [];

    private constructor(readonly renderer: THREE.WebGPURenderer, readonly map: THREE.Object3D,
        readonly definition: MapDefinition, private readonly display: WorldDisplay) {
        this.daylight = decorate(this.scene, map, definition);
        this.scene.add(map, this.overlay, this.physics.group);
        this.map.updateMatrixWorld(true);
        this.createOverlay();
        this.overlay.visible = false;
    }

    static async create(viewport: HTMLElement, map: string, report: (message: string) => void): Promise<WorldRenderer> {
        report('Initializing WebAssembly world display…');
        const display = await loadWorldDisplay();
        // WebGPU is mandatory. The backend check also rejects Three.js's internal fallback.
        report('Checking WebGPU support…');
        const gpu = (navigator as Navigator & { gpu?: { requestAdapter(): Promise<unknown> } }).gpu;
        if (!window.isSecureContext || !gpu || !await gpu.requestAdapter()) {
            throw new Error('WebGPU is unavailable. Use a WebGPU-capable browser and GPU. No WebGL fallback is supported.');
        }
        report('Initializing the WebGPU renderer…');
        const renderer = new THREE.WebGPURenderer({ antialias: true });
        await renderer.init();
        if (!('isWebGPUBackend' in renderer.backend) || renderer.backend.isWebGPUBackend !== true) {
            renderer.dispose();
            throw new Error('WebGPU initialization failed. WebGL rendering is not supported.');
        }
        renderer.setPixelRatio(Math.min(window.devicePixelRatio, 2));
        renderer.shadowMap.enabled = true;
        renderer.shadowMap.type = THREE.PCFShadowMap;
        viewport.appendChild(renderer.domElement);
        return WorldRenderer.load(renderer, display, map, report);
    }

    private readonly maps = new Map<string, WorldRenderer>();

    async loadMap(id: string) {
        if (id === this.definition.id) return this;
        const cached = this.maps.get(id);
        if (cached) return cached;
        const world = await WorldRenderer.load(this.renderer, this.display, id, () => {});
        this.maps.set(id, world);
        return world;
    }

    private static async load(renderer: THREE.WebGPURenderer, display: WorldDisplay, map: string, report: (message: string) => void) {
        const path = '/maps/' + encodeURIComponent(map) + '/';
        const response = await fetch(path + map + '.json', { cache: 'no-store', signal: AbortSignal.timeout(15000) });
        if (!response.ok) throw new Error(`Cannot load map metadata (HTTP ${response.status}). Check /health and Docker logs.`);
        const definition = await response.json() as MapDefinition;
        report('Loading the 3D map…');
        const asset = await fetch(path + map + '.glb', { cache: 'no-store', signal: AbortSignal.timeout(15000) });
        if (!asset.ok) throw new Error(`Cannot load the 3D map (HTTP ${asset.status}). Check /health and Docker logs.`);
        const gltf = await new GLTFLoader().parseAsync(await asset.arrayBuffer(), path);
        const extras = gltf.parser.json.extras;
        if (extras?.map_id !== definition.id || extras?.revision !== definition.revision) {
            throw new Error('Map visual and simulation revisions do not match.');
        }
        return new WorldRenderer(renderer, gltf.scene, definition, display);
    }

    attachCamera(camera: THREE.PerspectiveCamera) {
        this.scene.add(camera);
        // Keep the shadow frustum around the player without rotating it with the view.
        this.scene.onBeforeRender = () => {
            const { x, z } = camera.position;
            this.daylight.position.set(Math.round(x / 8) * 8, 0, Math.round(z / 8) * 8);
            this.daylight.updateMatrixWorld();
        };
    }

    apply(snapshot: Snapshot): void {
        if (snapshot.map_id !== this.definition.id || snapshot.map_revision !== this.definition.revision) {
            throw new Error('Server map revision does not match the loaded map.');
        }
        this.updateRoutes(snapshot.debug?.routes ?? []);
        const previous = this.previous;
        this.previous = { tick: snapshot.tick, actor: snapshot.controlled_id, paused: snapshot.paused };
        this.pendingCorrection = undefined;
        const compare = previous && !previous.paused && !snapshot.paused &&
            previous.actor === snapshot.controlled_id && previous.tick + 1 === snapshot.tick;
        this.physics.apply(snapshot.debug?.physics, snapshot.controlled_id);
        const poses = new Map<number, PhysicsFrame | null>((snapshot.physics ?? snapshot.debug?.physics)?.actors.map(a => [a.id, a.frame]));
        const live = new Set<number>();
        this.hostile = new Set(snapshot.entities.find(e => e.id === snapshot.controlled_id)?.hostile_zones);
        for (const state of snapshot.entities) {
            live.add(state.id);
            let visual = this.entities.get(state.id);
            if (!visual) {
                visual = new Actor(state, this.display);
                this.scene.add(visual.root);
                this.entities.set(state.id, visual);
                const marker = new THREE.Mesh(this.markerGeometry, this.markerMaterial);
                marker.rotation.x = -Math.PI / 2;
                marker.position.y = 0.04;
                visual.root.add(marker);
                this.markers.set(state.id, marker);
                const zone = new THREE.Group();
                zone.rotation.x = -Math.PI / 2;
                zone.position.y = .035;
                zone.add(new THREE.Mesh(this.arc, this.arcMaterial), new THREE.Mesh(this.sector, this.sectorMaterial));
                visual.root.add(zone);
                this.zones.set(state.id, zone);
            }
            const before = compare && state.id === snapshot.controlled_id ? visual.predictedLandmarks(state) : undefined;
            visual.apply(state, snapshot.tick, poses.get(state.id) ?? null);
            if (before) {
                const after = visual.landmarks();
                if (after) this.pendingCorrection = { before, after, tick: snapshot.tick, actor: state.id };
            }
            const zone = this.zones.get(state.id)!;
            zone.scale.setScalar(state.control_radius);
            zone.children[0].visible = this.hostile.has(state.id) || this.overlay.visible;
            zone.children[1].visible = this.overlay.visible;
            zone.visible = visual.alive && state.control_radius > 0;
        }
        for (const [id, visual] of this.entities) {
            if (!live.has(id)) {
                visual.dispose();
                this.entities.delete(id);
                this.markers.delete(id);
                this.zones.delete(id);
            }
        }
        const activeProjectiles = new Set<number>();
        for (const state of snapshot.projectiles) {
            activeProjectiles.add(state.id);
            let visual = this.projectiles.get(state.id);
            if (!visual) {
                visual = this.projectile(state.kind);
                this.projectiles.set(state.id, visual);
                this.scene.add(visual);
            }
            visual.position.set(...state.position);
            visual.quaternion.setFromUnitVectors(
                new THREE.Vector3(0, 1, 0), new THREE.Vector3(...state.velocity).normalize(),
            );
        }
        for (const [id, visual] of this.projectiles) {
            if (!activeProjectiles.has(id)) {
                visual.removeFromParent();
                this.projectiles.delete(id);
            }
        }
        this.applyImpacts(snapshot);
        for (const hit of snapshot.hits) {
            const key = [hit.tick, hit.source_id, hit.target_id].join('/');
            const target = this.entities.get(hit.target_id);
            if (!target || this.damage.has(key) || snapshot.tick - hit.tick >= 8) continue;
            const label = document.createElement('span');
            label.className = hit.critical ? 'combat-damage critical' : 'combat-damage';
            label.textContent = String(hit.amount) + (hit.critical ? '!' : '');
            document.body.append(label);
            this.damage.set(key, { label, target, age: (snapshot.tick - hit.tick) / 10 });
        }
    }

    private projectile(kind: string): THREE.Group {
        const group = new THREE.Group();
        if (kind === 'ranged' || kind === 'double_shot') {
            for (const x of kind === 'double_shot' ? [-.07, .07] : [0]) {
                const shaft = new THREE.Mesh(this.arrowGeometry, this.arrowMaterial);
                shaft.position.set(x, -.29, 0);
                const head = new THREE.Mesh(this.arrowhead, this.arrowMaterial);
                head.position.set(x, -.025, 0);
                group.add(shaft, head);
            }
        } else {
            group.add(new THREE.Mesh(this.spellGeometry, kind === 'fire_bolt' ? this.fireMaterial : this.spellMaterial));
        }
        return group;
    }

    private applyImpacts(snapshot: Snapshot) {
        const active = new Set<number>();
        for (const hit of snapshot.projectile_impacts) {
            if (!hit.contact) continue;
            active.add(hit.id);
            const age = (snapshot.tick - hit.tick) / 10;
            const current = this.impacts.get(hit.id);
            if (current) {
                current.age = age;
                continue;
            }
            const target = hit.target_id === null ? undefined : this.entities.get(hit.target_id);
            const arrow = hit.kind === 'ranged' || hit.kind === 'double_shot';
            const visual = arrow ? this.projectile(hit.kind) : new THREE.Group();
            if (!arrow) {
                const material = hit.kind === 'fire_bolt' ? this.fireMaterial : this.spellMaterial;
                visual.add(new THREE.Mesh(this.markGeometry, material));
                for (let i = 0; i < 10; i++) {
                    const spark = new THREE.Mesh(this.sparkGeometry, material);
                    spark.position.set(Math.sin(i * 2.4), Math.cos(i * 2.4), (i % 3 - 1) * .75);
                    visual.add(spark);
                }
            }
            const direction = new THREE.Vector3(...hit.velocity).normalize();
            if (target && hit.attached) {
                target.root.add(visual);
                visual.position.set(...hit.attached);
                direction.applyAxisAngle(new THREE.Vector3(0, 1, 0), -target.yaw);
            } else {
                this.scene.add(visual);
                visual.position.set(...hit.position);
            }
            visual.quaternion.setFromUnitVectors(new THREE.Vector3(0, 1, 0), direction);
            for (const mesh of visual.children as THREE.Mesh<THREE.BufferGeometry, THREE.MeshBasicMaterial>[]) {
                mesh.material = mesh.material.clone();
                mesh.material.transparent = true;
                mesh.material.depthWrite = false;
            }
            this.impacts.set(hit.id, { visual, age, arrow });
        }
        for (const id of this.impacts.keys()) if (!active.has(id)) this.removeImpact(id);
    }

    private removeImpact(id: number) {
        const visual = this.impacts.get(id)!.visual;
        visual.removeFromParent();
        for (const mesh of visual.children as THREE.Mesh<THREE.BufferGeometry, THREE.MeshBasicMaterial>[]) {
            mesh.material.dispose();
        }
        this.impacts.delete(id);
    }

    renderDamage(camera: THREE.PerspectiveCamera) {
        camera.updateMatrixWorld();
        const pending = this.pendingCorrection;
        this.pendingCorrection = undefined;
        if (pending) {
            const { before, after, tick, actor } = pending;
            const body = this.entities.get(actor)?.body.getObjectByName('body')?.visible
                ? screenDistance(camera, before.body, after.body) : null;
            const grip = screenDistance(camera, before.grip, after.grip);
            const tip = screenDistance(camera, before.tip, after.tip);
            if (Math.max(body ?? 0, grip ?? 0, tip ?? 0) >= 1) {
                const correction = { tick, actor, body, grip, tip, time: performance.now() };
                if (this.corrections.length === 120) {
                    this.corrections.splice(0, 60);
                    performance.clearMarks('heavens:pose-correction');
                    for (const detail of this.corrections) {
                        performance.mark('heavens:pose-correction', { detail, startTime: detail.time });
                    }
                }
                this.corrections.push(correction);
                performance.mark('heavens:pose-correction', { detail: correction, startTime: correction.time });
            }
        }
        for (const { target, label, age } of this.damage.values()) {
            const point = target.root.position.clone();
            point.y += target.height + .15 + age * .45;
            point.project(camera);
            label.hidden = point.z < -1 || point.z > 1 || Math.abs(point.x) > 1 || Math.abs(point.y) > 1;
            label.style.left = (point.x + 1) * 50 + '%';
            label.style.top = (1 - point.y) * 50 + '%';
            label.style.opacity = String(Math.min(1, (0.8 - age) * 4));
        }
    }

    update(dt: number, playerId: number | null, firstPerson: boolean, prediction: Prediction): void {
        for (const [key, damage] of this.damage) {
            damage.age += dt;
            if (damage.age >= .8) {
                damage.label.remove();
                this.damage.delete(key);
            }
        }
        for (const { visual, arrow, age } of this.impacts.values()) {
            const opacity = arrow ? Math.min(1, 31 - age) : 1 - age / 5;
            for (const [i, mesh] of visual.children.entries()) {
                const material = (mesh as THREE.Mesh<THREE.BufferGeometry, THREE.MeshBasicMaterial>).material;
                material.opacity = Math.max(0, opacity);
                if (!arrow && i > 0) {
                    mesh.visible = age < .35;
                    mesh.position.setLength(.05 + age * 1.4);
                    material.opacity = Math.max(0, 1 - age / .35);
                }
            }
        }
        for (const [id, visual] of this.entities) {
            const controlled = visual.alive && !this.previous?.paused && id === this.previous?.actor;
            visual.animate(dt, firstPerson && id === playerId, controlled ? prediction : undefined);
            this.markers.get(id)!.visible = this.showMarkers && visual.alive;
        }
    }

    position(id: number | null): THREE.Vector3 | undefined {
        return id === null ? undefined : this.entities.get(id)?.root.position;
    }

    private createOverlay(): void {
        const outline = (r: Rect, color: number, height = 0.05) => {
            const [x0, z0] = r.min, [x1, z1] = r.max;
            const points = [[x0,z0],[x1,z0],[x1,z1],[x0,z1]].map(([x,z]) => new THREE.Vector3(x, height, z));
            this.overlay.add(closedLine(points, new THREE.LineBasicMaterial({ color, depthTest: false })));
        };
        outline(this.definition.bounds, 0xffffff);
        for (const zone of this.definition.zones) outline(zone, 0xffd36b);
        for (const area of this.definition.areas) {
            outline(area, { safe: 0x55e3ff, spawn: 0xc98bff, pasture: 0x8feb87, training: 0xffb76b }[area.kind]);
        }
        for (const obstacle of this.definition.obstacles) outline(obstacle, 0xff6666, 0.12);
        this.overlay.add(this.routes);
    }

    private updateRoutes(routes: [number, number][][]): void {
        const key = JSON.stringify(routes);
        if (this.routeKey === key) return;
        this.routeKey = key;
        for (const route of this.routes.children) (route as THREE.Line).geometry.dispose();
        this.routes.clear();
        for (const route of routes) {
            const points = route.map(([x, z]) => new THREE.Vector3(x, 0.12, z));
            this.routes.add(closedLine(points, this.routeMaterial));
        }
    }

    debug(geometry: boolean, markers: boolean): void {
        this.overlay.visible = geometry;
        for (const [id, zone] of this.zones) {
            zone.children[0].visible = geometry || this.hostile.has(id);
            zone.children[1].visible = geometry;
        }
        this.showMarkers = markers;
    }

    clear(): void {
        this.previous = this.pendingCorrection = undefined;
        this.corrections.length = 0;
        performance.clearMarks('heavens:pose-correction');
        this.physics.apply(undefined, null);
        this.physics.group.visible = false;
        for (const visual of this.projectiles.values()) visual.removeFromParent();
        this.projectiles.clear();
        for (const id of this.impacts.keys()) this.removeImpact(id);
        for (const damage of this.damage.values()) damage.label.remove();
        this.damage.clear();
        this.zones.clear();
        for (const visual of this.entities.values()) visual.dispose();
        this.markers.clear();
        this.entities.clear();
        this.updateRoutes([]);
        this.debug(false, false);
    }
}
