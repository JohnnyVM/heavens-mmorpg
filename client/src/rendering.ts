import * as THREE from 'three/webgpu';
import { GLTFLoader } from 'three/addons/loaders/GLTFLoader.js';
import type { MapDefinition, Rect, Snapshot } from './protocol';
import { Actor } from './actor';
import { hands } from './models';
import { decorate } from './terrain';
import { loadWorldDisplay, type WorldDisplay } from './world-display';



export class WorldRenderer {
    readonly scene = new THREE.Scene();
    private readonly entities = new Map<number, Actor>();
    private readonly projectiles = new Map<number, THREE.Group>();
    private readonly seenImpacts = new Set<number>();
    private readonly impactTrails: { line: THREE.Line; remaining: number }[] = [];
    private readonly impactMaterial = new THREE.LineBasicMaterial({ color: 0xffe6a1 });
    private readonly arrowGeometry = new THREE.CapsuleGeometry(0.025, 0.45, 3, 6);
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

    private constructor(readonly renderer: THREE.WebGPURenderer, readonly map: THREE.Object3D,
        readonly definition: MapDefinition, private readonly display: WorldDisplay) {
        this.daylight = decorate(this.scene, map, definition);
        this.scene.add(map, this.overlay);
        this.map.updateMatrixWorld(true);
        this.createOverlay();
        this.overlay.visible = false;
    }

    static async create(viewport: HTMLElement, report: (message: string) => void): Promise<WorldRenderer> {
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
        report('Loading map metadata from the Heavens server…');
        const portal = await fetch('/portal', { cache: 'no-store', signal: AbortSignal.timeout(15000) });
        if (!portal.ok) throw new Error('Cannot load the portal.');
        const { map } = await portal.json() as { map: string };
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
        camera.add(...hands);
        for (const hand of hands) hand.visible = false;
    }

    apply(snapshot: Snapshot): void {
        if (snapshot.map_id !== this.definition.id || snapshot.map_revision !== this.definition.revision) {
            throw new Error('Server map revision does not match the loaded map.');
        }
        this.updateRoutes(snapshot.debug?.routes ?? []);
        const live = new Set<number>();
        for (const state of snapshot.entities) {
            live.add(state.id);
            let visual = this.entities.get(state.id);
            if (!visual) {
                visual = new Actor(state);
                this.scene.add(visual.root);
                this.entities.set(state.id, visual);
                const marker = new THREE.Mesh(this.markerGeometry, this.markerMaterial);
                marker.rotation.x = -Math.PI / 2;
                marker.position.y = 0.04;
                visual.root.add(marker);
                this.markers.set(state.id, marker);
            }
            visual.apply(state, snapshot.tick);
        }
        for (const [id, visual] of this.entities) {
            if (!live.has(id)) {
                visual.dispose();
                this.entities.delete(id);
                this.markers.delete(id);
            }
        }
        const activeProjectiles = new Set<number>();
        for (const state of snapshot.projectiles) {
            activeProjectiles.add(state.id);
            let visual = this.projectiles.get(state.id);
            if (!visual) {
                const arrow = state.kind === 'ranged' || state.kind === 'double_shot';
                visual = new THREE.Group();
                const mesh = new THREE.Mesh(
                    arrow ? this.arrowGeometry : this.spellGeometry,
                    arrow ? this.arrowMaterial : this.spellMaterial,
                );
                visual.add(mesh);
                if (state.kind === 'double_shot') {
                    mesh.position.x = -0.07;
                    const second = new THREE.Mesh(this.arrowGeometry, this.arrowMaterial);
                    second.position.x = 0.07;
                    visual.add(second);
                }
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
        const currentImpacts = new Set(snapshot.projectile_impacts.map(impact => impact.id));
        for (const id of this.seenImpacts) if (!currentImpacts.has(id)) this.seenImpacts.delete(id);
        for (const impact of snapshot.projectile_impacts) {
            if (this.seenImpacts.has(impact.id)) continue;
            this.seenImpacts.add(impact.id);
            const geometry = new THREE.BufferGeometry().setFromPoints([
                new THREE.Vector3(...impact.origin), new THREE.Vector3(...impact.position),
            ]);
            const line = new THREE.Line(geometry, this.impactMaterial);
            this.scene.add(line);
            this.impactTrails.push({ line, remaining: 0.25 });
        }
    }

    update(dt: number, playerId: number | null, firstPerson: boolean, drawing: boolean): void {
        for (let i = this.impactTrails.length - 1; i >= 0; i--) {
            const trail = this.impactTrails[i];
            trail.remaining -= dt;
            if (trail.remaining <= 0) {
                trail.line.removeFromParent();
                trail.line.geometry.dispose();
                this.impactTrails.splice(i, 1);
            }
        }
        const blend = this.display.display_blend(dt);
        let showHands = false;
        for (const [id, visual] of this.entities) {
            const position = visual.root.position;
            const distance = position.distanceTo(visual.target);
            position.set(
                this.display.display_position(position.x, visual.target.x, blend),
                this.display.display_position(position.y, visual.target.y, blend),
                this.display.display_position(position.z, visual.target.z, blend),
            );
            visual.root.rotation.y = this.display.display_yaw(visual.root.rotation.y, visual.yaw, blend);
            const local = firstPerson && id === playerId;
            visual.animate(dt, distance * blend / Math.max(dt, 0.001), local, local && drawing);
            if (local && visual.root.visible && visual.isAdventurer) showHands = true;
            this.markers.get(id)!.visible = this.showMarkers;
        }
        for (const hand of hands) hand.visible = showHands;
    }

    position(id: number | null): THREE.Vector3 | undefined {
        return id === null ? undefined : this.entities.get(id)?.root.position;
    }

    private createOverlay(): void {
        const outline = (r: Rect, color: number, height = 0.05) => {
            const [x0, z0] = r.min, [x1, z1] = r.max;
            const points = [[x0,z0],[x1,z0],[x1,z1],[x0,z1]].map(([x,z]) => new THREE.Vector3(x, height, z));
            const geometry = new THREE.BufferGeometry().setFromPoints(points);
            this.overlay.add(new THREE.LineLoop(geometry, new THREE.LineBasicMaterial({ color, depthTest: false })));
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
        for (const route of this.routes.children) (route as THREE.LineLoop).geometry.dispose();
        this.routes.clear();
        for (const route of routes) {
            const points = route.map(([x, z]) => new THREE.Vector3(x, 0.12, z));
            const geometry = new THREE.BufferGeometry().setFromPoints(points);
            this.routes.add(new THREE.LineLoop(geometry, this.routeMaterial));
        }
    }

    debug(geometry: boolean, markers: boolean): void {
        this.overlay.visible = geometry;
        this.showMarkers = markers;
    }

    clear(): void {
        for (const visual of this.projectiles.values()) visual.removeFromParent();
        this.projectiles.clear();
        for (const trail of this.impactTrails) {
            trail.line.removeFromParent();
            trail.line.geometry.dispose();
        }
        this.impactTrails.length = 0;
        this.seenImpacts.clear();
        for (const visual of this.entities.values()) visual.dispose();
        this.markers.clear();
        for (const hand of hands) hand.visible = false;
        this.entities.clear();
        this.updateRoutes([]);
        this.debug(false, false);
    }
}
