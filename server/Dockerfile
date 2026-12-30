FROM rust:1-bookworm AS build
WORKDIR /app
COPY Cargo.* ./
COPY server/ ./server/
COPY world-display/ ./world-display/
COPY physics/ ./physics/
COPY resources/skeletons/ ./resources/skeletons/
RUN cargo build --release --locked -p heavens-server

FROM rust:1-bookworm AS wasm
WORKDIR /app
RUN rustup target add wasm32-unknown-unknown
COPY Cargo.* ./
COPY server/ ./server/
COPY world-display/ ./world-display/
COPY physics/ ./physics/
COPY resources/skeletons/ ./resources/skeletons/
RUN cargo build --locked --release --target wasm32-unknown-unknown -p heavens-world-display

FROM node:22-bookworm-slim AS client
WORKDIR /app
COPY client/package*.json ./
RUN npm ci
COPY client/ ./
COPY --from=wasm /app/target/wasm32-unknown-unknown/release/heavens_world_display.wasm ./public/world-display.wasm
RUN npx tsc --noEmit && npx vite build

FROM debian:bookworm-slim
WORKDIR /app
RUN apt-get update \
    && apt-get install -y --no-install-recommends curl \
    && rm -rf /var/lib/apt/lists/*
COPY --from=build /app/target/release/heavens-server /usr/local/bin/heavens-server
COPY --from=client /app/dist/ ./client/dist/
COPY resources/ ./resources/
COPY scripts/ ./scripts/
ENV HEAVENS_BIND_ADDR=0.0.0.0:3000
USER 10001:10001
EXPOSE 3000
ENTRYPOINT ["/usr/local/bin/heavens-server"]
