FROM rust:slim-bookworm AS builder
WORKDIR /app
COPY . .
RUN cargo build --release --bin elevator-simulator

FROM debian:bookworm-slim AS base

LABEL name="elevator-simulator"
LABEL org.opencontainers.image.title="elevator-simulator"
LABEL org.opencontainers.image.description="Elevator simulator for the automatic FAT orchestrator"

WORKDIR /app

COPY --from=builder /app/target/release/elevator-simulator /usr/local/bin/elevator-simulator

RUN apt-get update && apt-get install -y curl && rm -rf /var/lib/apt/lists/*

# Pre-embed standard tools
RUN curl -fsSL https://github.com/TTK4145/Project-resources/releases/download/v1.1.3/hall_request_assigner -o /usr/local/bin/hall_request_assigner

RUN chmod +x /usr/local/bin/*

ENTRYPOINT ["elevator-simulator"]
