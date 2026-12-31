import * as THREE from 'three/webgpu';

function sealTexture() {
    const canvas = document.createElement('canvas');
    canvas.width = canvas.height = 256;
    const ink = canvas.getContext('2d')!;
    ink.translate(128, 128);
    const glow = ink.createRadialGradient(0, 0, 0, 0, 0, 128);
    glow.addColorStop(0, '#fff');
    glow.addColorStop(.24, '#ffffff90');
    glow.addColorStop(.65, '#ffffff26');
    glow.addColorStop(1, '#ffffff00');
    ink.fillStyle = glow;
    ink.fillRect(-128, -128, 256, 256);
    ink.strokeStyle = '#fff';
    ink.lineWidth = 2;
    for (const radius of [68, 92, 98]) {
        ink.beginPath();
        ink.arc(0, 0, radius, 0, 2 * Math.PI);
        ink.stroke();
    }
    for (let i = 0; i < 12; i++) {
        ink.rotate(Math.PI / 6);
        ink.beginPath();
        ink.moveTo(0, 68);
        ink.lineTo(5, 80);
        ink.lineTo(0, 92);
        ink.lineTo(-5, 80);
        ink.closePath();
        ink.stroke();
    }
    return new THREE.CanvasTexture(canvas);
}

const seal = sealTexture();
const spark = new THREE.OctahedronGeometry(.009);
const blue = 0x78dfff;

export class CastingEffect {
    private readonly ring = new THREE.Sprite(new THREE.SpriteMaterial({
        map: seal, blending: THREE.AdditiveBlending, depthWrite: false,
    }));
    private readonly light = new THREE.MeshBasicMaterial({ color: 0xffffff });
    private readonly sparks = Array.from({ length: 8 }, () => new THREE.Mesh(spark, this.light));
    private readonly group = new THREE.Group();
    private charge = 0;
    private release = 0;
    private color = blue;

    constructor() {
        this.group.add(this.ring, ...this.sparks);
    }

    cast(action: string) {
        this.release = 1;
        this.color = action === 'fire_bolt' ? 0xff7940
            : action === 'mend' || action === 'greater_mend' ? 0x77ffac : blue;
    }

    update(focus: THREE.Object3D | undefined, drawing: boolean, dt: number) {
        this.charge = drawing ? Math.min(1, this.charge + dt * 4) : 0;
        this.release = Math.max(0, this.release - dt / .55);
        if (!focus || (!this.charge && !this.release)) {
            this.group.removeFromParent();
            return;
        }
        if (this.group.parent !== focus) focus.add(this.group);
        const burst = this.release ? 1 - this.release : 0;
        const radius = .06 + .035 * this.charge + .17 * burst;
        this.ring.scale.setScalar(radius * 2.6);
        this.ring.material.rotation += dt * 2;
        this.ring.material.color.setHex(this.release ? this.color : blue);
        this.ring.material.opacity = Math.max(this.charge * .8, this.release);
        this.light.color.copy(this.ring.material.color);
        this.sparks.forEach((spark, i) => {
            const angle = i * Math.PI / 4 - this.ring.material.rotation;
            spark.position.set(Math.cos(angle) * radius, Math.sin(angle) * radius, .04);
            spark.scale.setScalar(this.ring.material.opacity);
        });
    }

    dispose() {
        this.group.removeFromParent();
        this.ring.material.dispose();
        this.light.dispose();
    }
}
