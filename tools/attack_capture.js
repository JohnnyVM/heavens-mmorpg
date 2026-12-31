// Bundled only for the local attack review. Both cameras share the game's scene.
import { WorldRenderer } from '../client/src/rendering';
import { CameraManager, eyeHeight } from '../client/src/camera';
import { Connection } from '../client/src/network';
import { version } from '../client/package.json';

const view = { yaw: 0, pitch: 0, forward: 0, strafe: 0, draw: null };
const samples = [];
let world, camera, connection;

window.connectReview = async token => {
    const { map } = await (await fetch('/portal')).json();
    world = await WorldRenderer.create(document.body, map, console.info);
    world.renderer.setSize(640, 384);
    const cameras = new CameraManager(view, world.map);
    camera = cameras.camera;
    camera.aspect = 640 / 384;
    camera.updateProjectionMatrix();
    world.attachCamera(camera);
    window.reviewVersion = version;
    connection = new Connection('observer', token, message => {
        if (message.type === 'snapshot') samples.push(message);
    }, () => {}, console.error);
};

window.readTick = async tick => {
    const deadline = performance.now() + 10000;
    while (samples.at(-1)?.tick !== tick) {
        if (performance.now() > deadline) throw Error('Missing server tick ' + tick);
        await new Promise(resolve => setTimeout(resolve, 5));
    }
    return samples.splice(0).at(-1);
};

function capture() {
    world.renderer.render(world.scene, camera);
    return world.renderer.domElement.toDataURL('image/jpeg', .84);
}

async function recordAngle({ snapshots, attacker, pitch, distance, rate }, firstPerson) {
    world.clear();
    view.pitch = pitch;
    const frames = [];
    for (const snapshot of snapshots) {
        world.apply(snapshot);
        const actor = snapshot.entities.find(entity => entity.id === attacker);
        const [x, , z] = actor.position;
        const step = 1 / (10 * rate);
        if (firstPerson) {
            camera.position.set(x, eyeHeight, z);
            camera.rotation.set(pitch, actor.yaw, 0, 'YXZ');
        } else {
            const span = Math.max(2.65, distance * .85);
            camera.position.set(x + span, 1.45 + span * .32, z - distance * .5 + 1.1);
            camera.lookAt(x, .85, z - distance * .5);
        }
        for (let i = 0; i < rate; ++i) {
            // WebGPU updates skinned bones once per animation frame. A synchronous
            // loop advances the rigid weapons while the hands stay on the old pose.
            await new Promise(requestAnimationFrame);
            world.update(step, attacker, firstPerson ? pitch : undefined, view);
            frames.push(capture());
        }
    }
    return frames;
}

// Each pass owns its rig. Never switch camera poses between consecutive updates.
window.record = async options => {
    const first = await recordAngle(options, true);
    const side = await recordAngle(options, false);
    return first.map((frame, i) => [frame, side[i]]);
};
