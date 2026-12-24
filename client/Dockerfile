FROM rust:1-bookworm AS wasm-build
WORKDIR /app
RUN rustup target add wasm32-unknown-unknown
COPY Cargo.* ./
COPY server/ ./server/
COPY world-display/ ./world-display/
RUN cargo build --locked --release --target wasm32-unknown-unknown -p heavens-world-display

FROM node:22-bookworm-slim AS build
WORKDIR /app
COPY client/package*.json ./
RUN if [ -f package-lock.json ]; then npm ci; else npm install; fi
COPY client/ ./
COPY --from=wasm-build /app/target/wasm32-unknown-unknown/release/heavens_world_display.wasm ./public/world-display.wasm
RUN npx tsc --noEmit && npx vite build

FROM nginx:stable-alpine
COPY client/nginx.conf /etc/nginx/conf.d/default.conf
COPY --from=build /app/dist/ /usr/share/nginx/html/
EXPOSE 80
