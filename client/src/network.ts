import { VERSION, type BowDraw, type ClientMessage, type CombatInput, type Role, type ServerMessage } from './protocol';

export class Connection {
    private readonly socket: WebSocket;
    private moving = false;
    private draw?: BowDraw;
    private angle = 0;
    private actor: string | null = null;
    private joined = false;

    constructor(role: Role, token: string, onMessage: (message: ServerMessage, received: number) => void, onClose: () => void, onError: (message: string) => void) {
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
            this.send({ type: 'hello', version: VERSION, role, ...(role !== 'player' ? { token } : {}) });
        });
        this.socket.addEventListener('message', event => {
            try {
                // The local authoritative server is the trusted source for this development protocol.
                const message = JSON.parse(event.data) as ServerMessage;
                if (message.type === 'welcome') {
                    if (message.version !== VERSION || message.role !== role) {
                        reportError('Server protocol version or session role does not match the client. Rebuild the client and server.');
                        this.close();
                        return;
                    }
                    this.send({ type: 'join_instance' });
                }
                if (message.type === 'snapshot' && !Array.isArray(message.combat_events)) {
                    reportError('The Heavens server is missing combat events. Rebuild the client and server.');
                    this.close();
                    return;
                }
                if (message.type === 'joined') {
                    this.joined = true;
                    window.clearTimeout(handshakeTimeout);
                }
                onMessage(message, event.timeStamp);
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

    resetInput(actor: string | null, angle: number): void {
        this.actor = actor;
        this.angle = angle;
        this.moving = false;
        this.draw = undefined;
    }

    command(line: string): void {
        if (this.joined) this.send({ type: 'command', line });
    }

    gameplay(name: string, args: object): void {
        if (this.actor !== null) {
            this.command(name + ' ' + JSON.stringify({ ...args, alias: this.actor }));
        }
    }

    private aim(angle: number): void {
        if (angle !== this.angle) {
            this.gameplay('/aim', { angle });
            this.angle = angle;
        }
    }

    move(forward: number, strafe: number, yaw: number, draw: BowDraw | null = null): void {
        if (!this.joined || this.actor === null) return;
        if (draw) {
            if (yaw !== this.angle || draw.strength !== this.draw?.strength ||
                draw.offset !== this.draw.offset || draw.pitch !== this.draw.pitch) {
                this.act({ type: 'draw', yaw, draw });
            }
        } else {
            this.aim(yaw);
        }
        const moving = !!(forward || strafe);
        if (moving || this.moving) this.gameplay('/move', { forward, strafe });
        this.moving = moving;
    }

    act(input: CombatInput, strikeHeight?: number): void {
        if (!this.joined || this.actor === null) return;
        if (input.type === 'draw') {
            this.gameplay('/draw', { angle: input.yaw, ...input.draw, cancel: input.cancel });
            this.draw = input.draw;
            this.angle = input.yaw;
            return;
        }
        this.draw = undefined;
        this.aim(input.yaw);
        if (input.type !== 'attack') {
            this.gameplay('/talk', {});
            return;
        }
        const target = strikeHeight === undefined ? undefined : { yaw: input.yaw, height: strikeHeight };
        this.gameplay('/attack', {
            kind: input.kind, data: input.data,
            aim: input.kind === 'melee' ? target : undefined,
            slash: input.kind === 'heavy_strike' ? target : undefined,
        });
    }

    close(): void { this.socket.close(); }
}
