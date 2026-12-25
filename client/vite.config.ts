import { defineConfig } from 'vite';

const proxy = {
    '/ws': { target: 'ws://127.0.0.1:3000', ws: true },
    '/portal': 'http://127.0.0.1:3000',
    '/maps': 'http://127.0.0.1:3000',
    '/health': 'http://127.0.0.1:3000',
};

export default defineConfig({
    server: { host: '127.0.0.1', port: 5173, strictPort: true, proxy },
    preview: { host: '127.0.0.1', port: 4173, strictPort: true, proxy },
});
