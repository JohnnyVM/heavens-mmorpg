import * as THREE from 'three/webgpu';
import { GLTFLoader } from 'three/addons/loaders/GLTFLoader.js';
import type { EntityState, MapDefinition, Rect, Snapshot } from './protocol';
import { loadWorldDisplay, type WorldDisplay } from './world-display';

interface VisualEntity {
    root: THREE.Group;
    body: THREE.Group;
    marker: THREE.Mesh;
    target: THREE.Vector3;
    yaw: number;
}

export class WorldRenderer {
    readonly scene = new THREE.Scene();
    private readonly entities = new Map<number, VisualEntity>();
    private readonly overlay = new THREE.Group();
    private readonly bodyGeometry = new THREE.CapsuleGeometry(0.30, 0.9, 4, 8);
    private readonly headGeometry = new THREE.SphereGeometry(0.23, 12, 8);
    private readonly noseGeometry = new THREE.BoxGeometry(0.18, 0.12, 0.22);
    private readonly markerGeometry = new THREE.RingGeometry(0.46, 0.54, 24);
    private readonly playerMaterial = new THREE.MeshStandardMaterial({ color: 0x5089c8 });
    private readonly mobMaterial = new THREE.MeshStandardMaterial({ color: 0xc48143 });
    private readonly hostile = new THREE.MeshStandardMaterial({ color: 0xcc5242 });
    private readonly wounded = new THREE.MeshStandardMaterial({ color: 0xffe6a1 });
    private readonly headMaterial = new THREE.MeshStandardMaterial({ color: 0xd7b395 });
    private readonly markerMaterial = new THREE.MeshBasicMaterial({ color: 0xffe6a1, side: THREE.DoubleSide });
    private showMarkers = false;

    private constructor(readonly renderer: THREE.WebGPURenderer, readonly map: THREE.Object3D,
        readonly definition: MapDefinition, private readonly display: WorldDisplay) {
        this.scene.background = new THREE.Color(0x9bb7c8);
        this.scene.fog = new THREE.Fog(0x9bb7c8, 55, 140);
        this.scene.add(new THREE.HemisphereLight(0xfff3e4, 0x4b6357, 2));
        const sun = new THREE.DirectionalLight(0xfff2d9, 2.4);
        sun.position.set(-20, 40, 15);
        this.scene.add(sun, map, this.overlay);
        this.map.updateMatrixWorld(true);
        this.createOverlay();
        this.overlay.visible = false;
    }

    static async create(viewport: HTMLElement, report: (message: string) => void): Promise<WorldRenderer> {
        report('Initializing WebAssembly world display?');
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
        report('Loading map metadata from the Rust server…');
        const response = await fetch('/maps/test_world/test_world.json', { cache: 'no-store', signal: AbortSignal.timeout(15000) });
        if (!response.ok) throw new Error(`Cannot load map metadata (HTTP ${response.status}). Check /health and Docker logs.`);
        const definition = await response.json() as MapDefinition;
        report('Loading the 3D map…');
        const asset = await fetch('/maps/test_world/test_world.glb', { cache: 'no-store', signal: AbortSignal.timeout(15000) });
        if (!asset.ok) throw new Error(`Cannot load the 3D map (HTTP ${asset.status}). Check /health and Docker logs.`);
        const gltf = await new GLTFLoader().parseAsync(await asset.arrayBuffer(), '/maps/test_world/');
        const extras = gltf.parser.json.extras;
        if (extras?.map_id !== definition.id || extras?.revision !== definition.revision) {
            throw new Error('Map visual and simulation revisions do not match.');
        }
        viewport.appendChild(renderer.domElement);
        return new WorldRenderer(renderer, gltf.scene, definition, display);
    }

    private createEntity(state: EntityState): VisualEntity {
        const root = new THREE.Group();
        const body = new THREE.Group();
        const material = state.type === 'mob' ? this.mobMaterial : this.playerMaterial;
        const torso = new THREE.Mesh(this.bodyGeometry, material);
        torso.position.y = 0.85;
        const head = new THREE.Mesh(this.headGeometry, state.type === 'mob' ? material : this.headMaterial);
        head.position.y = 1.65;
        const nose = new THREE.Mesh(this.noseGeometry, this.headMaterial);
        nose.position.set(0, 1.65, -0.23);
        body.add(torso, head, nose);
        const marker = new THREE.Mesh(this.markerGeometry, this.markerMaterial);
        marker.rotation.x = -Math.PI / 2;
        marker.position.y = 0.04;
        marker.visible = this.showMarkers;
        root.add(body, marker);
        const target = new THREE.Vector3(...state.position);
        root.position.copy(target);
        root.rotation.y = state.yaw;
        this.scene.add(root);
        return { root, body, marker, target, yaw: state.yaw };
    }

    apply(snapshot: Snapshot): void {
        if (snapshot.map_id !== this.definition.id || snapshot.map_revision !== this.definition.revision) {
            throw new Error('Server map revision does not match the loaded map.');
        }
        const live = new Set<number>();
        for (const state of snapshot.entities) {
            live.add(state.id);
            let visual = this.entities.get(state.id);
            if (!visual) {
                visual = this.createEntity(state);
                this.entities.set(state.id, visual);
            }
            visual.target.set(...state.position);
            visual.yaw = state.yaw;
            const hit = state.last_hit_tick !== null && snapshot.tick - state.last_hit_tick < 3;
            const material = hit ? this.wounded : state.mob?.target_id ? this.hostile
                : state.mob ? this.mobMaterial : this.playerMaterial;
            (visual.body.children[0] as THREE.Mesh).material = material;
            visual.root.visible = state.hp > 0;
            if (state.hp === 0 || (state.last_hit_tick === null && visual.root.position.distanceTo(visual.target) > 8)) {
                visual.root.position.copy(visual.target);
            }
        }
        for (const [id, visual] of this.entities) {
            if (!live.has(id)) { this.scene.remove(visual.root); this.entities.delete(id); }
        }
    }

    update(dt: number, playerId: number | null, firstPerson: boolean): void {
        // Smooth authoritative snapshot targets. No local physics or movement prediction.
        const blend = this.display.display_blend(dt);
        for (const [id, visual] of this.entities) {
            const position = visual.root.position;
            position.set(
                this.display.display_position(position.x, visual.target.x, blend),
                this.display.display_position(position.y, visual.target.y, blend),
                this.display.display_position(position.z, visual.target.z, blend),
            );
            visual.root.rotation.y = this.display.display_yaw(visual.root.rotation.y, visual.yaw, blend);
            visual.body.visible = !(firstPerson && id === playerId);
            visual.marker.visible = this.showMarkers;
        }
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
        outline(this.definition.safe_zone, 0x55e3ff);
        for (const obstacle of this.definition.obstacles) outline(obstacle, 0xff6666, 0.12);
        const patrol = this.definition.patrol.map(([x,z]) => new THREE.Vector3(x, 0.12, z));
        this.overlay.add(new THREE.LineLoop(new THREE.BufferGeometry().setFromPoints(patrol),
            new THREE.LineBasicMaterial({ color: 0xffd36b, depthTest: false })));
    }

    debug(geometry: boolean, markers: boolean): void {
        this.overlay.visible = geometry;
        this.showMarkers = markers;
    }

    clear(): void {
        for (const visual of this.entities.values()) this.scene.remove(visual.root);
        this.entities.clear();
        this.debug(false, false);
    }
}
