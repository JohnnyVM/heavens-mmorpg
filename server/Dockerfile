FROM rust:1-bookworm AS build
WORKDIR /app
COPY Cargo.* ./
COPY server/ ./server/
COPY world-display/ ./world-display/
COPY maps/ ./maps/
RUN if [ -f Cargo.lock ]; then \
        cargo build --release --locked -p heavens-server; \
    else \
        cargo build --release -p heavens-server; \
    fi

FROM debian:bookworm-slim
RUN apt-get update \
    && apt-get install -y --no-install-recommends curl \
    && rm -rf /var/lib/apt/lists/*
COPY --from=build /app/target/release/heavens-server /usr/local/bin/heavens-server
ENV HEAVENS_BIND_ADDR=0.0.0.0:3000
USER 10001:10001
EXPOSE 3000
ENTRYPOINT ["/usr/local/bin/heavens-server"]
