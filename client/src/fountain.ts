import * as THREE from 'three/webgpu';

import { waterTexture } from './surfaces';

export function fountain(scene: THREE.Scene, basins: THREE.Mesh[]) {
    const water = waterTexture();
    const material = new THREE.MeshStandardMaterial({
        color: 0x55999b, roughness: .22, metalness: .18, bumpMap: water, bumpScale: .04,
        emissive: 0x194547, emissiveMap: water,
    });
    const lower = new THREE.Box3();
    const upper = new THREE.Box3();
    for (const basin of basins) {
        basin.material = material;
        // The GLB batches both basins into a single mesh. Split its vertices by height.
        const points = basin.geometry.getAttribute('position');
        const point = new THREE.Vector3();
        for (let i = 0; i < points.count; i++) {
            point.fromBufferAttribute(points, i);
            if (point.y < 1) lower.expandByPoint(point);
            else upper.expandByPoint(point);
        }
    }
    if (lower.isEmpty() || upper.isEmpty()) return;
    const center = lower.getCenter(new THREE.Vector3());
    const landing = lower.max.y;
    const start = upper.max.y + .38;
    const radius = Math.min(lower.max.x - center.x, lower.max.z - center.z) * .81;
    const stream = new THREE.MeshStandardMaterial({
        color: 0xbfe9ed, roughness: .17, transparent: true, opacity: .46, depthWrite: false,
    });
    const glint = new THREE.MeshBasicMaterial({ color: 0xe7fbff, transparent: true, opacity: .76, depthWrite: false });
    const spray = new THREE.InstancedMesh(new THREE.SphereGeometry(1, 6, 5), glint, 100);
    const ring = new THREE.RingGeometry(.95, 1, 32);
    const ripples = new THREE.InstancedMesh(ring, new THREE.MeshBasicMaterial({
        color: 0xc3ebed, transparent: true, opacity: .35, depthWrite: false,
    }), 20);
    const transform = new THREE.Object3D();
    const paths: THREE.CatmullRomCurve3[] = [];
    for (let i = 0; i < 10; i++) {
        const angle = i * Math.PI / 5;
        const direction = new THREE.Vector3(Math.cos(angle), 0, Math.sin(angle));
        const path = new THREE.CatmullRomCurve3([0, .2, .4, .6, .8, 1].map(t => {
            const point = center.clone().addScaledVector(direction, .09 + (radius - .09) * t);
            point.y = start + .46 * Math.sin(t * Math.PI) - (start - landing) * t;
            return point;
        }));
        paths.push(path);
        const jet = new THREE.Mesh(new THREE.TubeGeometry(path, 24, .017, 6), stream);
        scene.add(jet);
    }
    spray.frustumCulled = ripples.frustumCulled = false;
    scene.add(spray, ripples);
    let elapsed = 0;
    return (dt: number) => {
        elapsed += dt;
        water.offset.set(elapsed * .034, elapsed * -.025);
        paths.forEach((path, i) => {
            const end = path.points[path.points.length - 1];
            for (let j = 0; j < 2; j++) {
                const phase = (elapsed * 1.18 + i * .17 + j * .5) % 1;
                transform.position.copy(end);
                transform.position.y += .004;
                transform.rotation.set(-Math.PI / 2, 0, 0);
                transform.scale.setScalar(.026 + phase * .19);
                transform.updateMatrix();
                ripples.setMatrixAt(i * 2 + j, transform.matrix);
            }
            for (let j = 0; j < 10; j++) {
                const phase = (elapsed * 1.24 + j * .137 + i * .37) % 1;
                const droplet = j < 7;
                if (droplet) {
                    path.getPoint(phase, transform.position);
                    transform.position.y += .012 * Math.sin(phase * 14 + i);
                } else {
                    const t = (phase * 2.8) % 1;
                    const angle = i * 2.4 + j * 2;
                    transform.position.copy(end);
                    transform.position.x += .093 * t * Math.cos(angle);
                    transform.position.z += .093 * t * Math.sin(angle);
                    transform.position.y += .12 * 4 * t * (1 - t);
                }
                transform.rotation.set(0, 0, 0);
                transform.scale.setScalar(droplet ? .005 + .003 * Math.sin(phase * 9 + j) : .006);
                transform.updateMatrix();
                spray.setMatrixAt(i * 10 + j, transform.matrix);
            }
        });
        spray.instanceMatrix.needsUpdate = ripples.instanceMatrix.needsUpdate = true;
    };
}
