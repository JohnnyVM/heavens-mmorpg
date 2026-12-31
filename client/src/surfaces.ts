import * as THREE from 'three/webgpu';

export function random(seed: number) {
    return () => {
        seed = (Math.imul(seed, 1664525) + 1013904223) >>> 0;
        return seed / 4294967296;
    };
}

export function canvas(size: number) {
    const surface = document.createElement('canvas');
    surface.width = surface.height = size;
    return surface.getContext('2d')!;
}

export function texture(ctx: CanvasRenderingContext2D, colorSpace: THREE.ColorSpace = THREE.SRGBColorSpace) {
    const map = new THREE.CanvasTexture(ctx.canvas);
    map.colorSpace = colorSpace;
    map.wrapS = map.wrapT = THREE.RepeatWrapping;
    map.anisotropy = 4;
    return map;
}

export function weather(ctx: CanvasRenderingContext2D, rng: () => number) {
    const size = ctx.canvas.width;
    const image = ctx.getImageData(0, 0, size, size);
    const pixels = image.data;
    const noise = new Float32Array(size * size);
    // Wrap every octave so weathering continues across the texture edges.
    for (let cells = 4; cells <= size; cells *= 2) {
        const grid = Float32Array.from({ length: cells * cells }, () => rng() - 0.5);
        const amplitude = cells < 32 ? 26 : 17;
        for (let y = 0; y < size; y++) {
            const row = y * cells / size;
            const a = Math.floor(row) * cells, b = (a + cells) % grid.length;
            const v = row % 1;
            for (let x = 0; x < size; x++) {
                const col = x * cells / size;
                const i = Math.floor(col), j = (i + 1) % cells;
                const u = col % 1;
                const top = grid[a+i] * (1-u) + grid[a+j] * u;
                const bottom = grid[b+i] * (1-u) + grid[b+j] * u;
                noise[y * size + x] += (top * (1-v) + bottom * v) * amplitude;
            }
        }
    }
    for (let i = 0; i < noise.length; i++) {
        const value = noise[i] + (rng() - 0.5) * 22;
        for (let c = 0; c < 3; c++) pixels[i*4+c] += value;
    }
    ctx.putImageData(image, 0, 0);
    return texture(ctx);
}

export function waterTexture() {
    const ctx = canvas(256);
    const image = ctx.createImageData(256, 256);
    for (let y = 0; y < 256; y++) {
        for (let x = 0; x < 256; x++) {
            const u = x * Math.PI / 128, v = y * Math.PI / 128;
            const wave = Math.sin(4 * u + 2 * Math.cos(3 * v)) + Math.sin(7 * v + 3 * Math.sin(2 * u));
            const i = (y * 256 + x) * 4;
            image.data[i] = image.data[i + 1] = image.data[i + 2] = 128 + wave * 55;
            image.data[i + 3] = 255;
        }
    }
    ctx.putImageData(image, 0, 0);
    return texture(ctx, THREE.NoColorSpace);
}

export function surface(mesh: THREE.Mesh, material: THREE.MeshStandardMaterial, scale: number) {
    const geometry = mesh.geometry;
    const pos = geometry.getAttribute('position');
    const normal = geometry.getAttribute('normal');
    const uv = new Float32Array(pos.count * 2);
    for (let i = 0; i < pos.count; i++) {
        const top = Math.abs(normal.getY(i)) > 0.5;
        uv[i * 2] = (Math.abs(normal.getX(i)) > 0.5 ? pos.getZ(i) : pos.getX(i)) / scale;
        uv[i * 2 + 1] = (top ? pos.getZ(i) : pos.getY(i)) / scale;
    }
    geometry.setAttribute('uv', new THREE.BufferAttribute(uv, 2));
    mesh.material = material;
}
