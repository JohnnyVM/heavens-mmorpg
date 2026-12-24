import { INSTANCE_ID, VERSION, type ClientMessage, type CombatInput, type Role, type ServerMessage } from './protocol';

export class Connection {
    private readonly socket: WebSocket;
    private sequence = 0;
    private actionSequence = 0;
    private joined = false;

    constructor(role: Role, token: string, onMessage: (message: ServerMessage) => void, onClose: () => void, onError: (message: string) => void) {
        const url = new URL('/ws', window.location.href);
        url.protocol = url.protocol === 'https:' ? 'wss:' : 'ws:';
        this.socket = new WebSocket(url);
        let failureReported = false;
        const reportError = (message: string) => {
            failureReported = true;
            onError(message);
        };
        const handshakeTimeout = window.setTimeout(() => {
            if (!this.joined) {
                reportError('Connection timed out. Check /health and the Docker server logs.');
                this.close();
            }
        }, 12000);
        this.socket.addEventListener('open', () => {
            this.send({ type: 'hello', version: VERSION, role, ...(role === 'observer' ? { token } : {}) });
        });
        this.socket.addEventListener('message', event => {
            try {
                // The local authoritative server is the trusted source for this development protocol.
                const message = JSON.parse(event.data) as ServerMessage;
                if (message.type === 'welcome') {
                    if (message.version !== VERSION || message.role !== role) {
                        reportError('Server protocol version or session role does not match the client. Rebuild both containers.');
                        this.close();
                        return;
                    }
                    this.send({ type: 'join_instance', instance_id: INSTANCE_ID });
                }
                if (message.type === 'joined') {
                    this.joined = true;
                    window.clearTimeout(handshakeTimeout);
                }
                onMessage(message);
            } catch (error) {
                console.error('Invalid server message', error);
                reportError('Invalid server message. Rebuild both containers.');
                this.close();
            }
        });
        this.socket.addEventListener('close', event => {
            window.clearTimeout(handshakeTimeout);
            if (!this.joined && event.code === 1006 && !failureReported) {
                reportError('Could not connect to the world server. Check /health and Docker logs.');
            }
            this.joined = false;
            onClose();
        });
        this.socket.addEventListener('error', () => console.error('WebSocket connection failed', url.href));
    }

    private send(message: ClientMessage): void {
        if (this.socket.readyState === WebSocket.OPEN) this.socket.send(JSON.stringify(message));
    }

    move(forward: number, strafe: number, yaw: number): void {
        if (!this.joined || this.socket.bufferedAmount > 8192) return;
        this.send({ type: 'move_input', sequence: ++this.sequence, forward, strafe, yaw });
    }

    act(input: CombatInput): void {
        if (!this.joined || this.socket.bufferedAmount > 8192) return;
        this.send({ ...input, sequence: ++this.actionSequence });
    }

    close(): void { this.socket.close(); }
}
