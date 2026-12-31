type Point = [number, number];

export type RecognizedGesture = { kind: 'bolt' | 'mend' | 'fire_bolt' | 'greater_mend' };

function delta(a: Point, b: Point): Point {
    return [b[0] - a[0], b[1] - a[1]];
}

function length(point: Point): number {
    return Math.hypot(...point);
}

export function recognizeSpell(points: Point[]): RecognizedGesture | null {
    const [x, y] = points[0];
    const [endX, endY] = points[points.length - 1];
    if (y - endY >= 0.18 && points.every(point => Math.abs(point[0] - x) <= 0.1) &&
        points.slice(1).every((point, i) => point[1] - points[i][1] <= 0.02)) {
        return { kind: 'bolt' };
    }
    let turn = 0;
    for (let i = 1; i < points.length; i++) if (points[i][1] >= points[turn][1]) turn = i;
    const [midX, midY] = points[turn];
    if (midX - x >= 0.1 && endX - midX >= 0.1 && midY - y >= 0.12 && midY - endY >= 0.12 &&
        points.slice(1).every((point, i) => {
            const [dx, dy] = delta(points[i], point);
            return dx >= -0.02 && (i < turn ? dy >= -0.02 : dy <= 0.02);
        })) return { kind: 'mend' };
    const minX = Math.min(...points.map(point => point[0]));
    const maxX = Math.max(...points.map(point => point[0]));
    const minY = Math.min(...points.map(point => point[1]));
    const height = midY - minY;
    const width = maxX - minX;
    if (width < 0.25 || height < 0.25 || length(delta(points[0], points[points.length - 1])) > 0.18) return null;
    const center = (minX + maxX) * 0.5;
    const lobe = (side: number) => points.some(point =>
        (point[0] - center) * side > width * 0.15 && point[1] < minY + height * 0.2);
    if (Math.abs(midX - center) < width * 0.22 && lobe(-1) && lobe(1) &&
        points.some(point => Math.abs(point[0] - center) < width * 0.15 &&
            point[1] > minY + height * 0.1 && point[1] < minY + height * 0.46)) {
        return { kind: 'greater_mend' };
    }
    const a = points[0];
    const b = points.reduce((best, point) => length(delta(a, point)) >= length(delta(a, best)) ? point : best);
    const [dx, dy] = delta(a, b);
    const area = (point: Point) => Math.abs((point[0] - a[0]) * dy - (point[1] - a[1]) * dx);
    const c = points.reduce((best, point) => area(point) >= area(best) ? point : best);
    if (area(c) < 0.08) return null;
    const edges: [Point, Point][] = [[a, b], [b, c], [c, a]];
    if (points.every(point => edges.some(([from, to]) => {
        const [u, v] = delta(from, to);
        const [px, py] = delta(from, point);
        const size = Math.hypot(u, v);
        const along = px * u + py * v;
        return Math.abs(px * v - py * u) <= 0.085 * size &&
            along >= -0.08 * size && along <= size * (size + 0.08);
    }))) return { kind: 'fire_bolt' };
    return null;
}
