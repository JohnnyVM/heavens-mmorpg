import assert from 'node:assert/strict';

export const protocolVersion = 14;
export const entity = (snapshot, id) => snapshot.entities.find(e => e.id === id);

export function sessions(baseUrl) {
    const url = new URL('/ws', baseUrl);
    url.protocol = url.protocol === 'https:' ? 'wss:' : 'ws:';
    const connections = [];

    function connect() {
        const socket = new WebSocket(url);
        connections.push(socket);
        const messages = [];
        socket.addEventListener('message', event => {
            const received = performance.now();
            messages.push({ ...JSON.parse(event.data), received });
        });
        async function waitFor(predicate, timeoutMs = 6000) {
            const deadline = Date.now() + timeoutMs;
            while (Date.now() < deadline) {
                const index = messages.findIndex(predicate);
                if (index >= 0) return messages.splice(index, 1)[0];
                if (socket.readyState === WebSocket.CLOSED) throw new Error('Socket closed before expected message.');
                await new Promise(resolve => setTimeout(resolve, 10));
            }
            throw new Error('Timed out waiting for a matching server message.');
        }
        const ready = new Promise((resolve, reject) => {
            socket.addEventListener('open', resolve, { once: true });
            socket.addEventListener('error', reject, { once: true });
        });
        return { socket, ready, waitFor, send: message => socket.send(JSON.stringify(message)) };
    }

    async function join(role, observerToken, instance_id) {
        const client = connect();
        await client.ready;
        client.send({ type: 'hello', version: protocolVersion, role, ...(observerToken ? { token: observerToken } : {}) });
        const welcome = await client.waitFor(m => m.type === 'welcome');
        assert.equal(welcome.version, protocolVersion);
        assert.equal(welcome.tick_hz, 10);
        client.send({ type: 'join_instance', instance_id });
        const joined = await client.waitFor(m => m.type === 'joined');
        return { ...client, id: joined.npc_id, command: line => client.send({ type: 'command', line }) };
    }

    function close() {
        for (const socket of connections) socket.close();
    }

    return { connect, join, close };
}
